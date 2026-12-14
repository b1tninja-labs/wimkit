//! Cabinet LZX decoder tests (wim.lzx).
//!
//! The vectors in `lzx_vectors/` are what Windows `makecab.exe` wrote (see its README). They test cabinet LZX with a
//! 32 KiB window. Whether a WIM LZX chunk is such a stream is unknown, so `decodes_a_real_lzx_chunk` stays an ignored
//! stub until a real LZX WIM exists. The hand-built streams cover what `makecab` never writes: the refusals.

#![allow(clippy::cast_possible_truncation)]

use std::path::PathBuf;

use wimkit::Error;
use wimkit::lzx::decompress_cabinet;

#[test]
#[ignore = "wim.lzx: needs a real LZX WIM; whether a WIM chunk is cabinet LZX is unknown, and nothing calls the decoder for a WIM"]
fn decodes_a_real_lzx_chunk() {}

/// A compressed payload and the original it came from.
fn vector(name: &str) -> (Vec<u8>, Vec<u8>) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/lzx_vectors");
    let read = |ext: &str| std::fs::read(dir.join(format!("{name}.{ext}"))).unwrap();
    (read("lzx"), read("bin"))
}

fn check(name: &str) {
    let (input, original) = vector(name);
    // dirty, so that a byte the decoder skips shows
    let mut output = vec![0x5a; original.len()];
    assert_eq!(
        decompress_cabinet(&input, &mut output),
        Ok(original.len()),
        "{name}"
    );
    let differs = output.iter().zip(&original).position(|(a, b)| a != b);
    assert_eq!(differs, None, "{name}: first differing byte");
}

#[test]
fn makecab_verbatim_blocks() {
    for name in ["text", "zeros"] {
        check(name);
    }
}

#[test]
fn makecab_aligned_offset_blocks() {
    for name in ["aligned", "near", "far"] {
        check(name);
    }
}

#[test]
fn makecab_uncompressed_blocks() {
    // odd and even lengths; `tiny` and `one` also have the E8 header bit clear
    for name in ["tiny", "one", "random", "randeven", "tail"] {
        check(name);
    }
}

#[test]
fn makecab_several_blocks_in_one_chunk() {
    // verbatim then aligned; an odd-length uncompressed block then aligned
    for name in ["mixed", "odd_then_aligned"] {
        check(name);
    }
}

#[test]
fn e8_translation_is_reversed() {
    // `calls`: negative, positive and out-of-range operands and adjacent E8 bytes. `tailN`: one E8 N bytes before the
    // end; makecab translates it 11 bytes before the end and leaves it 10, 7 and 6 before.
    for name in ["calls", "tail6", "tail7", "tail10", "tail11"] {
        check(name);
    }
}

#[test]
fn output_above_one_chunk_is_refused() {
    let (input, _) = vector("zeros");
    let mut output = vec![0; 32769];
    assert_eq!(
        decompress_cabinet(&input, &mut output),
        Err(Error::LzxChunkTooLarge)
    );
}

#[test]
fn a_wrong_output_size_is_refused() {
    for name in ["text", "random", "aligned"] {
        let (input, original) = vector(name);
        let mut short = vec![0; original.len() - 1];
        assert_eq!(
            decompress_cabinet(&input, &mut short),
            Err(Error::LzxBadBlockSize),
            "{name}"
        );
        let mut long = vec![0; original.len() + 1];
        assert!(decompress_cabinet(&input, &mut long).is_err(), "{name}");
    }
}

#[test]
fn truncated_and_extended_streams_are_refused() {
    for name in ["tiny", "random", "tail10", "text", "near", "calls"] {
        let (input, original) = vector(name);
        let mut output = vec![0; original.len()];
        for len in 0..input.len() {
            assert!(
                decompress_cabinet(&input[..len], &mut output).is_err(),
                "{name} cut to {len}"
            );
        }
        assert_eq!(
            decompress_cabinet(&input[..input.len() - 2], &mut output),
            Err(Error::LzxTruncated),
            "{name} without its last word"
        );
        for extra in 1..=2 {
            let mut long = input.clone();
            long.resize(input.len() + extra, 0);
            assert_eq!(
                decompress_cabinet(&long, &mut output),
                Err(Error::LzxTrailingData),
                "{name} with {extra} more"
            );
        }
    }
}

