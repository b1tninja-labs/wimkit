//! Resource headers and uncompressed resources (wim.res.*).
//!
//! Tests for unbuilt rows are `#[ignore]` stubs whose reason names the row (ROADMAP.md). Fill a stub in when its row
//! is built; never delete it.

mod common;

use common::reshdr;
use wimkit::{Error, RESOURCE_HEADER_LEN, ResourceHeader};

#[test]
fn size_and_flags_split_the_first_word() {
    assert_eq!(RESOURCE_HEADER_LEN, 24);
    let r = ResourceHeader::parse(&reshdr(0x00AB_CDEF_0123_4567, 0x06, 0x1000, 0x2000));
    assert_eq!(r.size(), 0x00AB_CDEF_0123_4567);
    assert_eq!(r.flags(), 0x06);
    assert_eq!(r.offset(), 0x1000);
    assert_eq!(r.original_size(), 0x2000);
    assert!(r.is_metadata());
    assert!(r.is_compressed());
    // the maximum 56-bit size does not leak into the flag byte
    let r = ResourceHeader::parse(&reshdr((1 << 56) - 1, 0, 0, 0));
    assert_eq!(r.size(), (1 << 56) - 1);
    assert_eq!(r.flags(), 0);
}

#[test]
fn unknown_flag_bits_are_reported() {
    let r = ResourceHeader::parse(&reshdr(0, 0x0F, 0, 0));
    assert_eq!(r.unknown_flags(), 0);
    let r = ResourceHeader::parse(&reshdr(0, 0x10 | 0x80 | ResourceHeader::COMPRESSED, 0, 0));
    assert_eq!(r.unknown_flags(), 0x90);
    assert_eq!(
        r.flags() & ResourceHeader::COMPRESSED,
        ResourceHeader::COMPRESSED
    );
}

#[test]
fn range_inside_the_source_is_accepted() {
    let r = ResourceHeader::parse(&reshdr(100, 0, 50, 100));
    assert_eq!(r.check_range(150, 100), Ok(()));
}

#[test]
fn range_past_end_is_refused() {
    let r = ResourceHeader::parse(&reshdr(100, 0, 50, 100));
    assert_eq!(r.check_range(149, 100), Err(Error::ResourceOutOfBounds));
    let r = ResourceHeader::parse(&reshdr(1, 0, u64::MAX, 1));
    assert_eq!(
        r.check_range(u64::MAX, u64::MAX),
        Err(Error::ResourceOutOfBounds)
    );
}

#[test]
fn offset_plus_size_overflow_is_refused() {
    let r = ResourceHeader::parse(&reshdr((1 << 56) - 1, 0, u64::MAX - 5, 0));
    assert_eq!(
        r.check_range(u64::MAX, u64::MAX),
        Err(Error::ResourceOutOfBounds)
    );
}

#[test]
fn original_size_above_the_cap_is_refused() {
    let r = ResourceHeader::parse(&reshdr(10, 0, 0, 1 << 63));
    assert_eq!(r.check_range(10, 1 << 40), Err(Error::ResourceTooLarge));
    let r = ResourceHeader::parse(&reshdr(10, 0, 0, 1 << 40));
    assert_eq!(r.check_range(10, 1 << 40), Ok(()));
}

#[test]
#[ignore = "wim.res.uncompressed: not built"]
fn uncompressed_resource_round_trips() {}

#[test]
#[ignore = "wim.res.uncompressed: not built"]
fn verification_catches_a_flipped_byte() {}
