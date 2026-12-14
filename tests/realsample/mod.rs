//! The one real image seen so far (`docs/sources.md` "Real image observed"). It is Microsoft's file and is never
//! committed: it is read from `WIMKIT_SAMPLE` or a local path, and the tests that need it skip when it is absent.

#![allow(dead_code)]

use wimkit::{Header, LookupEntry, LookupTable};

const DEFAULT_PATH: &str = r"D:\data\wim-samples\drtm-4fcb5cbd7f45.wim";

/// The whole file, or `None` (with a note) when there is no sample.
pub fn file() -> Option<Vec<u8>> {
    let path = std::env::var("WIMKIT_SAMPLE").unwrap_or_else(|_| DEFAULT_PATH.to_owned());
    match std::fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("skipped: no sample WIM at {path}");
            None
        }
        Err(error) => panic!("cannot read {path}: {error}"),
    }
}

/// The lookup table of `file`.
pub fn lookup(file: &[u8]) -> LookupTable<'_> {
    let header = Header::parse(file).unwrap();
    LookupTable::new(header.offset_table.uncompressed_bytes(file).unwrap()).unwrap()
}

/// The one image's metadata, decompressed (a single XPRESS chunk with no chunk table) and checked against the
/// lookup entry's SHA-1.
pub fn metadata(file: &[u8]) -> Vec<u8> {
    let entries: Vec<LookupEntry> = lookup(file).metadata_entries().collect();
    assert_eq!(entries.len(), 1);
    let resource = entries[0].resource;
    assert!(resource.is_compressed());
    let start = usize::try_from(resource.offset()).unwrap();
    let stored = usize::try_from(resource.size()).unwrap();
    let original = usize::try_from(resource.original_size()).unwrap();
    assert!(original <= 32768, "more than one chunk");
    let mut out = vec![0; original];
    let written = wimkit::xpress::decompress(&file[start..start + stored], &mut out).unwrap();
    assert_eq!(written, original);
    assert_eq!(wimkit::sha1::sha1(&out), entries[0].hash);
    out
}
