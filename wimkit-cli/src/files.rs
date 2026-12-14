//! The files of one image: `list --files` and the lookup of `extract --path`. A directory is the root, or an entry
//! with a non-zero subdirectory offset; everything else is a file.
//!
//! Names are untrusted. They are only compared and printed, never joined into a host path.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use wimkit::metadata::{DirEntry, Metadata, Name};
use wimkit::{LookupEntry, LookupTable, ResourceHeader};

use crate::common::{Failure, Wim, hex, json_escape, must_escape, refused, table_of};
use crate::data::metadata_of;

/// The most bytes of entry rows `list --files` builds: a deep tree of long names repeats its paths, so the entry
/// count alone does not bound the output.
pub const MAX_LIST_OUTPUT: usize = 16 << 20;

/// `text` with control and direction-changing characters written as `<U+XXXX>`, for a terminal.
pub fn printable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if must_escape(c) {
            let _ = write!(out, "<U+{:04X}>", u32::from(c));
        } else {
            out.push(c);
        }
    }
    out
}

/// One name as a path component. A separator or NUL inside a name is written as `<U+XXXX>` (Windows names hold no
/// `<`), so it cannot be read as a path separator; an unpaired surrogate is U+FFFD. JSON keeps other control
/// characters, which its own escaping makes harmless.
fn component(name: Name<'_>, json: bool) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if matches!(c, '\\' | '/' | '\0') || (!json && must_escape(c)) {
            let _ = write!(out, "<U+{:04X}>", u32::from(c));
        } else {
            out.push(c);
        }
    }
    out
}

/// Whether a file's data may be somewhere this tool does not look: no hash, and stream entries none of which is the
/// unnamed one.
fn data_unknown(entry: &DirEntry<'_>) -> bool {
    entry.data_hash() == [0; 20] && entry.stream_count() != 0 && entry.unnamed_stream().is_none()
}

/// The original size of `entry`'s data: 0 when it has none, `None` when the lookup table does not have it or when
/// [`data_unknown`].
fn size_of(entry: &DirEntry<'_>, is_dir: bool, sizes: &BTreeMap<[u8; 20], u64>) -> Option<u64> {
    let hash = entry.data_hash();
    if hash == [0; 20] {
        (is_dir || !data_unknown(entry)).then_some(0)
    } else {
        sizes.get(&hash).copied()
    }
}

/// The lookup table bytes; a file without one has no image.
fn lookup(wim: &mut Wim) -> Result<Vec<u8>, Failure> {
    wim.lookup_bytes()?
        .ok_or_else(|| Failure::Invalid("the lookup table is empty".into()))
}

fn tree_of(bytes: &[u8]) -> Result<Metadata<'_>, Failure> {
    Metadata::parse(bytes).map_err(|e| Failure::Invalid(e.to_string()))
}

