//! The XML data resource (`wim.xml`): a bounded, allocation-free reader over the raw bytes.
//!
//! The resource is UTF-16LE text that begins with a U+FEFF byte-order mark; the root is `<WIM>` and each image is an
//! `<IMAGE INDEX="n">` child (`docs/sources.md` "XML data"). The paper gives no schema, so unknown elements are
//! skipped and element order is not assumed.
//!
//! **The XML never supplies an offset, a length or a count that this crate acts on.** It is untrusted text. What it
//! says about an image (counts, times, names) is reported to the caller and never used to size a buffer or to
//! seek; the caller compares it with the header and the lookup table.
//!
//! What is refused, up front, by [`Xml::new`] (the whole document is walked once, so a later [`Xml::images`] walk
//! cannot meet a new error):
//!
//! - an odd length, a length above the caller's cap, and a missing BOM (a big-endian BOM is also "missing");
//! - any `<!DOCTYPE`, any `<!ENTITY`, and any `&name;` that is not one of the five predefined entities
//!   (`&lt; &gt; &amp; &quot; &apos;`) or a numeric character reference to a valid scalar value. **No entity is
//!   ever expanded beyond those**, so there is nothing to bomb;
//! - CDATA sections and other `<!` markup (unsupported, not silently misread);
//! - mismatched or unclosed tags, more than one root, text outside the root, and nesting deeper than
//!   [`MAX_DEPTH`]. Nesting is tracked in a fixed array of name ranges; there is no heap.
//!
//! Accepted and skipped: the XML declaration and other `<? ... ?>` instructions, and comments.
//!
//! Unverified: nothing here was checked against a real image's XML (`wim.spec.realimage`). In particular whether a
//! real writer ever emits a numeric character reference, CDATA, a namespace or a different root name is unknown.

use crate::Error;
use core::char::{REPLACEMENT_CHARACTER, decode_utf16};

/// The deepest element nesting accepted (open elements at once, the root counting as one). The paper's sample is
/// three deep and [MS-WDSOSD] 4.4 five; this is the crate's cap, not a format rule.
pub const MAX_DEPTH: usize = 16;

/// The longest character reference body accepted, in UTF-16 units, between `&` and `;`.
const MAX_REF_LEN: usize = 11;

const LT: u16 = b'<' as u16;
const GT: u16 = b'>' as u16;
const SLASH: u16 = b'/' as u16;
const AMP: u16 = b'&' as u16;
const SEMI: u16 = b';' as u16;
const EQ: u16 = b'=' as u16;
const DQUOTE: u16 = b'"' as u16;
const SQUOTE: u16 = b'\'' as u16;
const BOM: u16 = 0xFEFF;

/// Read UTF-16LE unit `i` of `bytes`, or `None` past the end.
fn unit(bytes: &[u8], i: usize) -> Option<u16> {
    let at = i.checked_mul(2)?;
    let pair = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([pair[0], pair[1]]))
}

const fn is_space(u: u16) -> bool {
    matches!(u, 0x20 | 0x09 | 0x0A | 0x0D)
}

/// A UTF-16LE view with unit-indexed access; every position below is in units.
#[derive(Clone, Copy)]
struct Doc<'a> {
    bytes: &'a [u8],
}