#[test]
fn damaged_streams_never_panic() {
    for name in ["tiny", "random", "tail10", "text", "near", "calls"] {
        let (input, original) = vector(name);
        let mut output = vec![0; original.len()];
        for at in 0..input.len() {
            for mask in [0x01, 0x10, 0x80, 0xff] {
                let mut bad = input.clone();
                bad[at] ^= mask;
                let _ = decompress_cabinet(&bad, &mut output);
            }
        }
    }
    let mut output = vec![0; 32768];
    let mut x = 1u32;
    for round in 0..3000 {
        let input: Vec<u8> = (0..round % 600)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (x >> 16) as u8
            })
            .collect();
        let size = [1, 100, 32768][round % 3];
        let _ = decompress_cabinet(&input, &mut output[..size]);
    }
}

/// Test-side bit writer: 16-bit little-endian words, filled from the most significant bit.
#[derive(Default)]
struct Stream {
    bytes: Vec<u8>,
    word: u16,
    used: u32,
}

/// Main tree elements and length tree elements for a 32 KiB window.
const MAIN: usize = 496;
const LENGTHS: usize = 249;

impl Stream {
    /// A stream with the E8 bit clear.
    fn new() -> Self {
        let mut s = Self::default();
        s.put(0, 1);
        s
    }

    fn put(&mut self, value: u32, bits: u32) {
        for i in (0..bits).rev() {
            self.word |= (((value >> i) & 1) as u16) << (15 - self.used);
            self.used += 1;
            if self.used == 16 {
                self.bytes.extend_from_slice(&self.word.to_le_bytes());
                self.word = 0;
                self.used = 0;
            }
        }
    }

    fn header(&mut self, kind: u32, size: u32) {
        self.put(kind, 3);
        self.put(size, 24);
    }

    /// A symbol of the canonical code with these lengths.
    fn symbol(&mut self, lengths: &[u8], symbol: usize) {
        let mut code = 0u32;
        for len in 1..=16u8 {
            for (s, &l) in lengths.iter().enumerate() {
                if l == len {
                    if s == symbol {
                        self.put(code, u32::from(len));
                        return;
                    }
                    code += 1;
                }
            }
            code <<= 1;
        }
        panic!("symbol {symbol} has no code");
    }

    /// The pretree used by every tree here: 12 codes of 4 bits and 8 of 5, a complete code over all 20.
    fn pretree(&mut self) -> [u8; 20] {
        let lengths: [u8; 20] = core::array::from_fn(|i| if i < 12 { 4 } else { 5 });
        for l in lengths {
            self.put(u32::from(l), 4);
        }
        lengths
    }

    /// A pretree and one delta per element from `previous` to `lengths`, with no run codes.
    fn lengths(&mut self, previous: &[u8], lengths: &[u8]) {
        let pre = self.pretree();
        for (&p, &l) in previous.iter().zip(lengths) {
            self.symbol(&pre, usize::from((p + 17 - l) % 17));
        }
    }

    /// The three trees of a verbatim block, coded against the previous block's.
    fn trees(&mut self, previous: (&[u8], &[u8]), main: &[u8], length: &[u8]) {
        self.lengths(&previous.0[..256], &main[..256]);
        self.lengths(&previous.0[256..], &main[256..]);
        self.lengths(previous.1, length);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.used > 0 {
            self.put(0, 16 - self.used);
        }
        self.bytes
    }

    /// Pad to a word boundary (a whole word if already there) and append an uncompressed block's bytes.
    fn uncompressed(&mut self, repeat: [u32; 3], data: &[u8]) {
        self.put(0, 16 - self.used);
        for r in repeat {
            self.bytes.extend_from_slice(&r.to_le_bytes());
        }
        self.bytes.extend_from_slice(data);
        self.bytes.resize(self.bytes.len() + data.len() % 2, 0);
    }
}

/// A tree of `size` elements with the given (element, length) pairs.
fn tree(size: usize, pairs: &[(usize, u8)]) -> Vec<u8> {
    let mut t = vec![0; size];
    for &(s, l) in pairs {
        t[s] = l;
    }
    t
}

/// The main element of a match: position slot and length header.
fn matched(slot: usize, header: usize) -> usize {
    256 + 8 * slot + header
}

/// A verbatim block of `size` bytes with these trees, followed by `body`.
fn verbatim(
    size: u32,
    main: &[u8],
    length: &[u8],
    body: impl FnOnce(&mut Stream),
) -> (Vec<u8>, usize) {
    let mut s = Stream::new();
    s.header(1, size);
    s.trees((&[0; MAIN], &[0; LENGTHS]), main, length);
    body(&mut s);
    (s.finish(), size as usize)
}

