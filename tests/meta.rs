//! The metadata resource (wim.meta.*).
//!
//! Every test here is an `#[ignore]` stub: the row named in its reason is not built (ROADMAP.md).
//! Fill a stub in when its row is built; never delete it.

#[test]
#[ignore = "wim.meta.security: not built"]
fn security_block_overrun_is_refused() {}

#[test]
#[ignore = "wim.meta.security: not built"]
fn root_follows_the_rounded_security_block() {}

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