impl Doc<'_> {
    fn len(self) -> usize {
        self.bytes.len() / 2
    }

    fn at(self, i: usize) -> Option<u16> {
        unit(self.bytes, i)
    }

    fn starts_with(self, i: usize, s: &str) -> bool {
        s.bytes()
            .enumerate()
            .all(|(k, b)| self.at(i + k) == Some(u16::from(b)))
    }

    /// Whether units `s..e` spell the ASCII string `t`.
    fn range_is(self, s: usize, e: usize, t: &str) -> bool {
        e >= s && e - s == t.len() && self.starts_with(s, t)
    }

    /// The first position at or after `from` where `pat` starts.
    fn find(self, from: usize, pat: &str) -> Option<usize> {
        let len = self.len();
        let mut i = from;
        while i + pat.len() <= len {
            if self.starts_with(i, pat) {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn skip_space(self, mut i: usize) -> usize {
        while self.at(i).is_some_and(is_space) {
            i += 1;
        }
        i
    }

    /// The end of the name that starts at `i` (equal to `i` if there is no name).
    fn name_end(self, mut i: usize) -> usize {
        while let Some(u) = self.at(i) {
            if is_space(u) || matches!(u, LT | GT | SLASH | EQ | AMP | DQUOTE | SQUOTE) {
                break;
            }
            i += 1;
        }
        i
    }

    fn same_range(self, a: (usize, usize), b: (usize, usize)) -> bool {
        a.1 - a.0 == b.1 - b.0 && (0..a.1 - a.0).all(|k| self.at(a.0 + k) == self.at(b.0 + k))
    }

    /// The scalar value a character reference body (the text between `&` and `;`) stands for.
    fn ref_value(self, s: usize, e: usize) -> Option<u32> {
        for (name, value) in [
            ("lt", '<'),
            ("gt", '>'),
            ("amp", '&'),
            ("quot", '"'),
            ("apos", '\''),
        ] {
            if self.range_is(s, e, name) {
                return Some(u32::from(value));
            }
        }
        if self.at(s) != Some(u16::from(b'#')) {
            return None;
        }
        let (radix, from) = if matches!(self.at(s + 1), Some(0x78 | 0x58)) {
            (16, s + 2)
        } else {
            (10, s + 1)
        };
        if from >= e {
            return None;
        }
        let mut v: u32 = 0;
        for i in from..e {
            let d = char::from_u32(u32::from(self.at(i)?))?.to_digit(radix)?;
            v = v.checked_mul(radix)?.checked_add(d)?;
            if v > 0x0010_FFFF {
                return None;
            }
        }
        // zero and the surrogate range are not scalar values; `from_u32` refuses the latter
        if v == 0 {
            return None;
        }
        char::from_u32(v).map(u32::from)
    }

    /// Check every `&` in `s..e` is a reference this reader decodes.
    fn check_refs(self, s: usize, e: usize) -> Result<(), Error> {
        let mut i = s;
        while i < e {
            if self.at(i) == Some(AMP) {
                let limit = e.min(i + 2 + MAX_REF_LEN);
                let semi = (i + 1..limit)
                    .find(|&k| self.at(k) == Some(SEMI))
                    .ok_or(Error::XmlEntity)?;
                self.ref_value(i + 1, semi).ok_or(Error::XmlEntity)?;
                i = semi + 1;
            } else {
                i += 1;
            }
        }
        Ok(())
    }

    /// One step inside a start tag, from `i`: an attribute, or the end of the tag.
    fn attr_step(self, i: usize) -> Result<AttrStep, Error> {
        let i = self.skip_space(i);
        match self.at(i) {
            None => Err(Error::XmlMalformed),
            Some(GT) => Ok(AttrStep::End {
                empty: false,
                next: i + 1,
            }),
            Some(SLASH) => {
                if self.at(i + 1) == Some(GT) {
                    Ok(AttrStep::End {
                        empty: true,
                        next: i + 2,
                    })
                } else {
                    Err(Error::XmlMalformed)
                }
            }
            Some(_) => {
                let name_end = self.name_end(i);
                if name_end == i {
                    return Err(Error::XmlMalformed);
                }
                let j = self.skip_space(name_end);
                if self.at(j) != Some(EQ) {
                    return Err(Error::XmlMalformed);
                }
                let j = self.skip_space(j + 1);
                let Some(quote @ (DQUOTE | SQUOTE)) = self.at(j) else {
                    return Err(Error::XmlMalformed);
                };
                let start = j + 1;
                let mut k = start;
                loop {
                    match self.at(k) {
                        None | Some(LT) => return Err(Error::XmlMalformed),
                        Some(u) if u == quote => break,
                        Some(_) => k += 1,
                    }
                }
                self.check_refs(start, k)?;
                Ok(AttrStep::Attr {
                    name: (i, name_end),
                    value: (start, k),
                    next: k + 1,
                })
            }
        }
    }
}

enum AttrStep {
    Attr {
        name: (usize, usize),
        value: (usize, usize),
        next: usize,
    },
    End {
        empty: bool,
        next: usize,
    },
}

#[derive(Clone, Copy)]
enum Kind {
    Start { name: (usize, usize), attrs: usize },
    End,
    Text { range: (usize, usize) },
}

/// A token and the number of open elements it sits in: a start tag counts its own element (the root is 1), a text
/// is in the innermost open element, an end tag carries the depth of the element it closes.
#[derive(Clone, Copy)]
struct Event {
    kind: Kind,
    depth: usize,
}

/// The tokenizer and the well-nestedness check: a fixed array of name ranges, no heap.
struct Walker<'a> {
    doc: Doc<'a>,
    pos: usize,
    stack: [(usize, usize); MAX_DEPTH],
    depth: usize,
    pending_end: bool,
    roots: usize,
}

impl<'a> Walker<'a> {
    fn new(doc: Doc<'a>) -> Self {
        Self {
            doc,
            pos: 1, // past the BOM
            stack: [(0, 0); MAX_DEPTH],
            depth: 0,
            pending_end: false,
            roots: 0,
        }
    }

    fn next_event(&mut self) -> Result<Option<Event>, Error> {
        let doc = self.doc;
        if self.pending_end {
            self.pending_end = false;
            let depth = self.depth;
            self.depth -= 1;
            return Ok(Some(Event {
                kind: Kind::End,
                depth,
            }));
        }
        loop {
            let Some(first) = doc.at(self.pos) else {
                if self.depth != 0 || self.roots == 0 {
                    return Err(Error::XmlMalformed);
                }
                return Ok(None);
            };
            if first != LT {
                let start = self.pos;
                let mut end = start;
                while doc.at(end).is_some_and(|u| u != LT) {
                    end += 1;
                }
                doc.check_refs(start, end)?;
                self.pos = end;
                if self.depth == 0 {
                    if (start..end).all(|i| doc.at(i).is_some_and(is_space)) {
                        continue;
                    }
                    return Err(Error::XmlMalformed);
                }
                return Ok(Some(Event {
                    kind: Kind::Text {
                        range: (start, end),
                    },
                    depth: self.depth,
                }));
            }
            match doc.at(self.pos + 1) {
                None => return Err(Error::XmlMalformed),
                Some(0x3F) => {
                    // `<? ... ?>`: the XML declaration or another instruction
                    let end = doc.find(self.pos + 2, "?>").ok_or(Error::XmlMalformed)?;
                    self.pos = end + 2;
                }
                Some(0x21) => {
                    if doc.starts_with(self.pos, "<!--") {
                        let end = doc.find(self.pos + 4, "-->").ok_or(Error::XmlMalformed)?;
                        self.pos = end + 3;
                    } else if doc.starts_with(self.pos, "<!DOCTYPE") {
                        return Err(Error::XmlDoctype);
                    } else if doc.starts_with(self.pos, "<!ENTITY") {
                        return Err(Error::XmlEntity);
                    } else {
                        return Err(Error::XmlUnsupportedMarkup);
                    }
                }
                Some(SLASH) => return self.end_tag().map(Some),
                Some(_) => return self.start_tag().map(Some),
            }
        }
    }

    fn end_tag(&mut self) -> Result<Event, Error> {
        let doc = self.doc;
        let start = self.pos + 2;
        let end = doc.name_end(start);
        if end == start {
            return Err(Error::XmlMalformed);
        }
        let close = doc.skip_space(end);
        if doc.at(close) != Some(GT) || self.depth == 0 {
            return Err(Error::XmlMalformed);
        }
        let name = (start, end);
        if !doc.same_range(self.stack[self.depth - 1], name) {
            return Err(Error::XmlMalformed);
        }
        let depth = self.depth;
        self.depth -= 1;
        self.pos = close + 1;
        Ok(Event {
            kind: Kind::End,
            depth,
        })
    }

    fn start_tag(&mut self) -> Result<Event, Error> {
        let doc = self.doc;
        let start = self.pos + 1;
        let name_end = doc.name_end(start);
        if name_end == start {
            return Err(Error::XmlMalformed);
        }
        if self.depth == 0 {
            self.roots += 1;
            if self.roots > 1 {
                return Err(Error::XmlMalformed);
            }
        }
        let mut at = name_end;
        let (empty, next) = loop {
            match doc.attr_step(at)? {
                AttrStep::Attr { next, .. } => at = next,
                AttrStep::End { empty, next } => break (empty, next),
            }
        };
        if self.depth >= MAX_DEPTH {
            return Err(Error::XmlTooDeep);
        }
        let name = (start, name_end);
        self.stack[self.depth] = name;
        self.depth += 1;
        self.pos = next;
        if empty {
            self.pending_end = true;
        }
        Ok(Event {
            kind: Kind::Start {
                name,
                attrs: name_end,
            },
            depth: self.depth,
        })
    }
}

/// A validated XML data resource (`wim.xml`).
#[derive(Clone, Copy, Debug)]
pub struct Xml<'a> {
    bytes: &'a [u8],
}

