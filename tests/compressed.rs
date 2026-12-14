//! `wimkit::compressed`: one resource, compressed or not, into a caller's buffer.
//!
//! The synthetic chunk tables follow `docs/sources.md`; no real multi-chunk resource has been seen. The real-image
//! test reads `WIMKIT_SAMPLE` (or the local sample path) and returns early when the file is absent.

#![allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]

use wimkit::compressed::{Chunk, ChunkedResource, MAX_CHUNK_LEN, chunk_table_len, read_resource};
use wimkit::sha1::sha1;
use wimkit::{Compression, Error, Header, LookupTable, ResourceHeader};

const C: u8 = ResourceHeader::COMPRESSED;
const N: usize = 32768;
const XP: Compression = Compression::Xpress;

/// A resource header with these fields.
fn res(flags: u8, offset: u64, size: u64, original: u64) -> ResourceHeader {
    let mut raw = [0u8; 24];
    raw[..8].copy_from_slice(&(size | u64::from(flags) << 56).to_le_bytes());
    raw[8..16].copy_from_slice(&offset.to_le_bytes());
    raw[16..].copy_from_slice(&original.to_le_bytes());
    ResourceHeader::parse(&raw)
}

/// Read with XPRESS and 32768-byte chunks into a buffer of exactly the original size.
fn read(source: &[u8], r: &ResourceHeader) -> Result<Vec<u8>, Error> {
    let mut out = vec![0u8; r.original_size() as usize];
    let n = read_resource(source, r, XP, 32768, &mut out)?;
    assert_eq!(n, out.len());
    Ok(out)
}

// The XPRESS test encoder, copied from tests/xpress.rs.

fn table(lengths: &[(usize, u8)]) -> Vec<u8> {
    let mut t = vec![0u8; 256];
    for &(s, l) in lengths {
        if s % 2 == 0 {
            t[s / 2] |= l;
        } else {
            t[s / 2] |= l << 4;
        }
    }
    t
}

fn codes(lengths: &[(usize, u8)]) -> Vec<(usize, u32, u8)> {
    let mut v: Vec<(u8, usize)> = lengths.iter().map(|&(s, l)| (l, s)).collect();
    v.sort_unstable();
    let mut out = Vec::new();
    let mut code = 0u32;
    let mut prev = v[0].0;
    for (l, s) in v {
        code <<= l - prev;
        prev = l;
        out.push((s, code, l));
        code += 1;
    }
    out
}

enum Item {
    Lit(u8),
    Match(usize, usize),
    Eof,
}

fn encode_block(lengths: &[(usize, u8)], items: &[Item]) -> Vec<u8> {
    let cs = codes(lengths);
    let find = |s: usize| *cs.iter().find(|c| c.0 == s).unwrap();
    let mut bytes = table(lengths);
    let mut reserved = vec![bytes.len(), bytes.len() + 2];
    bytes.extend_from_slice(&[0; 4]);
    let mut bits: Vec<bool> = Vec::new();
    let mut extra: i32 = 16;
    let mut put = |bytes: &mut Vec<u8>, reserved: &mut Vec<usize>, v: u32, n: u32| {
        for i in (0..n).rev() {
            bits.push((v >> i) & 1 == 1);
        }
        extra -= n as i32;
        if extra < 0 {
            reserved.push(bytes.len());
            bytes.extend_from_slice(&[0; 2]);
            extra += 16;
        }
    };
    for it in items {
        match *it {
            Item::Lit(b) => {
                let (_, c, l) = find(b as usize);
                put(&mut bytes, &mut reserved, c, l.into());
            }
            Item::Eof => {
                let (_, c, l) = find(256);
                put(&mut bytes, &mut reserved, c, l.into());
            }
            Item::Match(len, off) => {
                let ob = (usize::BITS - 1 - off.leading_zeros()) as usize;
                let l3 = len - 3;
                let sym = 256 + ob * 16 + l3.min(15);
                let (_, c, l) = find(sym);
                put(&mut bytes, &mut reserved, c, l.into());
                if l3 >= 15 {
                    let e = l3 - 15;
                    if e < 255 {
                        bytes.push(e as u8);
                    } else {
                        bytes.push(255);
                        bytes.extend_from_slice(&(l3 as u16).to_le_bytes());
                    }
                }
                put(
                    &mut bytes,
                    &mut reserved,
                    (off - (1 << ob)) as u32,
                    ob as u32,
                );
            }
        }
    }
    bits.resize(reserved.len() * 16, false);
    for (w, &pos) in reserved.iter().enumerate() {
        let mut v = 0u16;
        for i in 0..16 {
            v = (v << 1) | u16::from(bits[w * 16 + i]);
        }
        bytes[pos..pos + 2].copy_from_slice(&v.to_le_bytes());
    }
    bytes
}

