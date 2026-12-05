//! The metadata resource (wim.meta.*).
//!
//! Every test here is an `#[ignore]` stub: the row named in its reason is not built (ROADMAP.md).
//! Fill a stub in when its row is built; never delete it.

use wimkit::Error;
use wimkit::security::{SecurityBlock, round_up_to_root_alignment};

/// A security block laid out as the paper describes (total length counts head, table and descriptors; that is the
/// crate's unverified assumption), followed by `tail` bytes.
fn block(lengths: &[u64], descriptors: &[&[u8]], tail: &[u8]) -> Vec<u8> {
    let body: usize = descriptors.iter().map(|d| d.len()).sum();
    let total = 8 + 8 * lengths.len() + body;
    let mut v = Vec::new();
    v.extend_from_slice(&u32::try_from(total).unwrap().to_le_bytes());
    v.extend_from_slice(&u32::try_from(lengths.len()).unwrap().to_le_bytes());
    for l in lengths {
        v.extend_from_slice(&l.to_le_bytes());
    }
    for d in descriptors {
        v.extend_from_slice(d);
    }
    v.extend_from_slice(tail);
    v
}

fn raw(total: u32, n: u32, lengths: &[u64], body: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(&total.to_le_bytes());
    v.extend_from_slice(&n.to_le_bytes());
    for l in lengths {
        v.extend_from_slice(&l.to_le_bytes());
    }
    v.extend_from_slice(body);
    v
}

#[test]
fn security_block_overrun_is_refused() {
    // fewer than eight bytes
    assert_eq!(SecurityBlock::parse(&[0; 7]), Err(Error::TooShort));
    assert_eq!(SecurityBlock::parse(&[]), Err(Error::TooShort));
    // total length below head plus table: 2 entries need 24 bytes
    let v = raw(23, 2, &[0, 0], &[]);
    assert_eq!(
        SecurityBlock::parse(&v),
        Err(Error::SecurityLengthBelowTable)
    );
    // total length below the head itself
    assert_eq!(
        SecurityBlock::parse(&raw(7, 0, &[], &[])),
        Err(Error::SecurityLengthBelowTable)
    );
    // an entry count that would overflow 32-bit arithmetic is refused without allocating or looping
    let v = raw(64, u32::MAX, &[], &[0; 56]);
    assert_eq!(
        SecurityBlock::parse(&v),
        Err(Error::SecurityLengthBelowTable)
    );
    // total length past the bytes supplied, by one
    let mut v = block(&[4], &[&[1, 2, 3, 4]], &[]);
    v.pop();
    assert_eq!(
        SecurityBlock::parse(&v),
        Err(Error::SecurityLengthPastInput)
    );
    // total length u32::MAX with few bytes
    assert_eq!(
        SecurityBlock::parse(&raw(u32::MAX, 0, &[], &[])),
        Err(Error::SecurityLengthPastInput)
    );
    // descriptor lengths sum to one more than the room
    let v = raw(8 + 16 + 5, 2, &[3, 3], &[0; 5]);
    assert_eq!(
        SecurityBlock::parse(&v),
        Err(Error::SecurityDescriptorsOverrun)
    );
    // one length alone larger than the room
    let v = raw(8 + 8 + 4, 1, &[5], &[0; 4]);
    assert_eq!(
        SecurityBlock::parse(&v),
        Err(Error::SecurityDescriptorsOverrun)
    );
    // a length near u64::MAX makes the sum overflow
    let v = raw(8 + 16 + 4, 2, &[u64::MAX, 2], &[0; 4]);
    assert_eq!(
        SecurityBlock::parse(&v),
        Err(Error::SecurityDescriptorsOverrun)
    );
    // exactly filling the room is accepted
    let v = raw(8 + 16 + 5, 2, &[3, 2], &[0; 5]);
    assert!(SecurityBlock::parse(&v).is_ok());
}