impl<'a> Xml<'a> {
    /// Check `bytes` (the raw resource, BOM included) and keep a view of it.
    ///
    /// # Errors
    ///
    /// [`Error::XmlOddLength`] for an odd length, [`Error::XmlTooLarge`] above `max_len`, [`Error::XmlMissingBom`]
    /// without a little-endian BOM, [`Error::XmlDoctype`] or [`Error::XmlEntity`] for a declaration or a
    /// reference that is not accepted, [`Error::XmlTooDeep`], [`Error::XmlUnsupportedMarkup`] and
    /// [`Error::XmlMalformed`].
    pub fn new(bytes: &'a [u8], max_len: usize) -> Result<Self, Error> {
        if bytes.len() > max_len {
            return Err(Error::XmlTooLarge);
        }
        if bytes.len() % 2 != 0 {
            return Err(Error::XmlOddLength);
        }
        if unit(bytes, 0) != Some(BOM) {
            return Err(Error::XmlMissingBom);
        }
        let mut walker = Walker::new(Doc { bytes });
        while walker.next_event()?.is_some() {}
        Ok(Self { bytes })
    }

    /// The images, in document order: each `<IMAGE>` child of a `<WIM>` root. An image whose `INDEX` is missing or
    /// not a decimal `u32` yields an error item and the walk goes on. A root with another name yields nothing.
    #[must_use]
    pub fn images(&self) -> Images<'a> {
        Images {
            walker: Walker::new(Doc { bytes: self.bytes }),
            root_is_wim: false,
            current: None,
            finished: false,
        }
    }
}

