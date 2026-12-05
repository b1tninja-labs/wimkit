use crate::Error;
use crate::resource::{RESOURCE_HEADER_LEN, ResourceHeader};

/// Bytes in a lookup table entry: a 24-byte resource header, a 2-byte part number, a 4-byte reference count and a
/// 20-byte SHA-1. **Derived and unverified**: the paper's struct says the reference count is a DWORD, its figure
/// says WORD (which would make 48). `docs/sources.md` "Lookup table", `ROADMAP.md` `wim.lookup.table`.
pub const LOOKUP_ENTRY_LEN: usize = 50;

/// One lookup table entry (`wim.lookup.table`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LookupEntry {
    /// Where the resource is and how big.
    pub resource: ResourceHeader,
    /// The part of a split set that holds the resource.
    pub part_number: u16,
    /// How many times the resource is referenced; reported, never trusted.
    pub ref_count: u32,
    /// SHA-1 of the uncompressed data, as stored.
    pub hash: [u8; 20],
}

impl LookupEntry {
    /// Decode one entry from its 50 bytes.
    #[must_use]
    pub fn parse(bytes: &[u8; LOOKUP_ENTRY_LEN]) -> Self {
        let mut head = [0u8; RESOURCE_HEADER_LEN];
        head.copy_from_slice(&bytes[..RESOURCE_HEADER_LEN]);
        let mut hash = [0u8; 20];
        hash.copy_from_slice(&bytes[30..50]);
        Self {
            resource: ResourceHeader::parse(&head),
            part_number: u16::from_le_bytes([bytes[24], bytes[25]]),
            ref_count: u32::from_le_bytes([bytes[26], bytes[27], bytes[28], bytes[29]]),
            hash,
        }
    }
}

/// A lookup table held as bytes the caller already read. The table has no entry count; the count is the length
/// over [`LOOKUP_ENTRY_LEN`].
#[derive(Clone, Copy, Debug)]
pub struct LookupTable<'a> {
    bytes: &'a [u8],
}

impl<'a> LookupTable<'a> {
    /// Wrap the bytes of a lookup table.
    ///
    /// # Errors
    /// [`Error::LookupLengthNotWholeEntries`] when the length is not a multiple of [`LOOKUP_ENTRY_LEN`].
    pub const fn new(bytes: &'a [u8]) -> Result<Self, Error> {
        if bytes.len() % LOOKUP_ENTRY_LEN != 0 {
            return Err(Error::LookupLengthNotWholeEntries);
        }
        Ok(Self { bytes })
    }

    /// The number of entries.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.bytes.len() / LOOKUP_ENTRY_LEN
    }

    /// Whether the table has no entries.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Entry `index`, or `None` past the end.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<LookupEntry> {
        let start = index.checked_mul(LOOKUP_ENTRY_LEN)?;
        let end = start.checked_add(LOOKUP_ENTRY_LEN)?;
        let raw: &[u8; LOOKUP_ENTRY_LEN] = self.bytes.get(start..end)?.try_into().ok()?;
        Some(LookupEntry::parse(raw))
    }

    /// Every entry in order. No allocation: entries are decoded as they are visited.
    pub fn iter(&self) -> impl Iterator<Item = LookupEntry> + '_ {
        (0..self.len()).filter_map(|i| self.get(i))
    }
}

impl LookupTable<'_> {
    /// Entries that describe image metadata: the metadata flag set and the free flag clear. One per image
    /// (`wim.lookup.metadata`); their order being image order is an unverified assumption.
    pub fn metadata_entries(&self) -> impl Iterator<Item = LookupEntry> + '_ {
        self.iter()
            .filter(|e| e.resource.is_metadata() && e.resource.flags() & ResourceHeader::FREE == 0)
    }

    /// Check that the number of metadata entries equals the header's image count.
    ///
    /// # Errors
    /// [`Error::MetadataCountMismatch`] when they differ.
    pub fn check_image_count(&self, image_count: u32) -> Result<(), Error> {
        let have = self.metadata_entries().count();
        if u64::try_from(have).is_ok_and(|n| n == u64::from(image_count)) {
            Ok(())
        } else {
            Err(Error::MetadataCountMismatch)
        }
    }

    /// Find a data resource (not metadata, not free) by its SHA-1. When the table lists a hash twice the first
    /// entry wins, a rule of this crate (the paper is silent); an absent hash is an error, never an empty file.
    ///
    /// # Errors
    /// [`Error::HashNotFound`] when no entry matches.
    pub fn find_by_hash(&self, hash: &[u8; 20]) -> Result<LookupEntry, Error> {
        self.iter()
            .find(|e| {
                &e.hash == hash
                    && !e.resource.is_metadata()
                    && e.resource.flags() & ResourceHeader::FREE == 0
            })
            .ok_or(Error::HashNotFound)
    }
}
