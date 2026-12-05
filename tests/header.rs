//! The WIM header (paper "WIM Header"; wim.hdr.*).
//!
//! Every test here is an `#[ignore]` stub: the row named in its reason is not built (ROADMAP.md).
//! Fill a stub in when its row is built; never delete it.

#[test]
#[ignore = "wim.hdr.magic: not built"]
fn wrong_magic_is_rejected() {}

#[test]
#[ignore = "wim.hdr.magic: not built"]
fn short_file_is_rejected() {}

#[test]
#[ignore = "wim.hdr.size: not built"]
fn header_length_is_208() {}

#[test]
#[ignore = "wim.hdr.size: not built"]
fn cbsize_below_208_is_refused() {}

#[test]
#[ignore = "wim.hdr.version: not built"]
fn version_is_reported_not_interpreted() {}

#[test]
#[ignore = "wim.hdr.flags: not built"]
fn compression_bit_without_compression_flag_refused() {}

#[test]
#[ignore = "wim.hdr.flags: not built"]
fn unknown_compression_bit_refused() {}

#[test]
#[ignore = "wim.hdr.chunk: not built"]
fn chunk_size_field_agrees_with_a_real_image() {}

#[test]
#[ignore = "wim.hdr.parts: not built"]
fn part_number_outside_total_is_refused() {}

#[test]
#[ignore = "wim.hdr.parts: not built"]
fn boot_index_past_image_count_is_refused() {}

#[test]
#[ignore = "wim.hdr.parts: not built"]
fn guid_is_kept_as_bytes() {}
