//! Uncompressed WIM files written by **7-Zip 26.00**, compared with the synthetic tree they were captured from
//! (`wim.meta.*`, `wim.lookup.*`). 7-Zip is a third-party writer, so this is **secondary** evidence: it shows what one
//! other implementation writes, not what Microsoft's tools write.
//!
//! Nothing is committed: the images and their source trees are read from `WIMKIT_7Z_DIR`, or
//! `D:\data\wim-samples\sevenzip`, which holds the script that made them (`make.py`), and each test skips when the
//! directory is absent. Windows only, because the source tree has alternate data streams.
#![cfg(windows)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use wimkit::metadata::{DirEntry, Metadata};
use wimkit::sha1::sha1;
use wimkit::xml::Xml;
use wimkit::{Compression, Header, LookupTable};

const DEFAULT_DIR: &str = r"D:\data\wim-samples\sevenzip";

/// The named streams the generator wrote, by path relative to the source root.
const STREAMS: [(&str, &[&str]); 3] = [
    ("ads.txt", &["second", "third stream \u{e9}"]),
    ("adsonly.txt", &["s"]),
    ("dir1", &["dirstream"]),
];

fn dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var("WIMKIT_7Z_DIR").unwrap_or_else(|_| DEFAULT_DIR.into()));
    if dir.join("full.wim").is_file() {
        Some(dir)
    } else {
        eprintln!("skipped: no 7-Zip samples in {}", dir.display());
        None
    }
}

/// Every file and directory under `root`, relative, with `/` separators.
fn tree_on_disk(root: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut pending = vec![String::new()];
    while let Some(parent) = pending.pop() {
        for item in std::fs::read_dir(root.join(&parent)).unwrap() {
            let item = item.unwrap();
            let name = item.file_name().into_string().unwrap();
            let path = if parent.is_empty() {
                name
            } else {
                format!("{parent}/{name}")
            };
            if item.file_type().unwrap().is_dir() {
                pending.push(path.clone());
            }
            found.insert(path);
        }
    }
    found
}

/// A file time as 100 ns units since 1601, which is what 7-Zip stores.
fn filetime(path: &Path) -> u64 {
    let modified = std::fs::metadata(path).unwrap().modified().unwrap();
    let since = modified.duration_since(UNIX_EPOCH).unwrap();
    u64::try_from(since.as_nanos() / 100).unwrap() + 116_444_736_000_000_000
}

struct Wim {
    bytes: Vec<u8>,
    header: Header,
}

impl Wim {
    fn open(path: &Path) -> Self {
        let bytes = std::fs::read(path).unwrap();
        let header = Header::parse(&bytes).unwrap();
        Self { bytes, header }
    }

    fn table(&self) -> LookupTable<'_> {
        let raw = self.header.offset_table.uncompressed_bytes(&self.bytes);
        LookupTable::new(raw.unwrap()).unwrap()
    }

    fn metadata(&self, image: usize) -> Metadata<'_> {
        let entry = self.table().metadata_entries().nth(image - 1).unwrap();
        let bytes = entry.resource.verified_bytes(&self.bytes, &entry.hash);
        Metadata::parse(bytes.unwrap()).unwrap()
    }

    /// The bytes of the data with this SHA-1, checked; an all-zero hash is no data.
    fn data(&self, hash: [u8; 20]) -> &[u8] {
        if hash == [0; 20] {
            return &[];
        }
        let found = self.table().find_by_hash(&hash).unwrap();
        found
            .resource
            .verified_bytes(&self.bytes, &found.hash)
            .unwrap()
    }
}

/// The entries of image `image` by relative path, the root left out.
fn entries(wim: &Wim, image: usize) -> BTreeMap<String, DirEntry<'_>> {
    let mut found = BTreeMap::new();
    let mut names: Vec<String> = Vec::new();
    for item in wim.metadata(image).walk() {
        let item = item.unwrap();
        if item.depth == 0 {
            continue;
        }
        names.truncate(item.depth - 1);
        names.push(item.entry.name().chars().collect());
        assert!(!item.entry.name().has_separator_or_nul());
        assert!(found.insert(names.join("/"), item.entry).is_none());
    }
    found
}

