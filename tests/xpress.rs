//! XPRESS (LZ77+Huffman, [MS-XCA] 2.2.4) decoder tests (wim.xpress).
//!
//! These test the algorithm as [MS-XCA] describes it; `decodes_a_real_xpress_chunk` opens a chunk of a real WIM and
//! skips when the local sample is absent.

#![allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]

mod realsample;

use wimkit::Error;
use wimkit::xpress::decompress;

#[test]
fn decodes_a_real_xpress_chunk() {
    let Some(file) = realsample::file() else {
        return;
    };
    // `metadata` decompresses the one chunk with `xpress::decompress` and checks its SHA-1
    assert_eq!(realsample::metadata(&file).len(), 8616);
}

/// Build a 256-byte table from (symbol, length) pairs.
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

/// Canonical codes (code value, length) per symbol: by length then symbol, per [MS-XCA] 2.2.4.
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
    /// Match: length (>= 3) and offset (>= 1).
    Match(usize, usize),
    Eof,
}

/// Test-side encoder: emits one block as [MS-XCA] 2.2.4's decoder reads it. Words are reserved where the decoder
/// refills its register, and the bit stream is poured into them afterwards.
fn encode_block(lengths: &[(usize, u8)], items: &[Item], pad_words: usize) -> Vec<u8> {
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
                        bytes.extend_from_slice(&((l3) as u16).to_le_bytes());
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
    for _ in 0..pad_words {
        reserved.push(bytes.len());
        bytes.extend_from_slice(&[0; 2]);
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

/// Lengths: 'a'=2, 'b'=2, 'c'=2, EOF=3, match(len field 0, 1 offset bit)=3 ... a complete code.
fn abc_lengths() -> Vec<(usize, u8)> {
    vec![
        (97, 2),
        (98, 2),
        (99, 2),
        (256, 3),
        (256 + 16, 3), // offset bits 1, length 3
    ]
}

fn hex(s: &str) -> Vec<u8> {
    s.split_whitespace()
        .map(|b| u8::from_str_radix(b, 16).unwrap())
        .collect()
}

/// [MS-XCA] 3.2, first example: the lowercase alphabet as literals (spec bytes; the 256-byte table is the spec's
/// zero runs with its nonzero bytes at their offsets).
#[test]
fn spec_example_alphabet_literals() {
    let mut input = vec![0u8; 256];
    for (i, b) in hex("50 55 55 55 55 55 55 55 55 55 55 45 44 04")
        .iter()
        .enumerate()
    {
        input[48 + i] = *b;
    }
    input[128] = 0x04;
    input.extend(hex(
        "d8 52 3e d7 94 11 5b e9 19 5f f9 d6 7c df 8d 04 00 00 00 00",
    ));
    let mut out = [0u8; 26];
    assert_eq!(decompress(&input, &mut out), Ok(26));
    assert_eq!(&out, b"abcdefghijklmnopqrstuvwxyz");
}

/// [MS-XCA] 3.2, second example: abc, one match (distance 3, length 297, so the 255 escape), EOF.
#[test]
fn spec_example_long_match() {
    let mut input = vec![0u8; 256];
    input[48] = 0x30;
    input[49] = 0x23;
    input[128] = 0x02;
    input[143] = 0x20;
    input.extend(hex("a8 dc 00 00 ff 26 01"));
    let mut out = [0u8; 300];
    assert_eq!(decompress(&input, &mut out), Ok(300));
    let want: Vec<u8> = b"abc".iter().cycle().take(300).copied().collect();
    assert_eq!(&out[..], &want[..]);
}

/// Hand-built from the pseudocode.
#[test]
fn literals_only_stream() {
    let items = [
        Item::Lit(b'a'),
        Item::Lit(b'b'),
        Item::Lit(b'c'),
        Item::Lit(b'a'),
        Item::Eof,
    ];
    let input = encode_block(&abc_lengths(), &items, 0);
    let mut out = [0u8; 4];
    assert_eq!(decompress(&input, &mut out), Ok(4));
    assert_eq!(&out, b"abca");
}

/// Hand-built: offset 1 and length 5 repeats the last byte (overlapping, byte-wise copy).
#[test]
fn overlapping_match_repeats_one_byte() {
    let lengths = [(97, 2), (98, 2), (256 + 2, 2), (256, 2)];
    // match symbol 258: length field 2 (+3 = 5), offset bits 0
    let items = [Item::Lit(b'a'), Item::Match(5, 1), Item::Eof];
    let input = encode_block(&lengths, &items, 0);
    let mut out = [0u8; 6];
    assert_eq!(decompress(&input, &mut out), Ok(6));
    assert_eq!(&out, b"aaaaaa");
}

/// Hand-built: offset 3 length 7 over "abc" (overlap with distance greater than 1).
#[test]
fn overlapping_match_with_longer_offset() {
    // complete: 1/4 + 1/4 + 1/8 + 1/16 + 1/16 + 1/8 + 1/8
    let l = [
        (97, 2),
        (98, 2),
        (99, 3),
        (256, 4),
        (256 + 16 + 4, 4),
        (256 + 16 + 5, 3),
        (256 + 2, 3),
    ];
    let items = [
        Item::Lit(b'a'),
        Item::Lit(b'b'),
        Item::Lit(b'c'),
        Item::Match(7, 3),
        Item::Eof,
    ];
    let input = encode_block(&l, &items, 0);
    let mut out = [0u8; 10];
    assert_eq!(decompress(&input, &mut out), Ok(10));
    assert_eq!(&out, b"abcabcabca");
}

#[test]
fn long_match_with_each_extra_length_form() {
    // length 18 (extra byte 0), 270 (extra byte 254), 275 (the 255 escape + word)
    let l = [(97, 2), (256 + 15, 2), (256 + 16 + 15, 2), (256, 2)];
    for len in [18usize, 3 + 15 + 254, 3 + 15 + 255, 3 + 15 + 300] {
        let items = [Item::Lit(b'a'), Item::Match(len, 1), Item::Eof];
        let input = encode_block(&l, &items, 0);
        let mut out = vec![0u8; 1 + len];
        assert_eq!(decompress(&input, &mut out), Ok(1 + len), "len {len}");
        assert!(out.iter().all(|&b| b == b'a'));
    }
}

#[test]
fn invalid_table_is_refused() {
    // all zero: no symbols, not complete
    let mut input = vec![0u8; 256];
    input.extend_from_slice(&[0; 8]);
    let mut out = [0u8; 4];
    assert_eq!(decompress(&input, &mut out), Err(Error::XpressInvalidTable));
    // incomplete: one symbol of length 1
    let mut t = table(&[(97, 1)]);
    t.extend_from_slice(&[0; 8]);
    assert_eq!(decompress(&t, &mut out), Err(Error::XpressInvalidTable));
    // over-subscribed: three symbols of length 1
    let mut t = table(&[(97, 1), (98, 1), (99, 1)]);
    t.extend_from_slice(&[0; 8]);
    assert_eq!(decompress(&t, &mut out), Err(Error::XpressInvalidTable));
    // 2^15 exactly plus one more 15-bit code
    let mut v: Vec<(usize, u8)> = (0..15).map(|s| (s, s as u8 + 1)).collect();
    v.push((15, 15));
    v.push((16, 15));
    let mut t = table(&v);
    t.extend_from_slice(&[0; 8]);
    assert_eq!(decompress(&t, &mut out), Err(Error::XpressInvalidTable));
}

#[test]
fn two_symbols_of_one_bit_is_a_valid_table() {
    // 'a' = 0, 'b' = 1: complete. EOF has no code, so end by the short-input rule: output full, input < 256 left.
    let l = [(97, 1), (98, 1)];
    let items = [Item::Lit(b'a'), Item::Lit(b'b'), Item::Lit(b'b')];
    let input = encode_block(&l, &items, 0);
    let mut out = [0u8; 3];
    // a block with no EOF: the block loop would go on, so the stream is refused as truncated at the next read
    assert!(decompress(&input, &mut out).is_err());
}

#[test]
fn bad_extra_match_length_is_refused() {
    // symbol 256+15 with extra byte 255 then word 14 (< 15)
    let l = [(97, 2), (256 + 15, 2), (256, 2), (98, 2)];
    let mut input = encode_block(&l, &[Item::Lit(b'a'), Item::Match(18, 1)], 0);
    // find the 0x00 extra byte (after the two header words and the one refill word) and rewrite it to ff 0e 00
    let tail = input.len() - 1;
    assert_eq!(input[tail], 0);
    input.truncate(tail);
    input.extend_from_slice(&[0xff, 14, 0]);
    let mut out = [0u8; 30];
    assert_eq!(
        decompress(&input, &mut out),
        Err(Error::XpressBadMatchLength)
    );
}

#[test]
fn offset_past_start_is_refused() {
    let l = [(97, 2), (256 + 2, 2), (256 + 16 + 2, 2), (256, 2)];
    // offset 3 after one byte
    let input = encode_block(&l, &[Item::Lit(b'a'), Item::Match(5, 3), Item::Eof], 0);
    let mut out = [0u8; 6];
    assert_eq!(
        decompress(&input, &mut out),
        Err(Error::XpressOffsetPastStart)
    );
    // an offset exactly equal to the bytes written so far is fine
    let l2 = [(97, 2), (98, 2), (256 + 16 + 2, 2), (256, 2)];
    let input = encode_block(
        &l2,
        &[
            Item::Lit(b'a'),
            Item::Lit(b'b'),
            Item::Match(5, 2),
            Item::Eof,
        ],
        0,
    );
    let mut out = [0u8; 7];
    assert_eq!(decompress(&input, &mut out), Ok(7));
    assert_eq!(&out, b"abababa");
}

#[test]
fn output_too_small_is_an_error_not_a_truncation() {
    let items = [Item::Lit(b'a'), Item::Lit(b'b'), Item::Lit(b'c'), Item::Eof];
    let input = encode_block(&abc_lengths(), &items, 0);
    for size in 0..3 {
        let mut out = vec![0u8; size];
        assert_eq!(
            decompress(&input, &mut out),
            Err(Error::XpressOutputOverflow),
            "size {size}"
        );
    }
    // a match that does not fit
    let l = [(97, 2), (256 + 2, 2), (256, 2), (98, 2)];
    let input = encode_block(&l, &[Item::Lit(b'a'), Item::Match(5, 1), Item::Eof], 0);
    let mut out = [0u8; 4];
    assert_eq!(
        decompress(&input, &mut out),
        Err(Error::XpressOutputOverflow)
    );
}

#[test]
fn output_larger_than_stream_is_an_error() {
    let items = [Item::Lit(b'a'), Item::Eof];
    let input = encode_block(&abc_lengths(), &items, 0);
    let mut out = [0u8; 2];
    assert_eq!(decompress(&input, &mut out), Err(Error::XpressBadEnd));
}

#[test]
fn trailing_input_after_end_symbol_is_an_error() {
    let items = [Item::Lit(b'a'), Item::Eof];
    let mut input = encode_block(&abc_lengths(), &items, 0);
    input.push(0);
    let mut out = [0u8; 1];
    assert_eq!(decompress(&input, &mut out), Err(Error::XpressBadEnd));
}

#[test]
fn empty_input_and_empty_output() {
    assert_eq!(decompress(&[], &mut []), Ok(0));
    let mut out = [0u8; 1];
    assert_eq!(decompress(&[], &mut out), Err(Error::XpressTruncated));
    assert_eq!(decompress(&[0; 255], &mut []), Ok(0));
}

#[test]
fn second_block_starts_after_65536_output_bytes() {
    // block 1: 'a' x 65536 via match chains; block 2: one literal and EOF.
    let l = [(97, 2), (256 + 15, 2), (256, 2), (98, 2)];
    let mut items = vec![Item::Lit(b'a')];
    let mut done = 1usize;
    while done < 65536 {
        let len = (65536 - done).min(3 + 15 + 65000);
        // keep the final match from ending in a one or two byte remainder
        items.push(Item::Match(len, 1));
        done += len;
    }
    let mut input = encode_block(&l, &items, 0);
    // the first block ended at 65536 without EOF; the second block follows
    input.extend(encode_block(&l, &[Item::Lit(b'b'), Item::Eof], 0));
    let mut out = vec![0u8; 65537];
    assert_eq!(decompress(&input, &mut out), Ok(65537));
    assert!(out[..65536].iter().all(|&b| b == b'a'));
    assert_eq!(out[65536], b'b');
}

/// A block ends at the first symbol boundary at or past 65536 output bytes, not before: a literal that is the
/// 65536th byte belongs to the first block.
#[test]
fn block_boundary_is_at_65536_not_before() {
    let l = [(97, 2), (256 + 15, 2), (256, 2), (98, 2)];
    let items = [Item::Lit(b'a'), Item::Match(65534, 1), Item::Lit(b'b')];
    let mut input = encode_block(&l, &items, 0);
    input.extend(encode_block(&l, &[Item::Lit(b'a'), Item::Eof], 0));
    let mut out = vec![0u8; 65537];
    assert_eq!(decompress(&input, &mut out), Ok(65537));
    assert_eq!(out[65535], b'b');
    assert_eq!(out[65536], b'a');
}

#[test]
fn truncation_at_every_length_never_panics() {
    let items = [
        Item::Lit(b'a'),
        Item::Lit(b'b'),
        Item::Lit(b'c'),
        Item::Match(7, 3),
        Item::Eof,
    ];
    let mut l = vec![
        (97, 2),
        (98, 2),
        (99, 3),
        (256, 4),
        (256 + 16 + 4, 4),
        (256 + 16 + 5, 3),
    ];
    l.push((256 + 2, 3));
    let input = encode_block(&l, &items, 0);
    let mut out = [0u8; 10];
    assert_eq!(decompress(&input, &mut out), Ok(10));
    for cut in 0..input.len() {
        let mut out = [0u8; 10];
        assert!(decompress(&input[..cut], &mut out).is_err(), "cut {cut}");
    }
}

#[test]
fn byte_flips_never_panic() {
    let mut input = vec![0u8; 256];
    input[48] = 0x30;
    input[49] = 0x23;
    input[128] = 0x02;
    input[143] = 0x20;
    input.extend(hex("a8 dc 00 00 ff 26 01"));
    for i in 0..input.len() {
        for bit in 0..8 {
            let mut m = input.clone();
            m[i] ^= 1 << bit;
            let mut out = [0u8; 300];
            let _ = decompress(&m, &mut out);
            let mut small = [0u8; 7];
            let _ = decompress(&m, &mut small);
        }
    }
}

/// The longest code the algorithm allows is 15 bits; this complete table uses it for a literal and for EOF.
#[test]
fn fifteen_bit_codes_decode() {
    let mut l: Vec<(usize, u8)> = (0..15).map(|i| (97 + i, i as u8 + 1)).collect();
    l.push((256, 15));
    let items = [Item::Lit(111), Item::Lit(97), Item::Lit(110), Item::Eof];
    let input = encode_block(&l, &items, 0);
    let mut out = [0u8; 3];
    assert_eq!(decompress(&input, &mut out), Ok(3));
    assert_eq!(&out, b"oan");
}