fn decode((input, size): (Vec<u8>, usize)) -> Result<Vec<u8>, Error> {
    let mut output = vec![0; size];
    decompress_cabinet(&input, &mut output).map(|_| output)
}

/// Literal `a`, then a match of length 3 at slot 3 (offset 1).
fn run_tree() -> Vec<u8> {
    tree(MAIN, &[(97, 1), (matched(3, 1), 1)])
}

#[test]
fn hand_built_match_decodes() {
    let main = run_tree();
    let stream = verbatim(4, &main, &[0; LENGTHS], |s| {
        s.symbol(&main, 97);
        s.symbol(&main, matched(3, 1));
    });
    assert_eq!(decode(stream), Ok(b"aaaa".to_vec()));
}

#[test]
fn codes_of_sixteen_bits_decode() {
    // lengths 1 to 15 and two of 16: the last element's code is sixteen ones
    let mut pairs: Vec<(usize, u8)> = (0..15).map(|i| (i, i as u8 + 1)).collect();
    pairs.extend([(15, 16), (16, 16)]);
    let main = tree(MAIN, &pairs);
    let stream = verbatim(3, &main, &[0; LENGTHS], |s| {
        for symbol in [16, 15, 0] {
            s.symbol(&main, symbol);
        }
    });
    assert_eq!(decode(stream), Ok(vec![16, 15, 0]));
}

#[test]
fn unknown_block_types_are_refused() {
    for kind in [0, 4, 5, 6, 7] {
        let mut s = Stream::new();
        s.header(kind, 1);
        assert_eq!(
            decode((s.finish(), 1)),
            Err(Error::LzxBadBlockType),
            "{kind}"
        );
    }
}

#[test]
fn empty_and_oversize_blocks_are_refused() {
    for size in [0, 11, 0x01_0001, 0x00_0100] {
        let mut s = Stream::new();
        s.header(3, size);
        s.uncompressed([1; 3], b"");
        assert_eq!(
            decode((s.finish(), 10)),
            Err(Error::LzxBadBlockSize),
            "{size}"
        );
    }
}

#[test]
fn incomplete_and_oversubscribed_trees_are_refused() {
    for main in [
        tree(MAIN, &[(97, 1)]),
        tree(MAIN, &[(97, 1), (98, 1), (99, 1)]),
    ] {
        let stream = verbatim(1, &main, &[0; LENGTHS], |s| s.put(0, 32));
        assert_eq!(decode(stream), Err(Error::LzxInvalidTable));
    }
    // the same for the aligned tree, whose lengths are sent as they are
    let mut s = Stream::new();
    s.header(2, 1);
    s.put(1, 3);
    s.put(0, 21);
    assert_eq!(decode((s.finish(), 1)), Err(Error::LzxInvalidTable));
}

#[test]
fn a_symbol_from_an_empty_tree_is_refused() {
    let stream = verbatim(1, &[0; MAIN], &[0; LENGTHS], |s| s.put(0, 32));
    assert_eq!(decode(stream), Err(Error::LzxInvalidTable));
    // an empty length tree is accepted until a match needs it
    let main = tree(MAIN, &[(97, 1), (matched(3, 7), 1)]);
    let stream = verbatim(20, &main, &[0; LENGTHS], |s| {
        s.symbol(&main, 97);
        s.symbol(&main, matched(3, 7));
        s.put(0, 32);
    });
    assert_eq!(decode(stream), Err(Error::LzxInvalidTable));
}

#[test]
fn tree_runs_past_the_end_or_of_a_run_code_are_refused() {
    // 18 with 31 more is a run of 51: five fit in 256 elements, the sixth passes the end
    let mut s = Stream::new();
    s.header(1, 1);
    let pre = s.pretree();
    for _ in 0..6 {
        s.symbol(&pre, 18);
        s.put(31, 5);
    }
    assert_eq!(decode((s.finish(), 1)), Err(Error::LzxBadTreeRun));
    // code 19 followed by another run code
    for code in [17, 18, 19] {
        let mut s = Stream::new();
        s.header(1, 1);
        let pre = s.pretree();
        s.symbol(&pre, 19);
        s.put(0, 1);
        s.symbol(&pre, code);
        s.put(0, 32);
        assert_eq!(decode((s.finish(), 1)), Err(Error::LzxBadTreeRun), "{code}");
    }
}

