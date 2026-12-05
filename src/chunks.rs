//! The chunk table of a compressed resource (`wim.res.chunktable`).
//!
//! A compressed resource starts with a table of `ceil(original / 32768) - 1` offsets, then the compressed chunks.
//! Entry *i* is the offset of chunk *i + 1* relative to the **end of the table** (read from the paper's chunk-table
//! figure, not stated in its text; unverified against a real image). Chunk 0 starts at the end of the table and is
//! not listed. The last chunk runs to the end of the resource. See `docs/sources.md`, "File resources and the chunk
//! table".
//!
//! Nothing here allocates or loops over the original size: a hostile original size is handled by arithmetic only,
//! and the one loop in [`ChunkTable::new`] is bounded by the bytes the caller supplied.

use crate::Error;

/// Uncompressed bytes in every chunk but the last (the paper fixes 32 KiB; the header's chunk-size field may
/// override it, which is unverified, `wim.hdr.chunk`).
pub const CHUNK_SIZE: u64 = 32768;

/// Number of chunks in a resource of `original_size` bytes: `ceil(original_size / 32768)`, 0 for 0.
#[must_use]
pub const fn chunk_count(original_size: u64) -> u64 {
    original_size / CHUNK_SIZE + (original_size % CHUNK_SIZE != 0) as u64
}

/// Number of entries in the chunk table: one fewer than the chunks, since the first chunk is not listed.
#[must_use]
pub const fn table_entries(original_size: u64) -> u64 {
    chunk_count(original_size).saturating_sub(1)
}

/// Whether the table uses 8-byte entries for this original size.
///
/// This is the single place the 4 GiB boundary is decided. The paper says entries are DWORDs or `LARGE_INTEGER`s "if
/// the original file is >4GB" and does not cover exactly 2^32. wimlib (secondary, unverified) uses 8 bytes only when
/// the size is above `u32::MAX`, which is the rule here. To flip the boundary, change only this function.
#[must_use]
pub const fn wide_entries(original_size: u64) -> bool {
    original_size > u32::MAX as u64
}

/// Width of one chunk-table entry in bytes: 4, or 8 when [`wide_entries`].
#[must_use]
pub const fn entry_width(original_size: u64) -> usize {
    if wide_entries(original_size) { 8 } else { 4 }
}

/// A validated chunk table over the caller's bytes.
#[derive(Clone, Copy, Debug)]
pub struct ChunkTable<'a> {
    table: &'a [u8],
    width: usize,
    original_size: u64,
    stored_size: u64,
}

impl<'a> ChunkTable<'a> {
    /// Check the table at the start of `bytes` for a resource of `stored_size` bytes (table included) that expands
    /// to `original_size`.
    ///
    /// # Errors
    /// [`Error::ChunkTableTruncated`] when the entries do not fit in `bytes`, checked before any entry is read;
    /// [`Error::ResourceOutOfBounds`] when the table is longer than `stored_size`;
    /// [`Error::ChunkOffsetsDecrease`] when an offset is below its predecessor;
    /// [`Error::ChunkOffsetPastResource`] when an offset is above `stored_size` minus the table length.
    pub fn new(bytes: &'a [u8], stored_size: u64, original_size: u64) -> Result<Self, Error> {
        let width = entry_width(original_size);
        let table_len = table_entries(original_size)
            .checked_mul(width as u64)
            .ok_or(Error::ChunkTableTruncated)?;
        if table_len > bytes.len() as u64 {
            return Err(Error::ChunkTableTruncated);
        }
        let data_len = stored_size
            .checked_sub(table_len)
            .ok_or(Error::ResourceOutOfBounds)?;
        // table_len <= bytes.len(), so it fits usize.
        #[allow(clippy::cast_possible_truncation)]
        let table = &bytes[..table_len as usize];
        let mut previous = 0u64;
        for entry in table.chunks_exact(width) {
            let offset = read_entry(entry);
            if offset < previous {
                return Err(Error::ChunkOffsetsDecrease);
            }
            if offset > data_len {
                return Err(Error::ChunkOffsetPastResource);
            }
            previous = offset;
        }
        Ok(Self {
            table,
            width,
            original_size,
            stored_size,
        })
    }

    /// Number of chunks the resource holds.
    #[must_use]
    pub const fn chunk_count(&self) -> u64 {
        chunk_count(self.original_size)
    }

    /// Length of the table in bytes: the offset of chunk 0 from the start of the resource.
    #[must_use]
    pub const fn table_len(&self) -> u64 {
        self.table.len() as u64
    }

    /// The `[start, end)` byte range of chunk `index`, relative to the start of the resource (table included), or
    /// `None` when `index` is past the last chunk. The last chunk ends at the resource's stored size.
    #[must_use]
    pub fn chunk_range(&self, index: u64) -> Option<(u64, u64)> {
        if index >= self.chunk_count() {
            return None;
        }
        let base = self.table_len();
        let start = match index.checked_sub(1) {
            None => 0,
            Some(prev) => self.entry(prev)?,
        };
        let end = if index + 1 == self.chunk_count() {
            self.stored_size - base
        } else {
            self.entry(index)?
        };
        Some((base + start, base + end))
    }

    /// Bytes chunk `index` expands to: 32768 for every chunk but the last, which is the remainder. `None` when
    /// `index` is past the last chunk.
    #[must_use]
    pub fn uncompressed_len(&self, index: u64) -> Option<u64> {
        if index >= self.chunk_count() {
            None
        } else if index + 1 == self.chunk_count() {
            Some(self.original_size - index * CHUNK_SIZE)
        } else {
            Some(CHUNK_SIZE)
        }
    }

    fn entry(&self, index: u64) -> Option<u64> {
        let at = usize::try_from(index).ok()?.checked_mul(self.width)?;
        self.table.get(at..at + self.width).map(read_entry)
    }
}

/// Decode a 4- or 8-byte little-endian entry (byte order unverified, as for every field).
fn read_entry(entry: &[u8]) -> u64 {
    let mut out = [0u8; 8];
    out[..entry.len()].copy_from_slice(entry);
    u64::from_le_bytes(out)
}
