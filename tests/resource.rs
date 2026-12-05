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

fn source_with(payload: &[u8], at: usize) -> Vec<u8> {
    let mut v = vec![0xEEu8; at];
    v.extend_from_slice(payload);
    v.extend_from_slice(&[0xEE; 7]);
    v
}

#[test]
fn uncompressed_resource_round_trips() {
    let payload: Vec<u8> = (0..=250u8).collect();
    let source = source_with(&payload, 13);
    let r = ResourceHeader::parse(&reshdr(251, 0, 13, 251));
    assert_eq!(r.uncompressed_bytes(&source).unwrap(), payload.as_slice());
    // an empty resource
    let r = ResourceHeader::parse(&reshdr(0, 0, 13, 0));
    assert_eq!(r.uncompressed_bytes(&source).unwrap(), &[] as &[u8]);
    // compressed, mismatched sizes and out-of-range are refused
    let r = ResourceHeader::parse(&reshdr(251, 0x04, 13, 251));
    assert_eq!(
        r.uncompressed_bytes(&source),
        Err(Error::CompressedResource)
    );
    let r = ResourceHeader::parse(&reshdr(251, 0, 13, 250));
    assert_eq!(
        r.uncompressed_bytes(&source),
        Err(Error::ResourceSizeMismatch)
    );
    let r = ResourceHeader::parse(&reshdr(250, 0, 13, 251));
    assert_eq!(
        r.uncompressed_bytes(&source),
        Err(Error::ResourceSizeMismatch)
    );
    let r = ResourceHeader::parse(&reshdr(251, 0, 14 + 7, 251));
    assert_eq!(
        r.uncompressed_bytes(&source),
        Err(Error::ResourceOutOfBounds)
    );
    let r = ResourceHeader::parse(&reshdr(1 << 40, 0, 0, 1 << 40));
    assert_eq!(
        r.uncompressed_bytes(&source),
        Err(Error::ResourceOutOfBounds)
    );
}

#[test]
fn verification_catches_a_flipped_byte() {
    // SHA-1("abc"), computed with Python hashlib
    let digest: [u8; 20] = [
        0xa9, 0x99, 0x3e, 0x36, 0x47, 0x06, 0x81, 0x6a, 0xba, 0x3e, 0x25, 0x71, 0x78, 0x50, 0xc2,
        0x6c, 0x9c, 0xd0, 0xd8, 0x9d,
    ];
    let source = source_with(b"abc", 5);
    let r = ResourceHeader::parse(&reshdr(3, 0, 5, 3));
    assert_eq!(r.verified_bytes(&source, &digest).unwrap(), b"abc");
    let mut bad = source.clone();
    bad[6] ^= 1;
    assert_eq!(
        r.verified_bytes(&bad, &digest),
        Err(Error::ResourceHashMismatch)
    );
    let mut wrong = digest;
    wrong[19] ^= 1;
    assert_eq!(
        r.verified_bytes(&source, &wrong),
        Err(Error::ResourceHashMismatch)
    );
}
