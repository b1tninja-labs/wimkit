//! The lookup table (wim.lookup.*).
//!
//! Tests for unbuilt rows are `#[ignore]` stubs whose reason names the row (ROADMAP.md). Fill a stub in when its row
//! is built; never delete it. The 50-byte entry is derived and unverified (`docs/sources.md`).

mod common;

use common::{put16, put32, reshdr};
use wimkit::{Error, LOOKUP_ENTRY_LEN, LookupEntry, LookupTable};

fn entry(offset: u64, part: u16, refs: u32, hash_byte: u8) -> [u8; LOOKUP_ENTRY_LEN] {
    let mut e = [0u8; LOOKUP_ENTRY_LEN];
    e[..24].copy_from_slice(&reshdr(10, 0x02, offset, 20));
    put16(&mut e, 24, part);
    put32(&mut e, 26, refs);
    e[30..].fill(hash_byte);
    e
}

#[test]
fn entry_is_50_bytes() {
    assert_eq!(LOOKUP_ENTRY_LEN, 50);
    let parsed = LookupEntry::parse(&entry(4096, 3, 9, 0xAB));
    assert_eq!(parsed.resource.offset(), 4096);
    assert_eq!(parsed.resource.size(), 10);
    assert_eq!(parsed.resource.original_size(), 20);
    assert_eq!(parsed.part_number, 3);
    assert_eq!(parsed.ref_count, 9);
    assert_eq!(parsed.hash, [0xAB; 20]);
}

#[test]
fn table_count_is_length_over_entry_size() {
    let mut bytes = Vec::new();
    for i in 0..3u8 {
        bytes.extend_from_slice(&entry(u64::from(i) * 100, 1, 1, i));
    }
    let table = LookupTable::new(&bytes).unwrap();
    assert_eq!(table.len(), 3);
    assert!(!table.is_empty());
    let hashes: Vec<u8> = table.iter().map(|e| e.hash[0]).collect();
    assert_eq!(hashes, [0, 1, 2]);
    assert!(table.get(3).is_none());
    assert!(table.get(usize::MAX).is_none());
    assert!(LookupTable::new(&[]).unwrap().is_empty());
}

#[test]
fn length_not_a_multiple_of_entry_is_refused() {
    for len in [1usize, 49, 51, 99, 101] {
        let bytes = vec![0u8; len];
        assert_eq!(
            LookupTable::new(&bytes).unwrap_err(),
            Error::LookupLengthNotWholeEntries,
            "len {len}"
        );
    }
    assert!(LookupTable::new(&[0u8; 100]).is_ok());
}

#[test]
#[ignore = "wim.lookup.table: not built"]
fn entry_width_agrees_with_a_real_image() {}

#[test]
#[ignore = "wim.lookup.metadata: not built"]
fn metadata_entries_equal_image_count() {}

#[test]
#[ignore = "wim.lookup.metadata: not built"]
fn metadata_order_is_image_order() {}

#[test]
#[ignore = "wim.lookup.hash: not built"]
fn missing_hash_is_an_error() {}

#[test]
#[ignore = "wim.lookup.hash: not built"]
fn duplicate_hash_follows_the_stated_rule() {}
