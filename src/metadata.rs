//! The directory tree of an image (`wim.meta.dirent`, `wim.meta.streams`, `wim.meta.walk`, `wim.meta.names`,
//! `wim.meta.attrs`), read from the **decompressed** bytes of a metadata resource. The caller decompresses.
//!
//! The resource is a security block ([`crate::security::SecurityBlock`]), then the root directory entry at the
//! block's rounded-up length. Every other entry is found through a subdirectory offset, counted from the start of
//! the resource. A directory's entries are consecutive and end with an 8-byte zero.
//!
//! Entry offsets are those **observed in one real image** (`docs/sources.md` "Real image observed"): a 102-byte
//! base, not the 98 bytes the paper's struct sums to, then the UTF-16LE name (lengths in bytes) and a 2-byte NUL.
//!
//! **Unverified** (no image seen has them, or no source states them):
//!
//! - The 12 bytes at 84 to 95 are all zero in that image. They hold the reparse or hard-link union and four more
//!   bytes whose position is not settled, so they are exposed raw ([`DirEntry::union_bytes`]) and never
//!   interpreted.
//! - Alternate stream entries: the layout is the paper's (length 8, reserved 8, SHA-1 20, name length 2, name; a
//!   38-byte base). They are taken to follow their directory entry, before its next sibling. A third-party writer
//!   (7-Zip) agrees, and for a file with alternate streams it leaves the entry's own hash all zero and puts the data
//!   under a stream entry with an empty name ([`DirEntry::data_hash`]); no Microsoft-written image with streams has
//!   been seen.
//! - The next entry starts at this one's start plus its length rounded up to a multiple of 8. In the image every
//!   length already is such a multiple.
//! - A subdirectory offset of 0 means no children (the image's files all have 0).
//! - Where the short name sits: only its length is reported.
//!
//! Nothing here allocates, and every offset is checked before it is used. [`Metadata::walk`] is bounded by
//! [`MAX_DEPTH`] and [`MAX_ENTRIES`] and refuses every cycle; see [`Walk`] for what that does not catch.
use crate::Error;
use crate::security::SecurityBlock;

/// Bytes of a directory entry before its name. Observed in a real image; the paper's struct sums to 98.
pub const DIRENTRY_BASE_LEN: usize = 102;
/// Bytes of an alternate stream entry before its name. Derived from the paper, **unverified**.
pub const STREAM_BASE_LEN: usize = 38;
/// The deepest entry [`Metadata::walk`] reaches; the root is depth 0. This crate's cap, not the format's.
pub const MAX_DEPTH: usize = 256;
/// The most directory entries plus stream entries one walk visits. This crate's cap, not the format's.
pub const MAX_ENTRIES: usize = 1 << 22;

/// Entries and streams start this far apart (a multiple of it). See the module notes.
const ALIGNMENT: usize = 8;
/// Bytes of the UTF-16 NUL after a non-empty entry name.
const NUL_LEN: usize = 2;

fn bytes_at<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    let end = at.checked_add(N)?;
    bytes.get(at..end)?.try_into().ok()
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    bytes_at(bytes, at).map(u16::from_le_bytes)
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes_at(bytes, at).map(u32::from_le_bytes)
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    bytes_at(bytes, at).map(u64::from_le_bytes)
}

/// Where the thing after a `length`-byte entry at `at` starts, or `None` on overflow.
fn following(at: usize, length: usize) -> Option<usize> {
    at.checked_add(length.checked_next_multiple_of(ALIGNMENT)?)
}

/// A file or stream name: the UTF-16LE bytes as stored, without the terminating NUL.
///
/// The text is untrusted. This crate never turns a name into a host path; a caller that does must refuse names for
/// which [`Name::has_separator_or_nul`] is true, and must also decide what to do with `.` and `..`, which are not
/// flagged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Name<'a> {
    bytes: &'a [u8],
}