/// A chunk of `len` bytes alternating `a` and `b` (which differ), and its XPRESS stream.
fn xpress_chunk(a: u8, b: u8, len: usize) -> (Vec<u8>, Vec<u8>) {
    let lengths = [
        (usize::from(a), 2),
        (usize::from(b), 2),
        (256, 2),
        (256 + 16 + 15, 2),
    ];
    let items = [
        Item::Lit(a),
        Item::Lit(b),
        Item::Match(len - 2, 2),
        Item::Eof,
    ];
    let data = [a, b].iter().cycle().take(len).copied().collect();
    (data, encode_block(&lengths, &items))
}

/// A chunk that did not shrink: stored as it is.
fn raw_chunk(seed: usize, len: usize) -> (Vec<u8>, Vec<u8>) {
    let data: Vec<u8> = (0..len).map(|i| ((i * 7 + seed) % 251) as u8).collect();
    (data.clone(), data)
}

/// Where the built resource starts, so a mistake in using the offset shows.
const AT: usize = 13;

/// A file with a compressed resource of these `(data, stored)` chunks: junk, the table, the chunks, junk.
fn build(chunks: &[(Vec<u8>, Vec<u8>)]) -> (Vec<u8>, ResourceHeader, Vec<u8>) {
    let mut body = Vec::new();
    let mut at = 0u32;
    for (_, stored) in &chunks[..chunks.len() - 1] {
        at += stored.len() as u32;
        body.extend_from_slice(&at.to_le_bytes());
    }
    for (_, stored) in chunks {
        body.extend_from_slice(stored);
    }
    let data: Vec<u8> = chunks.iter().flat_map(|(d, _)| d.clone()).collect();
    let r = res(C, AT as u64, body.len() as u64, data.len() as u64);
    let mut source = vec![0xEE; AT];
    source.extend(body);
    source.extend([0xEE; 40]);
    (source, r, data)
}

/// Three chunks: XPRESS, raw, and a short XPRESS one.
fn mixed() -> (Vec<u8>, ResourceHeader, Vec<u8>) {
    build(&[
        xpress_chunk(b'a', b'b', N),
        raw_chunk(3, N),
        xpress_chunk(b'c', b'd', 1001),
    ])
}

#[test]
fn uncompressed_is_copied_and_nothing_past_it_is_written() {
    let source = b"0123456789";
    let r = res(0, 2, 5, 5);
    let mut out = [b'.'; 8];
    assert_eq!(read_resource(source, &r, XP, 32768, &mut out), Ok(5));
    assert_eq!(&out, b"23456...");
    // the header's compression and chunk size do not matter for it
    for c in [Compression::None, Compression::Lzx, XP] {
        let mut out = [0u8; 5];
        assert_eq!(read_resource(source, &r, c, 0, &mut out), Ok(5));
        assert_eq!(&out, b"23456");
    }
}

#[test]
fn uncompressed_sizes_must_agree() {
    let source = [1u8; 16];
    for (size, original) in [(5, 6), (6, 5), (0, 1), (1, 0)] {
        let mut out = [0u8; 16];
        assert_eq!(
            read_resource(&source, &res(0, 0, size, original), XP, 32768, &mut out),
            Err(Error::ResourceSizeMismatch)
        );
    }
}