/// Which child of `<IMAGE>` the walk is inside.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Other,
    Name,
    Description,
    Flags,
    DirCount,
    FileCount,
    TotalBytes,
    Creation,
    LastModification,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    None,
    High,
    Low,
}

type Span = Option<(usize, usize)>;

/// One `<IMAGE>`: the text of the fields this crate knows, as views of the resource. Nothing is decoded until asked.
#[derive(Clone, Copy, Debug)]
pub struct ImageInfo<'a> {
    bytes: &'a [u8],
    index: u32,
    name: Span,
    description: Span,
    flags: Span,
    dir_count: Span,
    file_count: Span,
    total_bytes: Span,
    creation: (Span, Span),
    last_modification: (Span, Span),
}

impl<'a> ImageInfo<'a> {
    fn text(&self, span: Span) -> Option<Utf16Text<'a>> {
        let (s, e) = span?;
        Some(Utf16Text {
            bytes: self.bytes.get(s * 2..e * 2)?,
        })
    }

    /// The `INDEX` attribute.
    #[must_use]
    pub const fn index(&self) -> u32 {
        self.index
    }

    /// `<NAME>`, if present.
    #[must_use]
    pub fn name(&self) -> Option<Utf16Text<'a>> {
        self.text(self.name)
    }

    /// `<DESCRIPTION>`, if present.
    #[must_use]
    pub fn description(&self) -> Option<Utf16Text<'a>> {
        self.text(self.description)
    }

    /// `<FLAGS>`, if present.
    #[must_use]
    pub fn flags(&self) -> Option<Utf16Text<'a>> {
        self.text(self.flags)
    }

    /// `<DIRCOUNT>` as a decimal `u64`: `Ok(None)` if absent.
    ///
    /// # Errors
    ///
    /// [`Error::XmlBadNumber`] if the text is not a decimal number that fits.
    pub fn dir_count(&self) -> Result<Option<u64>, Error> {
        self.text(self.dir_count)
            .map(Utf16Text::parse_dec)
            .transpose()
    }

    /// `<FILECOUNT>` as a decimal `u64`: `Ok(None)` if absent.
    ///
    /// # Errors
    ///
    /// [`Error::XmlBadNumber`] if the text is not a decimal number that fits.
    pub fn file_count(&self) -> Result<Option<u64>, Error> {
        self.text(self.file_count)
            .map(Utf16Text::parse_dec)
            .transpose()
    }

    /// `<TOTALBYTES>` of the image as a decimal `u64`: `Ok(None)` if absent.
    ///
    /// # Errors
    ///
    /// [`Error::XmlBadNumber`] if the text is not a decimal number that fits.
    pub fn total_bytes(&self) -> Result<Option<u64>, Error> {
        self.text(self.total_bytes)
            .map(Utf16Text::parse_dec)
            .transpose()
    }

    fn time(&self, parts: (Span, Span)) -> Result<Option<u64>, Error> {
        match (self.text(parts.0), self.text(parts.1)) {
            (None, None) => Ok(None),
            (Some(high), Some(low)) => {
                let high = high.parse_hex_word()?;
                let low = low.parse_hex_word()?;
                Ok(Some(u64::from(high) << 32 | u64::from(low)))
            }
            _ => Err(Error::XmlMalformed),
        }
    }

    /// `<CREATIONTIME>` as `HIGHPART << 32 | LOWPART`. The paper does not name the epoch; Windows FILETIME is the
    /// obvious reading (unverified). `Ok(None)` if the element is absent.
    ///
    /// # Errors
    ///
    /// [`Error::XmlBadNumber`] for a part that is not a `0x` hex word of at most 32 bits, [`Error::XmlMalformed`] if
    /// only one part is present.
    pub fn creation_time(&self) -> Result<Option<u64>, Error> {
        self.time(self.creation)
    }

    /// `<LASTMODIFICATIONTIME>`, read as [`ImageInfo::creation_time`] is.
    ///
    /// # Errors
    ///
    /// As [`ImageInfo::creation_time`].
    pub fn last_modification_time(&self) -> Result<Option<u64>, Error> {
        self.time(self.last_modification)
    }
}

