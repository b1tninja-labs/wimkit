//! The integrity table (wim.integrity).
//!
//! The table layout is from the paper; the covered span and the chunk-size unit are not (`docs/sources.md`). The tests
//! use a stand-in hash function, not SHA-1, and tables built by hand. The coverage stub stays ignored: only a real
//! image can answer it.

mod common;

use common::put32;
use wimkit::Error;
use wimkit::integrity::{IntegrityMismatch, IntegrityTable};

/// A stand-in for SHA-1: 20 bytes derived from the chunk's length and its byte sum.
fn fake_hash(chunk: &[u8]) -> [u8; 20] {
    let mut h = [0u8; 20];
    h[..8].copy_from_slice(&(chunk.len() as u64).to_le_bytes());
    let sum: u64 = chunk.iter().map(|b| u64::from(*b)).sum();
    h[8..16].copy_from_slice(&sum.to_le_bytes());
    h[19] = 0xAB;
    h
}

/// A table over `data` with `chunk` bytes per element, hashed with `fake_hash`.
fn table_over(data: &[u8], chunk: u32) -> Vec<u8> {
    let hashes: Vec<[u8; 20]> = data.chunks(chunk as usize).map(fake_hash).collect();
    let mut t = vec![0u8; 12];
    let n = u32::try_from(hashes.len()).unwrap();
    put32(&mut t, 0, 12 + 20 * n);
    put32(&mut t, 4, n);
    put32(&mut t, 8, chunk);
    for h in &hashes {
        t.extend_from_slice(h);
    }
    t
}

fn header_only(cb: u32, n: u32, chunk: u32, total_len: usize) -> Vec<u8> {
    let mut t = vec![0u8; total_len.max(12)];
    put32(&mut t, 0, cb);
    put32(&mut t, 4, n);
    put32(&mut t, 8, chunk);
    t
}

#[test]
fn table_count_past_resource_is_refused() {
    // Two hashes claimed, one present: cbSize says 52 but only 32 bytes exist.
    let t = header_only(52, 2, 4, 32);
    assert_eq!(
        IntegrityTable::parse(&t).unwrap_err(),
        Error::IntegritySizePastInput
    );
    // cbSize matches the bytes but is too small for the claimed count.
    let t = header_only(32, 2, 4, 32);
    assert_eq!(
        IntegrityTable::parse(&t).unwrap_err(),
        Error::IntegritySizeTooSmall
    );
    // A count of u32::MAX does not overflow and is refused.
    let t = header_only(u32::MAX, u32::MAX, 4, 64);
    assert_eq!(
        IntegrityTable::parse(&t).unwrap_err(),
        Error::IntegritySizeTooSmall
    );
    let t = header_only(0, u32::MAX, 4, 64);
    assert_eq!(
        IntegrityTable::parse(&t).unwrap_err(),
        Error::IntegritySizeTooSmall
    );
}

#[test]
fn sizes_at_the_boundary_are_accepted_or_refused() {
    // Exactly 12 + 20n fits, and so does a larger cbSize that the bytes cover.
    let t = header_only(32, 1, 4, 32);
    assert_eq!(IntegrityTable::parse(&t).unwrap().num_elements(), 1);
    let t = header_only(40, 1, 4, 40);
    assert!(IntegrityTable::parse(&t).is_ok());
    // One byte short of 12 + 20n.
    let t = header_only(31, 1, 4, 40);
    assert_eq!(
        IntegrityTable::parse(&t).unwrap_err(),
        Error::IntegritySizeTooSmall
    );
    // One byte past the input.
    let t = header_only(33, 1, 4, 32);
    assert_eq!(
        IntegrityTable::parse(&t).unwrap_err(),
        Error::IntegritySizePastInput
    );
    // Empty table: 12 bytes, no hashes.
    let t = header_only(12, 0, 4, 12);
    let table = IntegrityTable::parse(&t).unwrap();
    assert_eq!(table.num_elements(), 0);
    assert_eq!(table.hashes().count(), 0);
}

#[test]
fn short_input_and_zero_chunk_size_are_refused() {
    assert_eq!(
        IntegrityTable::parse(&[0u8; 11]).unwrap_err(),
        Error::TooShort
    );
    let t = header_only(12, 0, 0, 12);
    assert_eq!(
        IntegrityTable::parse(&t).unwrap_err(),
        Error::IntegrityChunkSizeZero
    );
}

#[test]
fn hashes_are_read_in_order_and_past_the_end_is_none() {
    let data: Vec<u8> = (0..10u8).collect();
    let t = table_over(&data, 4);
    let table = IntegrityTable::parse(&t).unwrap();
    assert_eq!(table.num_elements(), 3);
    assert_eq!(table.chunk_size(), 4);
    assert_eq!(table.hash(0), Some(fake_hash(&data[0..4])));
    assert_eq!(table.hash(2), Some(fake_hash(&data[8..10])));
    assert_eq!(table.hash(3), None);
    assert_eq!(table.hash(u32::MAX), None);
    let all: Vec<[u8; 20]> = table.hashes().collect();
    assert_eq!(all.len(), 3);
    assert_eq!(all[1], fake_hash(&data[4..8]));
}

