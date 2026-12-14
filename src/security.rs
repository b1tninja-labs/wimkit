//! The security block at the start of a metadata resource (`wim.meta.security`).
//!
//! Layout, from the paper's "Security Data" and the metadata figure (`docs/sources.md` "Metadata resource"):
//! `dwTotalLength` (4 bytes), `dwNumEntries` (4), `dwNumEntries` 8-byte descriptor lengths, then the descriptors
//! back to back. Little-endian is assumed (the paper states no byte order).
//!
//! Choices the paper leaves open. One real image agrees with the first two readings (`docs/sources.md`, "Real
//! image observed"); the empty case below has not been seen:
//!
//! - `dwTotalLength` counts the 8-byte head, the length table and the descriptors. The paper says only "the total
//!   length of the table". What it is for an image with no descriptors is not stated; 8 (head only) is accepted and
//!   any larger value is accepted too, the surplus being ignored.
//! - The root directory entry starts at `dwTotalLength` rounded up to a multiple of 8
//!   ([`round_up_to_root_alignment`]). The paper says both "quad-aligned" and "four-byte aligned"; `wimwire` uses 8.
//!
//! Descriptors are returned as bytes and never parsed. No allocation depends on the entry count: the count is
//! bounded by the bytes supplied before anything iterates over it.
use crate::Error;

/// Bytes in the fixed head: `dwTotalLength` and `dwNumEntries`.
const HEAD_LEN: usize = 8;
/// Bytes in one descriptor length.
const ENTRY_LEN: usize = 8;
/// The alignment this crate assumes for the root directory entry. **Unverified**; see the module notes.
const ROOT_ALIGNMENT: u64 = 8;

/// Round `n` up to the root entry's alignment, or `None` on overflow. The only place the rounding is written.
#[must_use]
pub const fn round_up_to_root_alignment(n: u64) -> Option<u64> {
    match n.checked_add(ROOT_ALIGNMENT - 1) {
        Some(sum) => Some(sum & !(ROOT_ALIGNMENT - 1)),
        None => None,
    }
}

fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let chunk = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(chunk.try_into().ok()?))
}

fn le_u64(bytes: &[u8], at: usize) -> Option<u64> {
    let chunk = bytes.get(at..at.checked_add(8)?)?;
    Some(u64::from_le_bytes(chunk.try_into().ok()?))
}

/// A parsed security block, borrowing the metadata resource's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecurityBlock<'a> {
    total_length: u32,
    num_entries: u32,
    /// The `8 * num_entries` bytes of descriptor lengths.
    table: &'a [u8],
    /// The bytes after the table, up to `total_length`.
    descriptors: &'a [u8],
}

impl<'a> SecurityBlock<'a> {
    /// Check and decode the security block at the start of `bytes` (an uncompressed metadata resource).
    ///
    /// Refused: fewer than 8 bytes; a total length below the head plus the length table; a total length past
    /// `bytes`; descriptor lengths whose sum is more than the room after the table.
    ///
    /// # Errors
    /// [`Error::TooShort`], [`Error::SecurityLengthBelowTable`], [`Error::SecurityLengthPastInput`] or
    /// [`Error::SecurityDescriptorsOverrun`].
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        let total_length = le_u32(bytes, 0).ok_or(Error::TooShort)?;
        let num_entries = le_u32(bytes, 4).ok_or(Error::TooShort)?;
        // u64 so that 8 * u32::MAX + 8 cannot overflow on any target.
        let table_len = u64::from(num_entries)
            .checked_mul(ENTRY_LEN as u64)
            .ok_or(Error::SecurityLengthBelowTable)?;
        let table_end = table_len
            .checked_add(HEAD_LEN as u64)
            .ok_or(Error::SecurityLengthBelowTable)?;
        if u64::from(total_length) < table_end {
            return Err(Error::SecurityLengthBelowTable);
        }
        let total = usize::try_from(total_length).map_err(|_| Error::SecurityLengthPastInput)?;
        let block = bytes.get(..total).ok_or(Error::SecurityLengthPastInput)?;
        // table_end <= total_length <= bytes.len(), so it fits usize and the count is bounded by the input.
        let table_end = usize::try_from(table_end).map_err(|_| Error::SecurityLengthPastInput)?;
        let table = &block[HEAD_LEN..table_end];
        let descriptors = &block[table_end..];
        let mut sum: u64 = 0;
        for chunk in table.chunks_exact(ENTRY_LEN) {
            let len = le_u64(chunk, 0).ok_or(Error::TooShort)?;
            sum = sum
                .checked_add(len)
                .ok_or(Error::SecurityDescriptorsOverrun)?;
            if sum > descriptors.len() as u64 {
                return Err(Error::SecurityDescriptorsOverrun);
            }
        }
        Ok(Self {
            total_length,
            num_entries,
            table,
            descriptors,
        })
    }

    /// The `dwTotalLength` field as stored.
    #[must_use]
    pub const fn total_length(&self) -> u32 {
        self.total_length
    }

    /// The `dwNumEntries` field as stored: the number of security descriptors.
    #[must_use]
    pub const fn num_entries(&self) -> u32 {
        self.num_entries
    }

    /// Where the root directory entry starts, from the start of the metadata resource: the total length rounded up
    /// to a multiple of 8. **Unverified** (module notes). `None` only if the value does not fit `usize`. The caller
    /// checks it against the resource length before reading there.
    #[must_use]
    pub fn root_offset(&self) -> Option<usize> {
        usize::try_from(round_up_to_root_alignment(u64::from(self.total_length))?).ok()
    }

    /// The descriptors in order, as raw bytes. Never allocates.
    #[must_use]
    pub const fn descriptors(&self) -> Descriptors<'a> {
        Descriptors {
            table: self.table,
            rest: self.descriptors,
        }
    }
}

/// Iterator over the raw descriptors of a [`SecurityBlock`].
#[derive(Clone, Debug)]
pub struct Descriptors<'a> {
    table: &'a [u8],
    rest: &'a [u8],
}

impl<'a> Iterator for Descriptors<'a> {
    type Item = Result<&'a [u8], Error>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.table.len() < ENTRY_LEN {
            return None;
        }
        let (entry, table) = self.table.split_at(ENTRY_LEN);
        self.table = table;
        let item = le_u64(entry, 0)
            .and_then(|len| usize::try_from(len).ok())
            .filter(|&len| len <= self.rest.len())
            .map(|len| {
                let (descriptor, rest) = self.rest.split_at(len);
                self.rest = rest;
                descriptor
            })
            .ok_or(Error::SecurityDescriptorsOverrun);
        if item.is_err() {
            // Stop after the first failure rather than yield descriptors from a misread offset.
            self.table = &[];
        }
        Some(item)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, Some(self.table.len() / ENTRY_LEN))
    }
}
