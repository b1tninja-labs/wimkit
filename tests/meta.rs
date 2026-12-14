//! The metadata resource (wim.meta.*).
//!
//! A test that is still an `#[ignore]` stub names the row or the gap in its reason (ROADMAP.md); never delete one.
//! The synthetic metadata here is laid out as the one real image shows it (`docs/sources.md` "Real image
//! observed"), with the offsets written out as numbers so that they do not come from the code under test. The
//! stream entries follow the paper and are unverified.

mod realsample;

use wimkit::Error;
use wimkit::metadata::{DirEntry, MAX_DEPTH, MAX_ENTRIES, Metadata, Name};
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

/// Where the root entry sits in the synthetic metadata: a security block with no descriptors is 8 bytes.
const ROOT: usize = 8;

fn put(buf: &mut [u8], at: usize, bytes: &[u8]) {
    buf[at..at + bytes.len()].copy_from_slice(bytes);
}

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// One directory entry: 102 bytes, the name, a NUL when there is a name, padded to a multiple of 8.
fn entry_units(name: &[u16], subdir: usize) -> Vec<u8> {
    let name_len = name.len() * 2;
    let nul = if name_len == 0 { 0 } else { 2 };
    let len = (102 + name_len + nul).next_multiple_of(8);
    let mut e = vec![0; len];
    put(&mut e, 0, &(len as u64).to_le_bytes());
    put(&mut e, 16, &(subdir as u64).to_le_bytes());
    put(&mut e, 100, &u16::try_from(name_len).unwrap().to_le_bytes());
    for (i, unit) in name.iter().enumerate() {
        put(&mut e, 102 + 2 * i, &unit.to_le_bytes());
    }
    e
}

fn entry(name: &str, subdir: usize) -> Vec<u8> {
    entry_units(&utf16(name), subdir)
}

/// A stream entry with the given length field, at least `38 + name` long, padded to a multiple of 8.
fn stream(name: &str, fill: u8, length: usize) -> Vec<u8> {
    let name = utf16(name);
    let mut s = vec![0; length.next_multiple_of(8)];
    put(&mut s, 0, &(length as u64).to_le_bytes());
    put(&mut s, 16, &[fill; 20]);
    put(
        &mut s,
        36,
        &u16::try_from(name.len() * 2).unwrap().to_le_bytes(),
    );
    for (i, unit) in name.iter().enumerate() {
        put(&mut s, 38 + 2 * i, &unit.to_le_bytes());
    }
    s
}

fn with_streams(mut entry: Vec<u8>, streams: &[Vec<u8>]) -> Vec<u8> {
    put(
        &mut entry,
        96,
        &u16::try_from(streams.len()).unwrap().to_le_bytes(),
    );
    for s in streams {
        entry.extend_from_slice(s);
    }
    entry
}

/// Security block, root entry (whose children start right after it) and the lists given, each ended by 8 zeros.
/// The caller computes the subdirectory offsets with [`Image::next_list`].
struct Image {
    bytes: Vec<u8>,
}

impl Image {
    fn new() -> Self {
        let mut bytes = block(&[], &[], &[]);
        let first = ROOT + entry("", 1).len();
        bytes.extend(entry("", first));
        Self { bytes }
    }

    /// Where the next list will start.
    fn next_list(&self) -> usize {
        self.bytes.len()
    }

    fn list(&mut self, entries: &[Vec<u8>]) -> &mut Self {
        for e in entries {
            self.bytes.extend_from_slice(e);
        }
        self.bytes.extend_from_slice(&[0; 8]);
        self
    }
}

/// The bytes a list of these entries occupies, end marker included.
fn list_len(entries: &[Vec<u8>]) -> usize {
    entries.iter().map(Vec::len).sum::<usize>() + 8
}

/// `\a`, `\dir\b`, `\dir\sub\c`, `\z`.
fn sample() -> Vec<u8> {
    let mut image = Image::new();
    let first = image.next_list();
    let top = |dir_at: usize| vec![entry("a", 0), entry("dir", dir_at), entry("z", 0)];
    let dir_at = first + list_len(&top(1));
    let middle = |sub_at: usize| vec![entry("sub", sub_at), entry("b", 0)];
    let sub_at = dir_at + list_len(&middle(1));
    image
        .list(&top(dir_at))
        .list(&middle(sub_at))
        .list(&[entry("c", 0)]);
    image.bytes
}

fn name_of(e: &DirEntry<'_>) -> String {
    e.name().chars().collect()
}