/// Paths, kinds, data, sizes, SHA-1s and last-write times of image `image` against the tree at `source`.
fn same_as_source(wim: &Wim, image: usize, source: &Path) {
    let found = entries(wim, image);
    let paths: BTreeSet<String> = found.keys().cloned().collect();
    assert_eq!(paths, tree_on_disk(source));
    for (path, entry) in &found {
        let on_disk = source.join(path);
        let is_dir = on_disk.is_dir();
        assert_eq!(entry.attributes() & 0x10 != 0, is_dir, "{path}");
        assert_eq!(entry.subdir_offset() != 0, is_dir, "{path}");
        // 7-Zip writes no short names
        assert_eq!(entry.short_name_length(), 0, "{path}");
        if is_dir {
            assert_eq!(entry.data_hash(), [0; 20], "{path}");
        } else {
            // files only: NTFS may report a directory's time late to the writer's directory listing
            assert_eq!(entry.last_write_time(), filetime(&on_disk), "{path}");
            let want = std::fs::read(&on_disk).unwrap();
            assert_eq!(wim.data(entry.data_hash()), want, "{path}");
            let hash = if want.is_empty() {
                [0; 20]
            } else {
                sha1(&want)
            };
            assert_eq!(entry.data_hash(), hash, "{path}");
        }
    }
}

/// The named streams of image `image` against the alternate data streams on disk, and how the unnamed one is stored.
fn streams_as_source(wim: &Wim, image: usize, source: &Path) {
    for (path, entry) in entries(wim, image) {
        let named = STREAMS.iter().find(|(p, _)| *p == path);
        let named: &[&str] = named.map_or(&[], |(_, names)| names);
        let is_dir = source.join(&path).is_dir();
        // a file with streams also has an unnamed entry, first, and an all-zero hash of its own; a directory does not
        let unnamed = !named.is_empty() && !is_dir;
        assert_eq!(entry.unnamed_stream().is_some(), unnamed, "{path}");
        if unnamed {
            assert_eq!(entry.hash(), [0; 20], "{path}");
            assert!(entry.streams().next().unwrap().name().is_empty(), "{path}");
        }
        let got: Vec<String> = entry
            .streams()
            .filter(|s| !s.name().is_empty())
            .map(|s| s.name().chars().collect())
            .collect();
        assert_eq!(got, named, "{path}");
        for stream in entry.streams().filter(|s| !s.name().is_empty()) {
            let name: String = stream.name().chars().collect();
            let on_disk = format!("{}:{name}", source.join(&path).display());
            let want = std::fs::read(on_disk).unwrap();
            assert_eq!(wim.data(stream.hash()), want, "{path}:{name}");
        }
    }
}

/// Each data resource's reference count is the number of entries and streams, over all images, that name its hash.
fn reference_counts_match(wim: &Wim) {
    let mut counts: BTreeMap<[u8; 20], u32> = BTreeMap::new();
    for image in 1..=wim.header.image_count as usize {
        for item in wim.metadata(image).walk() {
            let entry = item.unwrap().entry;
            let streams = entry.streams().map(|s| s.hash());
            for hash in std::iter::once(entry.hash()).chain(streams) {
                if hash != [0; 20] {
                    *counts.entry(hash).or_default() += 1;
                }
            }
        }
    }
    let table = wim.table();
    let listed: BTreeMap<[u8; 20], u32> = table
        .iter()
        .filter(|e| !e.resource.is_metadata())
        .map(|e| (e.hash, e.ref_count))
        .collect();
    assert_eq!(listed, counts);
}

/// `(index, name, directories, files, total bytes)` of every image in the XML data.
fn xml_images(wim: &Wim) -> Vec<(u32, String, u64, u64, u64)> {
    let raw = wim.header.xml_data.uncompressed_bytes(&wim.bytes).unwrap();
    let xml = Xml::new(raw, 1 << 20).unwrap();
    xml.images()
        .map(|image| {
            let image = image.unwrap();
            (
                image.index(),
                image.name().unwrap().chars().collect(),
                image.dir_count().unwrap().unwrap(),
                image.file_count().unwrap().unwrap(),
                image.total_bytes().unwrap().unwrap(),
            )
        })
        .collect()
}