impl<'a> Name<'a> {
    /// The stored bytes (an even number of them).
    #[must_use]
    pub const fn as_bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// Whether the name has no characters (the root's).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// The UTF-16 code units.
    pub fn units(&self) -> impl Iterator<Item = u16> + Clone + use<'a> {
        self.bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
    }

    /// The characters; an unpaired surrogate becomes U+FFFD.
    pub fn chars(&self) -> impl Iterator<Item = char> + use<'a> {
        char::decode_utf16(self.units()).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    /// Whether the name is exactly `text`, code unit for code unit: case-sensitive, no normalisation, and a name
    /// with an unpaired surrogate equals no `str`.
    #[must_use]
    pub fn eq_str(&self, text: &str) -> bool {
        self.units().eq(text.encode_utf16())
    }

    /// Whether the name holds a `\`, a `/` or a NUL, so it is not one path component.
    #[must_use]
    pub fn has_separator_or_nul(&self) -> bool {
        self.units()
            .any(|u| u == u16::from(b'\\') || u == u16::from(b'/') || u == 0)
    }
}

/// An alternate stream entry. Layout **unverified** (module notes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stream<'a> {
    length: u64,
    hash: [u8; 20],
    name: Name<'a>,
}

impl<'a> Stream<'a> {
    /// The entry's length field.
    #[must_use]
    pub const fn length(&self) -> u64 {
        self.length
    }

    /// The SHA-1 as stored.
    #[must_use]
    pub const fn hash(&self) -> [u8; 20] {
        self.hash
    }

    /// The stream's name.
    #[must_use]
    pub const fn name(&self) -> Name<'a> {
        self.name
    }

    /// Decode the stream entry at `at`, returning it and where the next thing starts.
    fn read(bytes: &'a [u8], at: usize) -> Result<(Self, usize), Error> {
        let length = u64_at(bytes, at).ok_or(Error::StreamPastResource)?;
        if length < STREAM_BASE_LEN as u64 {
            return Err(Error::StreamEntryTooShort);
        }
        let size = usize::try_from(length).map_err(|_| Error::StreamPastResource)?;
        let end = at.checked_add(size).ok_or(Error::StreamPastResource)?;
        let raw = bytes.get(at..end).ok_or(Error::StreamPastResource)?;
        let hash = bytes_at(raw, 16).ok_or(Error::StreamEntryTooShort)?;
        let name_len = usize::from(u16_at(raw, 36).ok_or(Error::StreamEntryTooShort)?);
        if name_len % 2 != 0 {
            return Err(Error::NameLengthOdd);
        }
        let name = raw
            .get(STREAM_BASE_LEN..STREAM_BASE_LEN + name_len)
            .ok_or(Error::StreamEntryTooShort)?;
        let next = following(at, size).ok_or(Error::StreamPastResource)?;
        let stream = Self {
            length,
            hash,
            name: Name { bytes: name },
        };
        Ok((stream, next))
    }
}

/// The alternate streams of one entry, already checked when the entry was decoded.
#[derive(Clone, Debug)]
pub struct Streams<'a> {
    bytes: &'a [u8],
    at: usize,
    left: u16,
}

impl<'a> Iterator for Streams<'a> {
    type Item = Stream<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        self.left = self.left.checked_sub(1)?;
        let (stream, next) = Stream::read(self.bytes, self.at).ok()?;
        self.at = next;
        Some(stream)
    }
}

/// One directory entry, borrowing the metadata resource's bytes. Every field is as stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirEntry<'a> {
    offset: usize,
    length: u64,
    attributes: u32,
    security_id: u32,
    subdir_offset: u64,
    creation_time: u64,
    last_access_time: u64,
    last_write_time: u64,
    hash: [u8; 20],
    union_bytes: [u8; 12],
    stream_count: u16,
    short_name_length: u16,
    name: Name<'a>,
    /// The bytes holding the stream entries.
    streams: &'a [u8],
    /// Where the next sibling (or the end marker) starts.
    next: usize,
}

