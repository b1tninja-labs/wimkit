//! Hostile-input suite (wim.hostile.*).
//!
//! Tests for unbuilt rows are `#[ignore]` stubs whose reason names the row (ROADMAP.md). Fill a stub in when its row
//! is built; never delete it.

mod common;

use common::{header, reshdr};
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

#[test]
#[ignore = "wim.hostile.alloc: not built"]
fn crafted_counts_never_allocate_unbounded() {}

#[test]
#[ignore = "wim.hostile.alloc: not built"]
fn huge_original_size_does_not_size_the_chunk_table() {}
