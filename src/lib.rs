//! Read-only, sans-I/O reader for Windows Imaging (WIM) files.
//!
//! Layouts come from the October 2007 paper and are recorded, with what is read, derived or unverified, in
//! `docs/sources.md`. One real XPRESS image has confirmed part of it;
//! the rest is unverified (`ROADMAP.md`, `wim.spec.realimage`).
//! The core does no I/O: the caller supplies bytes.
#![no_std]
#![doc = include_str!("../README.md")]

mod error;
mod header;
mod lookup;
mod resource;

pub mod chunks;
pub mod compressed;
pub mod integrity;
pub mod lzx;
pub mod metadata;
pub mod security;
pub mod sha1;
pub mod split;
pub mod xml;
pub mod xpress;

pub use error::Error;
pub use header::{Compression, Flags, HEADER_LEN, Header, MAX_IMAGE_COUNT};
pub use lookup::{LOOKUP_ENTRY_LEN, LookupEntry, LookupTable};
pub use resource::{RESOURCE_HEADER_LEN, ResourceHeader};

/// The name of this crate, as Cargo knows it.
#[must_use]
pub const fn name() -> &'static str {
    env!("CARGO_PKG_NAME")
}

#[cfg(test)]
mod tests {
    #[test]
    fn name_is_the_package_name() {
        assert_eq!(super::name(), "wimkit");
    }
}
