//! The WIM header (paper "WIM Header"; wim.hdr.*).
//!
//! Tests for unbuilt rows are `#[ignore]` stubs whose reason names the row (ROADMAP.md). Fill a stub in when its row
//! is built; never delete it. Images are hand-built (`tests/common`); none is a real capture.

mod common;
mod realsample;

use common::{header, put16, put32, reshdr};
use wimkit::{Compression, Error, Flags, HEADER_LEN, Header, MAX_IMAGE_COUNT};

#[test]
fn valid_header_parses_and_reports_its_fields() {
    let mut h = header();
    put32(&mut h, 120, 1); // boot index
    h[48..72].copy_from_slice(&reshdr(100, 0x02, 300, 400)); // offset table
    h[24..40].copy_from_slice(&[7u8; 16]);
    let parsed = Header::parse(&h).unwrap();
    assert_eq!(parsed.image_count, 1);
    assert_eq!(parsed.boot_index, 1);
    assert_eq!(parsed.compression, Compression::None);
    assert_eq!(parsed.guid, [7u8; 16]);
    assert_eq!(parsed.offset_table.offset(), 300);
    assert_eq!(parsed.offset_table.size(), 100);
    assert!(parsed.offset_table.is_metadata());
}

#[test]
fn wrong_magic_is_rejected() {
    let mut h = header();
    h[0] = b'X';
    assert_eq!(Header::parse(&h), Err(Error::BadMagic));
    // the eighth byte is part of the tag (secondary source; unverified)
    let mut h = header();
    h[7] = 1;
    assert_eq!(Header::parse(&h), Err(Error::BadMagic));
}

#[test]
fn short_file_is_rejected() {
    let h = header();
    assert_eq!(Header::parse(&h[..7]), Err(Error::TooShort));
    assert_eq!(Header::parse(&h[..207]), Err(Error::TooShort));
    assert_eq!(Header::parse(&[]), Err(Error::TooShort));
}

#[test]
fn header_length_is_208() {
    assert_eq!(HEADER_LEN, 208);
    assert!(Header::parse(&header()).is_ok());
}

#[test]
fn cbsize_below_208_is_refused() {
    let mut h = header();
    put32(&mut h, 8, 207);
    assert_eq!(Header::parse(&h), Err(Error::HeaderSizeTooSmall));
    put32(&mut h, 8, 0);
    assert_eq!(Header::parse(&h), Err(Error::HeaderSizeTooSmall));
}

#[test]
fn cbsize_past_the_input_is_refused() {
    let mut h = header();
    put32(&mut h, 8, 209);
    assert_eq!(Header::parse(&h), Err(Error::HeaderSizePastInput));
    put32(&mut h, 8, u32::MAX);
    assert_eq!(Header::parse(&h), Err(Error::HeaderSizePastInput));
}

#[test]
fn version_is_reported_not_interpreted() {
    for v in [0u32, 1, 0x0001_0d00, 0x0e00, u32::MAX] {
        let mut h = header();
        put32(&mut h, 12, v);
        assert_eq!(Header::parse(&h).unwrap().version, v);
    }
}

#[test]
fn compression_flags_select_the_type() {
    let cases = [
        (0, Compression::None),
        (
            Flags::COMPRESSION | Flags::COMPRESS_XPRESS,
            Compression::Xpress,
        ),
        (Flags::COMPRESSION | Flags::COMPRESS_LZX, Compression::Lzx),
        // other header flags do not change the compression
        (
            Flags::READONLY | Flags::SPANNED | Flags::RP_FIX,
            Compression::None,
        ),
    ];
    for (bits, want) in cases {
        let mut h = header();
        put32(&mut h, 16, bits);
        let parsed = Header::parse(&h).unwrap();
        assert_eq!(parsed.compression, want, "flags {bits:#x}");
        assert_eq!(parsed.flags.bits(), bits);
    }
}

#[test]
fn compression_bit_without_compression_flag_refused() {
    for bit in [Flags::COMPRESS_XPRESS, Flags::COMPRESS_LZX] {
        let mut h = header();
        put32(&mut h, 16, bit);
        assert_eq!(Header::parse(&h), Err(Error::CompressionBitWithoutFlag));
    }
}

#[test]
fn compression_flag_without_a_type_is_refused() {
    let mut h = header();
    put32(&mut h, 16, Flags::COMPRESSION);
    assert_eq!(Header::parse(&h), Err(Error::CompressionFlagWithoutType));
}