#[test]
fn a_small_output_is_refused_before_the_data_is_looked_at() {
    for flags in [0, C] {
        // the offset is far outside the source, which would be reported if the data were looked at first
        let r = res(flags, 1 << 40, 4, 4);
        let mut out = [7u8; 3];
        assert_eq!(
            read_resource(&[], &r, XP, 32768, &mut out),
            Err(Error::OutputTooSmall)
        );
        assert_eq!(out, [7; 3]);
        let huge = res(flags, 0, 4, u64::MAX);
        assert_eq!(
            read_resource(&[0; 64], &huge, XP, 32768, &mut out),
            Err(Error::OutputTooSmall)
        );
    }
}

#[test]
fn a_resource_past_the_source_is_refused() {
    let source = [0u8; 10];
    for flags in [0, C] {
        for r in [res(flags, 7, 4, 4), res(flags, u64::MAX, 4, 4)] {
            assert_eq!(read(&source, &r), Err(Error::ResourceOutOfBounds));
        }
    }
    // ending exactly at the end is inside
    assert_eq!(read(&source, &res(C, 6, 4, 4)), Ok(vec![0; 4]));
}

#[test]
fn raw_stored_chunks_round_trip() {
    for lens in [vec![N, N, 100], vec![N, N], vec![N, 1], vec![N], vec![1]] {
        let chunks: Vec<_> = lens
            .iter()
            .enumerate()
            .map(|(i, &n)| raw_chunk(i * 11 + 1, n))
            .collect();
        let (source, r, data) = build(&chunks);
        assert_eq!(read(&source, &r), Ok(data), "{lens:?}");
    }
}

#[test]
fn xpress_and_raw_chunks_round_trip() {
    let (source, r, data) = mixed();
    assert!(r.size() < r.original_size());
    assert_eq!(read(&source, &r), Ok(data.clone()));
    // a larger buffer keeps its tail
    let mut out = vec![9u8; data.len() + 5];
    assert_eq!(
        read_resource(&source, &r, XP, 32768, &mut out),
        Ok(data.len())
    );
    assert_eq!(&out[..data.len()], &data[..]);
    assert_eq!(&out[data.len()..], &[9; 5]);
}

#[test]
fn a_single_chunk_has_no_table() {
    let chunk = xpress_chunk(b'x', b'y', N);
    let stored = chunk.1.len();
    let (source, r, data) = build(&[chunk]);
    assert_eq!(chunk_table_len(&r), Ok(0));
    assert_eq!(r.size(), stored as u64);
    assert_eq!(read(&source, &r), Ok(data));
}

#[test]
fn chunk_by_chunk_names_each_range() {
    let (source, r, data) = mixed();
    let table_len = chunk_table_len(&r).unwrap();
    assert_eq!(table_len, 8);
    // only the table bytes are needed
    let table = &source[AT..AT + table_len as usize];
    let chunked = ChunkedResource::new(&r, XP, 32768, table).unwrap();
    assert_eq!(chunked.chunk_count(), 3);
    let mut all = Vec::new();
    let mut next = table_len;
    let mut buffer = vec![0u8; MAX_CHUNK_LEN];
    for index in 0..3 {
        let chunk = chunked.chunk(index).unwrap();
        assert_eq!(chunk.offset, next);
        next += chunk.stored_len as u64;
        let start = AT + chunk.offset as usize;
        let stored = &source[start..start + chunk.stored_len];
        assert_eq!(
            chunked.decompress_chunk(index, stored, &mut buffer),
            Ok(chunk.len)
        );
        all.extend_from_slice(&buffer[..chunk.len]);
    }
    assert_eq!(next, r.size());
    assert_eq!(all, data);
    assert_eq!(
        chunked.chunk(1),
        Ok(Chunk {
            offset: table_len + chunked.chunk(0).unwrap().stored_len as u64,
            stored_len: N,
            len: N
        })
    );
    assert_eq!(chunked.chunk(3), Err(Error::ChunkIndexOutOfRange));
    assert_eq!(chunked.chunk(u64::MAX), Err(Error::ChunkIndexOutOfRange));
    assert_eq!(
        chunked.decompress_chunk(3, &[], &mut buffer),
        Err(Error::ChunkIndexOutOfRange)
    );
}

