//! Split sets (wim.split).
//!
//! Headers are built with the public parser from hand-built bytes (`tests/common`); none is a real capture. The GUID
//! stub stays ignored: the paper does not say whether the GUID matches across parts.

mod common;

use common::{header, put16, reshdr};
use wimkit::split::{Location, PartInfo, same_guid, validate_set};
use wimkit::{Error, Header, LOOKUP_ENTRY_LEN, LookupEntry};

fn part(number: u16, total: u16, guid: u8) -> Header {
    let mut h = header();
    put16(&mut h, 40, number);
    put16(&mut h, 42, total);
    h[24..40].copy_from_slice(&[guid; 16]);
    Header::parse(&h).unwrap()
}

fn entry_in_part(part_number: u16) -> LookupEntry {
    let mut e = [0u8; LOOKUP_ENTRY_LEN];
    e[..24].copy_from_slice(&reshdr(10, 0, 100, 10));
    put16(&mut e, 24, part_number);
    LookupEntry::parse(&e)
}

#[test]
fn resource_in_other_part_is_reported() {
    let info = PartInfo::from_header(&part(2, 3, 1));
    assert_eq!(info.locate(&entry_in_part(2)), Ok(Location::ThisPart));
    assert_eq!(info.locate(&entry_in_part(1)), Ok(Location::OtherPart(1)));
    assert_eq!(info.locate(&entry_in_part(3)), Ok(Location::OtherPart(3)));
}

#[test]
fn resource_part_outside_the_set_is_an_error() {
    let info = PartInfo::from_header(&part(2, 3, 1));
    assert_eq!(
        info.locate(&entry_in_part(0)),
        Err(Error::ResourcePartOutOfRange)
    );
    assert_eq!(
        info.locate(&entry_in_part(4)),
        Err(Error::ResourcePartOutOfRange)
    );
    assert_eq!(
        info.locate(&entry_in_part(u16::MAX)),
        Err(Error::ResourcePartOutOfRange)
    );
    // The last valid number is the total itself.
    assert_eq!(info.locate(&entry_in_part(3)), Ok(Location::OtherPart(3)));
}

#[test]
fn part_info_reports_numbers_and_whether_the_set_is_split() {
    let one = PartInfo::from_header(&part(1, 1, 1));
    assert!(!one.is_split());
    assert_eq!((one.part_number, one.total_parts), (1, 1));
    let two = PartInfo::from_header(&part(2, 2, 1));
    assert!(two.is_split());
    assert_eq!((two.part_number, two.total_parts), (2, 2));
}

#[test]
fn a_complete_set_in_any_order_is_valid() {
    let set = [part(3, 3, 1), part(1, 3, 1), part(2, 3, 1)];
    assert_eq!(validate_set(&set), Ok(()));
    assert_eq!(validate_set(&[part(1, 1, 1)]), Ok(()));
}

#[test]
fn differing_totals_are_refused() {
    let set = [part(1, 2, 1), part(2, 3, 1)];
    assert_eq!(validate_set(&set), Err(Error::SplitTotalPartsDiffer));
    // The smaller total second must be caught too.
    let set = [part(2, 3, 1), part(1, 2, 1)];
    assert_eq!(validate_set(&set), Err(Error::SplitTotalPartsDiffer));
}

#[test]
fn a_repeated_part_number_is_refused() {
    let set = [part(1, 3, 1), part(2, 3, 1), part(2, 3, 1)];
    assert_eq!(validate_set(&set), Err(Error::SplitPartRepeated));
}

#[test]
fn a_missing_part_or_an_empty_set_is_refused() {
    let set = [part(1, 3, 1), part(3, 3, 1)];
    assert_eq!(validate_set(&set), Err(Error::SplitPartMissing));
    assert_eq!(validate_set(&[part(2, 2, 1)]), Err(Error::SplitPartMissing));
    assert_eq!(validate_set(&[]), Err(Error::SplitPartMissing));
}

#[test]
fn more_headers_than_parts_is_refused() {
    let set = [part(1, 1, 1), part(1, 1, 1)];
    assert_eq!(validate_set(&set), Err(Error::SplitPartRepeated));
}

#[test]
fn guid_is_exposed_and_never_enforced() {
    let same = [part(1, 2, 7), part(2, 2, 7)];
    let differ = [part(1, 2, 7), part(2, 2, 8)];
    assert!(same_guid(&same));
    assert!(!same_guid(&differ));
    assert!(same_guid(&[]));
    assert!(same_guid(&same[..1]));
    // The set is still valid when the GUIDs differ: the paper does not make them equal.
    assert_eq!(validate_set(&differ), Ok(()));
    // A difference anywhere in the slice is seen, not only between the first two.
    let third = [part(1, 3, 7), part(2, 3, 7), part(3, 3, 9)];
    assert!(!same_guid(&third));
    // A difference in the last byte only is seen too.
    let mut tail = part(2, 2, 7);
    tail.guid[15] = 8;
    assert!(!same_guid(&[part(1, 2, 7), tail]));
}

#[test]
#[ignore = "wim.split: needs a real split set (wim.spec.realimage): the paper does not say whether the GUID matches across parts"]
fn part_guid_rule_agrees_with_a_real_image() {}