/// The walk as (depth, name) pairs, stopping at the first error.
fn walked(bytes: &[u8]) -> Result<Vec<(usize, String)>, Error> {
    Metadata::parse(bytes)?
        .walk()
        .map(|item| item.map(|w| (w.depth, name_of(&w.entry))))
        .collect()
}

/// The error a walk ends with, how many entries came before it, and that nothing comes after it.
fn walk_error(bytes: &[u8]) -> (usize, Error) {
    let tree = Metadata::parse(bytes).unwrap();
    let mut walk = tree.walk();
    let mut seen = 0;
    loop {
        match walk.next() {
            Some(Ok(_)) => seen += 1,
            Some(Err(error)) => {
                assert!(walk.next().is_none(), "the walk goes on after an error");
                return (seen, error);
            }
            None => panic!("the walk ended without an error after {seen} entries"),
        }
    }
}

#[test]
fn walk_is_depth_first_in_stored_order() {
    let want = [
        (0, ""),
        (1, "a"),
        (1, "dir"),
        (2, "sub"),
        (3, "c"),
        (2, "b"),
        (1, "z"),
    ];
    let got = walked(&sample()).unwrap();
    let got: Vec<(usize, &str)> = got.iter().map(|(d, n)| (*d, n.as_str())).collect();
    assert_eq!(got, want);
}

#[test]
fn find_is_exact_and_case_sensitive() {
    let bytes = sample();
    let tree = Metadata::parse(&bytes).unwrap();
    assert_eq!(tree.find(&[]).unwrap(), Some(tree.root()));
    let c = tree.find(&["dir", "sub", "c"]).unwrap().unwrap();
    assert_eq!(name_of(&c), "c");
    assert_eq!(name_of(&tree.find(&["z"]).unwrap().unwrap()), "z");
    for missing in [
        &["Z"][..],
        &["b"],
        &["dir", "c"],
        &["a", "b"],
        &["dir", "sub", "c", "d"],
        &[""],
        &["d"],
        &["dot"],
        &["dirs"],
    ] {
        assert_eq!(tree.find(missing).unwrap(), None, "{missing:?}");
    }
}

#[test]
fn a_repeated_name_finds_the_first() {
    let mut image = Image::new();
    image.list(&[entry("x", 0), entry("x", 0)]);
    let tree = Metadata::parse(&image.bytes).unwrap();
    let first = tree.children(&tree.root()).next().unwrap().unwrap();
    assert_eq!(tree.find(&["x"]).unwrap(), Some(first));
}

#[test]
fn a_zero_subdirectory_offset_means_no_children() {
    let bytes = sample();
    let tree = Metadata::parse(&bytes).unwrap();
    let a = tree.find(&["a"]).unwrap().unwrap();
    assert_eq!(a.subdir_offset(), 0);
    assert!(tree.children(&a).next().is_none());
    // a root with no subdirectory offset is the whole tree
    let mut bytes = block(&[], &[], &[]);
    bytes.extend(entry("", 0));
    assert_eq!(walked(&bytes).unwrap(), vec![(0, String::new())]);
}

#[test]
fn a_root_is_required() {
    assert_eq!(
        Metadata::parse(&block(&[], &[], &[0; 8])).unwrap_err(),
        Error::MetadataNoRoot
    );
    assert_eq!(
        Metadata::parse(&block(&[], &[], &[])).unwrap_err(),
        Error::DirectoryUnterminated
    );
    assert_eq!(Metadata::parse(&[0; 4]).unwrap_err(), Error::TooShort);
}

#[test]
fn the_root_follows_the_security_descriptors() {
    // 8 + 8 + 5 = 21, so the root is at 24
    let mut bytes = block(&[5], &[&[1, 2, 3, 4, 5]], &[0; 3]);
    bytes.extend(entry("", 0));
    let tree = Metadata::parse(&bytes).unwrap();
    assert_eq!(tree.root().offset(), 24);
    assert_eq!(tree.security().num_entries(), 1);
}

#[test]
fn base_size_agrees_with_a_real_image() {
    let Some(file) = realsample::file() else {
        return;
    };
    let bytes = realsample::metadata(&file);
    let tree = Metadata::parse(&bytes).unwrap();
    assert_eq!(tree.security().total_length(), 460);
    assert_eq!(tree.root().offset(), 464);
    assert_eq!(tree.root().length(), 104);
    for item in tree.walk() {
        let entry = item.unwrap().entry;
        let name = entry.name().as_bytes().len();
        let nul = if name == 0 { 0 } else { 2 };
        assert_eq!(
            entry.length(),
            (102 + name + nul).next_multiple_of(8) as u64
        );
    }
}