struct Building<'a> {
    info: ImageInfo<'a>,
    index: Result<u32, Error>,
    field: Field,
    part: Part,
}

/// The images of an [`Xml`], from [`Xml::images`].
pub struct Images<'a> {
    walker: Walker<'a>,
    root_is_wim: bool,
    current: Option<Building<'a>>,
    finished: bool,
}

impl<'a> Images<'a> {
    fn begin(&self, attrs: usize) -> Building<'a> {
        let doc = self.walker.doc;
        let mut index = Err(Error::XmlMalformed);
        let mut at = attrs;
        while let Ok(AttrStep::Attr { name, value, next }) = doc.attr_step(at) {
            if doc.range_is(name.0, name.1, "INDEX") {
                let text = Utf16Text {
                    bytes: doc.bytes.get(value.0 * 2..value.1 * 2).unwrap_or(&[]),
                };
                index = text
                    .parse_dec()
                    .and_then(|v| u32::try_from(v).map_err(|_| Error::XmlBadNumber));
                break;
            }
            at = next;
        }
        Building {
            info: ImageInfo {
                bytes: doc.bytes,
                index: 0,
                name: None,
                description: None,
                flags: None,
                dir_count: None,
                file_count: None,
                total_bytes: None,
                creation: (None, None),
                last_modification: (None, None),
            },
            index,
            field: Field::Other,
            part: Part::None,
        }
    }

    fn handle(&mut self, event: Event) -> Option<Result<ImageInfo<'a>, Error>> {
        let doc = self.walker.doc;
        match event.kind {
            Kind::Start { name, attrs } => match event.depth {
                1 => self.root_is_wim = doc.range_is(name.0, name.1, "WIM"),
                2 if self.root_is_wim && doc.range_is(name.0, name.1, "IMAGE") => {
                    self.current = Some(self.begin(attrs));
                }
                3 => {
                    if let Some(b) = self.current.as_mut() {
                        b.part = Part::None;
                        b.field = [
                            ("NAME", Field::Name),
                            ("DESCRIPTION", Field::Description),
                            ("FLAGS", Field::Flags),
                            ("DIRCOUNT", Field::DirCount),
                            ("FILECOUNT", Field::FileCount),
                            ("TOTALBYTES", Field::TotalBytes),
                            ("CREATIONTIME", Field::Creation),
                            ("LASTMODIFICATIONTIME", Field::LastModification),
                        ]
                        .into_iter()
                        .find(|(n, _)| doc.range_is(name.0, name.1, n))
                        .map_or(Field::Other, |(_, f)| f);
                    }
                }
                4 => {
                    if let Some(b) = self.current.as_mut() {
                        b.part = if doc.range_is(name.0, name.1, "HIGHPART") {
                            Part::High
                        } else if doc.range_is(name.0, name.1, "LOWPART") {
                            Part::Low
                        } else {
                            Part::None
                        };
                    }
                }
                _ => {}
            },
            Kind::Text { range } => {
                if let Some(b) = self.current.as_mut() {
                    let slot = match (event.depth, b.field, b.part) {
                        (3, Field::Name, _) => Some(&mut b.info.name),
                        (3, Field::Description, _) => Some(&mut b.info.description),
                        (3, Field::Flags, _) => Some(&mut b.info.flags),
                        (3, Field::DirCount, _) => Some(&mut b.info.dir_count),
                        (3, Field::FileCount, _) => Some(&mut b.info.file_count),
                        (3, Field::TotalBytes, _) => Some(&mut b.info.total_bytes),
                        (4, Field::Creation, Part::High) => Some(&mut b.info.creation.0),
                        (4, Field::Creation, Part::Low) => Some(&mut b.info.creation.1),
                        (4, Field::LastModification, Part::High) => {
                            Some(&mut b.info.last_modification.0)
                        }
                        (4, Field::LastModification, Part::Low) => {
                            Some(&mut b.info.last_modification.1)
                        }
                        _ => None,
                    };
                    // The first text of a field wins. (Not a let-chain: those need a compiler newer than the MSRV.)
                    match slot {
                        Some(s) if s.is_none() => *s = Some(range),
                        _ => {}
                    }
                }
            }
            Kind::End => match event.depth {
                2 => {
                    if let Some(b) = self.current.take() {
                        return Some(b.index.map(|index| ImageInfo { index, ..b.info }));
                    }
                }
                3 => {
                    if let Some(b) = self.current.as_mut() {
                        b.field = Field::Other;
                        b.part = Part::None;
                    }
                }
                4 => {
                    if let Some(b) = self.current.as_mut() {
                        b.part = Part::None;
                    }
                }
                _ => {}
            },
        }
        None
    }
}

