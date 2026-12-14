//! Decoder for **cabinet** LZX with a 32 KiB (2^15) window, one chunk of at most 32,768 output bytes.
//!
//! **Whether a WIM LZX chunk uses this framing, or this bitstream at all, is unknown.** No primary document defines LZX
//! inside WIM, nothing here has seen a real LZX WIM, and no WIM code path calls this module; ROADMAP row `wim.lzx`
//! stays `[open]`. What it decodes is what Windows `makecab.exe` writes into one `CFDATA` block
//! (`CompressionType=LZX`, `CompressionMemory=15`); `tests/lzx.rs` holds such blocks with their originals.
//!
//! The layout is in two layers. The block layer (verbatim, aligned-offset and uncompressed blocks, the pretree-coded
//! length deltas, the three repeated offsets) knows nothing of cabinets, so another container can reuse it.
//! [`decompress_cabinet`] adds the cabinet framing: the leading E8 translation bit, its 32-bit file size, and the
//! reversal of that translation on the output.
//!
//! Sources: Microsoft's 1997 "Microsoft LZX Data Compression Format" chapter of the cabinet format page, and
//! [MS-PATCH] (LZX DELTA, a variant of LZX). Where they disagree, or are silent, the `makecab` vectors decide:
//! - an aligned-offset block starts with the aligned tree, before the main tree ([MS-PATCH] 2.3.2.3; the cabinet
//!   chapter lists it after), and has a length tree like a verbatim block (the chapter's table omits it);
//! - a length delta is `(previous - code) mod 17` ([MS-PATCH] 2.5; the chapter prints `+`);
//! - an uncompressed block's data is followed by one pad byte when its length is odd ([MS-PATCH] 2.3.2.1; the chapter
//!   does not mention it), and its length is the block size field;
//! - a match is at most 257 bytes, with no extra length field (the chapter; [MS-PATCH] 2.6.6 adds one);
//! - an aligned-offset match uses the aligned tree from **3** footer bits up (position slot 8), as both documents'
//!   prose on splitting the footer implies; their decoding pseudocode says "more than 3", which the vectors reject;
//! - E8 reversal leaves the last 10 bytes of a chunk alone ([MS-PATCH] 2.2.2; the chapter says 6).
//!
//! Refused rather than guessed at: a block that is empty or larger than the output still to be written (blocks that
//! span chunks are not supported), a match that passes the end of its block, a tree whose codes neither fill the code
//! space nor are all absent, and input left over after the last block. The values of padding bits and of the pad byte
//! are not checked. Nothing is allocated; every loop is bounded by the input length, the output length or a tree size.

// Every cast below narrows a value already bounded by the format: a symbol index is below 512, a code length is at
// most 16, and a literal symbol is below 256. The E8 arithmetic converts between signed and unsigned 32-bit values.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]

use crate::error::Error;

/// The most output one call produces: one 32 KiB chunk.
const CHUNK: usize = 32768;
/// Position slots of a 2^15 window.
const SLOTS: usize = 30;
/// Main tree elements: 256 literals and eight length headers per position slot.
const MAIN: usize = 256 + 8 * SLOTS;
/// Length tree elements.
const LENGTHS: usize = 249;
/// Aligned offset tree elements.
const ALIGNED: usize = 8;
/// Pretree elements.
const PRETREE: usize = 20;
/// Longest code length of any tree.
const MAX_BITS: usize = 16;

const VERBATIM: u32 = 1;
const ALIGNED_OFFSET: u32 = 2;
const UNCOMPRESSED: u32 = 3;

/// The bitstream: 16-bit little-endian words, each read from its most significant bit.
struct Bits<'a> {
    input: &'a [u8],
    /// Bits consumed.
    pos: usize,
}

impl Bits<'_> {
    /// The word at index `i`, or zero past the end (only peeked at; consuming it is an error).
    fn word(&self, i: usize) -> u32 {
        match self.input.get(2 * i..2 * i + 2) {
            Some(b) => u32::from(u16::from_le_bytes([b[0], b[1]])),
            None => 0,
        }
    }

    /// The next `n` bits (at most 16), not consumed.
    fn peek(&self, n: u32) -> u32 {
        let i = self.pos / 16;
        let both = (self.word(i) << 16) | self.word(i + 1);
        let top = both << (self.pos % 16);
        top.checked_shr(32 - n).unwrap_or(0)
    }

    fn consume(&mut self, n: u32) -> Result<(), Error> {
        self.pos += n as usize;
        if self.pos > self.input.len() / 2 * 16 {
            return Err(Error::LzxTruncated);
        }
        Ok(())
    }

    fn read(&mut self, n: u32) -> Result<u32, Error> {
        let value = self.peek(n);
        self.consume(n)?;
        Ok(value)
    }

    /// Leave the bitstream for the byte stream: 1 to 16 padding bits to a word boundary, a whole word if already on
    /// one. Returns the byte position.
    fn align_to_bytes(&mut self) -> Result<usize, Error> {
        self.consume(16 - (self.pos % 16) as u32)?;
        Ok(self.pos / 8)
    }

    /// `n` bytes of the byte stream. Only valid on a byte position.
    fn bytes(&mut self, n: usize) -> Result<&[u8], Error> {
        let at = self.pos / 8;
        let taken = self.input.get(at..at + n).ok_or(Error::LzxTruncated)?;
        self.pos += 8 * n;
        Ok(taken)
    }
}

