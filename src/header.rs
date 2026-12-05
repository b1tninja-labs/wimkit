use crate::Error;
use crate::resource::{RESOURCE_HEADER_LEN, ResourceHeader};

/// Bytes in the WIM header. Derived by summing the paper's field widths (148) plus the 60 unused bytes; wimlib's
/// header constant agrees (secondary). `docs/sources.md` "WIM header".
pub const HEADER_LEN: usize = 208;

/// The most images this crate accepts in one file. The paper gives no bound; this is the crate's cap
/// (`wim.hdr.parts`), applied before any per-image work.
pub const MAX_IMAGE_COUNT: u32 = 1 << 16;

/// The eight-byte image tag: `MSWIM` and three zero bytes. The paper prints seven characters; the eighth byte
/// is from wimlib (secondary) and unverified.
const MAGIC: [u8; 8] = *b"MSWIM\0\0\0";

/// Header flags as stored. The paper defines the bits below; unknown bits outside the compression-type range are
/// kept and reported, not refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flags(u32);

impl Flags {
    /// Resources are compressed (`0x02`).
    pub const COMPRESSION: u32 = 0x0000_0002;
    /// The contents should not be changed (`0x04`).
    pub const READONLY: u32 = 0x0000_0004;
    /// Resource data may be in another WIM (`0x08`).
    pub const SPANNED: u32 = 0x0000_0008;
    /// The file holds resources only (`0x10`).
    pub const RESOURCE_ONLY: u32 = 0x0000_0010;
    /// The file holds metadata only (`0x20`).
    pub const METADATA_ONLY: u32 = 0x0000_0020;
    /// A writer has the file open (`0x40`).
    pub const WRITE_IN_PROGRESS: u32 = 0x0000_0040;
    /// Reparse-point fixup (`0x80`).
    pub const RP_FIX: u32 = 0x0000_0080;
    /// Compression type: XPRESS (`0x0002_0000`).
    pub const COMPRESS_XPRESS: u32 = 0x0002_0000;
    /// Compression type: LZX (`0x0004_0000`).
    pub const COMPRESS_LZX: u32 = 0x0004_0000;
    /// Compression-type reserved bit (`0x0001_0000`); refused, as its meaning is not stated.
    pub const COMPRESS_RESERVED: u32 = 0x0001_0000;
    /// The byte this crate treats as the compression-type range (an assumption from the paper's bit pattern:
    /// it defines only `0x1_0000` to `0x4_0000`; wimlib adds `0x8_0000` and `0x20_0000` here).
    const COMPRESS_RANGE: u32 = 0x00FF_0000;

    /// The raw flag word.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Whether every bit of `mask` is set.
    #[must_use]
    pub const fn contains(self, mask: u32) -> bool {
        self.0 & mask == mask
    }
}

/// The compression the header flags select (`wim.hdr.flags`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compression {
    /// Resources are not compressed.
    None,
    /// XPRESS.
    Xpress,
    /// LZX.
    Lzx,
}

/// A decoded WIM header. The 60 unused bytes and the GUID are kept raw or ignored, never interpreted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// The version word, reported and never interpreted (the paper gives no value).
    pub version: u32,
    /// The flags.
    pub flags: Flags,
    /// The compression the flags select.
    pub compression: Compression,
    /// The `dwCompressionSize` word, raw. Its meaning is disputed (`wim.hdr.chunk`).
    pub compression_size: u32,
    /// The WIM GUID as stored; its byte order is not stated.
    pub guid: [u8; 16],
    /// This part's number, 1 unless the file is one part of a split set.
    pub part_number: u16,
    /// The number of parts in the set.
    pub total_parts: u16,
    /// The number of images.
    pub image_count: u32,
    /// The lookup table's resource header.
    pub offset_table: ResourceHeader,
    /// The XML data's resource header.
    pub xml_data: ResourceHeader,
    /// The boot image's metadata resource header.
    pub boot_metadata: ResourceHeader,
    /// The 1-based boot image index; 0 means none.
    pub boot_index: u32,
    /// The integrity table's resource header.
    pub integrity: ResourceHeader,
}

impl Header {
    /// Decode and validate a header from the start of a file.
    ///
    /// Offsets are derived from the paper's packed struct (`docs/sources.md`).
    ///
    /// # Errors
    /// An [`Error`] naming the first rule that failed; no field is trusted before the checks pass.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() < MAGIC.len() {
            return Err(Error::TooShort);
        }
        if bytes[..8] != MAGIC {
            return Err(Error::BadMagic);
        }
        if bytes.len() < HEADER_LEN {
            return Err(Error::TooShort);
        }
        let cb_size = u32_at(bytes, 8);
        if usize::try_from(cb_size).map_or(true, |n| n < HEADER_LEN) {
            return Err(Error::HeaderSizeTooSmall);
        }
        if usize::try_from(cb_size).map_or(true, |n| n > bytes.len()) {
            return Err(Error::HeaderSizePastInput);
        }
        let flags = Flags(u32_at(bytes, 16));
        let compression = compression_of(flags)?;
        let part_number = u16_at(bytes, 40);
        let total_parts = u16_at(bytes, 42);
        if part_number == 0 || total_parts == 0 || part_number > total_parts {
            return Err(Error::PartNumberOutOfRange);
        }
        let image_count = u32_at(bytes, 44);
        if image_count > MAX_IMAGE_COUNT {
            return Err(Error::ImageCountTooLarge);
        }
        let boot_index = u32_at(bytes, 120);
        if boot_index > image_count {
            return Err(Error::BootIndexPastImageCount);
        }
        let mut guid = [0u8; 16];
        guid.copy_from_slice(&bytes[24..40]);
        Ok(Self {
            version: u32_at(bytes, 12),
            flags,
            compression,
            compression_size: u32_at(bytes, 20),
            guid,
            part_number,
            total_parts,
            image_count,
            offset_table: resource_at(bytes, 48),
            xml_data: resource_at(bytes, 72),
            boot_metadata: resource_at(bytes, 96),
            boot_index,
            integrity: resource_at(bytes, 124),
        })
    }
}

fn compression_of(flags: Flags) -> Result<Compression, Error> {
    let types = flags.bits() & Flags::COMPRESS_RANGE;
    if types & !(Flags::COMPRESS_XPRESS | Flags::COMPRESS_LZX) != 0 {
        return Err(Error::UnknownCompressionBit);
    }
    let compressed = flags.contains(Flags::COMPRESSION);
    match (compressed, types) {
        (false, 0) => Ok(Compression::None),
        (false, _) => Err(Error::CompressionBitWithoutFlag),
        (true, 0) => Err(Error::CompressionFlagWithoutType),
        (true, t) if t == Flags::COMPRESS_XPRESS => Ok(Compression::Xpress),
        (true, t) if t == Flags::COMPRESS_LZX => Ok(Compression::Lzx),
        (true, _) => Err(Error::BothCompressionBits),
    }
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn resource_at(bytes: &[u8], at: usize) -> ResourceHeader {
    let mut raw = [0u8; RESOURCE_HEADER_LEN];
    raw.copy_from_slice(&bytes[at..at + RESOURCE_HEADER_LEN]);
    ResourceHeader::parse(&raw)
}