#[test]
fn root_follows_the_rounded_security_block() {
    // empty: total 8, no entries
    let v = block(&[], &[], &[0xEE; 16]);
    let b = SecurityBlock::parse(&v).unwrap();
    assert_eq!((b.total_length(), b.num_entries()), (8, 0));
    assert_eq!(b.root_offset(), Some(8));
    assert_eq!(b.descriptors().count(), 0);
    // one 5-byte descriptor: 8 + 8 + 5 = 21 rounds to 24
    let v = block(&[5], &[&[1, 2, 3, 4, 5]], &[0xEE; 8]);
    let b = SecurityBlock::parse(&v).unwrap();
    assert_eq!(b.total_length(), 21);
    assert_eq!(b.root_offset(), Some(24));
    // already a multiple of 8 stays: 8 + 8 + 8 = 24
    let v = block(&[8], &[&[9; 8]], &[]);
    assert_eq!(SecurityBlock::parse(&v).unwrap().root_offset(), Some(24));
    // one past a multiple of 8 goes up by seven: 8 + 8 + 1 = 17
    let v = block(&[1], &[&[9]], &[]);
    assert_eq!(SecurityBlock::parse(&v).unwrap().root_offset(), Some(24));
    // the rounding function alone
    assert_eq!(round_up_to_root_alignment(0), Some(0));
    assert_eq!(round_up_to_root_alignment(1), Some(8));
    assert_eq!(round_up_to_root_alignment(8), Some(8));
    assert_eq!(round_up_to_root_alignment(9), Some(16));
    assert_eq!(round_up_to_root_alignment(u64::MAX), None);
}

#[test]
fn descriptors_come_back_in_order_with_exact_bounds() {
    let v = block(
        &[3, 0, 4, 1],
        &[&[1, 2, 3], &[], &[4, 5, 6, 7], &[8]],
        &[0xEE; 3],
    );
    let b = SecurityBlock::parse(&v).unwrap();
    assert_eq!(b.num_entries(), 4);
    let got: Vec<&[u8]> = b.descriptors().map(Result::unwrap).collect();
    let want: Vec<&[u8]> = vec![&[1, 2, 3], &[], &[4, 5, 6, 7], &[8]];
    assert_eq!(got, want);
    // bytes after total_length are not part of the block
    let last = b.descriptors().last().unwrap().unwrap();
    assert_eq!(last, &[8]);
}

#[test]
fn surplus_inside_total_length_is_ignored() {
    // lengths sum to 2 but the block holds 6 descriptor bytes
    let v = raw(8 + 8 + 6, 1, &[2], &[1, 2, 3, 4, 5, 6]);
    let b = SecurityBlock::parse(&v).unwrap();
    let got: Vec<&[u8]> = b.descriptors().map(Result::unwrap).collect();
    assert_eq!(got, vec![&[1u8, 2][..]]);
}

#[test]
fn many_entries_are_bounded_by_the_input() {
    // 1000 empty descriptors parse without any allocation sized by the count
    let lengths = vec![0u64; 1000];
    let v = block(&lengths, &[], &[]);
    let b = SecurityBlock::parse(&v).unwrap();
    assert_eq!(b.descriptors().count(), 1000);
}

#[test]
#[ignore = "wim.meta.dirent: not built"]
fn base_size_agrees_with_a_real_image() {}

#[test]
#[ignore = "wim.meta.dirent: not built"]
fn entry_length_below_base_is_refused() {}

#[test]
#[ignore = "wim.meta.streams: not built"]
fn stream_count_past_resource_is_refused() {}

#[test]
#[ignore = "wim.meta.streams: not built"]
fn unnamed_stream_rule_agrees_with_a_real_image() {}

#[test]
#[ignore = "wim.meta.walk: not built"]
fn directory_loop_is_refused() {}

#[test]
#[ignore = "wim.meta.walk: not built"]
fn missing_end_marker_is_refused() {}

#[test]
#[ignore = "wim.meta.walk: not built"]
fn depth_cap_is_enforced() {}

#[test]
#[ignore = "wim.meta.names: not built"]
fn odd_name_length_is_refused() {}

#[test]
#[ignore = "wim.meta.names: not built"]
fn name_with_separator_is_reported() {}

#[test]
#[ignore = "wim.meta.attrs: not built"]
fn reparse_union_selected_by_attribute() {}

#[test]
#[ignore = "wim.meta.attrs: not built"]
fn times_are_raw_values() {}
