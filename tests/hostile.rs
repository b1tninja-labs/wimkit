//! Hostile-input suite (wim.hostile.*).
//!
//! Every test here is an `#[ignore]` stub: the row named in its reason is not built (ROADMAP.md).
//! Fill a stub in when its row is built; never delete it.

#[test]
#[ignore = "wim.hostile.alloc: not built"]
fn crafted_counts_never_allocate_unbounded() {}

#[test]
#[ignore = "wim.hostile.alloc: not built"]
fn huge_original_size_does_not_size_the_chunk_table() {}

#[test]
#[ignore = "wim.hostile.truncate: not built"]
fn truncation_and_bitflip_sweep_never_panics() {}
