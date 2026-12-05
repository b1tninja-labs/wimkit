//! Split (spanned) sets (`wim.split`): bookkeeping only.
//!
//! A `.swm` set is several files. The header carries `usPartNumber` and `usTotalParts`, and each lookup entry carries
//! the part number that holds its resource (paper, "Split (Spanned) WIM"; `docs/sources.md`). This module says which
//! part a resource lives in and whether a set of headers the caller collected is consistent. It reads no file and
//! guesses no file name: the caller finds the other parts and supplies each one itself.
//!
//! **Not settled.** The paper does not say whether `gWIMGuid` is equal across the parts, so no function here refuses
//! a set for differing GUIDs; [`same_guid`] only reports it. The meaning of the spanned flag on a resource is also
//! unstated. The row stays open until a real split set answers both (`wim.spec.realimage`).

use crate::{Error, Header, LookupEntry};

/// Which part of a set a file is, taken from its header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartInfo {
    /// This part's number, from 1.
    pub part_number: u16,
    /// The number of parts in the set.
    pub total_parts: u16,
}

/// Where a resource lives relative to the part being read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Location {
    /// In the part being read.
    ThisPart,
    /// In another part of the set, which the caller must supply.
    OtherPart(u16),
}

impl PartInfo {
    /// The part and total a parsed header names. [`Header::parse`] has already checked that the part number is
    /// between 1 and the total.
    #[must_use]
    pub const fn from_header(header: &Header) -> Self {
        Self {
            part_number: header.part_number,
            total_parts: header.total_parts,
        }
    }

    /// Whether the set has more than one part.
    #[must_use]
    pub const fn is_split(&self) -> bool {
        self.total_parts > 1
    }

    /// Where the resource a lookup entry describes lives.
    ///
    /// # Errors
    /// [`Error::ResourcePartOutOfRange`] when the entry's part number is zero or above the total.
    pub const fn locate(&self, entry: &LookupEntry) -> Result<Location, Error> {
        let n = entry.part_number;
        if n == 0 || n > self.total_parts {
            return Err(Error::ResourcePartOutOfRange);
        }
        if n == self.part_number {
            Ok(Location::ThisPart)
        } else {
            Ok(Location::OtherPart(n))
        }
    }
}

/// Check that headers the caller gathered form one complete set: the same part total in each, no part number twice,
/// and every part from 1 to the total present. The slice may be in any order. Nothing is allocated.
///
/// The GUID is not compared; see [`same_guid`].
///
/// # Errors
/// [`Error::SplitTotalPartsDiffer`], [`Error::SplitPartRepeated`], or [`Error::SplitPartMissing`] (also for an
/// empty slice), checked in that order.
pub fn validate_set(headers: &[Header]) -> Result<(), Error> {
    let Some(first) = headers.first() else {
        return Err(Error::SplitPartMissing);
    };
    let total = first.total_parts;
    if headers.iter().any(|h| h.total_parts != total) {
        return Err(Error::SplitTotalPartsDiffer);
    }
    for (i, h) in headers.iter().enumerate() {
        if headers[..i].iter().any(|p| p.part_number == h.part_number) {
            return Err(Error::SplitPartRepeated);
        }
    }
    // Each header's number is already within 1..=total (Header::parse) and the numbers are distinct, so a full
    // count means every part is present.
    if headers.len() != usize::from(total) {
        return Err(Error::SplitPartMissing);
    }
    Ok(())
}

/// Whether every header carries the same GUID bytes (true for an empty or one-element slice). The paper does not say
/// the GUID must match across parts, so [`validate_set`] does not enforce it.
#[must_use]
pub fn same_guid(headers: &[Header]) -> bool {
    headers.windows(2).all(|w| w[0].guid == w[1].guid)
}