#[test]
fn entry_length_below_base_is_refused() {
    let with_length = |name: &str, length: u64| {
        let mut bytes = block(&[], &[], &[]);
        let mut e = entry(name, 0);
        put(&mut e, 0, &length.to_le_bytes());
        bytes.extend(e);
        bytes.extend([0; 64]);
        Metadata::parse(&bytes).map(|t| t.root().length())
    };
    for short in [1, 8, 100, 101] {
        assert_eq!(with_length("", short), Err(Error::DirEntryTooShort));
    }
    assert_eq!(with_length("", 102), Ok(102));
    // "ab" needs 102 + 4 + 2
    for short in [102, 106, 107] {
        assert_eq!(with_length("ab", short), Err(Error::DirEntryTooShort));
    }
    assert_eq!(with_length("ab", 108), Ok(108));
    // past the resource: the entry here is 112 bytes and 64 follow
    assert_eq!(with_length("ab", 176), Ok(176));
    assert_eq!(with_length("ab", 177), Err(Error::DirEntryPastResource));
    assert_eq!(
        with_length("ab", u64::MAX),
        Err(Error::DirEntryPastResource)
    );
}

#[test]
fn an_unaligned_length_is_rounded_up_to_the_next_entry() {
    // "a" needs 106 bytes; a writer that stored 106 still put the next entry at 112
    let mut a = entry("a", 0);
    put(&mut a, 0, &106u64.to_le_bytes());
    let mut image = Image::new();
    image.list(&[a, entry("b", 0)]);
    let got = walked(&image.bytes).unwrap();
    assert_eq!(got.len(), 3);
    assert_eq!(got[2], (1, "b".to_owned()));
}

#[test]
fn stream_count_past_resource_is_refused() {
    let parse = |e: Vec<u8>| {
        let mut bytes = block(&[], &[], &[]);
        bytes.extend(e);
        Metadata::parse(&bytes).map(|_| ())
    };
    let claiming = |count: u16, mut e: Vec<u8>| {
        put(&mut e, 96, &count.to_le_bytes());
        e
    };
    // no bytes at all after the entry
    assert_eq!(
        parse(claiming(1, entry("", 0))),
        Err(Error::StreamPastResource)
    );
    // one stream present, two or 65535 claimed
    let one = with_streams(entry("", 0), &[stream("s", 1, 42)]);
    assert_eq!(parse(one.clone()), Ok(()));
    for count in [2, u16::MAX] {
        assert_eq!(
            parse(claiming(count, one.clone())),
            Err(Error::StreamPastResource)
        );
    }
    let bad = |s: Vec<u8>| parse(with_streams(entry("", 0), &[s]));
    let mut short = stream("", 1, 38);
    put(&mut short, 0, &37u64.to_le_bytes());
    assert_eq!(bad(short), Err(Error::StreamEntryTooShort));
    // a zero length is not an end marker here
    assert_eq!(bad(vec![0; 40]), Err(Error::StreamEntryTooShort));
    // the name is longer than the entry
    let mut long_name = stream("ab", 1, 42);
    put(&mut long_name, 36, &6u16.to_le_bytes());
    assert_eq!(bad(long_name), Err(Error::StreamEntryTooShort));
    let mut odd = stream("ab", 1, 42);
    put(&mut odd, 36, &3u16.to_le_bytes());
    assert_eq!(bad(odd), Err(Error::NameLengthOdd));
    let mut past = stream("", 1, 40);
    put(&mut past, 0, &41u64.to_le_bytes());
    assert_eq!(bad(past), Err(Error::StreamPastResource));
    let mut huge = stream("", 1, 40);
    put(&mut huge, 0, &u64::MAX.to_le_bytes());
    assert_eq!(bad(huge), Err(Error::StreamPastResource));
}

