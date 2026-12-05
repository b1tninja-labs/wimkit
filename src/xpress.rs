//! Decoder for the [MS-XCA] LZ77+Huffman algorithm, sections 2.2.1 to 2.2.4.
//!
//! This decodes the algorithm exactly as [MS-XCA] 2.2 describes it: a series of blocks, each a 256-byte table of 512
//! four-bit code lengths followed by a Huffman-coded stream of literals (symbols 0 to 255) and matches (256 to 511),
//! read as little-endian 16-bit words with the bits taken from the top. **Whether a WIM compressed chunk is this
//! stream** (its block layout, its chunk framing, one block per 32 KiB chunk or not) is **not stated by any primary
//! document** and is unverified until a real XPRESS WIM exists; ROADMAP row `wim.xpress` stays `[open]` for that
//! reason. [MS-XCA] does not name WIM (its section 1.4).
//!
//! Sections 2.2.1 to 2.2.3 of the specification are empty ("None"); everything here is from 2.2.4 and the example in
//! 3.2.
//!
//! The specification builds a 2^15-entry decoding table and says an implementation MAY use another method that gives
//! equivalent results. This module allocates nothing and keeps no table of that size: it counts the symbols of each
//! code length, sorts the symbols by length then value into a 512-entry array (1 KiB on the stack), and decodes by
//! comparing the next 15 bits with the first code of each length (canonical decoding). The table's validity rule is
//! the same: the codes must fill the 15-bit space exactly, no more and no less.
//!
//! Decisions where the pseudocode is silent, each refused rather than guessed at:
//! - reading a 16-bit word or a length byte past the end of the input is an error (the specification says an improper
//!   access outside the buffer is invalid data), so an encoder must pad the stream the way its refill reads it;
//! - the end-of-data symbol (256) is accepted only when all input has been read and the output is exactly full;
//!   anywhere else it is an error (the pseudocode would fall through to decode it as a match, which no encoder emits);
//! - a match or literal that would pass the end of `output`, or a match reaching before the first output byte, is an
//!   error.

// Every cast below narrows a value already bounded by the format: a symbol index is below 512, a code length is at
// most 15, a match symbol minus 256 is below 256, and a literal symbol is below 256 where it is cast to a byte.
#![allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]

use crate::error::Error;

/// Bytes of the code-length table that opens each block (512 four-bit lengths).
const TABLE_BYTES: usize = 256;
/// Number of symbols: 256 literals and 256 match symbols.
const SYMBOLS: usize = 512;
/// Longest code length the algorithm permits.
const MAX_BITS: usize = 15;
/// Output bytes after which a block ends and a new table is read.
const BLOCK_OUTPUT: usize = 65536;

/// Canonical decoding data for one block, built from its code lengths.
struct Code {
    /// Symbols sorted by code length (low to high), then by value.
    sorted: [u16; SYMBOLS],
    /// First canonical code value of each length.
    first: [u32; MAX_BITS + 1],
    /// Number of symbols of each length.
    count: [u16; MAX_BITS + 1],
    /// Index into `sorted` of the first symbol of each length.
    start: [u16; MAX_BITS + 1],
}

/// The code length of `symbol`: two four-bit lengths per byte, the even symbol in the low nibble.
fn length_of(table: &[u8], symbol: usize) -> usize {
    let byte = table[symbol / 2];
    usize::from(if symbol % 2 == 0 {
        byte & 15
    } else {
        byte >> 4
    })
}

impl Code {
    /// Build from the 256-byte table; refuses a table whose codes do not fill the 15-bit space exactly.
    fn build(table: &[u8]) -> Result<Self, Error> {
        let mut count = [0u16; MAX_BITS + 1];
        for s in 0..SYMBOLS {
            count[length_of(table, s)] += 1;
        }
        count[0] = 0;
        // 2.2.4: each symbol of length X takes 2^(15 - X) of the 2^15 entries; the total must be exactly 2^15.
        let mut filled: u32 = 0;
        for (len, &n) in count.iter().enumerate().skip(1) {
            filled += u32::from(n) << (MAX_BITS - len);
        }
        if filled != 1 << MAX_BITS {
            return Err(Error::XpressInvalidTable);
        }
        let mut first = [0u32; MAX_BITS + 1];
        let mut start = [0u16; MAX_BITS + 1];
        let mut code: u32 = 0;
        let mut index: u16 = 0;
        for len in 1..=MAX_BITS {
            code = (code + u32::from(count[len - 1])) << 1;
            first[len] = code;
            start[len] = index;
            index += count[len];
        }
        let mut next = start;
        let mut sorted = [0u16; SYMBOLS];
        for s in 0..SYMBOLS {
            let len = length_of(table, s);
            if len != 0 {
                sorted[usize::from(next[len])] = s as u16;
                next[len] += 1;
            }
        }
        Ok(Self {
            sorted,
            first,
            count,
            start,
        })
    }

