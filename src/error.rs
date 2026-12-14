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
    /// The XML data has an odd number of bytes, so it is not UTF-16 (`wim.xml`).
    XmlOddLength,
    /// The XML data does not begin with a little-endian U+FEFF (`wim.xml`).
    XmlMissingBom,
    /// The XML data is longer than the caller's cap (`wim.xml`).
    XmlTooLarge,
    /// The XML data has a `<!DOCTYPE`; none is accepted (`wim.xml`).
    XmlDoctype,
    /// The XML data has an `<!ENTITY` or a reference other than the five predefined and numeric ones (`wim.xml`).
    XmlEntity,
    /// The XML data nests deeper than [`crate::xml::MAX_DEPTH`] (`wim.xml`).
    XmlTooDeep,
    /// The XML data has markup this reader does not support, such as CDATA (`wim.xml`).
    XmlUnsupportedMarkup,
    /// The XML data is not well formed, or an image lacks its `INDEX` (`wim.xml`).
    XmlMalformed,
    /// An XML number is empty, has a bad digit, or does not fit (`wim.xml`).
    XmlBadNumber,
    /// The lookup table has a different number of metadata entries than the header's image count (`wim.lookup.metadata`).
    MetadataCountMismatch,
    /// No lookup entry has the requested hash (`wim.lookup.hash`).
    HashNotFound,
    /// The resource is compressed; this crate reads only uncompressed resources (`wim.res.uncompressed`).
    CompressedResource,
    /// An uncompressed resource's stored size differs from its original size (`wim.res.uncompressed`).
    ResourceSizeMismatch,
    /// The resource's bytes do not hash to the expected SHA-1 (`wim.res.uncompressed`).
    ResourceHashMismatch,
    /// An XPRESS block's code lengths do not fill the 15-bit code space exactly (`wim.xpress`).
    XpressInvalidTable,
    /// An XPRESS extra match length is below 15 after the 255 escape (`wim.xpress`).
    XpressBadMatchLength,
    /// An XPRESS match reaches before the first output byte (`wim.xpress`).
    XpressOffsetPastStart,
    /// An XPRESS stream needs bytes past the end of its input (`wim.xpress`).
    XpressTruncated,
    /// An XPRESS stream would write past the end of the output buffer (`wim.xpress`).
    XpressOutputOverflow,
    /// An XPRESS end-of-data symbol appears before all input is read and the output is full (`wim.xpress`).
    XpressBadEnd,
    /// The resource's original size is above the output buffer supplied (`wim.res.uncompressed`).
    OutputTooSmall,
    /// The resource is LZX compressed, which this crate does not decode (`wim.lzx`).
    LzxUnsupported,
    /// A resource flag this crate does not know is set, such as solid (`wim.solid`).
    UnknownResourceFlags,
    /// The WIM's chunk size is not 32768, the only one this crate reads (`wim.hdr.chunk`).
    ChunkSizeUnsupported,
    /// A resource is flagged compressed in a WIM whose header names no compression (`wim.hdr.flags`).
    CompressionNotDeclared,
    /// A chunk is stored longer than the data it expands to (`wim.res.chunktable`).
    ChunkStoredTooLong,
    /// A chunk index is at or past the resource's chunk count (`wim.res.chunktable`).
    ChunkIndexOutOfRange,
    /// The metadata resource has no root directory entry after its security block (`wim.meta.dirent`).
    MetadataNoRoot,
    /// A directory entry's length is below its 102-byte base plus its name (`wim.meta.dirent`).
    DirEntryTooShort,
    /// A directory entry's length runs past the metadata resource (`wim.meta.dirent`).
    DirEntryPastResource,
    /// A directory or stream name has an odd number of bytes, so it is not UTF-16 (`wim.meta.names`).
    NameLengthOdd,
    /// A directory runs to the end of the resource without its 8-byte zero (`wim.meta.walk`).
    DirectoryUnterminated,
    /// A subdirectory offset points before the root entry or past the resource (`wim.meta.walk`).
    SubdirOffsetOutOfRange,
    /// A subdirectory offset leads back to a directory that is being walked (`wim.meta.walk`).
    DirectoryLoop,
    /// The tree is deeper than [`crate::metadata::MAX_DEPTH`] (`wim.meta.walk`).
    DirectoryTooDeep,
    /// The tree has more entries than [`crate::metadata::MAX_ENTRIES`] (`wim.meta.walk`).
    TooManyEntries,
    /// A stream entry's length is below its base plus its name (`wim.meta.streams`).
    StreamEntryTooShort,
    /// A stream entry, or the stream count, runs past the metadata resource (`wim.meta.streams`).
    StreamPastResource,
    /// The output asked of the LZX decoder is above one 32,768-byte chunk (`wim.lzx`).
    LzxChunkTooLarge,
    /// An LZX block type is not verbatim, aligned offset or uncompressed (`wim.lzx`).
    LzxBadBlockType,
    /// An LZX block is empty or larger than the output still to be written (`wim.lzx`).
    LzxBadBlockSize,
    /// An LZX tree's code lengths are neither a complete code nor all zero, or an empty tree is used (`wim.lzx`).
    LzxInvalidTable,
    /// An LZX tree run passes the end of its elements or repeats a run code (`wim.lzx`).
    LzxBadTreeRun,
    /// An LZX match offset is zero or reaches before the first output byte (`wim.lzx`).
    LzxOffsetPastStart,
    /// An LZX match passes the end of its block (`wim.lzx`).
    LzxOutputOverflow,
    /// An LZX stream needs bytes past the end of its input (`wim.lzx`).
    LzxTruncated,
    /// An LZX stream leaves input unused after its last block (`wim.lzx`).
    LzxTrailingData,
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
            Self::XmlOddLength => "XML data has an odd number of bytes",
            Self::XmlMissingBom => "XML data does not begin with a little-endian byte-order mark",
            Self::XmlTooLarge => "XML data is above the cap",
            Self::XmlDoctype => "XML data has a document type declaration",
            Self::XmlEntity => "XML data has an entity declaration or an unsupported reference",
            Self::XmlTooDeep => "XML data nests deeper than the cap",
            Self::XmlUnsupportedMarkup => "XML data has unsupported markup",
            Self::XmlMalformed => "XML data is not well formed",
            Self::XmlBadNumber => "an XML number is malformed or too large",
            Self::MetadataCountMismatch => "metadata entries differ from the image count",
            Self::HashNotFound => "no lookup entry has that hash",
            Self::CompressedResource => "the resource is compressed",
            Self::ResourceSizeMismatch => "stored size differs from original size",
            Self::ResourceHashMismatch => "resource bytes do not match the expected hash",
            Self::XpressInvalidTable => "XPRESS code lengths do not fill the code space",
            Self::XpressBadMatchLength => "XPRESS extra match length is invalid",
            Self::XpressOffsetPastStart => "XPRESS match offset is before the start of output",
            Self::XpressTruncated => "XPRESS stream ends before its data does",
            Self::XpressOutputOverflow => "XPRESS stream writes past the output buffer",
            Self::XpressBadEnd => "XPRESS end-of-data symbol is out of place",
            Self::OutputTooSmall => "resource is larger than the output buffer",
            Self::LzxUnsupported => "LZX compression is not supported",
            Self::UnknownResourceFlags => "an unknown resource flag is set",
            Self::ChunkSizeUnsupported => "a chunk size other than 32768 is not supported",
            Self::CompressionNotDeclared => {
                "a resource is compressed but the header names no compression"
            }
            Self::ChunkStoredTooLong => "a chunk is stored longer than its data",
            Self::ChunkIndexOutOfRange => "chunk index is past the last chunk",
            Self::MetadataNoRoot => "metadata has no root directory entry",
            Self::DirEntryTooShort => "directory entry length is below its base and name",
            Self::DirEntryPastResource => "directory entry runs past the metadata resource",
            Self::NameLengthOdd => "name has an odd number of bytes",
            Self::DirectoryUnterminated => "directory has no end marker",
            Self::SubdirOffsetOutOfRange => "subdirectory offset is outside the directory data",
            Self::DirectoryLoop => "directory tree has a loop",
            Self::DirectoryTooDeep => "directory tree is deeper than the cap",
            Self::TooManyEntries => "directory tree has more entries than the cap",
            Self::StreamEntryTooShort => "stream entry length is below its base and name",
            Self::StreamPastResource => "stream entry runs past the metadata resource",
            Self::LzxChunkTooLarge => "LZX output is larger than one chunk",
            Self::LzxBadBlockType => "LZX block type is invalid",
            Self::LzxBadBlockSize => "LZX block size is invalid",
            Self::LzxInvalidTable => "LZX code lengths do not form a usable tree",
            Self::LzxBadTreeRun => "LZX tree run is invalid",
            Self::LzxOffsetPastStart => "LZX match offset is before the start of output",
            Self::LzxOutputOverflow => "LZX match passes the end of its block",
            Self::LzxTruncated => "LZX stream ends before its data does",
            Self::LzxTrailingData => "LZX stream has bytes after its last block",
        };
        f.write_str(text)
    }
}

impl core::error::Error for Error {}