impl<'a> DirEntry<'a> {
    /// Decode the entry at `at`; `None` is the 8-byte zero that ends a directory. The entry's streams are checked
    /// too, so that the next sibling's position is known.
    fn read(bytes: &'a [u8], at: usize) -> Result<Option<Self>, Error> {
        let length = u64_at(bytes, at).ok_or(Error::DirectoryUnterminated)?;
        if length == 0 {
            return Ok(None);
        }
        if length < DIRENTRY_BASE_LEN as u64 {
            return Err(Error::DirEntryTooShort);
        }
        let size = usize::try_from(length).map_err(|_| Error::DirEntryPastResource)?;
        let end = at.checked_add(size).ok_or(Error::DirEntryPastResource)?;
        let raw = bytes.get(at..end).ok_or(Error::DirEntryPastResource)?;
        // `raw` holds at least the base, so the fixed offsets below are all inside it.
        let short = Error::DirEntryTooShort;
        let name_len = usize::from(u16_at(raw, 100).ok_or(short)?);
        if name_len % 2 != 0 {
            return Err(Error::NameLengthOdd);
        }
        let nul = if name_len == 0 { 0 } else { NUL_LEN };
        if size < DIRENTRY_BASE_LEN + name_len + nul {
            return Err(Error::DirEntryTooShort);
        }
        let name = raw
            .get(DIRENTRY_BASE_LEN..DIRENTRY_BASE_LEN + name_len)
            .ok_or(short)?;
        let stream_count = u16_at(raw, 96).ok_or(short)?;
        let first_stream = following(at, size).ok_or(Error::DirEntryPastResource)?;
        let mut next = first_stream;
        for _ in 0..stream_count {
            next = Stream::read(bytes, next)?.1;
        }
        // With no streams `first_stream` may be past the end; the slice is then empty.
        let streams = bytes
            .get(first_stream..next.min(bytes.len()))
            .unwrap_or_default();
        Ok(Some(Self {
            offset: at,
            length,
            attributes: u32_at(raw, 8).ok_or(short)?,
            security_id: u32_at(raw, 12).ok_or(short)?,
            subdir_offset: u64_at(raw, 16).ok_or(short)?,
            creation_time: u64_at(raw, 40).ok_or(short)?,
            last_access_time: u64_at(raw, 48).ok_or(short)?,
            last_write_time: u64_at(raw, 56).ok_or(short)?,
            hash: bytes_at(raw, 64).ok_or(short)?,
            union_bytes: bytes_at(raw, 84).ok_or(short)?,
            stream_count,
            short_name_length: u16_at(raw, 98).ok_or(short)?,
            name: Name { bytes: name },
            streams,
            next,
        }))
    }

    /// How much this entry counts towards [`MAX_ENTRIES`]: itself and its streams.
    fn weight(&self) -> usize {
        1 + usize::from(self.stream_count)
    }

    /// Where the entry starts, from the start of the metadata resource.
    #[must_use]
    pub const fn offset(&self) -> usize {
        self.offset
    }

    /// The length field.
    #[must_use]
    pub const fn length(&self) -> u64 {
        self.length
    }

    /// `dwAttributes`.
    #[must_use]
    pub const fn attributes(&self) -> u32 {
        self.attributes
    }

    /// `dwSecurityId`: an index into the security descriptors, `u32::MAX` for none. Not checked here.
    #[must_use]
    pub const fn security_id(&self) -> u32 {
        self.security_id
    }

    /// Where this entry's children start, from the start of the metadata resource; 0 for none.
    #[must_use]
    pub const fn subdir_offset(&self) -> u64 {
        self.subdir_offset
    }

    /// The creation time, raw. The epoch is **unverified**; nothing is converted.
    #[must_use]
    pub const fn creation_time(&self) -> u64 {
        self.creation_time
    }

    /// The last-access time, raw.
    #[must_use]
    pub const fn last_access_time(&self) -> u64 {
        self.last_access_time
    }

    /// The last-write time, raw.
    #[must_use]
    pub const fn last_write_time(&self) -> u64 {
        self.last_write_time
    }

    /// The entry's own SHA-1 field, as stored. For a file with alternate streams it may be all zero while the data
    /// is elsewhere: to find the data use [`DirEntry::data_hash`].
    #[must_use]
    pub const fn hash(&self) -> [u8; 20] {
        self.hash
    }