#[test]
fn both_compression_bits_are_refused() {
    let mut h = header();
    put32(
        &mut h,
        16,
        Flags::COMPRESSION | Flags::COMPRESS_XPRESS | Flags::COMPRESS_LZX,
    );
    assert_eq!(Header::parse(&h), Err(Error::BothCompressionBits));
}

#[test]
fn unknown_compression_bit_refused() {
    // the reserved bit, a bit wimlib knows (LZMS) and one nobody knows
    for bit in [
        Flags::COMPRESS_RESERVED,
        0x0008_0000,
        0x0020_0000,
        0x0080_0000,
    ] {
        let mut h = header();
        put32(&mut h, 16, Flags::COMPRESSION | Flags::COMPRESS_LZX | bit);
        assert_eq!(
            Header::parse(&h),
            Err(Error::UnknownCompressionBit),
            "bit {bit:#x}"
        );
    }
}

#[test]
fn part_number_outside_total_is_refused() {
    for (part, total) in [(0u16, 1u16), (2, 1), (1, 0), (0, 0), (u16::MAX, 3)] {
        let mut h = header();
        put16(&mut h, 40, part);
        put16(&mut h, 42, total);
        assert_eq!(
            Header::parse(&h),
            Err(Error::PartNumberOutOfRange),
            "{part}/{total}"
        );
    }
    let mut h = header();
    put16(&mut h, 40, 3);
    put16(&mut h, 42, 3);
    assert!(Header::parse(&h).is_ok());
}

#[test]
fn image_count_is_capped() {
    let mut h = header();
    put32(&mut h, 44, MAX_IMAGE_COUNT);
    assert!(Header::parse(&h).is_ok());
    put32(&mut h, 44, MAX_IMAGE_COUNT + 1);
    assert_eq!(Header::parse(&h), Err(Error::ImageCountTooLarge));
    put32(&mut h, 44, u32::MAX);
    assert_eq!(Header::parse(&h), Err(Error::ImageCountTooLarge));
}

#[test]
fn boot_index_past_image_count_is_refused() {
    let mut h = header();
    put32(&mut h, 44, 2);
    put32(&mut h, 120, 2);
    assert!(Header::parse(&h).is_ok());
    put32(&mut h, 120, 3);
    assert_eq!(Header::parse(&h), Err(Error::BootIndexPastImageCount));
    // zero means no bootable image and is always fine
    put32(&mut h, 120, 0);
    assert!(Header::parse(&h).is_ok());
}

#[test]
fn guid_is_kept_as_bytes() {
    let mut h = header();
    let guid: [u8; 16] = core::array::from_fn(|i| u8::try_from(i).unwrap() + 1);
    h[24..40].copy_from_slice(&guid);
    assert_eq!(Header::parse(&h).unwrap().guid, guid);
}

#[test]
fn unused_bytes_are_not_interpreted() {
    let mut h = header();
    h[148..208].fill(0xFF);
    assert!(Header::parse(&h).is_ok());
}

#[test]
fn chunk_size_field_agrees_with_a_real_image() {
    let Some(file) = realsample::file() else {
        return;
    };
    let h = Header::parse(&file).unwrap();
    // the field the paper calls the compressed file size is the chunk size
    assert_eq!(h.compression_size, 32768);
    assert_ne!(u64::from(h.compression_size), file.len() as u64);
}

#[test]
fn the_four_resource_headers_are_at_their_derived_offsets() {
    let mut h = header();
    h[48..72].copy_from_slice(&reshdr(1, 0x02, 1001, 11)); // offset (lookup) table
    h[72..96].copy_from_slice(&reshdr(2, 0x00, 1002, 12)); // XML data
    h[96..120].copy_from_slice(&reshdr(3, 0x02, 1003, 13)); // boot metadata
    put32(&mut h, 120, 1); // boot index sits between the last two
    h[124..148].copy_from_slice(&reshdr(4, 0x00, 1004, 14)); // integrity
    let p = Header::parse(&h).unwrap();
    assert_eq!(p.boot_index, 1);
    for (r, n) in [
        (p.offset_table, 1),
        (p.xml_data, 2),
        (p.boot_metadata, 3),
        (p.integrity, 4),
    ] {
        assert_eq!(
            (r.size(), r.offset(), r.original_size()),
            (n, 1000 + n, 10 + n)
        );
    }
}