#[test]
fn streams_are_listed_and_skipped_to_the_next_sibling() {
    let streams = [stream("one", 0x11, 44), stream("", 0x22, 38)];
    let a = with_streams(entry("a", 0), &streams);
    let mut image = Image::new();
    image.list(&[a, entry("b", 0)]);
    let tree = Metadata::parse(&image.bytes).unwrap();
    let got = walked(&image.bytes).unwrap();
    assert_eq!(got[1..], [(1, "a".to_owned()), (1, "b".to_owned())]);
    let a = tree.find(&["a"]).unwrap().unwrap();
    assert_eq!(a.stream_count(), 2);
    let listed: Vec<_> = a.streams().collect();
    assert_eq!(listed.len(), 2);
    assert!(listed[0].name().eq_str("one"));
    assert_eq!((listed[0].hash(), listed[0].length()), ([0x11; 20], 44));
    assert!(listed[1].name().is_empty());
    assert_eq!((listed[1].hash(), listed[1].length()), ([0x22; 20], 38));
    let b = tree.find(&["b"]).unwrap().unwrap();
    assert_eq!(b.streams().count(), 0);
}

#[test]
fn data_hash_is_the_entry_hash_or_else_the_unnamed_stream() {
    let hashed = |mut entry: Vec<u8>, fill: u8| {
        put(&mut entry, 64, &[fill; 20]);
        entry
    };
    let root = |entry: Vec<u8>| {
        let mut bytes = block(&[], &[], &[]);
        bytes.extend(entry);
        bytes.extend([0; 8]);
        let tree = Metadata::parse(&bytes).unwrap();
        let root = tree.root();
        (root.data_hash(), root.unnamed_stream().map(|s| s.hash()))
    };
    let named = stream("s", 1, 42);
    let first = stream("", 2, 40);
    let second = stream("", 3, 40);
    // no streams: the entry's own, zero or not
    assert_eq!(root(entry("", 0)), ([0; 20], None));
    assert_eq!(root(hashed(entry("", 0), 9)), ([9; 20], None));
    // a zero entry hash: the first unnamed stream, wherever it stands
    let all = [named.clone(), first.clone(), second];
    assert_eq!(
        root(with_streams(entry("", 0), &all)),
        ([2; 20], Some([2; 20]))
    );
    // a non-zero entry hash wins
    let got = root(with_streams(hashed(entry("", 0), 9), &[first]));
    assert_eq!(got, ([9; 20], Some([2; 20])));
    // only named streams: nothing is guessed
    assert_eq!(root(with_streams(entry("", 0), &[named])), ([0; 20], None));
}

#[test]
fn a_last_stream_may_end_at_the_resource_end() {
    // length 38 and nothing after it: the padding to 40 is not required
    let mut bytes = block(&[], &[], &[]);
    let mut s = stream("", 7, 38);
    s.truncate(38);
    bytes.extend(with_streams(entry("", 0), &[s]));
    let tree = Metadata::parse(&bytes).unwrap();
    let root = tree.root();
    assert_eq!(root.streams().next().unwrap().hash(), [7; 20]);
}

#[test]
#[ignore = "wim.meta.streams: no Microsoft-written image with alternate streams has been seen; tests/sevenzip.rs covers a third-party writer's"]
fn unnamed_stream_rule_agrees_with_a_real_image() {}

#[test]
fn directory_loop_is_refused() {
    let first = Image::new().next_list();
    // a child that is its own directory
    let mut image = Image::new();
    image.list(&[entry("self", first)]);
    assert_eq!(walk_error(&image.bytes), (2, Error::DirectoryLoop));
    // a child that leads back to the root entry
    let mut image = Image::new();
    image.list(&[entry("up", ROOT)]);
    assert_eq!(walk_error(&image.bytes), (2, Error::DirectoryLoop));
    // two levels: the grandchild points at the first list
    let second = first + list_len(&[entry("down", 1)]);
    let mut image = Image::new();
    image
        .list(&[entry("down", second)])
        .list(&[entry("back", first)]);
    assert_eq!(walk_error(&image.bytes), (3, Error::DirectoryLoop));
    // two directories sharing a list is not a loop and is walked twice
    let shared = first + list_len(&[entry("p", 1), entry("q", 1)]);
    let mut image = Image::new();
    image
        .list(&[entry("p", shared), entry("q", shared)])
        .list(&[entry("f", 0)]);
    assert_eq!(walked(&image.bytes).unwrap().len(), 5);
}

#[test]
fn a_subdirectory_offset_outside_the_entries_is_refused() {
    let len = {
        let mut image = Image::new();
        image.list(&[entry("d", 1)]);
        image.bytes.len()
    };
    for offset in [1, ROOT - 1, len, len + 8, usize::MAX] {
        let mut image = Image::new();
        image.list(&[entry("d", offset)]);
        assert_eq!(
            walk_error(&image.bytes),
            (2, Error::SubdirOffsetOutOfRange),
            "{offset}"
        );
        let tree = Metadata::parse(&image.bytes).unwrap();
        let d = tree.find(&["d"]).unwrap().unwrap();
        let mut children = tree.children(&d);
        assert_eq!(children.next(), Some(Err(Error::SubdirOffsetOutOfRange)));
        assert_eq!(children.next(), None);
        assert_eq!(tree.find(&["d", "x"]), Err(Error::SubdirOffsetOutOfRange));
    }
}