/// Canonical Huffman decoding data for a tree of at most `N` elements.
struct Tree<const N: usize> {
    /// Symbols sorted by code length (low to high), then by value.
    sorted: [u16; N],
    /// Number of symbols of each length.
    count: [u16; MAX_BITS + 1],
}

impl<const N: usize> Tree<N> {
    /// Build from the path lengths, each at most 16. All zero is an empty tree; otherwise the codes must be complete.
    fn build(lengths: &[u8; N]) -> Result<Self, Error> {
        let mut count = [0u16; MAX_BITS + 1];
        for &len in lengths {
            count[usize::from(len)] += 1;
        }
        count[0] = 0;
        let mut filled: u32 = 0;
        for (len, &n) in count.iter().enumerate().skip(1) {
            filled += u32::from(n) << (MAX_BITS - len);
        }
        if filled != 0 && filled != 1 << MAX_BITS {
            return Err(Error::LzxInvalidTable);
        }
        let mut next = [0u16; MAX_BITS + 1];
        for len in 1..MAX_BITS {
            next[len + 1] = next[len] + count[len];
        }
        let mut sorted = [0u16; N];
        for (symbol, &len) in lengths.iter().enumerate() {
            let len = usize::from(len);
            if len != 0 {
                sorted[usize::from(next[len])] = symbol as u16;
                next[len] += 1;
            }
        }
        Ok(Self { sorted, count })
    }

    /// Decode one symbol: canonical codes, shorter ones numerically first.
    fn decode(&self, bits: &mut Bits<'_>) -> Result<usize, Error> {
        let next = bits.peek(16);
        let mut first: u32 = 0;
        let mut start: u32 = 0;
        for len in 1..=MAX_BITS {
            let count = u32::from(self.count[len]);
            let rel = (next >> (MAX_BITS - len)).wrapping_sub(first);
            if rel < count {
                bits.consume(len as u32)?;
                return Ok(usize::from(self.sorted[(start + rel) as usize]));
            }
            first = (first + count) << 1;
            start += count;
        }
        // Only an empty tree gets here: a complete code matches by length 16.
        Err(Error::LzxInvalidTable)
    }
}

/// Read one pretree and apply it to `lengths`, the previous block's lengths for the same elements.
fn read_lengths(bits: &mut Bits<'_>, lengths: &mut [u8]) -> Result<(), Error> {
    let mut pre = [0u8; PRETREE];
    for len in &mut pre {
        *len = bits.read(4)? as u8;
    }
    let pre = Tree::build(&pre)?;
    let delta = |previous: u8, code: usize| ((usize::from(previous) + 17 - code) % 17) as u8;
    let mut i = 0;
    while i < lengths.len() {
        let code = pre.decode(bits)?;
        let (run, value) = match code {
            17 => (4 + bits.read(4)? as usize, 0),
            18 => (20 + bits.read(5)? as usize, 0),
            19 => {
                let run = 4 + bits.read(1)? as usize;
                let code = pre.decode(bits)?;
                if code > 16 {
                    return Err(Error::LzxBadTreeRun);
                }
                (run, delta(lengths[i], code))
            }
            _ => (1, delta(lengths[i], code)),
        };
        lengths
            .get_mut(i..i + run)
            .ok_or(Error::LzxBadTreeRun)?
            .fill(value);
        i += run;
    }
    Ok(())
}

/// What carries from one block to the next: the tree lengths and the three repeated offsets.
struct State {
    main: [u8; MAIN],
    length: [u8; LENGTHS],
    repeat: [u32; 3],
}

/// Base formatted offset and footer bits of a position slot below 30.
fn slot_info(slot: usize) -> (u32, u32) {
    if slot < 4 {
        (slot as u32, 0)
    } else {
        let footer = slot as u32 / 2 - 1;
        ((2 + (slot as u32 & 1)) << footer, footer)
    }
}

