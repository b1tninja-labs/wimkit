//! The integrity table (`wim.integrity`).
//!
//! Layout (paper, "Integrity Table Layout"; `docs/sources.md` "Integrity table"): `cbSize` (4), `dwNumElements` (4),
//! `dwChunkSize` (4), then `dwNumElements` SHA-1 values of 20 bytes each. The table is optional and is located by the
//! header's integrity resource header.
//!
//! **What this module does not settle.** The paper says each hash covers one chunk of the span "from the end of the
//! WIM header to the end of the lookup table", and that the chunk size is currently fixed at 10 MB. It does not say
//! whether the resources are in that span, whether MB means 10,000,000 or 10,485,760 bytes, or what the last chunk's
//! length is. So the covered span is a parameter the caller supplies, the chunk size is whatever the table says, the
//! last chunk is taken as the short remainder, and no hash is computed here: [`IntegrityTable::verify`] is generic
//! over the hash function. The row stays open until a real image answers these (`wim.spec.realimage`).

use core::fmt;
use core::ops::Range;

use crate::Error;

/// Bytes before the hash list: `cbSize`, `dwNumElements`, `dwChunkSize`.
const FIXED_LEN: usize = 12;

/// Bytes in one SHA-1 value.
const HASH_LEN: usize = 20;

/// An integrity table held as bytes the caller already read. Parsing checks the counts against the bytes; no
/// allocation depends on the element count, since hashes are decoded one at a time.
#[derive(Clone, Copy, Debug)]
pub struct IntegrityTable<'a> {
    /// The hash list only, exactly `num_elements * 20` bytes.
    hashes: &'a [u8],
    num_elements: u32,
    chunk_size: u32,
}

/// Why a verification failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntegrityMismatch {
    /// The covered span needs a different number of chunks than the table holds.
    ChunkCount {
        /// Elements in the table.
        table: u32,
        /// Chunks the supplied span divides into.
        covered: u64,
    },
    /// The hash of this chunk (0-based) differs from the table's.
    Chunk(u32),
}

impl fmt::Display for IntegrityMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ChunkCount { table, covered } => write!(
                f,
                "integrity table has {table} elements but the covered span has {covered} chunks"
            ),
            Self::Chunk(i) => write!(f, "integrity hash of chunk {i} does not match"),
        }
    }
}

impl core::error::Error for IntegrityMismatch {}

impl<'a> IntegrityTable<'a> {
    /// Decode and check a table.
    ///
    /// # Errors
    /// [`Error::TooShort`] under 12 bytes; [`Error::IntegritySizeTooSmall`] when `cbSize` is below
    /// `12 + 20 * dwNumElements` (computed without overflow); [`Error::IntegritySizePastInput`] when `cbSize` is
    /// above the bytes supplied; [`Error::IntegrityChunkSizeZero`] when the chunk size is zero.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        if bytes.len() < FIXED_LEN {
            return Err(Error::TooShort);
        }
        let cb_size = u32_at(bytes, 0);
        let num_elements = u32_at(bytes, 4);
        let chunk_size = u32_at(bytes, 8);
        // u64 holds 12 + 20 * u32::MAX, so this cannot overflow.
        let needed = FIXED_LEN as u64 + HASH_LEN as u64 * u64::from(num_elements);
        if u64::from(cb_size) < needed {
            return Err(Error::IntegritySizeTooSmall);
        }
        if usize::try_from(cb_size).map_or(true, |n| n > bytes.len()) {
            return Err(Error::IntegritySizePastInput);
        }
        if chunk_size == 0 {
            return Err(Error::IntegrityChunkSizeZero);
        }
        // `needed <= cb_size <= bytes.len()`, so the conversion and the range hold.
        let end = usize::try_from(needed).map_err(|_| Error::IntegritySizePastInput)?;
        Ok(Self {
            hashes: &bytes[FIXED_LEN..end],
            num_elements,
            chunk_size,
        })
    }

    /// The number of hashes.
    #[must_use]
    pub const fn num_elements(&self) -> u32 {
        self.num_elements
    }

    /// The chunk size the table states, in bytes.
    #[must_use]
    pub const fn chunk_size(&self) -> u32 {
        self.chunk_size
    }

    /// Hash `index`, or `None` past the end.
    #[must_use]
    pub fn hash(&self, index: u32) -> Option<[u8; 20]> {
        if index >= self.num_elements {
            return None;
        }
        let start = usize::try_from(index).ok()?.checked_mul(HASH_LEN)?;
        let end = start.checked_add(HASH_LEN)?;
        self.hashes.get(start..end)?.try_into().ok()
    }

    /// Every hash in order, decoded as visited.
    pub fn hashes(&self) -> impl Iterator<Item = [u8; 20]> + '_ {
        (0..self.num_elements).filter_map(|i| self.hash(i))
    }

    /// How many chunks a span of `covered_len` bytes divides into (the last one may be short).
    #[must_use]
    pub fn chunks_in(&self, covered_len: u64) -> u64 {
        let size = u64::from(self.chunk_size);
        covered_len / size + u64::from(covered_len % size != 0)
    }

    /// The byte range of chunk `index` within a span of `covered_len` bytes, with the last chunk short; `None` when
    /// `index` is past the table or past the span.
    #[must_use]
    pub fn chunk_range(&self, index: u32, covered_len: u64) -> Option<Range<u64>> {
        if index >= self.num_elements {
            return None;
        }
        let size = u64::from(self.chunk_size);
        let start = u64::from(index).checked_mul(size)?;
        if start >= covered_len {
            return None;
        }
        let end = start.checked_add(size)?.min(covered_len);
        Some(start..end)
    }

    /// Check every chunk of `covered` against the table with the caller's hash function (SHA-1 in practice; this
    /// module computes no hash). `covered` is the span the caller believes the table covers.
    ///
    /// # Errors
    /// [`IntegrityMismatch::ChunkCount`] when the span does not divide into exactly the table's element count, else
    /// [`IntegrityMismatch::Chunk`] for the first chunk whose hash differs.
    pub fn verify<F: FnMut(&[u8]) -> [u8; 20]>(
        &self,
        covered: &[u8],
        mut hash: F,
    ) -> Result<(), IntegrityMismatch> {
        let len = covered.len() as u64;
        let chunks = self.chunks_in(len);
        if chunks != u64::from(self.num_elements) {
            return Err(IntegrityMismatch::ChunkCount {
                table: self.num_elements,
                covered: chunks,
            });
        }
        for index in 0..self.num_elements {
            let range = self
                .chunk_range(index, len)
                .ok_or(IntegrityMismatch::Chunk(index))?;
            // The range lies inside `covered`, whose length is a usize.
            let part = usize::try_from(range.start)
                .ok()
                .zip(usize::try_from(range.end).ok())
                .and_then(|(s, e)| covered.get(s..e))
                .ok_or(IntegrityMismatch::Chunk(index))?;
            if self.hash(index) != Some(hash(part)) {
                return Err(IntegrityMismatch::Chunk(index));
            }
        }
        Ok(())
    }
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}
