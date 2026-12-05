//! SHA-1, used only to check resource and integrity hashes (`wim.hash.sha1`).
//!
//! The lookup table, directory entries and integrity table carry SHA-1 digests of uncompressed data
//! (`docs/sources.md`). This module recomputes them to compare. SHA-1 is broken as a collision-resistant hash: it
//! must never back a security decision here, and a matching digest proves only that the bytes agree with what the
//! image recorded, not that the image is trustworthy.
//!
//! The algorithm is the standard one (FIPS 180-4, which the project has not read; see `docs/sources.md`). Correctness
//! rests on the test vectors in `tests/hash.rs`, which were computed with an independent implementation.
//!
//! No allocation and no I/O: [`Sha1`] holds a 64-byte block buffer and five state words.

const BLOCK: usize = 64;

/// Length in bytes of a SHA-1 digest.
pub const DIGEST_LEN: usize = 20;

const INIT: [u32; 5] = [
    0x6745_2301,
    0xefcd_ab89,
    0x98ba_dcfe,
    0x1032_5476,
    0xc3d2_e1f0,
];

/// An incremental SHA-1 computation.
#[derive(Clone, Debug)]
pub struct Sha1 {
    state: [u32; 5],
    buf: [u8; BLOCK],
    /// Bytes currently held in `buf`, always below [`BLOCK`] between calls.
    filled: usize,
    /// Total message length in bytes (wrapping, as the length field is taken modulo 2^64 bits).
    total: u64,
}

impl Default for Sha1 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha1 {
    /// A fresh computation over the empty message.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: INIT,
            buf: [0; BLOCK],
            filled: 0,
            total: 0,
        }
    }

    /// Feed more message bytes; any split of the input gives the same digest.
    pub fn update(&mut self, mut data: &[u8]) {
        self.total = self.total.wrapping_add(data.len() as u64);
        if self.filled > 0 {
            let take = (BLOCK - self.filled).min(data.len());
            self.buf[self.filled..self.filled + take].copy_from_slice(&data[..take]);
            self.filled += take;
            data = &data[take..];
            if self.filled < BLOCK {
                return;
            }
            let block = self.buf;
            compress(&mut self.state, &block);
            self.filled = 0;
        }
        let mut chunks = data.chunks_exact(BLOCK);
        for block in &mut chunks {
            let mut whole = [0u8; BLOCK];
            whole.copy_from_slice(block);
            compress(&mut self.state, &whole);
        }
        let rest = chunks.remainder();
        self.buf[..rest.len()].copy_from_slice(rest);
        self.filled = rest.len();
    }

    /// Pad, finish and return the 20-byte digest.
    #[must_use]
    pub fn finalize(mut self) -> [u8; DIGEST_LEN] {
        let bits = self.total.wrapping_mul(8);
        self.buf[self.filled] = 0x80;
        self.filled += 1;
        if self.filled > BLOCK - 8 {
            self.buf[self.filled..].fill(0);
            let block = self.buf;
            compress(&mut self.state, &block);
            self.filled = 0;
        }
        self.buf[self.filled..BLOCK - 8].fill(0);
        self.buf[BLOCK - 8..].copy_from_slice(&bits.to_be_bytes());
        let block = self.buf;
        compress(&mut self.state, &block);
        let mut out = [0u8; DIGEST_LEN];
        for (dst, word) in out.chunks_exact_mut(4).zip(self.state) {
            dst.copy_from_slice(&word.to_be_bytes());
        }
        out
    }
}

/// SHA-1 of `data` in one call.
#[must_use]
pub fn sha1(data: &[u8]) -> [u8; DIGEST_LEN] {
    let mut h = Sha1::new();
    h.update(data);
    h.finalize()
}

// The working variables a..e and the schedule index t are the names the algorithm is always written with.
#[allow(clippy::many_single_char_names)]
fn compress(state: &mut [u32; 5], block: &[u8; BLOCK]) {
    let mut w = [0u32; 80];
    for (word, bytes) in w.iter_mut().zip(block.chunks_exact(4)) {
        *word = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    }
    for t in 16..80 {
        w[t] = (w[t - 3] ^ w[t - 8] ^ w[t - 14] ^ w[t - 16]).rotate_left(1);
    }
    let [mut a, mut b, mut c, mut d, mut e] = *state;
    for (t, &word) in w.iter().enumerate() {
        let (f, k) = match t {
            0..=19 => ((b & c) | (!b & d), 0x5a82_7999_u32),
            20..=39 => (b ^ c ^ d, 0x6ed9_eba1),
            40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
            _ => (b ^ c ^ d, 0xca62_c1d6),
        };
        let tmp = a
            .rotate_left(5)
            .wrapping_add(f)
            .wrapping_add(e)
            .wrapping_add(k)
            .wrapping_add(word);
        e = d;
        d = c;
        c = b.rotate_left(30);
        b = a;
        a = tmp;
    }
    for (s, v) in state.iter_mut().zip([a, b, c, d, e]) {
        *s = s.wrapping_add(v);
    }
}
