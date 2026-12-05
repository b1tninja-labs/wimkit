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
            Self::XmlOddLength => "XML data has an odd number of bytes",
            Self::XmlMissingBom => "XML data does not begin with a little-endian byte-order mark",
            Self::XmlTooLarge => "XML data is above the cap",
            Self::XmlDoctype => "XML data has a document type declaration",
            Self::XmlEntity => "XML data has an entity declaration or an unsupported reference",
            Self::XmlTooDeep => "XML data nests deeper than the cap",
            Self::XmlUnsupportedMarkup => "XML data has unsupported markup",
            Self::XmlMalformed => "XML data is not well formed",
            Self::XmlBadNumber => "an XML number is malformed or too large",
        };
        f.write_str(text)
    }
}

impl core::error::Error for Error {}
