//! Reading the data of one resource, stored or XPRESS-compressed, in bounded pieces, and the metadata resource of an
//! image. Nothing here sizes a buffer from a length the file claims before that length is checked against a cap.

use std::io::{Read, Seek, SeekFrom};

use wimkit::compressed::{ChunkedResource, MAX_CHUNK_LEN, chunk_table_len};
use wimkit::sha1::sha1;
use wimkit::split::{Location, PartInfo};
use wimkit::{Error, LookupEntry, LookupTable};

use crate::common::{Failure, MAX_RESOURCE, Wim, read_range};

/// The piece size for a resource stored as it is.
const PIECE: usize = 64 * 1024;

/// The largest metadata resource (decompressed) read into memory (64 MiB).
pub const MAX_METADATA: u64 = 64 << 20;

/// A library error from reading a resource: what this tool does not support is told apart from damage.
fn resource_error(e: Error) -> Failure {
    match e {
        Error::LzxUnsupported | Error::UnknownResourceFlags | Error::ChunkSizeUnsupported => {
            Failure::Unsupported(e.to_string())
        }
        _ => Failure::Invalid(e.to_string()),
    }
}

/// Give the data of `entry`'s resource to `sink`, in order. A stored resource comes in 64 KiB pieces; an XPRESS one
/// chunk by chunk through two 32 KiB buffers. The SHA-1 is the caller's business.
pub fn for_each_piece(
    wim: &mut Wim,
    entry: &LookupEntry,
    mut sink: impl FnMut(&[u8]) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let res = entry.resource;
    if res.unknown_flags() != 0 {
        return Err(Failure::Unsupported(
            "the resource has unknown flags (solid, perhaps), which are not supported".into(),
        ));
    }
    // A part number outside the set the header names is a broken file (exit 2), not another part (exit 5).
    match PartInfo::from_header(&wim.header).locate(entry) {
        Ok(Location::ThisPart) => {}
        Ok(Location::OtherPart(_)) => {
            return Err(Failure::Unsupported(
                "the resource is in another part of a split set; open that part".into(),
            ));
        }
        Err(e) => return Err(Failure::Invalid(e.to_string())),
    }
    if res.check_range(wim.len, u64::MAX).is_err() {
        return Err(Failure::Invalid(
            "the resource lies outside the file".into(),
        ));
    }
    if !res.is_compressed() {
        if res.size() != res.original_size() {
            return Err(Failure::Invalid(
                "stored size differs from the original size".into(),
            ));
        }
        wim.file.seek(SeekFrom::Start(res.offset()))?;
        let mut buf = vec![0u8; PIECE];
        let mut remaining = res.size();
        while remaining > 0 {
            let want = usize::try_from(remaining.min(PIECE as u64)).unwrap_or(PIECE);
            wim.file.read_exact(&mut buf[..want])?;
            sink(&buf[..want])?;
            remaining -= want as u64;
        }
        return Ok(());
    }
    let table_len = chunk_table_len(&res).map_err(resource_error)?;
    if table_len > MAX_RESOURCE {
        return Err(Failure::Limit(format!(
            "the chunk table is {table_len} bytes, above {MAX_RESOURCE}"
        )));
    }
    let table = read_range(&mut wim.file, res.offset(), table_len, wim.len)?;
    let chunked = ChunkedResource::new(
        &res,
        wim.header.compression,
        wim.header.compression_size,
        &table,
    )
    .map_err(resource_error)?;
    let mut stored = vec![0u8; MAX_CHUNK_LEN];
    let mut output = vec![0u8; MAX_CHUNK_LEN];
    for index in 0..chunked.chunk_count() {
        // `chunk` bounds the stored length by 32 KiB and the table by the resource, which is inside the file.
        let chunk = chunked.chunk(index).map_err(resource_error)?;
        wim.file
            .seek(SeekFrom::Start(res.offset() + chunk.offset))?;
        let stored = &mut stored[..chunk.stored_len];
        wim.file.read_exact(stored)?;
        let n = chunked
            .decompress_chunk(index, stored, &mut output)
            .map_err(resource_error)?;
        sink(&output[..n])?;
    }
    Ok(())
}

/// The decompressed metadata resource of image `image` (from 1), checked against the lookup entry's SHA-1. Image N is
/// taken to be the Nth metadata entry in table order (**unverified** for more than one image).
pub fn metadata_of(
    wim: &mut Wim,
    table: &LookupTable<'_>,
    image: usize,
) -> Result<Vec<u8>, Failure> {
    let entry = image
        .checked_sub(1)
        .and_then(|n| table.metadata_entries().nth(n))
        .ok_or_else(|| Failure::Invalid(format!("there is no image {image}")))?;
    let original = entry.resource.original_size();
    if original > MAX_METADATA {
        return Err(Failure::Limit(format!(
            "the metadata resource is {original} bytes, above {MAX_METADATA}"
        )));
    }
    let mut bytes = Vec::new();
    for_each_piece(wim, &entry, |piece| {
        bytes.extend_from_slice(piece);
        Ok(())
    })?;
    if sha1(&bytes) != entry.hash {
        return Err(Failure::Invalid(
            "the metadata resource does not match its SHA-1 in the lookup table".into(),
        ));
    }
    Ok(bytes)
}