#[test]
fn a_match_before_the_first_byte_is_refused() {
    let main = run_tree();
    // nothing written yet
    let stream = verbatim(4, &main, &[0; LENGTHS], |s| {
        s.symbol(&main, matched(3, 1));
    });
    assert_eq!(decode(stream), Err(Error::LzxOffsetPastStart));
    // one byte written, slot 4 with footer 0 is offset 2
    let main = tree(MAIN, &[(97, 1), (matched(4, 1), 1)]);
    let stream = verbatim(4, &main, &[0; LENGTHS], |s| {
        s.symbol(&main, 97);
        s.symbol(&main, matched(4, 1));
        s.put(0, 1);
    });
    assert_eq!(decode(stream), Err(Error::LzxOffsetPastStart));
}

/// An uncompressed block setting R0, then a verbatim block with one match of length 2 using R0.
fn repeat_after_uncompressed(r0: u32) -> (Vec<u8>, usize) {
    let main = tree(MAIN, &[(97, 1), (matched(0, 0), 1)]);
    let mut s = Stream::new();
    s.header(3, 3);
    s.uncompressed([r0, 1, 1], b"xyz");
    s.header(1, 2);
    s.trees((&[0; MAIN], &[0; LENGTHS]), &main, &[0; LENGTHS]);
    s.symbol(&main, matched(0, 0));
    (s.finish(), 5)
}

#[test]
fn an_uncompressed_block_sets_the_repeated_offsets() {
    assert_eq!(decode(repeat_after_uncompressed(3)), Ok(b"xyzxy".to_vec()));
    // every byte of the stored value counts
    for r0 in [0, 4, 0x103, 0x1_0003, 0x0100_0003, u32::MAX] {
        assert_eq!(
            decode(repeat_after_uncompressed(r0)),
            Err(Error::LzxOffsetPastStart),
            "{r0}"
        );
    }
}

#[test]
fn a_match_past_the_end_of_its_block_is_refused() {
    let main = run_tree();
    let mut s = Stream::new();
    s.header(1, 3);
    s.trees((&[0; MAIN], &[0; LENGTHS]), &main, &[0; LENGTHS]);
    s.symbol(&main, 97);
    s.symbol(&main, matched(3, 1));
    // the output has room for the match; the block does not
    assert_eq!(decode((s.finish(), 10)), Err(Error::LzxOutputOverflow));
}

#[test]
fn an_uncompressed_block_aligns_from_every_bit_position() {
    // one to forty literals of one bit each move the next header over every position in a word, the boundary included,
    // where a whole word of padding follows
    let main = tree(MAIN, &[(97, 1), (98, 1)]);
    let mut on_a_boundary = 0;
    for n in 1..=40u32 {
        let mut s = Stream::new();
        s.header(1, n);
        s.trees((&[0; MAIN], &[0; LENGTHS]), &main, &[0; LENGTHS]);
        for _ in 0..n {
            s.symbol(&main, 98);
        }
        s.header(3, 3);
        on_a_boundary += u32::from(s.used == 0);
        s.uncompressed([1; 3], b"xyz");
        let mut expected = vec![b'b'; n as usize];
        expected.extend_from_slice(b"xyz");
        assert_eq!(decode((s.finish(), n as usize + 3)), Ok(expected), "{n}");
    }
    assert!(on_a_boundary > 0);
}

#[test]
fn a_repeating_run_takes_its_delta_from_the_first_element() {
    // [MS-PATCH] 2.5: code 19 computes one length, from the previous length of the first element of the run, and gives
    // it to the whole run. The previous lengths here differ along the run (1, 2, 3, 3).
    let first = tree(MAIN, &[(97, 1), (98, 2), (99, 3), (100, 3)]);
    let second = tree(MAIN, &[(97, 2), (98, 2), (99, 2), (100, 2)]);
    let mut s = Stream::new();
    s.header(1, 1);
    s.trees((&[0; MAIN], &[0; LENGTHS]), &first, &[0; LENGTHS]);
    s.symbol(&first, 97);
    s.header(1, 4);
    let pre = s.pretree();
    for _ in 0..97 {
        s.symbol(&pre, 0);
    }
    s.symbol(&pre, 19);
    s.put(0, 1);
    // (1 - 16) mod 17 = 2
    s.symbol(&pre, 16);
    for _ in 101..256 {
        s.symbol(&pre, 0);
    }
    s.lengths(&first[256..], &second[256..]);
    s.lengths(&[0; LENGTHS], &[0; LENGTHS]);
    for symbol in 97..101 {
        s.symbol(&second, symbol);
    }
    assert_eq!(decode((s.finish(), 5)), Ok(b"aabcd".to_vec()));
}
