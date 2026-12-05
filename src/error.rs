use core::fmt;

/// Why a structure was refused. Every variant names the rule that failed; none carries file-controlled text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// Fewer bytes than the structure needs.
    TooShort,
    /// The first eight bytes are not `MSWIM` and three zero bytes (`wim.hdr.magic`).
    BadMagic,
    /// `cbSize` is below the 208 bytes the fields occupy (`wim.hdr.size`).
    HeaderSizeTooSmall,
    /// `cbSize` is larger than the bytes supplied (`wim.hdr.size`).
    HeaderSizePastInput,
    /// A compression-type bit is set but the compression flag is not (`wim.hdr.flags`).
    CompressionBitWithoutFlag,
    /// The compression flag is set and no compression-type bit is (`wim.hdr.flags`).
    CompressionFlagWithoutType,
    /// Both the XPRESS and the LZX bits are set (`wim.hdr.flags`).
    BothCompressionBits,
    /// A compression-type bit this crate does not know is set (`wim.hdr.flags`).
    UnknownCompressionBit,
    /// Part number is zero or above the total part count, or the total is zero (`wim.hdr.parts`).
    PartNumberOutOfRange,
    /// The image count is above [`crate::MAX_IMAGE_COUNT`] (`wim.hdr.parts`).
    ImageCountTooLarge,
    /// The boot index is above the image count (`wim.hdr.parts`).
    BootIndexPastImageCount,
    /// A resource's offset plus size overflows or passes the end of the source (`wim.res.range`).
    ResourceOutOfBounds,
    /// A resource's original size is above the caller's cap (`wim.res.range`).
    ResourceTooLarge,
    /// A lookup table length is not a whole number of entries (`wim.lookup.table`).
    LookupLengthNotWholeEntries,
    /// The chunk table needs more bytes than were supplied (`wim.res.chunktable`).
    ChunkTableTruncated,
    /// A chunk-table offset is below the one before it (`wim.res.chunktable`).
    ChunkOffsetsDecrease,
    /// A chunk-table offset lies past the end of the resource's chunk data (`wim.res.chunktable`).
    ChunkOffsetPastResource,
    /// The security block's total length is below its head plus length table (`wim.meta.security`).
    SecurityLengthBelowTable,
    /// The security block's total length is past the bytes supplied (`wim.meta.security`).
    SecurityLengthPastInput,
    /// Security descriptor lengths add up to more than the block holds (`wim.meta.security`).
    SecurityDescriptorsOverrun,
    /// An integrity table's `cbSize` is below 12 plus 20 per element (`wim.integrity`).
    IntegritySizeTooSmall,
    /// An integrity table's `cbSize` is larger than the bytes supplied (`wim.integrity`).
    IntegritySizePastInput,
    /// An integrity table's chunk size is zero (`wim.integrity`).
    IntegrityChunkSizeZero,
    /// A lookup entry names a part number outside the set the header describes (`wim.split`).
    ResourcePartOutOfRange,
    /// Headers in a split set disagree on the total part count (`wim.split`).
    SplitTotalPartsDiffer,
    /// Two headers in a split set carry the same part number (`wim.split`).
    SplitPartRepeated,
    /// A split set has fewer headers than its total part count (`wim.split`).
    SplitPartMissing,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::TooShort => "fewer bytes than the structure needs",
            Self::BadMagic => "not a WIM: the image tag is wrong",
            Self::HeaderSizeTooSmall => "header size is below the 208 bytes of fields",
            Self::HeaderSizePastInput => "header size is larger than the bytes supplied",
            Self::CompressionBitWithoutFlag => {
                "a compression type is set without the compression flag"
            }
            Self::CompressionFlagWithoutType => {
                "the compression flag is set with no compression type"
            }
            Self::BothCompressionBits => "both XPRESS and LZX are set",
            Self::UnknownCompressionBit => "an unknown compression bit is set",
            Self::PartNumberOutOfRange => "part number is outside the set the header names",
            Self::ImageCountTooLarge => "image count is above the crate's cap",
            Self::BootIndexPastImageCount => "boot index is above the image count",
            Self::ResourceOutOfBounds => "resource extends past the end of the source",
            Self::ResourceTooLarge => "resource original size is above the cap",
            Self::LookupLengthNotWholeEntries => {
                "lookup table length is not a whole number of entries"
            }
            Self::ChunkTableTruncated => "chunk table is longer than the bytes supplied",
            Self::ChunkOffsetsDecrease => "a chunk offset is below the one before it",
            Self::ChunkOffsetPastResource => "a chunk offset lies past the end of the resource",
            Self::SecurityLengthBelowTable => {
                "security block length is below its head and length table"
            }
            Self::SecurityLengthPastInput => "security block length is past the bytes supplied",
            Self::SecurityDescriptorsOverrun => "security descriptors are longer than the block",
            Self::IntegritySizeTooSmall => "integrity table size is below its header and hashes",
            Self::IntegritySizePastInput => {
                "integrity table size is larger than the bytes supplied"
            }
            Self::IntegrityChunkSizeZero => "integrity table chunk size is zero",
            Self::ResourcePartOutOfRange => "resource part number is outside the set",
            Self::SplitTotalPartsDiffer => "parts of a split set disagree on the part total",
            Self::SplitPartRepeated => "a part number appears twice in a split set",
            Self::SplitPartMissing => "a part of the split set is missing",
        };
        f.write_str(text)
    }
}

impl core::error::Error for Error {}
