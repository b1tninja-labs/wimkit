//! Hostile-input suite (wim.hostile.*).
//!
//! Tests for unbuilt rows are `#[ignore]` stubs whose reason names the row (ROADMAP.md). Fill a stub in when its row
//! is built; never delete it.

mod common;

use common::{header, reshdr};
use wimkit::chunks::ChunkTable;
use wimkit::integrity::IntegrityTable;
use wimkit::security::SecurityBlock;
use wimkit::xml::Xml;
use wimkit::{Header, LOOKUP_ENTRY_LEN, LookupEntry, LookupTable, ResourceHeader};

/// Every structure built so far is fixed-size, so the sweep is: every truncation length, then every byte set to each
/// of four values. A parse may refuse; it must never panic. Wider structures extend this test as their rows land.
#[test]
fn truncation_and_bitflip_sweep_never_panics() {
    let valid = header();
    for len in 0..=valid.len() {
        let _ = Header::parse(&valid[..len]);
    }
    for at in 0..valid.len() {
        for value in [0x00u8, 0x01, 0x7F, 0xFF] {
            let mut h = valid;
            h[at] = value;
            let _ = Header::parse(&h);
        }
    }
    // resource headers and lookup entries accept any 24 or 50 bytes and the range check never panics on them
    let r = reshdr(u64::MAX >> 8, 0xFF, u64::MAX, u64::MAX);
    let r = ResourceHeader::parse(&r);
    let _ = r.check_range(0, 0);
    let _ = r.check_range(u64::MAX, u64::MAX);
    for fill in [0x00u8, 0x7F, 0xFF] {
        let e = LookupEntry::parse(&[fill; LOOKUP_ENTRY_LEN]);
        let _ = e.resource.check_range(u64::MAX, u64::MAX);
    }
    for len in 0..=(LOOKUP_ENTRY_LEN * 3 + 1) {
        let bytes = vec![0xFFu8; len];
        if let Ok(table) = LookupTable::new(&bytes) {
            assert_eq!(table.iter().count(), table.len());
        }
    }
}

fn le32(v: u32) -> [u8; 4] {
    v.to_le_bytes()
}

/// The core has no `alloc` (lint.rs enforces `#![no_std]` with no `extern crate`), so no input can size an
/// allocation. What remains to prove is that crafted counts and sizes at their limits are refused by arithmetic,
/// without reading past the input or looping over the claimed count.
#[test]
fn crafted_counts_never_allocate_unbounded() {
    // security block: entry count at u32::MAX with a tiny buffer
    let mut sec = [0u8; 16];
    sec[..4].copy_from_slice(&le32(16));
    sec[4..8].copy_from_slice(&le32(u32::MAX));
    assert!(SecurityBlock::parse(&sec).is_err());
    sec[..4].copy_from_slice(&le32(u32::MAX));
    assert!(SecurityBlock::parse(&sec).is_err());
    // integrity table: element count at u32::MAX, size at u32::MAX
    let mut int = [0u8; 12];
    int[..4].copy_from_slice(&le32(u32::MAX));
    int[4..8].copy_from_slice(&le32(u32::MAX));
    int[8..12].copy_from_slice(&le32(1));
    assert!(IntegrityTable::parse(&int).is_err());
    int[..4].copy_from_slice(&le32(12));
    assert!(IntegrityTable::parse(&int).is_err());
    // lookup table: a length that is not whole entries
    assert!(LookupTable::new(&[0u8; 51]).is_err());
    // a resource whose offset and size are at their maxima
    let r = ResourceHeader::parse(&reshdr((1 << 56) - 1, 0, u64::MAX, u64::MAX));
    assert!(r.check_range(u64::MAX, u64::MAX).is_err());
    assert!(r.uncompressed_bytes(&[0u8; 8]).is_err());
    // header: image count at u32::MAX
    let mut h = header();
    h[44..48].copy_from_slice(&le32(u32::MAX));
    assert!(Header::parse(&h).is_err());
    // xml: a cap of zero and a huge declared cap with a short buffer
    assert!(Xml::new(&[0xFF, 0xFE], 0).is_err());
    assert!(Xml::new(&[0xFF, 0xFE, 0x3C, 0x00], usize::MAX).is_err());
}

#[test]
fn huge_original_size_does_not_size_the_chunk_table() {
    // an original size of 2^63 claims about 2^48 chunk entries; the table bytes supplied are tiny
    let table = [0u8; 16];
    for original in [1u64 << 40, 1 << 56, 1 << 63, u64::MAX] {
        assert!(
            ChunkTable::new(&table, 1 << 20, original).is_err(),
            "original {original:#x}"
        );
    }
}

/// The sweep for every structure built so far: every truncation length, then each byte set to four values. A parse
/// may refuse; it must never panic, and iterators it hands back must terminate.
#[test]
fn every_parser_survives_truncation_and_byte_flips() {
    let mut sec = Vec::new();
    sec.extend_from_slice(&le32(8 + 16 + 5 + 3));
    sec.extend_from_slice(&le32(2));
    sec.extend_from_slice(&5u64.to_le_bytes());
    sec.extend_from_slice(&3u64.to_le_bytes());
    sec.extend_from_slice(b"abcde");
    sec.extend_from_slice(b"xyz");
    let mut int = Vec::new();
    int.extend_from_slice(&le32(12 + 40));
    int.extend_from_slice(&le32(2));
    int.extend_from_slice(&le32(4096));
    int.extend_from_slice(&[0x11; 40]);
    let mut chunks = Vec::new();
    for off in [0x748u32, 0xe14, 0x1830, 0x2322] {
        chunks.extend_from_slice(&le32(off));
    }
    let mut xml: Vec<u8> = vec![0xFF, 0xFE];
    for u in
        "<WIM><IMAGE INDEX=\"1\"><NAME>a</NAME><DIRCOUNT>3</DIRCOUNT></IMAGE></WIM>".encode_utf16()
    {
        xml.extend_from_slice(&u.to_le_bytes());
    }
    let seeds: [(&str, &[u8]); 4] = [
        ("security", &sec),
        ("integrity", &int),
        ("chunks", &chunks),
        ("xml", &xml),
    ];
    for (name, seed) in seeds {
        let run = |bytes: &[u8]| match name {
            "security" => {
                if let Ok(b) = SecurityBlock::parse(bytes) {
                    let _ = b.descriptors().count();
                    let _ = b.root_offset();
                }
            }
            "integrity" => {
                if let Ok(t) = IntegrityTable::parse(bytes) {
                    let _ = t.hashes().count();
                    let _ = t.chunk_range(0, 10_000);
                }
            }
            "chunks" => {
                if let Ok(t) = ChunkTable::new(bytes, 0x3000, 5 * 32768) {
                    for i in 0..6 {
                        let _ = t.chunk_range(i);
                        let _ = t.uncompressed_len(i);
                    }
                }
            }
            _ => {
                if let Ok(x) = Xml::new(bytes, 1 << 16) {
                    for image in x.images().flatten() {
                        let _ = image.name().map(|n| n.chars().count());
                        let _ = image.dir_count();
                    }
                }
            }
        };
        for len in 0..=seed.len() {
            run(&seed[..len]);
        }
        for at in 0..seed.len() {
            for value in [0x00u8, 0x01, 0x7F, 0xFF] {
                let mut copy = seed.to_vec();
                copy[at] = value;
                run(&copy);
            }
        }
    }
}