impl<'a> Iterator for Images<'a> {
    type Item = Result<ImageInfo<'a>, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        while !self.finished {
            match self.walker.next_event() {
                Ok(Some(event)) => {
                    if let Some(item) = self.handle(event) {
                        return Some(item);
                    }
                }
                // `Xml::new` walked the same bytes, so an error cannot occur here; stop if one ever does
                Ok(None) | Err(_) => self.finished = true,
            }
        }
        None
    }
}

/// UTF-16LE text taken from the resource, with character references not yet decoded.
///
/// [`Utf16Text::units`] and [`Utf16Text::chars`] decode the five predefined entities and numeric character
/// references (all were checked by [`Xml::new`]).
#[derive(Clone, Copy, Debug)]
pub struct Utf16Text<'a> {
    bytes: &'a [u8],
}

impl<'a> Utf16Text<'a> {
    /// The raw little-endian bytes, references undecoded.
    #[must_use]
    pub const fn raw_bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// The UTF-16 code units, references decoded. Unpaired surrogates are passed through as they are.
    #[must_use]
    pub const fn units(&self) -> Units<'a> {
        Units {
            bytes: self.bytes,
            pos: 0,
            pending: None,
        }
    }

    /// The characters. A surrogate with no partner becomes U+FFFD (the replacement character); nothing is dropped.
    pub fn chars(&self) -> impl Iterator<Item = char> + 'a {
        decode_utf16(self.units()).map(|r| r.unwrap_or(REPLACEMENT_CHARACTER))
    }

    /// Whether the decoded text is exactly the ASCII string `s` (case-sensitive).
    #[must_use]
    pub fn eq_ascii(&self, s: &str) -> bool {
        s.is_ascii() && self.units().eq(s.bytes().map(u16::from))
    }

    fn trimmed(self) -> Self {
        let doc = Doc { bytes: self.bytes };
        let mut s = 0;
        let mut e = doc.len();
        while s < e && doc.at(s).is_some_and(is_space) {
            s += 1;
        }
        while e > s && doc.at(e - 1).is_some_and(is_space) {
            e -= 1;
        }
        Self {
            bytes: self.bytes.get(s * 2..e * 2).unwrap_or(&[]),
        }
    }

    fn parse_radix(self, radix: u32, prefix: bool) -> Result<u64, Error> {
        let mut units = self.trimmed().units();
        if prefix {
            if units.next() != Some(u16::from(b'0')) {
                return Err(Error::XmlBadNumber);
            }
            if !matches!(units.next(), Some(0x78 | 0x58)) {
                return Err(Error::XmlBadNumber);
            }
        }
        let mut value: u64 = 0;
        let mut digits = 0usize;
        for u in units {
            let d = char::from_u32(u32::from(u))
                .and_then(|c| c.to_digit(radix))
                .ok_or(Error::XmlBadNumber)?;
            value = value
                .checked_mul(u64::from(radix))
                .and_then(|v| v.checked_add(u64::from(d)))
                .ok_or(Error::XmlBadNumber)?;
            digits += 1;
        }
        if digits == 0 {
            return Err(Error::XmlBadNumber);
        }
        Ok(value)
    }

    fn parse_dec(self) -> Result<u64, Error> {
        self.parse_radix(10, false)
    }

    /// A `0x`-prefixed hex word of at most 32 bits (the paper's `HIGHPART` and `LOWPART`).
    fn parse_hex_word(self) -> Result<u32, Error> {
        u32::try_from(self.parse_radix(16, true)?).map_err(|_| Error::XmlBadNumber)
    }
}