#[test]
fn header_and_counts_of_every_sample() {
    let Some(dir) = dir() else { return };
    for (name, images) in [
        ("plain.wim", 1),
        ("full.wim", 1),
        ("secure.wim", 1),
        ("multi.wim", 2),
    ] {
        let wim = Wim::open(&dir.join(name));
        assert_eq!(wim.header.version, 0x0001_0d00, "{name}");
        assert_eq!(wim.header.compression, Compression::None, "{name}");
        assert_eq!(wim.header.compression_size, 0, "{name}");
        assert_eq!(wim.header.image_count, images, "{name}");
        wim.table().check_image_count(images).unwrap();
        reference_counts_match(&wim);
    }
}

#[test]
fn files_streams_and_security_match_the_source_tree() {
    let Some(dir) = dir() else { return };
    let source = dir.join("src");
    for (name, descriptors) in [("full.wim", 0), ("secure.wim", 2)] {
        let wim = Wim::open(&dir.join(name));
        same_as_source(&wim, 1, &source);
        streams_as_source(&wim, 1, &source);
        let tree = wim.metadata(1);
        let security = tree.security();
        assert_eq!(security.num_entries(), descriptors, "{name}");
        assert_eq!(security.descriptors().count(), descriptors as usize);
        assert!(security.descriptors().all(|d| d.is_ok()));
        for item in tree.walk() {
            let id = item.unwrap().entry.security_id();
            assert!(id == u32::MAX || id < descriptors, "{name}: {id}");
        }
        let images = xml_images(&wim);
        assert_eq!(images, [(1, "1".into(), 5, 14, 148_820)], "{name}");
    }
}

/// With `-snh`, 7-Zip writes one 8-byte value into both names of a hard link, at offset 88: the last eight of the
/// twelve bytes this crate leaves uninterpreted.
#[test]
fn hard_links_share_the_value_at_offset_88() {
    let Some(dir) = dir() else { return };
    let wim = Wim::open(&dir.join("full.wim"));
    let found = entries(&wim, 1);
    let a = found["hardlink-a.bin"].union_bytes();
    let b = found["dir1/hardlink-b.bin"].union_bytes();
    assert_eq!(a, b);
    assert_eq!(a[..4], [0; 4]);
    assert_ne!(a[4..], [0; 8]);
    for (path, entry) in &found {
        if !path.contains("hardlink") {
            assert_eq!(entry.union_bytes(), [0; 12], "{path}");
        }
    }
}

#[test]
fn a_capture_without_streams_keeps_the_hash_in_the_entry() {
    let Some(dir) = dir() else { return };
    let wim = Wim::open(&dir.join("plain.wim"));
    same_as_source(&wim, 1, &dir.join("src"));
    for (path, entry) in entries(&wim, 1) {
        assert_eq!(entry.stream_count(), 0, "{path}");
        assert_eq!(entry.hash(), entry.data_hash(), "{path}");
    }
}

/// The second metadata entry of the lookup table is image 2, both as first appended and after image 1 was rewritten.
#[test]
fn metadata_entries_are_in_image_order_in_a_two_image_file() {
    let Some(dir) = dir() else { return };
    let wim = Wim::open(&dir.join("multi.wim"));
    same_as_source(&wim, 1, &dir.join("src"));
    same_as_source(&wim, 2, &dir.join("src2"));
    let counts = [(1, "1".into(), 5, 14, 148_820), (2, "2".into(), 1, 2, 14)];
    assert_eq!(xml_images(&wim), counts);

    let updated = Wim::open(&dir.join("multi-upd.wim"));
    assert!(entries(&updated, 1).contains_key("added-to-1.txt"));
    assert!(entries(&updated, 1).contains_key("big100000.bin"));
    same_as_source(&updated, 2, &dir.join("src2"));
}