/// The literals and matches of one verbatim or aligned-offset block, filling `output[start..end]`.
fn tokens(
    bits: &mut Bits<'_>,
    state: &mut State,
    aligned: Option<&Tree<ALIGNED>>,
    output: &mut [u8],
    start: usize,
    end: usize,
) -> Result<(), Error> {
    let main = Tree::build(&state.main)?;
    let length_tree = Tree::build(&state.length)?;
    let mut pos = start;
    while pos < end {
        let symbol = main.decode(bits)?;
        if symbol < 256 {
            output[pos] = symbol as u8;
            pos += 1;
            continue;
        }
        let symbol = symbol - 256;
        let mut length = (symbol & 7) + 2;
        if length == 9 {
            length += length_tree.decode(bits)?;
        }
        let slot = symbol >> 3;
        let [r0, r1, r2] = state.repeat;
        let (offset, repeat) = match slot {
            0 => (r0, [r0, r1, r2]),
            1 => (r1, [r1, r0, r2]),
            2 => (r2, [r2, r1, r0]),
            _ => {
                let (base, footer) = slot_info(slot);
                let extra = match aligned {
                    Some(tree) if footer >= 3 => {
                        let high = bits.read(footer - 3)? << 3;
                        high + tree.decode(bits)? as u32
                    }
                    _ => bits.read(footer)?,
                };
                let offset = base + extra - 2;
                (offset, [offset, r0, r1])
            }
        };
        state.repeat = repeat;
        let offset = offset as usize;
        if offset == 0 || offset > pos {
            return Err(Error::LzxOffsetPastStart);
        }
        if length > end - pos {
            return Err(Error::LzxOutputOverflow);
        }
        for _ in 0..length {
            output[pos] = output[pos - offset];
            pos += 1;
        }
    }
    Ok(())
}

/// The block layer: decode blocks until `output` is full. No container framing is read here.
fn decode_blocks(bits: &mut Bits<'_>, output: &mut [u8]) -> Result<(), Error> {
    let mut state = State {
        main: [0; MAIN],
        length: [0; LENGTHS],
        repeat: [1; 3],
    };
    let mut pos = 0;
    while pos < output.len() {
        let kind = bits.read(3)?;
        if !(VERBATIM..=UNCOMPRESSED).contains(&kind) {
            return Err(Error::LzxBadBlockType);
        }
        let mut size = 0usize;
        for _ in 0..3 {
            size = (size << 8) | bits.read(8)? as usize;
        }
        if size == 0 || size > output.len() - pos {
            return Err(Error::LzxBadBlockSize);
        }
        let end = pos + size;
        if kind == UNCOMPRESSED {
            bits.align_to_bytes()?;
            for r in &mut state.repeat {
                let b = bits.bytes(4)?;
                *r = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            }
            output[pos..end].copy_from_slice(bits.bytes(size)?);
            bits.bytes(size % 2)?;
        } else {
            let aligned = if kind == ALIGNED_OFFSET {
                let mut lengths = [0u8; ALIGNED];
                for len in &mut lengths {
                    *len = bits.read(3)? as u8;
                }
                Some(Tree::build(&lengths)?)
            } else {
                None
            };
            read_lengths(bits, &mut state.main[..256])?;
            read_lengths(bits, &mut state.main[256..])?;
            read_lengths(bits, &mut state.length)?;
            tokens(bits, &mut state, aligned.as_ref(), output, pos, end)?;
        }
        pos = end;
    }
    Ok(())
}

/// Reverse the E8 call translation of the first chunk of a stream ([MS-PATCH] 2.2.2). An absolute target stored after
/// an `E8` byte becomes the displacement again; the last 10 bytes are never touched.
fn reverse_e8(chunk: &mut [u8], file_size: i32) {
    let mut i = 0;
    while i + 10 < chunk.len() {
        if chunk[i] != 0xE8 {
            i += 1;
            continue;
        }
        let here = i as i32;
        let field = &mut chunk[i + 1..i + 5];
        let value = i32::from_le_bytes([field[0], field[1], field[2], field[3]]);
        if value >= -here && value < file_size {
            let displacement = if value >= 0 {
                value - here
            } else {
                value.wrapping_add(file_size)
            };
            field.copy_from_slice(&displacement.to_le_bytes());
        }
        i += 5;
    }
}

/// Decompress one cabinet LZX chunk (window 2^15), the first `CFDATA` payload of a folder, into `output`, returning
/// the number of bytes written.
///
/// `output.len()` is the chunk's uncompressed size (`cbUncomp`), at most 32,768: the stream must produce exactly that
/// many bytes and use all of `input`. A later `CFDATA` block of the same folder continues this one's state and is not
/// decodable here.
///
/// # Errors
///
/// An output buffer above 32,768 bytes, an unknown block type, a bad block size, tree or tree run, a match offset
/// before the start of output, a match past the end of its block, input that ends early or has bytes left over.
pub fn decompress_cabinet(input: &[u8], output: &mut [u8]) -> Result<usize, Error> {
    if output.len() > CHUNK {
        return Err(Error::LzxChunkTooLarge);
    }
    let mut bits = Bits { input, pos: 0 };
    // Cabinet framing: one bit says whether E8 translation was applied; a 32-bit file size follows if it was.
    let file_size = if bits.read(1)? == 1 {
        let high = bits.read(16)?;
        Some(((high << 16) | bits.read(16)?) as i32)
    } else {
        None
    };
    decode_blocks(&mut bits, output)?;
    // The stream ends padded to a word boundary.
    if bits.pos.div_ceil(16) * 2 != input.len() {
        return Err(Error::LzxTrailingData);
    }
    if let Some(file_size) = file_size {
        reverse_e8(output, file_size);
    }
    Ok(output.len())
}