    /// The first stream entry with an empty name, if there is one.
    #[must_use]
    pub fn unnamed_stream(&self) -> Option<Stream<'a>> {
        self.streams().find(|stream| stream.name.is_empty())
    }

    /// The SHA-1 of the file's data, the key into the lookup table: the entry's own hash, or, when that is all zero,
    /// the hash of [`DirEntry::unnamed_stream`] (seen only from a third-party writer, module notes).
    ///
    /// All zero means there is no data, **unless** the entry has streams and none of them is unnamed: then where the
    /// data is, if anywhere, is not known.
    #[must_use]
    pub fn data_hash(&self) -> [u8; 20] {
        if self.hash != [0; 20] {
            return self.hash;
        }
        self.unnamed_stream()
            .map_or(self.hash, |stream| stream.hash)
    }

    /// The 12 bytes at offsets 84 to 95, uninterpreted (module notes).
    #[must_use]
    pub const fn union_bytes(&self) -> [u8; 12] {
        self.union_bytes
    }

    /// `wStreams`: the number of alternate stream entries that follow.
    #[must_use]
    pub const fn stream_count(&self) -> u16 {
        self.stream_count
    }

    /// `wShortNameLength` in bytes. The short name itself is not located (module notes).
    #[must_use]
    pub const fn short_name_length(&self) -> u16 {
        self.short_name_length
    }

    /// The file name; empty for the root.
    #[must_use]
    pub const fn name(&self) -> Name<'a> {
        self.name
    }

    /// The alternate stream entries. Layout **unverified**.
    #[must_use]
    pub const fn streams(&self) -> Streams<'a> {
        Streams {
            bytes: self.streams,
            at: 0,
            left: self.stream_count,
        }
    }
}

/// A decompressed metadata resource: its security block and root entry have been checked.
#[derive(Clone, Copy, Debug)]
pub struct Metadata<'a> {
    bytes: &'a [u8],
    security: SecurityBlock<'a>,
    root: DirEntry<'a>,
}

impl<'a> Metadata<'a> {
    /// Read the security block and the root entry of a decompressed metadata resource. The rest of the tree is
    /// checked as it is visited.
    ///
    /// # Errors
    /// The errors of [`SecurityBlock::parse`]; [`Error::MetadataNoRoot`] when the end marker stands where the root
    /// should; or the entry errors ([`Error::DirEntryTooShort`], [`Error::DirEntryPastResource`],
    /// [`Error::DirectoryUnterminated`], [`Error::NameLengthOdd`] and the stream errors).
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        let security = SecurityBlock::parse(bytes)?;
        let at = security.root_offset().ok_or(Error::MetadataNoRoot)?;
        let root = DirEntry::read(bytes, at)?.ok_or(Error::MetadataNoRoot)?;
        Ok(Self {
            bytes,
            security,
            root,
        })
    }

    /// The security block.
    #[must_use]
    pub const fn security(&self) -> SecurityBlock<'a> {
        self.security
    }

    /// The root directory entry.
    #[must_use]
    pub const fn root(&self) -> DirEntry<'a> {
        self.root
    }

    /// Where a non-zero subdirectory offset points, checked to lie at or after the root and inside the resource.
    fn list_start(&self, subdir_offset: u64) -> Result<usize, Error> {
        usize::try_from(subdir_offset)
            .ok()
            .filter(|&at| at >= self.root.offset && at < self.bytes.len())
            .ok_or(Error::SubdirOffsetOutOfRange)
    }

    /// The entries of the directory `entry`, in stored order; none when its subdirectory offset is 0. `entry` must
    /// come from this resource. After an error the iterator ends.
    #[must_use]
    pub fn children(&self, entry: &DirEntry<'a>) -> Children<'a> {
        let (at, pending) = match entry.subdir_offset {
            0 => (None, None),
            offset => match self.list_start(offset) {
                Ok(at) => (Some(at), None),
                Err(error) => (None, Some(error)),
            },
        };
        Children {
            bytes: self.bytes,
            at,
            pending,
        }
    }

    /// The whole tree, depth first, the root first.
    #[must_use]
    pub const fn walk(&self) -> Walk<'a> {
        Walk {
            tree: *self,
            stack: [Frame { start: 0, at: 0 }; MAX_DEPTH],
            depth: 0,
            visited: 0,
            root_pending: true,
            descend: 0,
            done: false,
        }
    }

    /// The entry at `path`, one name per component, from the root; an empty path is the root. Names are compared
    /// exactly and **case-sensitively** ([`Name::eq_str`]); where a directory repeats a name the first wins.
    ///
    /// # Errors
    /// A damaged directory on the way ([`Metadata::children`]). A name that is absent is `Ok(None)`.
    pub fn find(&self, path: &[&str]) -> Result<Option<DirEntry<'a>>, Error> {
        let mut here = self.root;
        'components: for component in path {
            for child in self.children(&here) {
                let child = child?;
                if child.name.eq_str(component) {
                    here = child;
                    continue 'components;
                }
            }
            return Ok(None);
        }
        Ok(Some(here))
    }
}

