//! Helpers shared by every subcommand: the failure type and its exit codes, bounded range reads, an opened WIM, hex and
//! JSON text helpers. All reads are checked against the file length and a cap before any buffer is sized.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use wimkit::{Error, HEADER_LEN, Header, LookupTable, ResourceHeader};

/// The largest lookup table or XML resource the tool reads into memory (16 MiB).
pub const MAX_RESOURCE: u64 = 16 << 20;

/// Why a command failed. Each kind has its own exit code (`Failure::code`).
pub enum Failure {
    /// The file is not a readable WIM, or a structure in it is invalid (exit 2).
    Invalid(String),
    /// A size limit was hit (exit 3).
    Limit(String),
    /// Bad usage or an I/O error (exit 4).
    Io(String),
    /// A valid feature this tool does not support yet, such as a compressed resource (exit 5).
    Unsupported(String),
}

impl Failure {
    /// The process exit code for this failure.
    pub const fn code(&self) -> u8 {
        match self {
            Self::Invalid(_) => 2,
            Self::Limit(_) => 3,
            Self::Io(_) => 4,
            Self::Unsupported(_) => 5,
        }
    }

    /// The one-line message printed on stderr.
    pub fn message(&self) -> String {
        match self {
            Self::Invalid(m) => format!("invalid: {m}"),
            Self::Limit(m) => format!("limit: {m}"),
            Self::Io(m) => format!("io: {m}"),
            Self::Unsupported(m) => format!("unsupported: {m}"),
        }
    }
}

/// A library error from reading a structure: one of the library's own caps is a limit, anything else is damage.
pub fn refused(e: Error) -> Failure {
    match e {
        Error::ImageCountTooLarge
        | Error::XmlTooLarge
        | Error::XmlTooDeep
        | Error::DirectoryTooDeep
        | Error::TooManyEntries => Failure::Limit(e.to_string()),
        _ => Failure::Invalid(e.to_string()),
    }
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

/// Read `len` bytes at `offset`, after checking the range against the file length (callers also cap `len`).
pub fn read_range(
    file: &mut File,
    offset: u64,
    len: u64,
    file_len: u64,
) -> Result<Vec<u8>, Failure> {
    match offset.checked_add(len) {
        Some(end) if end <= file_len => {}
        _ => return Err(Failure::Invalid("range lies outside the file".into())),
    }
    let size =
        usize::try_from(len).map_err(|_| Failure::Limit("range does not fit in memory".into()))?;
    file.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; size];
    file.read_exact(&mut buf)?;
    Ok(buf)
}

/// An opened WIM file: the handle, its length and the decoded header.
pub struct Wim {
    /// The read-only file handle.
    pub file: File,
    /// The file length in bytes.
    pub len: u64,
    /// The decoded header.
    pub header: Header,
}

impl Wim {
    /// Open `path` read-only and decode its header.
    pub fn open(path: &str) -> Result<Self, Failure> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let head_len = u64::try_from(HEADER_LEN).unwrap_or(u64::MAX).min(len);
        let head = read_range(&mut file, 0, head_len, len)?;
        let header = Header::parse(&head).map_err(|e| match e {
            // LZMS, the compression of solid images, has a header bit of its own.
            Error::UnknownCompressionBit => Failure::Unsupported(e.to_string()),
            _ => refused(e),
        })?;
        Ok(Self { file, len, header })
    }

    /// The bytes of a resource that must be read into memory (lookup table, XML), with every check applied.
    /// `Ok(None)` when the resource is empty.
    pub fn small_resource(
        &mut self,
        res: &ResourceHeader,
        what: &str,
    ) -> Result<Option<Vec<u8>>, Failure> {
        if res.is_compressed() {
            return Err(Failure::Unsupported(format!(
                "the {what} is compressed; compressed resources are not supported yet"
            )));
        }
        if res.size() == 0 {
            return Ok(None);
        }
        if res.size() > MAX_RESOURCE {
            return Err(Failure::Limit(format!(
                "the {what} is {} bytes, above {MAX_RESOURCE}",
                res.size()
            )));
        }
        if res.check_range(self.len, u64::MAX).is_err() {
            return Err(Failure::Invalid(format!(
                "the {what} lies outside the file"
            )));
        }
        read_range(&mut self.file, res.offset(), res.size(), self.len).map(Some)
    }

    /// The lookup table bytes, or `None` when the table is empty.
    pub fn lookup_bytes(&mut self) -> Result<Option<Vec<u8>>, Failure> {
        let res = self.header.offset_table;
        self.small_resource(&res, "lookup table")
    }

    /// The XML data bytes, or `None` when there is none.
    pub fn xml_bytes(&mut self) -> Result<Option<Vec<u8>>, Failure> {
        let res = self.header.xml_data;
        self.small_resource(&res, "XML data")
    }
}

/// Wrap lookup table bytes, mapping the library's error.
pub fn table_of(bytes: &[u8]) -> Result<LookupTable<'_>, Failure> {
    LookupTable::new(bytes).map_err(|e| Failure::Invalid(e.to_string()))
}

/// Lowercase hex of `bytes`.
pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// Parse exactly 40 hex digits into a SHA-1.
pub fn parse_hash(text: &str) -> Option<[u8; 20]> {
    if text.len() != 40 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 20];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// Whether a character from the file must not reach a terminal as it is: a control character, a line or paragraph
/// separator, or one that changes the direction of text.
pub fn must_escape(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

/// Escape text for a JSON string: quotes, backslashes and what [`must_escape`] names.
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if must_escape(c) => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out
}
