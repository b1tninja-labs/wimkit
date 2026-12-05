//! The chunk table of a compressed resource (wim.res.chunktable).
//!
//! The 4 GiB boundary and the figure-derived entry meaning are unverified (ROADMAP.md): no real image exists.

use wimkit::Error;
use wimkit::chunks::{ChunkTable, chunk_count, entry_width, table_entries};

fn table4(entries: &[u32]) -> Vec<u8> {
    entries.iter().flat_map(|e| e.to_le_bytes()).collect()
}

#[test]
fn entry_count_for_sizes_around_32k() {
    let cases = [
        (0u64, 0u64, 0u64),
        (1, 1, 0),
        (32767, 1, 0),
        (32768, 1, 0),
        (32769, 2, 1),
        (65536, 2, 1),
        (65537, 3, 2),
    ];
    for (size, chunks, entries) in cases {
        assert_eq!(chunk_count(size), chunks, "chunks for {size}");
        assert_eq!(table_entries(size), entries, "entries for {size}");
    }
    assert_eq!(chunk_count(u64::MAX), 1 << 49, "no overflow near u64::MAX");
}

#[test]
fn offsets_are_relative_to_the_end_of_the_table() {
    // The figure: chunks 2 to 5 at 0x748 0xe14 0x1830 0x2322; chunk 1 at resource offset 0x10. Five chunks.
    let bytes = table4(&[0x748, 0xe14, 0x1830, 0x2322]);
    let original = 4 * 32768 + 100;
    let stored = 0x10 + 0x2322 + 0x500;
    let t = ChunkTable::new(&bytes, stored, original).unwrap();
    assert_eq!(t.table_len(), 0x10);
    assert_eq!(t.chunk_count(), 5);
    assert_eq!(t.chunk_range(0), Some((0x10, 0x758)));
    assert_eq!(t.chunk_range(1), Some((0x758, 0x10 + 0xe14)));
    assert_eq!(t.chunk_range(3), Some((0x10 + 0x1830, 0x10 + 0x2322)));
    assert_eq!(t.chunk_range(4), Some((0x10 + 0x2322, stored)));
    assert_eq!(t.chunk_range(5), None);
    assert_eq!(t.uncompressed_len(0), Some(32768));
    assert_eq!(t.uncompressed_len(3), Some(32768));
    assert_eq!(t.uncompressed_len(4), Some(100));
    assert_eq!(t.uncompressed_len(5), None);
}

#[test]
fn single_chunk_has_no_table_and_runs_to_the_end() {
    let t = ChunkTable::new(&[], 77, 1000).unwrap();
    assert_eq!(t.table_len(), 0);
    assert_eq!(t.chunk_range(0), Some((0, 77)));
    assert_eq!(t.uncompressed_len(0), Some(1000));
    let empty = ChunkTable::new(&[], 0, 0).unwrap();
    assert_eq!(empty.chunk_count(), 0);
    assert_eq!(empty.chunk_range(0), None);
}

#[test]
fn full_last_chunk_is_32768() {
    let bytes = table4(&[10]);
    let t = ChunkTable::new(&bytes, 4 + 20, 65536).unwrap();
    assert_eq!(t.uncompressed_len(1), Some(32768));
    let t = ChunkTable::new(&bytes, 4 + 20, 32769).unwrap();
    assert_eq!(t.uncompressed_len(1), Some(1));
}

#[test]
fn decreasing_offsets_are_refused() {
    let bytes = table4(&[0x100, 0x80, 0x200]);
    assert_eq!(
        ChunkTable::new(&bytes, 0x1000, 4 * 32768).unwrap_err(),
        Error::ChunkOffsetsDecrease
    );
    // Equal offsets are not decreasing.
    let bytes = table4(&[0x100, 0x100, 0x200]);
    assert!(ChunkTable::new(&bytes, 0x1000, 4 * 32768).is_ok());
}

#[test]
fn offset_past_the_resource_is_refused() {
    let bytes = table4(&[0x100, 0x200]);
    // data_len = 0x20c - 8 = 0x204; the last offset 0x200 is inside.
    assert!(ChunkTable::new(&bytes, 0x208, 3 * 32768).is_ok());
    // Exactly at the end of the data is allowed (0x208 - 8 = 0x200).
    assert!(ChunkTable::new(&bytes, 0x208, 3 * 32768).is_ok());
    assert_eq!(
        ChunkTable::new(&bytes, 0x207, 3 * 32768).unwrap_err(),
        Error::ChunkOffsetPastResource
    );
    // A table longer than the resource.
    assert_eq!(
        ChunkTable::new(&bytes, 7, 3 * 32768).unwrap_err(),
        Error::ResourceOutOfBounds
    );
}

#[test]
fn four_gib_boundary_width() {
    assert_eq!(entry_width(0), 4);
    assert_eq!(entry_width(u64::from(u32::MAX)), 4);
    // Unverified boundary: wimlib's rule; the paper is silent at exactly 2^32.
    assert_eq!(entry_width(1 << 32), 8);
    assert_eq!(entry_width((1 << 32) + 1), 8);
    let original = (1u64 << 32) + 1; // 131073 chunks, 131072 entries
    assert_eq!(table_entries(original), 131_072);
    // Width 4 would fit in this many bytes; width 8 does not.
    let short = vec![0u8; 4 * 131_072];
    assert_eq!(
        ChunkTable::new(&short, 1 << 40, original).unwrap_err(),
        Error::ChunkTableTruncated
    );
    let mut wide = Vec::new();
    for _ in 0..131_072 {
        wide.extend_from_slice(&0x1_0000_0000u64.to_le_bytes());
    }
    let base = 8 * 131_072u64;
    let t = ChunkTable::new(&wide, base + 0x1_0000_0010, original).unwrap();
    assert_eq!(t.table_len(), base);
    assert_eq!(t.chunk_range(1).unwrap().0, base + 0x1_0000_0000);
    // At the largest 4-byte size the entries are 4 bytes.
    let at_max = u64::from(u32::MAX);
    assert_eq!(table_entries(at_max), 131_071);
    let narrow = vec![0u8; 4 * 131_071];
    let t = ChunkTable::new(&narrow, 4 * 131_071 + 5, at_max).unwrap();
    assert_eq!(t.table_len(), 4 * 131_071);
}

#[test]
fn hostile_original_sizes_use_arithmetic_only() {
    for original in [1u64 << 56, 1 << 63, u64::MAX] {
        let r = ChunkTable::new(&[0u8; 64], u64::MAX >> 8, original);
        assert_eq!(r.unwrap_err(), Error::ChunkTableTruncated, "{original}");
    }
}

#[test]
fn table_claiming_more_entries_than_bytes_is_refused() {
    let bytes = [0u8; 8]; // two entries; five chunks need four
    assert_eq!(
        ChunkTable::new(&bytes, 1000, 4 * 32768 + 1).unwrap_err(),
        Error::ChunkTableTruncated
    );
    // One entry short.
    assert_eq!(
        ChunkTable::new(&[0u8; 12], 1000, 4 * 32768 + 1).unwrap_err(),
        Error::ChunkTableTruncated
    );
    // Exactly fitting is fine; extra bytes after the table are ignored.
    assert!(ChunkTable::new(&[0u8; 16], 1000, 4 * 32768 + 1).is_ok());
    assert!(ChunkTable::new(&[0u8; 100], 1000, 4 * 32768 + 1).is_ok());
}