/// `list --files`: every entry of one image, depth first, at most `limit` of them.
pub fn list_files(path: &str, json: bool, image: usize, limit: usize) -> Result<String, Failure> {
    let mut wim = Wim::open(path)?;
    let table_bytes = lookup(&mut wim)?;
    let table = table_of(&table_bytes)?;
    let metadata = metadata_of(&mut wim, &table, image)?;
    let tree = tree_of(&metadata)?;
    // The first entry with a hash wins, as in `LookupTable::find_by_hash`.
    let mut sizes = BTreeMap::new();
    for e in table.iter() {
        if !e.resource.is_metadata() && e.resource.flags() & ResourceHeader::FREE == 0 {
            sizes.entry(e.hash).or_insert(e.resource.original_size());
        }
    }

    let mut rows = String::new();
    let (mut files, mut directories) = (0usize, 0usize);
    let mut names: Vec<String> = Vec::new();
    let mut cut = None;
    for item in tree.walk() {
        let listed = files + directories;
        if listed == limit {
            cut = Some(format!("the file listing was cut at {limit} entries"));
            break;
        }
        let item = item.map_err(refused)?;
        names.truncate(item.depth.saturating_sub(1));
        if item.depth > 0 {
            names.push(component(item.entry.name(), json));
        }
        let shown = format!("\\{}", names.join("\\"));
        let is_dir = item.depth == 0 || item.entry.subdir_offset() != 0;
        let kind = if is_dir { "dir" } else { "file" };
        let size = size_of(&item.entry, is_dir, &sizes);
        let hash = hex(&item.entry.data_hash());
        let row = if json {
            format!(
                "{}{{\"path\":\"{}\",\"kind\":\"{kind}\",\"size\":{},\"hash\":\"{hash}\"}}",
                if listed == 0 { "" } else { "," },
                json_escape(&shown),
                size.map_or("null".to_string(), |n| n.to_string()),
            )
        } else {
            format!(
                "  {kind:<4}  {:>12}  {hash}  {shown}\n",
                size.map_or("?".to_string(), |n| n.to_string()),
            )
        };
        if rows.len() + row.len() > MAX_LIST_OUTPUT {
            cut = Some(format!(
                "the file listing was cut at {listed} entries: the output cap of {MAX_LIST_OUTPUT} bytes"
            ));
            break;
        }
        rows.push_str(&row);
        if is_dir {
            directories += 1;
        } else {
            files += 1;
        }
    }

    let was_cut = cut.is_some();
    let mut notes: Vec<String> = cut.into_iter().collect();
    if table.metadata_entries().count() > 1 {
        notes
            .push("images are taken to be the metadata entries in table order (unverified)".into());
    }
    let mut out = String::new();
    if json {
        let notes = notes
            .iter()
            .map(|n| format!("\"{}\"", json_escape(n)))
            .collect::<Vec<_>>()
            .join(",");
        let _ = write!(
            out,
            "{{\"file\":\"{}\",\"image\":{image},\"entries\":[{rows}],\"files\":{files},\"directories\":{directories},\"cut\":{was_cut},\"notes\":[{notes}]}}",
            json_escape(path)
        );
    } else {
        let _ = writeln!(out, "image {image}:");
        out.push_str(&rows);
        let _ = write!(out, "listed: {files} files, {directories} directories");
        for n in notes {
            let _ = write!(out, "\nnote: {n}");
        }
    }
    Ok(out)
}

/// The components of a path inside an image, split on `\` or `/`, with at most one leading separator. `None` for an
/// empty path or component, `.` or `..`.
fn components(path: &str) -> Option<Vec<&str>> {
    let separators = ['\\', '/'];
    let parts: Vec<&str> = path
        .strip_prefix(separators)
        .unwrap_or(path)
        .split(separators)
        .collect();
    parts
        .iter()
        .all(|p| !matches!(*p, "" | "." | ".."))
        .then_some(parts)
}

/// The lookup entry holding the data of the file at `path` in image `image`, or `None` for an empty file. Names are
/// compared exactly and case-sensitively. A name holding a separator or NUL can match no component.
pub fn find_file(
    wim: &mut Wim,
    table: &LookupTable<'_>,
    path: &str,
    image: usize,
) -> Result<Option<LookupEntry>, Failure> {
    let parts = components(path).ok_or_else(|| {
        Failure::Io("--path needs names separated by \\ or /, without empty, . or .. parts".into())
    })?;
    let metadata = metadata_of(wim, table, image)?;
    let entry = tree_of(&metadata)?
        .find(&parts)
        .map_err(|e| Failure::Invalid(e.to_string()))?
        .ok_or_else(|| Failure::Invalid(format!("image {image} has no file at that path")))?;
    if entry.subdir_offset() != 0 {
        return Err(Failure::Invalid("that path is a directory".into()));
    }
    if data_unknown(&entry) {
        return Err(Failure::Unsupported(
            "the file has streams but no unnamed one, so where its data is is not known".into(),
        ));
    }
    if entry.data_hash() == [0; 20] {
        return Ok(None);
    }
    table
        .find_by_hash(&entry.data_hash())
        .map(Some)
        .map_err(|_| Failure::Invalid("no data resource has the file's hash".into()))
}
