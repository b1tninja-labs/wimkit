//! The lookup table (wim.lookup.*).
//!
//! Tests for unbuilt rows are `#[ignore]` stubs whose reason names the row (ROADMAP.md). Fill a stub in when its row
//! is built; never delete it. The 50-byte entry is derived and unverified (`docs/sources.md`).

mod common;
mod realsample;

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
fn entry_width_agrees_with_a_real_image() {
    let Some(file) = realsample::file() else {
        return;
    };
    let header = wimkit::Header::parse(&file).unwrap();
    // 54 entries of 50 bytes fill the table exactly, and every hash field verifies against its resource's data
    assert_eq!(header.offset_table.size(), 54 * 50);
    let table = realsample::lookup(&file);
    assert_eq!(table.len(), 54);
    for entry in table.iter() {
        let mut out = vec![0u8; usize::try_from(entry.resource.original_size()).unwrap()];
        let n = wimkit::compressed::read_resource(
            &file,
            &entry.resource,
            header.compression,
            header.compression_size,
            &mut out,
        )
        .unwrap();
        assert_eq!(n, out.len());
        assert_eq!(wimkit::sha1::sha1(&out), entry.hash);
        assert_eq!(entry.ref_count, 1);
        assert_eq!(entry.part_number, 1);
    }
}

#[test]
#[ignore = "wim.lookup.metadata: not built"]
fn metadata_order_is_image_order() {}

fn entry_with(flags: u8, offset: u64, hash_byte: u8) -> [u8; LOOKUP_ENTRY_LEN] {
    let mut e = entry(offset, 1, 1, hash_byte);
    e[..24].copy_from_slice(&reshdr(10, flags, offset, 10));
    e
}

fn table_of(entries: &[[u8; LOOKUP_ENTRY_LEN]]) -> Vec<u8> {
    entries.concat()
}

#[test]
fn metadata_entries_equal_image_count() {
    // two metadata entries, one free metadata entry, two data entries
    let bytes = table_of(&[
        entry_with(0x02, 100, 1),
        entry_with(0x00, 200, 2),
        entry_with(0x02, 300, 3),
        entry_with(0x03, 400, 4), // metadata but free: not an image
        entry_with(0x04, 500, 5),
    ]);
    let table = LookupTable::new(&bytes).unwrap();
    let offsets: Vec<u64> = table
        .metadata_entries()
        .map(|e| e.resource.offset())
        .collect();
    assert_eq!(offsets, [100, 300]);
    assert_eq!(table.check_image_count(2), Ok(()));
    assert_eq!(
        table.check_image_count(1),
        Err(Error::MetadataCountMismatch)
    );
    assert_eq!(
        table.check_image_count(3),
        Err(Error::MetadataCountMismatch)
    );
    assert_eq!(
        table.check_image_count(u32::MAX),
        Err(Error::MetadataCountMismatch)
    );
    assert_eq!(LookupTable::new(&[]).unwrap().check_image_count(0), Ok(()));
}

#[test]
fn missing_hash_is_an_error() {
    let bytes = table_of(&[entry_with(0x00, 100, 1), entry_with(0x02, 200, 9)]);
    let table = LookupTable::new(&bytes).unwrap();
    assert_eq!(table.find_by_hash(&[7u8; 20]), Err(Error::HashNotFound));
    // a metadata entry's hash is not a data resource
    assert_eq!(table.find_by_hash(&[9u8; 20]), Err(Error::HashNotFound));
    assert_eq!(
        table.find_by_hash(&[1u8; 20]).unwrap().resource.offset(),
        100
    );
    // a free entry is not found either
    let bytes = table_of(&[entry_with(0x01, 100, 1)]);
    assert_eq!(
        LookupTable::new(&bytes).unwrap().find_by_hash(&[1u8; 20]),
        Err(Error::HashNotFound)
    );
}

#[test]
fn duplicate_hash_follows_the_stated_rule() {
    // the rule: the first entry wins
    let bytes = table_of(&[entry_with(0x00, 100, 1), entry_with(0x00, 200, 1)]);
    let table = LookupTable::new(&bytes).unwrap();
    assert_eq!(
        table.find_by_hash(&[1u8; 20]).unwrap().resource.offset(),
        100
    );
}

#[test]
fn hashes_are_compared_in_full() {
    // two data entries whose hashes differ only in the last byte, and one differing only in the first
    let mut a = entry_with(0x00, 100, 5);
    let mut b = entry_with(0x00, 200, 5);
    let mut c = entry_with(0x00, 300, 5);
    a[49] = 1;
    b[49] = 2;
    c[30] = 9;
    let bytes = table_of(&[a, b, c]);
    let table = LookupTable::new(&bytes).unwrap();
    let mut want = [5u8; 20];
    want[19] = 2;
    assert_eq!(table.find_by_hash(&want).unwrap().resource.offset(), 200);
    want[19] = 1;
    assert_eq!(table.find_by_hash(&want).unwrap().resource.offset(), 100);
    let mut first = [5u8; 20];
    first[0] = 9;
    assert_eq!(table.find_by_hash(&first).unwrap().resource.offset(), 300);
    // a hash that matches none of them in the middle bytes
    let mut none = [5u8; 20];
    none[10] = 0;
    assert_eq!(table.find_by_hash(&none), Err(Error::HashNotFound));
}
