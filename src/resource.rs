use crate::Error;

/// Bytes in a resource header (`RESHDR_DISK_SHORT`): 8 for size and flags, 8 offset, 8 original size. Derived,
/// `docs/sources.md` "Resource header".
pub const RESOURCE_HEADER_LEN: usize = 24;

const SIZE_MASK: u64 = (1 << 56) - 1;

/// A resource header: where a resource is in the file and how big it is (`wim.res.entry`).
///
/// The compressed size is the low seven bytes of the first word and the flag byte is the eighth, read as a
/// little-endian 64-bit word (derived from the paper's union; byte order is unverified).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceHeader {
    size: u64,
    flags: u8,
    offset: u64,
    original_size: u64,
}

impl ResourceHeader {
    /// Resource flag: free (meaning not stated by the paper).
    pub const FREE: u8 = 0x01;
    /// Resource flag: the resource is image metadata.
    pub const METADATA: u8 = 0x02;
    /// Resource flag: the resource is compressed.
    pub const COMPRESSED: u8 = 0x04;
    /// Resource flag: spanned (meaning not stated by the paper).
    pub const SPANNED: u8 = 0x08;
    const KNOWN: u8 = Self::FREE | Self::METADATA | Self::COMPRESSED | Self::SPANNED;

    /// Decode a resource header from its 24 bytes.
    #[must_use]
    pub fn parse(bytes: &[u8; RESOURCE_HEADER_LEN]) -> Self {
        let word = u64::from_le_bytes(array8(bytes, 0));
        // The shift leaves 8 bits, so the narrowing is exact.
        #[allow(clippy::cast_possible_truncation)]
        let flags = (word >> 56) as u8;
        Self {
            size: word & SIZE_MASK,
            flags,
            offset: u64::from_le_bytes(array8(bytes, 8)),
            original_size: u64::from_le_bytes(array8(bytes, 16)),
        }
    }

    /// The size of the resource as stored in the file, in bytes (56 bits).
    #[must_use]
    pub const fn size(&self) -> u64 {
        self.size
    }

    /// The flag byte as stored.
    #[must_use]
    pub const fn flags(&self) -> u8 {
        self.flags
    }

    /// The offset of the resource from the start of the file.
    #[must_use]
    pub const fn offset(&self) -> u64 {
        self.offset
    }

    /// The size of the data once decompressed, in bytes.
    #[must_use]
    pub const fn original_size(&self) -> u64 {
        self.original_size
    }

    /// Whether the compressed flag is set.
    #[must_use]
    pub const fn is_compressed(&self) -> bool {
        self.flags & Self::COMPRESSED != 0
    }

    /// Whether the metadata flag is set.
    #[must_use]
    pub const fn is_metadata(&self) -> bool {
        self.flags & Self::METADATA != 0
    }

    /// Flag bits this crate does not know. They are kept and reported, never dropped.
    #[must_use]
    pub const fn unknown_flags(&self) -> u8 {
        self.flags & !Self::KNOWN
    }

    /// Check that the resource lies inside a source of `source_len` bytes and that its original size is at most
    /// `max_original`, before anything is allocated or read (`wim.res.range`).
    ///
    /// # Errors
    /// [`Error::ResourceOutOfBounds`] when offset plus size overflows or passes `source_len`;
    /// [`Error::ResourceTooLarge`] when the original size is above `max_original`.
    pub fn check_range(&self, source_len: u64, max_original: u64) -> Result<(), Error> {
        match self.offset.checked_add(self.size) {
            Some(end) if end <= source_len => {}
            _ => return Err(Error::ResourceOutOfBounds),
        }
        if self.original_size > max_original {
            return Err(Error::ResourceTooLarge);
        }
        Ok(())
    }
}

impl ResourceHeader {
    /// The bytes of an uncompressed resource inside `source` (`wim.res.uncompressed`).
    ///
    /// # Errors
    /// [`Error::CompressedResource`] for a compressed resource, [`Error::ResourceSizeMismatch`] when the stored
    /// size differs from the original size, and the range errors of [`ResourceHeader::check_range`], applied
    /// with the source length as the cap so nothing past the source is ever sliced.
    pub fn uncompressed_bytes<'a>(&self, source: &'a [u8]) -> Result<&'a [u8], Error> {
        if self.is_compressed() {
            return Err(Error::CompressedResource);
        }
        if self.size != self.original_size {
            return Err(Error::ResourceSizeMismatch);
        }
        let len = u64::try_from(source.len()).map_err(|_| Error::ResourceOutOfBounds)?;
        self.check_range(len, len)?;
        let start = usize::try_from(self.offset).map_err(|_| Error::ResourceOutOfBounds)?;
        let size = usize::try_from(self.size).map_err(|_| Error::ResourceOutOfBounds)?;
        let end = start.checked_add(size).ok_or(Error::ResourceOutOfBounds)?;
        source.get(start..end).ok_or(Error::ResourceOutOfBounds)
    }

    /// Like [`ResourceHeader::uncompressed_bytes`], and also checks the SHA-1 of the bytes against `expected`.
    /// Verification is a deliberate call, never silent.
    ///
    /// # Errors
    /// Those of `uncompressed_bytes`, and [`Error::ResourceHashMismatch`] when the digest differs.
    pub fn verified_bytes<'a>(
        &self,
        source: &'a [u8],
        expected: &[u8; 20],
    ) -> Result<&'a [u8], Error> {
        let bytes = self.uncompressed_bytes(source)?;
        if &crate::sha1::sha1(bytes) == expected {
            Ok(bytes)
        } else {
            Err(Error::ResourceHashMismatch)
        }
    }
}

/// Copy eight bytes at `at`. The callers pass fixed-size arrays and constant offsets, so the slice is in range.
pub(crate) fn array8(bytes: &[u8], at: usize) -> [u8; 8] {
    let mut out = [0u8; 8];
    out.copy_from_slice(&bytes[at..at + 8]);
    out
}