#[test]
fn chunk_by_chunk_checks_both_buffers() {
    let (source, r, _) = mixed();
    let chunked = ChunkedResource::new(&r, XP, 32768, &source[AT..]).unwrap();
    for index in [0, 1] {
        let chunk = chunked.chunk(index).unwrap();
        let start = AT + chunk.offset as usize;
        let mut buffer = vec![0u8; chunk.len];
        for wrong in [chunk.stored_len - 1, chunk.stored_len + 1] {
            assert_eq!(
                chunked.decompress_chunk(index, &source[start..start + wrong], &mut buffer),
                Err(Error::ResourceSizeMismatch)
            );
        }
        let stored = &source[start..start + chunk.stored_len];
        assert_eq!(
            chunked.decompress_chunk(index, stored, &mut buffer[1..]),
            Err(Error::OutputTooSmall)
        );
    }
}

#[test]
fn bad_chunk_tables_are_refused() {
    let (source, r, _) = mixed();
    let mut decrease = source.clone();
    decrease[AT + 4..AT + 8].copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(read(&decrease, &r), Err(Error::ChunkOffsetsDecrease));
    let mut past = source.clone();
    past[AT + 4..AT + 8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(read(&past, &r), Err(Error::ChunkOffsetPastResource));
    // fewer stored bytes than the table itself
    let short = res(C, AT as u64, 7, r.original_size());
    assert_eq!(read(&source, &short), Err(Error::ChunkTableTruncated));
    assert_eq!(chunk_table_len(&short), Err(Error::ResourceOutOfBounds));
    let exact = res(C, AT as u64, 8, r.original_size());
    assert_eq!(chunk_table_len(&exact), Ok(8));
    assert_eq!(
        ChunkedResource::new(&r, XP, 32768, &source[AT..AT + 7]).err(),
        Some(Error::ChunkTableTruncated)
    );
}

#[test]
fn a_chunk_longer_than_its_data_is_refused() {
    let (data, mut stored) = raw_chunk(5, 100);
    stored.push(0);
    let (source, r, _) = build(&[(data, stored)]);
    assert_eq!(read(&source, &r), Err(Error::ChunkStoredTooLong));
    // the same for a chunk that is not the last
    let mut long = raw_chunk(1, N);
    long.1.push(0);
    let (source, r, _) = build(&[long, raw_chunk(2, 4)]);
    assert_eq!(read(&source, &r), Err(Error::ChunkStoredTooLong));
}

#[test]
fn a_truncated_resource_does_not_borrow_bytes_after_it() {
    let (source, r, _) = mixed();
    // the last stream loses one byte; the source still holds it
    let cut = res(C, AT as u64, r.size() - 1, r.original_size());
    assert!(read(&source, &cut).is_err());
    // and a source that ends early is out of bounds
    let end = AT + r.size() as usize;
    assert_eq!(
        read(&source[..end - 1], &r),
        Err(Error::ResourceOutOfBounds)
    );
    assert!(read(&source[..end], &r).is_ok());
}

#[test]
fn what_the_header_names_is_checked() {
    let (source, r, _) = mixed();
    let mut out = vec![0u8; r.original_size() as usize];
    let mut go = |c, size| read_resource(&source, &r, c, size, &mut out);
    assert_eq!(go(Compression::Lzx, 32768), Err(Error::LzxUnsupported));
    assert_eq!(
        go(Compression::None, 32768),
        Err(Error::CompressionNotDeclared)
    );
    for size in [0, 4096, 32767, 32769, 65536, u32::MAX] {
        assert_eq!(go(XP, size), Err(Error::ChunkSizeUnsupported), "{size}");
    }
}

#[test]
fn unknown_resource_flags_are_refused_and_known_ones_accepted() {
    let source = [4u8; 8];
    for bit in [0x10, 0x20, 0x40, 0x80] {
        for flags in [bit, bit | C] {
            let r = res(flags, 0, 4, 4);
            assert_eq!(read(&source, &r), Err(Error::UnknownResourceFlags));
            assert_eq!(
                ChunkedResource::new(&r, XP, 32768, &source).err(),
                Some(Error::UnknownResourceFlags)
            );
        }
    }
    for known in [
        ResourceHeader::FREE,
        ResourceHeader::METADATA,
        ResourceHeader::SPANNED,
    ] {
        for flags in [known, known | C] {
            assert_eq!(read(&source, &res(flags, 0, 4, 4)), Ok(vec![4; 4]));
        }
    }
    assert_eq!(
        ChunkedResource::new(&res(0, 0, 4, 4), XP, 32768, &source).err(),
        Some(Error::ResourceSizeMismatch)
    );
}

#[test]
fn empty_resources() {
    assert_eq!(read(&[], &res(0, 0, 0, 0)), Ok(vec![]));
    assert_eq!(read(&[], &res(C, 0, 0, 0)), Ok(vec![]));
    assert_eq!(
        read(&[0; 8], &res(C, 0, 8, 0)),
        Err(Error::ResourceSizeMismatch)
    );
}

#[test]
fn a_huge_original_size_is_arithmetic_only() {
    for original in [u64::MAX, 1 << 63, u64::from(u32::MAX), 1 << 32] {
        let r = res(C, 0, (1 << 56) - 1, original);
        let _ = chunk_table_len(&r);
        assert_eq!(
            ChunkedResource::new(&r, XP, 32768, &[0; 64]).err(),
            Some(Error::ChunkTableTruncated)
        );
    }
    // 131072 chunks, past u32::MAX bytes, so 8-byte entries
    let r = res(C, 0, 1 << 30, 1 << 32);
    assert_eq!(chunk_table_len(&r), Ok(131_071 * 8));
}

#[test]
fn truncation_and_byte_flips_never_panic() {
    let (source, r, _) = mixed();
    let mut out = vec![0u8; r.original_size() as usize];
    for cut in (0..r.size()).step_by(7).chain(r.size() - 300..r.size()) {
        let short = res(C, AT as u64, cut, r.original_size());
        assert!(
            read_resource(&source, &short, XP, 32768, &mut out).is_err(),
            "cut {cut}"
        );
    }
    // the table and the first stream, then the last stream
    let end = AT + r.size() as usize;
    for i in (AT..AT + 280).chain(end - 280..end) {
        for bit in 0..8 {
            let mut m = source.clone();
            m[i] ^= 1 << bit;
            let _ = read_resource(&m, &r, XP, 32768, &mut out);
        }
    }
}

#[test]
fn real_image_resources_match_their_hashes() {
    let path = std::env::var("WIMKIT_SAMPLE")
        .unwrap_or_else(|_| r"D:\data\wim-samples\drtm-4fcb5cbd7f45.wim".to_owned());
    let Ok(file) = std::fs::read(&path) else {
        eprintln!("skipped: no sample image at {path}");
        return;
    };
    let header = Header::parse(&file).unwrap();
    assert_eq!(header.compression, XP);
    let load = |r: &ResourceHeader| {
        let mut out = vec![0u8; usize::try_from(r.original_size()).unwrap()];
        let n = read_resource(
            &file,
            r,
            header.compression,
            header.compression_size,
            &mut out,
        )
        .unwrap();
        assert_eq!(n, out.len());
        out
    };
    let lookup = load(&header.offset_table);
    let lookup = LookupTable::new(&lookup).unwrap();
    assert!(!lookup.is_empty());
    let mut compressed_metadata = 0;
    for entry in lookup.iter() {
        let data = load(&entry.resource);
        assert_eq!(sha1(&data), entry.hash, "{:?}", entry.resource);
        if entry.resource.is_compressed() && entry.resource.is_metadata() {
            compressed_metadata += 1;
        }
    }
    assert!(compressed_metadata > 0);
    let xml = load(&header.xml_data);
    let xml = wimkit::xml::Xml::new(&xml, 1 << 20).unwrap();
    assert_eq!(xml.images().count(), header.image_count as usize);
}
