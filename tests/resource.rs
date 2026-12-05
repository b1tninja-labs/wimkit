//! Resource headers and uncompressed resources (wim.res.*).
//!
//! Every test here is an `#[ignore]` stub: the row named in its reason is not built (ROADMAP.md).
//! Fill a stub in when its row is built; never delete it.

#[test]
#[ignore = "wim.res.entry: not built"]
fn size_and_flags_split_the_first_word() {}

#[test]
#[ignore = "wim.res.entry: not built"]
fn unknown_flag_bits_are_reported() {}

#[test]
#[ignore = "wim.res.range: not built"]
fn offset_plus_size_overflow_is_refused() {}

#[test]
#[ignore = "wim.res.range: not built"]
fn range_past_end_is_refused() {}

#[test]
#[ignore = "wim.res.uncompressed: not built"]
fn uncompressed_resource_round_trips() {}

#[test]
#[ignore = "wim.res.uncompressed: not built"]
fn verification_catches_a_flipped_byte() {}
