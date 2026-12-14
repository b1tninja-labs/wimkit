//! Reading one resource, compressed or not, into a buffer the caller supplies (`wim.res.uncompressed`,
//! `wim.res.chunktable`, `wim.xpress`).
//!
//! [`read_resource`] reads a whole resource from a source held in memory. A caller that does its own I/O streams a
//! large compressed resource instead: read [`chunk_table_len`] bytes from the start of the resource, build a
//! [`ChunkedResource`] over them, and for each index read the bytes [`ChunkedResource::chunk`] names and pass them to
//! [`ChunkedResource::decompress_chunk`]. Neither a stored chunk nor an expanded one is longer than
//! [`MAX_CHUNK_LEN`], so two buffers of that size serve any resource. An uncompressed resource has no chunks: its
//! bytes are the data, and the caller copies them as they are.
//!
//! What is supported is XPRESS with 32768-byte chunks. LZX, solid resources and other chunk sizes are refused.
//!
//! What a real image has shown (`docs/sources.md`, "Real image observed"): the chunk-size field is 32768, and a
//! compressed resource that expands to less than one chunk has no chunk table and is one [MS-XCA] 2.2 stream.
//! **Unverified**, for want of an image with a resource above 32 KiB: the chunk table of a real multi-chunk
//! resource, and how a chunk that did not shrink is stored.

use crate::chunks::{CHUNK_SIZE, ChunkTable, entry_width, table_entries};
use crate::{Compression, Error, ResourceHeader, xpress};

/// The most bytes a chunk holds, stored or expanded.
pub const MAX_CHUNK_LEN: usize = 32768;

/// Whether a chunk's bytes are the data itself rather than a compressed stream: its stored length equals the length
/// it expands to.
///
/// **Unverified.** The paper does not say how a chunk that did not shrink is stored, and no real image seen so far
/// has one. This is the only place the rule is decided.
const fn chunk_is_stored_raw(stored_len: usize, len: usize) -> bool {
    stored_len == len
}

/// Refuse a resource carrying a flag this crate does not know, since it may change what the bytes mean.
const fn check_flags(res: &ResourceHeader) -> Result<(), Error> {
    if res.unknown_flags() != 0 {
        return Err(Error::UnknownResourceFlags);
    }
    Ok(())
}

/// Bytes of the chunk table at the start of a compressed resource, 0 when it expands to one chunk or none.
///
/// The result is at most the resource's stored size, so it is safe to size a read by it once
/// [`ResourceHeader::check_range`] has placed the resource inside the file.
///
/// # Errors
/// [`Error::ResourceOutOfBounds`] when the table would be longer than the resource.
pub fn chunk_table_len(res: &ResourceHeader) -> Result<u64, Error> {
    let original = res.original_size();
    // At most 2^49 entries of 8 bytes, so the product fits.
    let len = table_entries(original) * entry_width(original) as u64;
    if len > res.size() {
        return Err(Error::ResourceOutOfBounds);
    }
    Ok(len)
}

/// Where one chunk is and how long it is, stored and expanded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chunk {
    /// Offset of the stored bytes from the start of the **resource** (add [`ResourceHeader::offset`] for the file).
    pub offset: u64,
    /// Bytes stored, at most `len`.
    pub stored_len: usize,
    /// Bytes the chunk expands to, at most [`MAX_CHUNK_LEN`].
    pub len: usize,
}

/// A compressed resource with a validated chunk table, for reading chunk by chunk.
#[derive(Clone, Copy, Debug)]
pub struct ChunkedResource<'t> {
    table: ChunkTable<'t>,
}

impl<'t> ChunkedResource<'t> {
    /// Check a compressed resource and its chunk table.
    ///
    /// `compression` and `chunk_size` are the header's ([`crate::Header::compression`] and
    /// [`crate::Header::compression_size`]). `table` holds at least [`chunk_table_len`] bytes from the start of the
    /// resource; bytes past that are ignored. Where the resource lies in the file is not checked here.
    ///
    /// # Errors
    /// [`Error::UnknownResourceFlags`]; [`Error::ResourceSizeMismatch`] for a resource that is not flagged compressed,
    /// or one that expands to nothing but stores bytes; [`Error::CompressionNotDeclared`],
    /// [`Error::LzxUnsupported`] or [`Error::ChunkSizeUnsupported`] for what the header names; and the errors of
    /// [`ChunkTable::new`].
    pub fn new(
        res: &ResourceHeader,
        compression: Compression,
        chunk_size: u32,
        table: &'t [u8],
    ) -> Result<Self, Error> {
        check_flags(res)?;
        if !res.is_compressed() {
            return Err(Error::ResourceSizeMismatch);
        }
        match compression {
            Compression::Xpress => {}
            Compression::Lzx => return Err(Error::LzxUnsupported),
            Compression::None => return Err(Error::CompressionNotDeclared),
        }
        if u64::from(chunk_size) != CHUNK_SIZE {
            return Err(Error::ChunkSizeUnsupported);
        }
        // What an empty compressed resource looks like is not stated; only one that stores nothing is accepted.
        if res.original_size() == 0 && res.size() != 0 {
            return Err(Error::ResourceSizeMismatch);
        }
        Ok(Self {
            table: ChunkTable::new(table, res.size(), res.original_size())?,
        })
    }