/// The entries of one directory ([`Metadata::children`]). Each entry is at least [`DIRENTRY_BASE_LEN`] bytes, so
/// the iterator always moves forward and ends within the resource.
#[derive(Clone, Debug)]
pub struct Children<'a> {
    bytes: &'a [u8],
    at: Option<usize>,
    pending: Option<Error>,
}

impl<'a> Iterator for Children<'a> {
    type Item = Result<DirEntry<'a>, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(error) = self.pending.take() {
            return Some(Err(error));
        }
        let at = self.at.take()?;
        match DirEntry::read(self.bytes, at) {
            Ok(Some(entry)) => {
                self.at = Some(entry.next);
                Some(Ok(entry))
            }
            Ok(None) => None,
            Err(error) => Some(Err(error)),
        }
    }
}

/// An entry met by [`Walk`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkEntry<'a> {
    /// 0 for the root, 1 for its children, and so on. A caller builds paths by keeping the names by depth.
    pub depth: usize,
    /// The entry.
    pub entry: DirEntry<'a>,
}

/// One open directory of a walk.
#[derive(Clone, Copy, Debug)]
struct Frame {
    /// Where its list starts, for loop detection.
    start: usize,
    /// Where its next entry is.
    at: usize,
}

/// A depth-first walk ([`Metadata::walk`]), iterative, with a fixed stack of [`MAX_DEPTH`] directories. An entry is
/// yielded before its children. The first error is yielded once and ends the walk.
///
/// Loops: a subdirectory offset equal to the root's offset, or to the start of any directory still open, is
/// [`Error::DirectoryLoop`]. Following offsets round any cycle must reach one of those again, so no cycle goes
/// unnoticed. **Not detected:** two directories that are not ancestor and descendant sharing a list, or lists that
/// overlap. Those are walked as often as they are referenced, bounded only by [`MAX_ENTRIES`].
#[derive(Clone, Debug)]
pub struct Walk<'a> {
    tree: Metadata<'a>,
    stack: [Frame; MAX_DEPTH],
    depth: usize,
    visited: usize,
    root_pending: bool,
    /// The subdirectory offset of the entry yielded last; 0 for none.
    descend: u64,
    done: bool,
}

impl<'a> Walk<'a> {
    fn open(&mut self, subdir_offset: u64) -> Result<(), Error> {
        let start = self.tree.list_start(subdir_offset)?;
        let open = self.stack.get(..self.depth).unwrap_or_default();
        if start == self.tree.root.offset || open.iter().any(|frame| frame.start == start) {
            return Err(Error::DirectoryLoop);
        }
        let slot = self
            .stack
            .get_mut(self.depth)
            .ok_or(Error::DirectoryTooDeep)?;
        *slot = Frame { start, at: start };
        self.depth += 1;
        Ok(())
    }

    fn step(&mut self) -> Result<Option<WalkEntry<'a>>, Error> {
        let (depth, entry) = if self.root_pending {
            self.root_pending = false;
            (0, self.tree.root)
        } else {
            let subdir_offset = core::mem::take(&mut self.descend);
            if subdir_offset != 0 {
                self.open(subdir_offset)?;
            }
            loop {
                let Some(top) = self.depth.checked_sub(1) else {
                    return Ok(None);
                };
                if let Some(entry) = DirEntry::read(self.tree.bytes, self.stack[top].at)? {
                    self.stack[top].at = entry.next;
                    break (self.depth, entry);
                }
                self.depth = top;
            }
        };
        self.visited = self.visited.saturating_add(entry.weight());
        if self.visited > MAX_ENTRIES {
            return Err(Error::TooManyEntries);
        }
        self.descend = entry.subdir_offset;
        Ok(Some(WalkEntry { depth, entry }))
    }
}

impl<'a> Iterator for Walk<'a> {
    type Item = Result<WalkEntry<'a>, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let item = self.step().transpose();
        self.done = !matches!(item, Some(Ok(_)));
        item
    }
}