#[test]
fn missing_end_marker_is_refused() {
    let mut image = Image::new();
    image.list(&[entry("a", 0)]);
    let full = image.bytes;
    assert_eq!(walked(&full).unwrap().len(), 2);
    for cut in 1..=8 {
        let bytes = &full[..full.len() - cut];
        assert_eq!(
            walk_error(bytes),
            (2, Error::DirectoryUnterminated),
            "cut {cut}"
        );
        let tree = Metadata::parse(bytes).unwrap();
        let mut children = tree.children(&tree.root());
        assert!(children.next().unwrap().is_ok());
        assert_eq!(children.next(), Some(Err(Error::DirectoryUnterminated)));
        assert_eq!(children.next(), None);
    }
}

/// A chain of directories: the root's list holds one directory, whose list holds one, and so on, `depth` entries
/// below the root; the last is a file.
fn chain(depth: usize) -> Vec<u8> {
    let mut image = Image::new();
    for level in 1..=depth {
        let subdir = if level == depth {
            0
        } else {
            image.next_list() + list_len(&[entry("d", 1)])
        };
        image.list(&[entry("d", subdir)]);
    }
    image.bytes
}

#[test]
fn depth_cap_is_enforced() {
    assert_eq!(MAX_DEPTH, 256);
    let got = walked(&chain(MAX_DEPTH)).unwrap();
    assert_eq!(got.len(), MAX_DEPTH + 1);
    assert_eq!(got.last().unwrap().0, MAX_DEPTH);
    assert_eq!(
        walk_error(&chain(MAX_DEPTH + 1)),
        (MAX_DEPTH + 1, Error::DirectoryTooDeep)
    );
}

/// `levels` lists of two directories each, both pointing at the next list: no loop, but 2^levels paths. Each entry
/// carries `streams` stream entries.
fn fan(levels: usize, streams: usize) -> Vec<u8> {
    let make = |subdir: usize| {
        let s = vec![stream("", 0, 38); streams];
        with_streams(entry("d", subdir), &s)
    };
    let mut image = Image::new();
    for level in 1..=levels {
        let subdir = if level == levels {
            0
        } else {
            image.next_list() + list_len(&[make(1), make(1)])
        };
        image.list(&[make(subdir), make(subdir)]);
    }
    image.bytes
}

#[test]
fn entry_cap_is_enforced() {
    assert_eq!(MAX_ENTRIES, 1 << 22);
    // 2^23 - 2 entries below the root
    assert_eq!(
        walk_error(&fan(22, 0)),
        (MAX_ENTRIES, Error::TooManyEntries)
    );
    // stream entries count too: each entry weighs 1024, the root 1
    assert_eq!(
        walk_error(&fan(12, 1023)),
        (1 + (MAX_ENTRIES - 1) / 1024, Error::TooManyEntries)
    );
}

#[test]
fn odd_name_length_is_refused() {
    let mut bytes = block(&[], &[], &[]);
    let mut e = entry("abc", 0);
    put(&mut e, 100, &5u16.to_le_bytes());
    bytes.extend(e);
    assert_eq!(Metadata::parse(&bytes).unwrap_err(), Error::NameLengthOdd);
    // and in a child
    let mut e = entry("abc", 0);
    put(&mut e, 100, &1u16.to_le_bytes());
    let mut image = Image::new();
    image.list(&[e]);
    assert_eq!(walk_error(&image.bytes), (1, Error::NameLengthOdd));
}

