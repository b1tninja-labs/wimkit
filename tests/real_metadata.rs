//! The metadata reader against the one real image (`wim.meta.*`). Skips when the sample is absent.

mod realsample;

use std::collections::BTreeSet;
use wimkit::metadata::Metadata;

#[test]
fn walks_the_real_image() {
    let Some(file) = realsample::file() else {
        return;
    };
    let bytes = realsample::metadata(&file);
    let tree = Metadata::parse(&bytes).unwrap();
    let table = realsample::lookup(&file);
    assert!(tree.root().name().is_empty());
    let mut names = BTreeSet::new();
    let mut files = 0;
    let mut visited = 0;
    for item in tree.walk() {
        let item = item.unwrap();
        visited += 1;
        let entry = item.entry;
        if item.depth == 0 {
            assert!(entry.name().is_empty());
            continue;
        }
        let name: String = entry.name().chars().collect();
        assert!(!name.is_empty() && !entry.name().has_separator_or_nul());
        assert_eq!(entry.stream_count(), 0);
        assert_eq!(entry.short_name_length(), 0);
        assert_eq!(entry.union_bytes(), [0; 12]);
        if entry.subdir_offset() == 0 {
            files += 1;
            let found = table.find_by_hash(&entry.hash()).unwrap();
            assert_eq!(found.hash, entry.hash());
        }
        assert!(names.insert((item.depth, entry.offset(), name)));
    }
    assert_eq!(files, 53);
    assert!(visited > 53);
    for wanted in ["DrtmAuth1KeyDelegate.bin", "DrtmAuth1KeyDelegate_Test.bin"] {
        assert!(names.iter().any(|(_, _, name)| name == wanted), "{wanted}");
    }
    // the same names through `find`, from wherever the walk met them
    let mut path: Vec<String> = Vec::new();
    for item in tree.walk() {
        let item = item.unwrap();
        if item.depth == 0 {
            continue;
        }
        path.truncate(item.depth - 1);
        path.push(item.entry.name().chars().collect());
        let parts: Vec<&str> = path.iter().map(String::as_str).collect();
        assert_eq!(tree.find(&parts).unwrap(), Some(item.entry));
    }
}