/// The decoded UTF-16 units of a [`Utf16Text`].
#[derive(Clone, Debug)]
pub struct Units<'a> {
    bytes: &'a [u8],
    pos: usize,
    pending: Option<u16>,
}

impl Iterator for Units<'_> {
    type Item = u16;

    fn next(&mut self) -> Option<u16> {
        if let Some(low) = self.pending.take() {
            return Some(low);
        }
        let u = unit(self.bytes, self.pos)?;
        self.pos += 1;
        if u != AMP {
            return Some(u);
        }
        let doc = Doc { bytes: self.bytes };
        let limit = doc.len().min(self.pos + MAX_REF_LEN + 1);
        let Some(semi) = (self.pos..limit).find(|&k| doc.at(k) == Some(SEMI)) else {
            // cannot happen after `Xml::new`; report it visibly rather than guess
            self.pos = doc.len();
            return Some(0xFFFD);
        };
        let value = doc.ref_value(self.pos, semi);
        self.pos = semi + 1;
        let c = value
            .and_then(char::from_u32)
            .unwrap_or(REPLACEMENT_CHARACTER);
        let mut buf = [0u16; 2];
        let units = c.encode_utf16(&mut buf);
        if let Some(&low) = units.get(1) {
            self.pending = Some(low);
        }
        Some(units[0])
    }
}