#[test]
fn name_with_separator_is_reported() {
    let names: [&[u16]; 6] = [
        &[b'a'.into(), b'\\'.into(), b'b'.into()],
        &[b'.'.into(), b'.'.into(), b'/'.into()],
        &[b'a'.into(), 0, b'b'.into()],
        &[b'a'.into(), 0xD800, b'b'.into()],
        &[0xD83D, 0xDE00],
        &[0x2215, 0x5C00, 0x2F00],
    ];
    let mut image = Image::new();
    image.list(&names.map(|n| entry_units(n, 0)));
    let tree = Metadata::parse(&image.bytes).unwrap();
    let got: Vec<_> = tree
        .children(&tree.root())
        .map(|e| e.unwrap().name())
        .collect();
    let flags: Vec<bool> = got.iter().map(Name::has_separator_or_nul).collect();
    assert_eq!(flags, [true, true, true, false, false, false]);
    for (name, units) in got.iter().zip(names) {
        assert_eq!(name.units().collect::<Vec<_>>(), units);
        assert_eq!(name.as_bytes().len(), 2 * units.len());
    }
    assert_eq!(got[3].chars().collect::<String>(), "a\u{FFFD}b");
    assert!(!got[3].eq_str("a\u{FFFD}b"));
    assert_eq!(got[4].chars().collect::<String>(), "\u{1F600}");
    assert!(got[4].eq_str("\u{1F600}"));
    assert!(!got[0].eq_str("a\\"));
    assert!(!got[0].eq_str("a\\bc"));
    assert!(got[0].eq_str("a\\b"));
}

#[test]
#[ignore = "wim.meta.attrs: the split of the 12 bytes at 84..96 (reparse or hard-link union and four more) is unsettled"]
fn reparse_union_selected_by_attribute() {}

#[test]
fn times_are_raw_values() {
    let mut e = entry("n", 0);
    put(&mut e, 8, &0x1122_3344u32.to_le_bytes());
    put(&mut e, 12, &u32::MAX.to_le_bytes());
    put(&mut e, 24, &[0xEE; 16]);
    put(&mut e, 40, &0x0102_0304_0506_0708u64.to_le_bytes());
    put(&mut e, 48, &u64::MAX.to_le_bytes());
    put(&mut e, 56, &1u64.to_le_bytes());
    let hash: [u8; 20] = std::array::from_fn(|i| 0x40 + u8::try_from(i).unwrap());
    put(&mut e, 64, &hash);
    let union: [u8; 12] = std::array::from_fn(|i| 0x80 + u8::try_from(i).unwrap());
    put(&mut e, 84, &union);
    put(&mut e, 98, &0x1234u16.to_le_bytes());
    let mut image = Image::new();
    image.list(&[e]);
    let tree = Metadata::parse(&image.bytes).unwrap();
    let n = tree.find(&["n"]).unwrap().unwrap();
    assert_eq!(n.attributes(), 0x1122_3344);
    assert_eq!(n.security_id(), u32::MAX);
    assert_eq!(n.subdir_offset(), 0);
    assert_eq!(n.creation_time(), 0x0102_0304_0506_0708);
    assert_eq!(n.last_access_time(), u64::MAX);
    assert_eq!(n.last_write_time(), 1);
    assert_eq!(n.hash(), hash);
    assert_eq!(n.union_bytes(), union);
    assert_eq!(n.stream_count(), 0);
    assert_eq!(n.short_name_length(), 0x1234);
    assert_eq!(n.length(), 112);
}

/// Use everything the reader offers on `bytes`; only panics and endless loops matter.
fn exercise(bytes: &[u8]) {
    let Ok(tree) = Metadata::parse(bytes) else {
        return;
    };
    for descriptor in tree.security().descriptors() {
        let _ = descriptor;
    }
    for item in tree.walk().take(1000) {
        let Ok(item) = item else { break };
        let entry = item.entry;
        let _ = entry.name().chars().count();
        for s in entry.streams() {
            let _ = s.name().chars().count();
        }
        for child in tree.children(&entry).take(1000) {
            let _ = child;
        }
    }
    let _ = tree.find(&["dir", "sub", "c"]);
}

#[test]
fn metadata_survives_truncation_and_byte_flips() {
    let mut image = Image::new();
    let first = image.next_list();
    let top = |d: usize| {
        let s = [stream("one", 1, 44), stream("", 2, 38)];
        vec![with_streams(entry("a", 0), &s), entry("dir", d)]
    };
    let dir_at = first + list_len(&top(1));
    image.list(&top(dir_at)).list(&[entry("sub", 0)]);
    for source in [sample(), image.bytes] {
        for cut in 0..=source.len() {
            exercise(&source[..cut]);
        }
        let mut bytes = source.clone();
        for at in 0..bytes.len() {
            for value in [
                0,
                1,
                2,
                7,
                8,
                0x26,
                0x66,
                0x70,
                0x7F,
                0x80,
                0xFF,
                source[at] ^ 1,
            ] {
                bytes[at] = value;
                exercise(&bytes);
            }
            bytes[at] = source[at];
        }
    }
}