    /// Decode from the top 15 bits of the register; returns the symbol and its code length.
    fn decode(&self, next15: u32) -> (u16, u32) {
        for len in 1..=MAX_BITS {
            let code = next15 >> (MAX_BITS - len);
            let rel = code.wrapping_sub(self.first[len]);
            if rel < u32::from(self.count[len]) {
                return (
                    self.sorted[usize::from(self.start[len]) + rel as usize],
                    len as u32,
                );
            }
        }
        // A complete code always matches by length 15; unreachable for a table that passed `build`.
        (self.sorted[0], MAX_BITS as u32)
    }
}

fn read16(input: &[u8], pos: usize) -> Result<u32, Error> {
    match input.get(pos..pos + 2) {
        Some(b) => Ok(u32::from(u16::from_le_bytes([b[0], b[1]]))),
        None => Err(Error::XpressTruncated),
    }
}

/// Decompress an [MS-XCA] LZ77+Huffman stream (2.2.4) into `output`, returning the number of bytes written.
///
/// `output.len()` is the expected decompressed size: the stream must produce exactly that many bytes and end with the
/// end-of-data symbol having consumed all of `input`, or end where the remaining input is too short to hold another
/// block header and `output` is full. Nothing is allocated; every loop is bounded by the lengths of `input` and
/// `output`.
///
/// # Errors
///
/// An invalid code-length table, a bad extra match length, a match offset before the start of output, input that
/// ends early, or output that would overflow `output`.
pub fn decompress(input: &[u8], output: &mut [u8]) -> Result<usize, Error> {
    let mut out_pos = 0usize;
    let mut in_pos = 0usize;
    loop {
        // Start of a block: the table needs 256 bytes of what remains.
        if input.len() - in_pos < TABLE_BYTES {
            if out_pos == output.len() {
                return Ok(out_pos);
            }
            return Err(Error::XpressTruncated);
        }
        let code = Code::build(&input[in_pos..in_pos + TABLE_BYTES])?;
        let mut pos = in_pos + TABLE_BYTES;
        let mut next_bits = read16(input, pos)? << 16;
        pos += 2;
        next_bits |= read16(input, pos)?;
        pos += 2;
        let mut extra: i32 = 16;
        let block_end = out_pos.saturating_add(BLOCK_OUTPUT);
        while out_pos < block_end {
            let (symbol, len) = code.decode(next_bits >> (32 - MAX_BITS));
            next_bits <<= len;
            extra -= len as i32;
            if extra < 0 {
                next_bits |= read16(input, pos)? << (-extra);
                extra += 16;
                pos += 2;
            }
            if symbol < 256 {
                if out_pos >= output.len() {
                    return Err(Error::XpressOutputOverflow);
                }
                output[out_pos] = symbol as u8;
                out_pos += 1;
                continue;
            }
            if symbol == 256 {
                if pos == input.len() && out_pos == output.len() {
                    return Ok(out_pos);
                }
                return Err(Error::XpressBadEnd);
            }
            let sym = symbol - 256;
            let mut length = usize::from(sym % 16);
            let offset_bits = u32::from(sym / 16);
            if length == 15 {
                length = usize::from(*input.get(pos).ok_or(Error::XpressTruncated)?);
                pos += 1;
                if length == 255 {
                    length = read16(input, pos)? as usize;
                    pos += 2;
                    if length < 15 {
                        return Err(Error::XpressBadMatchLength);
                    }
                    length -= 15;
                }
                length += 15;
            }
            length += 3;
            let mut offset = 1usize << offset_bits;
            if offset_bits > 0 {
                offset += (next_bits >> (32 - offset_bits)) as usize;
            }
            next_bits <<= offset_bits;
            extra -= offset_bits as i32;
            if extra < 0 {
                next_bits |= read16(input, pos)? << (-extra);
                extra += 16;
                pos += 2;
            }
            if offset > out_pos {
                return Err(Error::XpressOffsetPastStart);
            }
            if length > output.len() - out_pos {
                return Err(Error::XpressOutputOverflow);
            }
            for _ in 0..length {
                output[out_pos] = output[out_pos - offset];
                out_pos += 1;
            }
        }
        in_pos = pos;
    }
}