    /// Number of chunks.
    #[must_use]
    pub const fn chunk_count(&self) -> u64 {
        self.table.chunk_count()
    }

    /// Where chunk `index` is.
    ///
    /// # Errors
    /// [`Error::ChunkIndexOutOfRange`] past the last chunk; [`Error::ChunkStoredTooLong`] when the chunk is stored
    /// longer than it expands to, which a writer that keeps unshrunk chunks raw would never do (unverified).
    pub fn chunk(&self, index: u64) -> Result<Chunk, Error> {
        let (Some((start, end)), Some(len)) = (
            self.table.chunk_range(index),
            self.table.uncompressed_len(index),
        ) else {
            return Err(Error::ChunkIndexOutOfRange);
        };
        // The table was validated, so end >= start.
        let stored_len = end - start;
        if stored_len > len {
            return Err(Error::ChunkStoredTooLong);
        }
        // Both are at most 32768.
        #[allow(clippy::cast_possible_truncation)]
        Ok(Chunk {
            offset: start,
            stored_len: stored_len as usize,
            len: len as usize,
        })
    }

    /// Expand chunk `index` from its stored bytes into the start of `output`, returning the bytes written, which is
    /// always the chunk's [`Chunk::len`]. On an error the contents of `output` are unspecified.
    ///
    /// # Errors
    /// Those of [`ChunkedResource::chunk`]; [`Error::ResourceSizeMismatch`] when `stored` is not exactly
    /// [`Chunk::stored_len`] bytes; [`Error::OutputTooSmall`] when `output` is shorter than [`Chunk::len`]; and the
    /// errors of [`xpress::decompress`].
    pub fn decompress_chunk(
        &self,
        index: u64,
        stored: &[u8],
        output: &mut [u8],
    ) -> Result<usize, Error> {
        let chunk = self.chunk(index)?;
        if stored.len() != chunk.stored_len {
            return Err(Error::ResourceSizeMismatch);
        }
        let out = output.get_mut(..chunk.len).ok_or(Error::OutputTooSmall)?;
        if chunk_is_stored_raw(chunk.stored_len, chunk.len) {
            out.copy_from_slice(stored);
        } else {
            // Succeeds only when the stream fills `out` exactly.
            xpress::decompress(stored, out)?;
        }
        Ok(chunk.len)
    }
}

/// Read the resource `res` of the file held in `source` into the start of `output`, returning its original size.
///
/// `compression` and `chunk_size` are the header's ([`crate::Header::compression`] and
/// [`crate::Header::compression_size`]); they matter only for a resource flagged compressed. The hash is not checked:
/// compare [`crate::sha1::sha1`] of the result with the lookup entry's. Nothing past the returned length is written,
/// and on an error the contents of `output` are unspecified.
///
/// # Errors
/// [`Error::UnknownResourceFlags`]; [`Error::OutputTooSmall`], before any data is read;
/// [`Error::ResourceOutOfBounds`]; [`Error::ResourceSizeMismatch`] for an uncompressed resource whose sizes differ;
/// and for a compressed one the errors of [`ChunkedResource::new`] and [`ChunkedResource::decompress_chunk`].
pub fn read_resource(
    source: &[u8],
    res: &ResourceHeader,
    compression: Compression,
    chunk_size: u32,
    output: &mut [u8],
) -> Result<usize, Error> {
    check_flags(res)?;
    let original = usize::try_from(res.original_size()).map_err(|_| Error::OutputTooSmall)?;
    let output = output.get_mut(..original).ok_or(Error::OutputTooSmall)?;
    if !res.is_compressed() {
        output.copy_from_slice(res.uncompressed_bytes(source)?);
        return Ok(original);
    }
    res.check_range(source.len() as u64, res.original_size())?;
    // In range of the source, so both fit usize.
    #[allow(clippy::cast_possible_truncation)]
    let data = &source[res.offset() as usize..][..res.size() as usize];
    let chunked = ChunkedResource::new(res, compression, chunk_size, data)?;
    let mut done = 0;
    // The count follows from the original size, which the output buffer bounds.
    for index in 0..chunked.chunk_count() {
        let chunk = chunked.chunk(index)?;
        // The table was validated against the stored size, so the chunk is inside `data`.
        #[allow(clippy::cast_possible_truncation)]
        let stored = &data[chunk.offset as usize..][..chunk.stored_len];
        done += chunked.decompress_chunk(index, stored, &mut output[done..])?;
    }
    Ok(done)
}