#[test]
fn huge_count_with_a_lying_size_allocates_nothing_and_iterates_lazily() {
    // 12 + 20 * 1_000_000 = 20_000_012 would be needed; the input is tiny, so parse refuses before any loop.
    let t = header_only(20_000_012, 1_000_000, 4, 40);
    assert_eq!(
        IntegrityTable::parse(&t).unwrap_err(),
        Error::IntegritySizePastInput
    );
}

#[test]
fn chunk_ranges_cover_the_span_with_a_short_last_chunk() {
    let data = vec![1u8; 10];
    let t = table_over(&data, 4);
    let table = IntegrityTable::parse(&t).unwrap();
    assert_eq!(table.chunk_range(0, 10), Some(0..4));
    assert_eq!(table.chunk_range(1, 10), Some(4..8));
    assert_eq!(table.chunk_range(2, 10), Some(8..10));
    assert_eq!(table.chunk_range(3, 10), None);
    // A span that is an exact multiple has a full last chunk and no extra one.
    assert_eq!(table.chunk_range(2, 12), Some(8..12));
    assert_eq!(table.chunks_in(12), 3);
    assert_eq!(table.chunks_in(13), 4);
    assert_eq!(table.chunks_in(0), 0);
    assert_eq!(table.chunk_range(0, 0), None);
    // The end of a range near u64::MAX does not overflow.
    assert_eq!(table.chunk_range(0, u64::MAX), Some(0..4));
    assert_eq!(table.chunks_in(u64::MAX), u64::MAX / 4 + 1);
}

#[test]
fn matching_span_verifies() {
    let data: Vec<u8> = (0..23u8).collect();
    let t = table_over(&data, 5);
    let table = IntegrityTable::parse(&t).unwrap();
    assert_eq!(table.verify(&data, fake_hash), Ok(()));
}

#[test]
fn a_changed_byte_names_its_chunk() {
    let data: Vec<u8> = (0..23u8).collect();
    let t = table_over(&data, 5);
    let table = IntegrityTable::parse(&t).unwrap();
    for (at, chunk) in [(0usize, 0u32), (4, 0), (5, 1), (14, 2), (22, 4)] {
        let mut bad = data.clone();
        bad[at] ^= 0xFF;
        assert_eq!(
            table.verify(&bad, fake_hash),
            Err(IntegrityMismatch::Chunk(chunk)),
            "byte {at}"
        );
    }
}

#[test]
fn a_span_of_the_wrong_length_is_a_count_mismatch() {
    let data: Vec<u8> = (0..23u8).collect();
    let t = table_over(&data, 5);
    let table = IntegrityTable::parse(&t).unwrap();
    assert_eq!(
        table.verify(&data[..20], fake_hash),
        Err(IntegrityMismatch::ChunkCount {
            table: 5,
            covered: 4
        })
    );
    let mut longer = data.clone();
    longer.extend_from_slice(&[0u8; 5]);
    assert_eq!(
        table.verify(&longer, fake_hash),
        Err(IntegrityMismatch::ChunkCount {
            table: 5,
            covered: 6
        })
    );
}

#[test]
fn verify_calls_the_hash_once_per_chunk_with_that_chunk() {
    let data: Vec<u8> = (0..12u8).collect();
    let t = table_over(&data, 5);
    let table = IntegrityTable::parse(&t).unwrap();
    let mut lens = Vec::new();
    table
        .verify(&data, |c| {
            lens.push(c.len());
            fake_hash(c)
        })
        .unwrap();
    assert_eq!(lens, [5, 5, 2]);
}

#[test]
fn empty_table_verifies_an_empty_span_only() {
    let t = header_only(12, 0, 4, 12);
    let table = IntegrityTable::parse(&t).unwrap();
    assert_eq!(table.verify(&[], fake_hash), Ok(()));
    assert_eq!(
        table.verify(&[1], fake_hash),
        Err(IntegrityMismatch::ChunkCount {
            table: 0,
            covered: 1
        })
    );
}

#[test]
fn mismatch_displays_without_file_text() {
    let s = IntegrityMismatch::Chunk(3).to_string();
    assert!(s.contains('3'));
    let s = IntegrityMismatch::ChunkCount {
        table: 2,
        covered: 5,
    }
    .to_string();
    assert!(s.contains('2') && s.contains('5'));
}

#[test]
#[ignore = "wim.integrity: needs a real image (wim.spec.realimage): the covered span, the chunk-size unit and the last chunk's length are not stated by the paper"]
fn coverage_agrees_with_a_real_image() {}
