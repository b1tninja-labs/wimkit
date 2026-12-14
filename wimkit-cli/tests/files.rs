//! `list --files`, `extract --path` and XPRESS extraction, on images built here: a metadata resource with the layout
//! observed in a real image (`docs/sources.md`) and XPRESS resources from a test-side encoder ([MS-XCA] 2.2.4). The
//! last test reads the real sample when it is present and skips when it is not.

#![allow(clippy::cast_possible_truncation)]

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::{Command, Output};

use wimkit::sha1::sha1;

// --- XPRESS encoder (after tests/xpress.rs in the library) -------------------------------------------------------

/// Literals 0..=255 at 9 bits and the sixteen offset-1 match symbols at 5 bits: a complete code.
fn lengths() -> Vec<(usize, u8)> {
    (0..272).map(|s| (s, if s < 256 { 9 } else { 5 })).collect()
}

fn table(lengths: &[(usize, u8)]) -> Vec<u8> {
    let mut t = vec![0u8; 256];
    for &(s, l) in lengths {
        t[s / 2] |= l << (4 * (s % 2));
    }
    t
}

/// Canonical codes (code value, length) by symbol: by length then symbol.
fn codes(lengths: &[(usize, u8)]) -> Vec<(u32, u8)> {
    let mut v: Vec<(u8, usize)> = lengths.iter().map(|&(s, l)| (l, s)).collect();
    v.sort_unstable();
    let mut out = vec![(0, 0); 272];
    let mut code = 0u32;
    let mut prev = v[0].0;
    for (l, s) in v {
        code <<= l - prev;
        prev = l;
        out[s] = (code, l);
        code += 1;
    }
    out
}

/// One XPRESS stream: literals, and runs of one byte as matches at offset 1.
fn xpress(data: &[u8]) -> Vec<u8> {
    let cs = codes(&lengths());
    let mut bytes = table(&lengths());
    let mut reserved = vec![bytes.len(), bytes.len() + 2];
    bytes.extend_from_slice(&[0; 4]);
    let mut bits: Vec<bool> = Vec::new();
    let mut extra: i32 = 16;
    let mut put = |bytes: &mut Vec<u8>, reserved: &mut Vec<usize>, symbol: usize| {
        let (code, n) = cs[symbol];
        for i in (0..n).rev() {
            bits.push((code >> i) & 1 == 1);
        }
        extra -= i32::from(n);
        if extra < 0 {
            reserved.push(bytes.len());
            bytes.extend_from_slice(&[0; 2]);
            extra += 16;
        }
    };
    let mut at = 0;
    while at < data.len() {
        let run = if at == 0 {
            0
        } else {
            data[at..]
                .iter()
                .take_while(|&&b| b == data[at - 1])
                .count()
        };
        if run < 4 {
            put(&mut bytes, &mut reserved, usize::from(data[at]));
            at += 1;
            continue;
        }
        let l3 = run - 3;
        put(&mut bytes, &mut reserved, 256 + l3.min(15));
        if l3 >= 15 {
            if l3 - 15 < 255 {
                bytes.push((l3 - 15) as u8);
            } else {
                bytes.push(255);
                bytes.extend_from_slice(&(l3 as u16).to_le_bytes());
            }
        }
        at += run;
    }
    put(&mut bytes, &mut reserved, 256);
    bits.resize(reserved.len() * 16, false);
    for (w, &pos) in reserved.iter().enumerate() {
        let v = (0..16).fold(0u16, |v, i| (v << 1) | u16::from(bits[w * 16 + i]));
        bytes[pos..pos + 2].copy_from_slice(&v.to_le_bytes());
    }
    bytes
}

/// A compressed resource's stored bytes: the chunk table, then each 32 KiB chunk.
fn chunked(data: &[u8]) -> Vec<u8> {
    let chunks: Vec<Vec<u8>> = data
        .chunks(32768)
        .map(|c| {
            let s = xpress(c);
            assert!(s.len() < c.len(), "test data must shrink");
            s
        })
        .collect();
    let mut out = Vec::new();
    let mut at = 0u32;
    for c in &chunks[..chunks.len() - 1] {
        at += c.len() as u32;
        out.extend_from_slice(&at.to_le_bytes());
    }
    for c in &chunks {
        out.extend_from_slice(c);
    }
    out
}

// --- metadata resource -------------------------------------------------------------------------------------------

struct Node {
    name: Vec<u16>,
    hash: [u8; 20],
    /// Stream entries: name and data hash.
    streams: Vec<(&'static str, [u8; 20])>,
    children: Option<Vec<Node>>,
}

fn node(name: &str, hash: [u8; 20], children: Option<Vec<Node>>) -> Node {
    Node {
        name: name.encode_utf16().collect(),
        hash,
        streams: Vec::new(),
        children,
    }
}

fn file(name: &str, data: &[u8]) -> Node {
    node(name, sha1(data), None)
}

fn put(b: &mut [u8], at: usize, bytes: &[u8]) {
    b[at..at + bytes.len()].copy_from_slice(bytes);
}

fn entry(n: &Node) -> Vec<u8> {
    let name_len = n.name.len() * 2;
    let nul = if name_len == 0 { 0 } else { 2 };
    let len = (102 + name_len + nul).next_multiple_of(8);
    let mut e = vec![0; len];
    put(&mut e, 0, &(len as u64).to_le_bytes());
    put(&mut e, 64, &n.hash);
    put(&mut e, 96, &(n.streams.len() as u16).to_le_bytes());
    put(&mut e, 100, &(name_len as u16).to_le_bytes());
    for (i, unit) in n.name.iter().enumerate() {
        put(&mut e, 102 + 2 * i, &unit.to_le_bytes());
    }
    for (stream, hash) in &n.streams {
        let units: Vec<u16> = stream.encode_utf16().collect();
        let length = (38 + units.len() * 2 + 2).next_multiple_of(8);
        let mut s = vec![0; length];
        put(&mut s, 0, &(length as u64).to_le_bytes());
        put(&mut s, 16, hash);
        put(&mut s, 36, &(units.len() as u16 * 2).to_le_bytes());
        for (i, unit) in units.iter().enumerate() {
            put(&mut s, 38 + 2 * i, &unit.to_le_bytes());
        }
        e.extend(s);
    }
    e
}

/// An empty security block, the root, then each directory's list; padded with zeros so that it compresses.
fn metadata(children: Vec<Node>) -> Vec<u8> {
    let mut out = vec![0u8; 8];
    put(&mut out, 0, &8u32.to_le_bytes());
    let root = node("", [0; 20], Some(children));
    out.extend(entry(&root));
    let mut pending = vec![(8usize, root)];
    while let Some((parent, dir)) = pending.pop() {
        let start = out.len() as u64;
        put(&mut out, parent + 16, &start.to_le_bytes());
        for child in dir.children.unwrap() {
            let at = out.len();
            out.extend(entry(&child));
            if child.children.is_some() {
                pending.push((at, child));
            }
        }
        out.extend_from_slice(&[0; 8]);
    }
    out.resize(out.len() + 4096, 0);
    out
}

// --- the image ---------------------------------------------------------------------------------------------------

const RAW: u8 = 0;
const METADATA: u8 = 0x02;
const COMPRESSED: u8 = 0x04;
const XPRESS_FLAGS: u32 = 0x0002_0002;

struct Resource {
    stored: Vec<u8>,
    flags: u8,
    original: u64,
    part: u16,
    hash: [u8; 20],
}

fn raw(data: &[u8]) -> Resource {
    Resource {
        stored: data.to_vec(),
        flags: RAW,
        original: data.len() as u64,
        part: 1,
        hash: sha1(data),
    }
}

fn packed(data: &[u8]) -> Resource {
    Resource {
        stored: chunked(data),
        flags: COMPRESSED,
        original: data.len() as u64,
        part: 1,
        hash: sha1(data),
    }
}

fn meta_of(mut r: Resource) -> Resource {
    r.flags |= METADATA;
    r
}

fn reshdr(size: u64, flags: u8, offset: u64, original: u64) -> [u8; 24] {
    let mut r = [0u8; 24];
    put(&mut r, 0, &(size | (u64::from(flags) << 56)).to_le_bytes());
    put(&mut r, 8, &offset.to_le_bytes());
    put(&mut r, 16, &original.to_le_bytes());
    r
}

/// Header, the resources in order, then the lookup table (one entry per resource, in order).
fn image(resources: &[Resource]) -> Vec<u8> {
    let mut body = vec![0u8; 208];
    let mut lookup = Vec::new();
    for r in resources {
        let mut e = vec![0u8; 50];
        let size = r.stored.len() as u64;
        let at = body.len() as u64;
        put(&mut e, 0, &reshdr(size, r.flags, at, r.original));
        put(&mut e, 24, &r.part.to_le_bytes());
        put(&mut e, 30, &r.hash);
        lookup.extend(e);
        body.extend_from_slice(&r.stored);
    }
    let images = resources.iter().filter(|r| r.flags & METADATA != 0).count();
    let at = body.len() as u64;
    let len = lookup.len() as u64;
    body.extend(lookup);
    put(&mut body, 0, b"MSWIM\0\0\0");
    put(&mut body, 8, &208u32.to_le_bytes());
    put(&mut body, 16, &XPRESS_FLAGS.to_le_bytes());
    put(&mut body, 20, &32768u32.to_le_bytes());
    put(&mut body, 40, &1u16.to_le_bytes());
    put(&mut body, 42, &1u16.to_le_bytes());
    put(&mut body, 44, &(images as u32).to_le_bytes());
    put(&mut body, 48, &reshdr(len, RAW, at, len));
    body
}

const HELLO: &[u8] = b"hello world";

/// 70,000 bytes in runs: three chunks.
fn big() -> Vec<u8> {
    (0..70_000u32).map(|i| (i / 100 % 7) as u8 + b'a').collect()
}

fn inner() -> Vec<u8> {
    vec![b'i'; 1000]
}

fn tree() -> Vec<Node> {
    vec![
        node(
            "dir",
            [0; 20],
            Some(vec![
                file("inner.txt", &inner()),
                node("hollow", [0; 20], Some(vec![])),
            ]),
        ),
        file("hello.txt", HELLO),
        node("empty", [0; 20], None),
        node("missing", [0x11; 20], None),
        file("big.bin", &big()),
    ]
}

/// The metadata is XPRESS-compressed, as in the real image; `inner.txt` and `big.bin` are too.
fn with_tree(children: Vec<Node>) -> Vec<u8> {
    image(&[
        meta_of(packed(&metadata(children))),
        raw(HELLO),
        packed(&inner()),
        packed(&big()),
    ])
}

fn good() -> Vec<u8> {
    with_tree(tree())
}

// --- running the tool --------------------------------------------------------------------------------------------

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("wimkit-cli-files-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn write_temp(name: &str, bytes: &[u8]) -> String {
    let path = dir().join(name);
    std::fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().to_string()
}

fn out_path(name: &str) -> (PathBuf, String) {
    let path = dir().join(name);
    let _ = std::fs::remove_file(&path);
    let text = path.to_str().unwrap().to_string();
    (path, text)
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wimkit-cli"))
        .args(args)
        .output()
        .unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn code(args: &[&str]) -> i32 {
    run(args).status.code().unwrap()
}

/// Standard output of a command that must succeed.
fn stdout(args: &[&str]) -> Vec<u8> {
    let r = run(args);
    assert_eq!(r.status.code(), Some(0), "{args:?}: {}", text(&r.stderr));
    r.stdout
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn row(path: &str, kind: &str, size: &str, hash: &[u8; 20]) -> String {
    format!(
        "{{\"path\":\"{path}\",\"kind\":\"{kind}\",\"size\":{size},\"hash\":\"{}\"}}",
        hex(hash)
    )
}

// --- list --files ------------------------------------------------------------------------------------------------

#[test]
fn list_files_json_has_every_entry_with_kind_size_and_hash() {
    let p = write_temp("list.wim", &good());
    let out = text(&stdout(&["list", &p, "--files", "--json"]));
    assert_eq!(out.lines().count(), 1);
    let rows = [
        row(r"\\", "dir", "0", &[0; 20]),
        row(r"\\dir", "dir", "0", &[0; 20]),
        row(r"\\dir\\inner.txt", "file", "1000", &sha1(&inner())),
        row(r"\\dir\\hollow", "dir", "0", &[0; 20]),
        row(r"\\hello.txt", "file", "11", &sha1(HELLO)),
        row(r"\\empty", "file", "0", &[0; 20]),
        row(r"\\missing", "file", "null", &[0x11; 20]),
        row(r"\\big.bin", "file", "70000", &sha1(&big())),
    ];
    let want = format!(
        "\"image\":1,\"entries\":[{}],\"files\":5,\"directories\":3,\"cut\":false,\"notes\":[]}}",
        rows.join(",")
    );
    assert!(out.contains(&want), "{out}\nwant {want}");
}

#[test]
fn a_root_without_a_subdirectory_offset_is_still_a_directory() {
    let mut meta = metadata(Vec::new());
    put(&mut meta, 24, &[0; 8]);
    let p = write_temp("bare.wim", &image(&[meta_of(raw(&meta))]));
    let out = text(&stdout(&["list", &p, "--files", "--json"]));
    assert!(out.contains(&row(r"\\", "dir", "0", &[0; 20])), "{out}");
    assert!(out.contains("\"files\":0,\"directories\":1"), "{out}");
}

#[test]
fn list_files_human() {
    let p = write_temp("listh.wim", &good());
    let out = text(&stdout(&["list", &p, "--files"]));
    for needle in [
        format!("  dir              0  {}  \\\n", "0".repeat(40)),
        format!(
            "  file          1000  {}  \\dir\\inner.txt\n",
            hex(&sha1(&inner()))
        ),
        format!("  file             ?  {}  \\missing\n", "11".repeat(20)),
        "listed: 5 files, 3 directories".to_string(),
    ] {
        assert!(out.contains(&needle), "missing {needle:?} in {out}");
    }
    assert!(!out.contains("note:"), "{out}");
}

#[test]
fn list_files_limit_cuts_and_says_so() {
    let p = write_temp("limit.wim", &good());
    let out = text(&stdout(&["list", &p, "--files", "--limit", "3", "--json"]));
    assert_eq!(out.matches("\"path\"").count(), 3, "{out}");
    assert!(
        out.contains("\"files\":1,\"directories\":2,\"cut\":true"),
        "{out}"
    );
    assert!(out.contains("cut at 3 entries"));
    // exactly as many entries as there are is not a cut
    let out = text(&stdout(&["list", &p, "--files", "--limit", "8", "--json"]));
    assert!(out.contains("\"cut\":false"), "{out}");
    let out = text(&stdout(&["list", &p, "--files", "--limit", "7"]));
    assert!(
        out.contains("note: the file listing was cut at 7 entries"),
        "{out}"
    );
    let out = text(&stdout(&["list", &p, "--files", "--limit", "0"]));
    assert!(out.contains("listed: 0 files, 0 directories"), "{out}");
}

#[test]
fn list_files_output_is_capped_in_bytes() {
    // one directory with a long name, repeated in every child's path
    let long = "d".repeat(30_000);
    let children = (0..700)
        .map(|i| node(&format!("f{i}"), [0; 20], None))
        .collect();
    let tree = vec![node(&long, [0; 20], Some(children))];
    let p = write_temp("cap.wim", &image(&[meta_of(raw(&metadata(tree)))]));
    for json in [false, true] {
        let mut args = vec!["list", &p, "--files", "--limit", "100000"];
        if json {
            args.push("--json");
        }
        let out = text(&stdout(&args));
        assert!(out.len() < (16 << 20) + 4096, "{}", out.len());
        assert!(out.len() > (16 << 20) - 100_000, "{}", out.len());
        assert!(out.contains("the output cap of 16777216 bytes"));
    }
}

#[test]
fn names_are_escaped_for_a_terminal_and_kept_in_json() {
    let names = [
        "a\u{1b}[2J",
        "del\u{7f}",
        "csi\u{9b}",
        "rtl\u{202e}txt",
        "x\\y/z",
        "n\0l",
        "q\"uote",
    ];
    let mut nodes: Vec<Node> = names.iter().map(|n| node(n, [0; 20], None)).collect();
    nodes.push(Node {
        name: vec![u16::from(b's'), 0xD800],
        hash: [0; 20],
        streams: Vec::new(),
        children: None,
    });
    let p = write_temp("names.wim", &with_tree(nodes));
    let human = text(&stdout(&["list", &p, "--files"]));
    for needle in [
        r"\a<U+001B>[2J",
        r"\del<U+007F>",
        r"\csi<U+009B>",
        r"\rtl<U+202E>txt",
        r"\x<U+005C>y<U+002F>z",
        r"\n<U+0000>l",
        "\\q\"uote",
        "\\s\u{fffd}",
    ] {
        assert!(human.contains(needle), "missing {needle:?} in {human:?}");
    }
    let unsafe_char = |c: char| c.is_control() || c == '\u{202e}';
    assert!(
        !human.chars().any(|c| c != '\n' && unsafe_char(c)),
        "{human:?}"
    );
    let json = text(&stdout(&["list", &p, "--files", "--json"]));
    for needle in [
        r"\\a\u001b[2J",
        r"\\del\u007f",
        r"\\csi\u009b",
        r"\\rtl\u202etxt",
        r"\\x<U+005C>y<U+002F>z",
        r"\\n<U+0000>l",
        r#"\\q\"uote"#,
    ] {
        assert!(json.contains(needle), "missing {needle:?} in {json:?}");
    }
    assert!(!json.trim_end().chars().any(unsafe_char), "{json:?}");
}

#[test]
fn xml_image_names_are_escaped_for_a_terminal() {
    let mut xml = vec![0xFF, 0xFE];
    for u in "<WIM><IMAGE INDEX=\"1\"><NAME>a\u{9b}b</NAME></IMAGE></WIM>".encode_utf16() {
        xml.extend_from_slice(&u.to_le_bytes());
    }
    let mut img = good();
    let (at, len) = (img.len() as u64, xml.len() as u64);
    img.extend(xml);
    put(&mut img, 72, &reshdr(len, RAW, at, len));
    let p = write_temp("xmlname.wim", &img);
    let out = text(&stdout(&["list", &p, "--images"]));
    assert!(out.contains("a<U+009B>b"), "{out:?}");
}

#[test]
fn sizes_come_from_the_first_data_entry_with_the_hash() {
    let data = b"twice in the table";
    let resource = |flags: u8, original: u64| Resource {
        stored: Vec::new(),
        flags,
        original,
        part: 1,
        hash: sha1(data),
    };
    let meta = metadata(vec![file("f", data)]);
    let mut other_metadata = meta_of(raw(b""));
    other_metadata.hash = sha1(data);
    let img = image(&[
        meta_of(raw(&meta)),
        resource(0x01, 1), // free
        other_metadata,
        resource(RAW, 7),
        resource(RAW, 9),
    ]);
    let p = write_temp("dup.wim", &img);
    let out = text(&stdout(&["list", &p, "--files", "--json"]));
    assert!(
        out.contains(&row(r"\\f", "file", "7", &sha1(data))),
        "{out}"
    );
}

#[test]
fn a_zero_hash_with_stream_entries_is_not_called_empty() {
    let mut n = node("s", [0; 20], None);
    n.streams = vec![("ads", sha1(HELLO))];
    let p = write_temp("streams.wim", &with_tree(vec![n]));
    let out = text(&stdout(&["list", &p, "--files", "--json"]));
    assert!(
        out.contains(&row(r"\\s", "file", "null", &[0; 20])),
        "{out}"
    );
    let r = run(&["extract", &p, "--path", "s"]);
    assert_eq!(r.status.code(), Some(5), "{}", text(&r.stderr));
}

/// The layout a third-party writer (7-Zip) produces for a file with alternate streams: the entry's hash is zero and
/// the data is the stream entry with no name (`docs/sources.md`, secondary).
#[test]
fn the_data_of_a_file_with_streams_is_its_unnamed_stream() {
    let mut a = node("a", [0; 20], None);
    a.streams = vec![("", sha1(HELLO)), ("ads", sha1(&inner()))];
    let mut e = node("e", [0; 20], None);
    e.streams = vec![("", [0; 20]), ("ads", sha1(HELLO))];
    let mut d = node("d", [0; 20], Some(vec![]));
    d.streams = vec![("ads", sha1(HELLO))];
    let p = write_temp("unnamed.wim", &with_tree(vec![a, e, d]));
    let out = text(&stdout(&["list", &p, "--files", "--json"]));
    for want in [
        row(r"\\a", "file", "11", &sha1(HELLO)),
        row(r"\\e", "file", "0", &[0; 20]),
        row(r"\\d", "dir", "0", &[0; 20]),
    ] {
        assert!(out.contains(&want), "{want}\n{out}");
    }
    assert_eq!(stdout(&["extract", &p, "--path", "a"]), HELLO);
    assert_eq!(stdout(&["extract", &p, "--path", "e"]), b"");
}

fn two_images() -> Vec<u8> {
    image(&[
        meta_of(raw(&metadata(vec![file("one", HELLO)]))),
        raw(HELLO),
        meta_of(packed(&metadata(vec![file("two", &inner())]))),
        packed(&inner()),
    ])
}

#[test]
fn image_n_is_the_nth_metadata_entry() {
    let p = write_temp("two.wim", &two_images());
    let first = text(&stdout(&["list", &p, "--files"]));
    assert!(
        first.contains(r"\one") && !first.contains(r"\two"),
        "{first}"
    );
    assert!(first.contains("table order (unverified)"), "{first}");
    let second = text(&stdout(&["list", &p, "--files", "--image", "2", "--json"]));
    assert!(second.contains("\"image\":2"), "{second}");
    assert!(
        second.contains(r"\\two") && !second.contains(r"\\one"),
        "{second}"
    );
    assert_eq!(
        stdout(&["extract", &p, "--path", "two", "--image", "2"]),
        inner()
    );
    assert_eq!(code(&["extract", &p, "--path", "two"]), 2);
    assert_eq!(code(&["list", &p, "--files", "--image", "3"]), 2);
    assert_eq!(code(&["extract", &p, "--path", "one", "--image", "3"]), 2);
}

#[test]
fn usage_errors() {
    let p = write_temp("usage.wim", &good());
    for args in [
        vec!["list", &p, "--image", "1"],
        vec!["list", &p, "--files", "--image", "0"],
        vec!["list", &p, "--files", "--images"],
        vec!["list", &p, "--files", "--resources"],
        vec!["info", &p, "--files"],
        vec!["extract", &p, "--index", "1", "--image", "1"],
        vec!["extract", &p, "--index", "1", "--path", "empty"],
        vec!["extract", &p, "--hash", "00", "--path", "empty"],
        vec!["extract", &p, "--path"],
    ] {
        assert_eq!(code(&args), 4, "{args:?}");
    }
}

// --- extract -----------------------------------------------------------------------------------------------------

#[test]
fn extract_by_path_stored_and_compressed() {
    let p = write_temp("path.wim", &good());
    let get = |path: &str| stdout(&["extract", &p, "--path", path]);
    assert_eq!(get(r"\hello.txt"), HELLO);
    assert_eq!(get("hello.txt"), HELLO);
    assert_eq!(get("/dir/inner.txt"), inner());
    assert_eq!(get(r"dir\inner.txt"), inner());
    let (out, name) = out_path("big.out");
    let r = run(&["extract", &p, "--path", "big.bin", "-o", &name]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    assert_eq!(std::fs::read(&out).unwrap(), big());
    let done = text(&r.stderr);
    assert!(done.contains("extracted 70000 bytes"), "{done}");
    assert!(done.contains(&hex(&sha1(&big()))) && done.contains("(verified)"));
    // never overwritten
    assert_eq!(
        code(&["extract", &p, "--path", "hello.txt", "-o", &name]),
        4
    );
    assert_eq!(std::fs::read(&out).unwrap(), big());
}

#[test]
fn extract_compressed_by_hash_and_index() {
    let p = write_temp("hash.wim", &good());
    let hash = hex(&sha1(&big()));
    assert_eq!(stdout(&["extract", &p, "--hash", &hash]), big());
    assert_eq!(stdout(&["extract", &p, "--index", "2"]), inner());
}

#[test]
fn extract_an_empty_file() {
    let p = write_temp("empty.wim", &good());
    let (out, name) = out_path("empty.out");
    let r = run(&["extract", &p, "--path", "empty", "-o", &name]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    assert_eq!(std::fs::read(&out).unwrap(), b"");
    assert!(text(&r.stderr).contains("da39a3ee5e6b4b0d3255bfef95601890afd80709"));
    assert!(text(&r.stderr).contains("not compared"));
}

#[test]
fn extract_by_path_refusals() {
    let p = write_temp("refuse.wim", &good());
    let (out, name) = out_path("refuse.out");
    for (path, want) in [
        ("HELLO.TXT", 2),
        ("nothing", 2),
        (r"hello.txt\x", 2),
        ("dir", 2),
        ("dir/hollow", 2),
        ("missing", 2),
        ("", 4),
        (r"\", 4),
        (r"\\hello.txt", 4),
        ("dir\\", 4),
        (".", 4),
        ("./hello.txt", 4),
        (r"dir\..\hello.txt", 4),
    ] {
        let r = run(&["extract", &p, "--path", path, "-o", &name]);
        assert_eq!(r.status.code(), Some(want), "{path:?}: {}", text(&r.stderr));
        assert!(!out.exists(), "{path:?}");
    }
    let r = run(&["extract", &p, "--path", "dir"]);
    assert!(text(&r.stderr).contains("is a directory"));
}

#[test]
fn dot_and_separator_names_cannot_be_reached() {
    let names = ["..", ".", "a/b", r"c\d"];
    let nodes = names.iter().map(|n| file(n, HELLO)).collect();
    let p = write_temp("dots.wim", &with_tree(nodes));
    for n in names {
        let want = if n.len() < 3 { 4 } else { 2 };
        assert_eq!(code(&["extract", &p, "--path", n]), want, "{n:?}");
    }
}

#[test]
fn the_size_cap_is_on_the_expanded_size() {
    let p = write_temp("max.wim", &good());
    // big.bin is stored in far fewer bytes than 69999
    assert!(chunked(&big()).len() < 60_000);
    let r = run(&["extract", &p, "--path", "big.bin", "--max-bytes", "69999"]);
    assert_eq!(r.status.code(), Some(3), "{}", text(&r.stderr));
    assert_eq!(r.stdout.len(), 0);
    assert_eq!(
        stdout(&["extract", &p, "--path", "big.bin", "--max-bytes", "70000"]),
        big()
    );
}

#[test]
fn a_damaged_or_mismatched_compressed_resource_writes_nothing() {
    // a wrong SHA-1 in the lookup table
    let mut wrong = packed(&big());
    wrong.hash = [9; 20];
    let meta = metadata(vec![node("f", [9; 20], None)]);
    let p = write_temp("wrong.wim", &image(&[meta_of(raw(&meta)), wrong]));
    let (out, name) = out_path("wrong.out");
    assert_eq!(code(&["extract", &p, "--path", "f", "-o", &name]), 2);
    assert!(!out.exists());
    let r = run(&["extract", &p, "--path", "f", "--no-verify", "-o", &name]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    assert_eq!(std::fs::read(&out).unwrap(), big());
    assert!(text(&r.stderr).contains("not compared"));
    // a last chunk that does not decompress: nothing is written, even without the hash comparison
    let mut bad = packed(&big());
    let end = bad.stored.len();
    let last = xpress(&big()[65536..]).len();
    bad.stored[end - last..end - last + 256].fill(0);
    let p = write_temp("damaged.wim", &image(&[bad]));
    let (out, name) = out_path("damaged.out");
    for extra in [None, Some("--no-verify")] {
        let mut args = vec!["extract", &p, "--index", "0", "-o", &name];
        args.extend(extra);
        assert_eq!(code(&args), 2);
        assert!(!out.exists());
    }
}

#[test]
fn what_is_not_supported_exits_5() {
    // LZX: the compressed metadata cannot be read, nor a compressed file
    let mut lzx = good();
    put(&mut lzx, 16, &0x0004_0002u32.to_le_bytes());
    let p = write_temp("lzx.wim", &lzx);
    assert_eq!(code(&["list", &p, "--files"]), 5);
    assert_eq!(code(&["extract", &p, "--path", "hello.txt"]), 5);
    assert_eq!(code(&["extract", &p, "--index", "2"]), 5);
    // a chunk size this tool does not read
    let mut chunk = good();
    put(&mut chunk, 20, &65536u32.to_le_bytes());
    let p = write_temp("chunk.wim", &chunk);
    assert_eq!(code(&["list", &p, "--files"]), 5);
    // LZMS in the header
    let mut lzms = good();
    put(&mut lzms, 16, &0x0008_0002u32.to_le_bytes());
    let p = write_temp("lzms.wim", &lzms);
    assert_eq!(code(&["info", &p]), 5);
    // an unknown resource flag (solid, perhaps), even on a stored resource
    let mut solid = raw(HELLO);
    solid.flags = 0x10;
    let p = write_temp("solid.wim", &image(&[solid]));
    let r = run(&["extract", &p, "--index", "0"]);
    assert_eq!(r.status.code(), Some(5), "{}", text(&r.stderr));
    assert_eq!(r.stdout.len(), 0);
    // metadata in another part of a split set
    let mut away = meta_of(raw(&metadata(tree())));
    away.part = 2;
    let mut img = image(&[away]);
    // as a one-part file, part 2 cannot exist: the file is invalid, not split
    let p = write_temp("badaway.wim", &img);
    assert_eq!(code(&["list", &p, "--files"]), 2);
    put(&mut img, 42, &2u16.to_le_bytes());
    let p = write_temp("away.wim", &img);
    assert_eq!(code(&["list", &p, "--files"]), 5);
}

#[test]
fn a_compressed_resource_outside_the_file_is_invalid() {
    let mut img = good();
    let data_entry = img.len() - 50;
    let header = reshdr(100, COMPRESSED, 1 << 40, 70_000);
    put(&mut img, data_entry, &header);
    let p = write_temp("outside.wim", &img);
    let r = run(&["extract", &p, "--index", "3"]);
    assert_eq!(r.status.code(), Some(2));
    assert!(text(&r.stderr).contains("outside the file"));
}

#[test]
fn a_chunk_table_above_the_cap_is_a_limit() {
    // 2^22 + 1 chunks above 4 GiB: 8-byte entries, 32 MiB of table inside a 40 MiB (zero-filled) file
    let original = 32768u64 * ((1 << 22) + 1);
    let mut img = image(&[Resource {
        stored: Vec::new(),
        flags: COMPRESSED,
        original,
        part: 1,
        hash: [1; 20],
    }]);
    let lookup = img.len() - 50;
    put(&mut img, lookup, &reshdr(40 << 20, COMPRESSED, 0, original));
    let p = write_temp("table.wim", &img);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&p)
        .unwrap()
        .set_len(41 << 20)
        .unwrap();
    let r = run(&["extract", &p, "--index", "0", "--max-bytes", "999999999999"]);
    std::fs::remove_file(&p).unwrap();
    assert_eq!(r.status.code(), Some(3), "{}", text(&r.stderr));
    assert!(text(&r.stderr).contains("chunk table"));
}

#[test]
fn the_metadata_is_checked_against_its_hash_and_capped() {
    let meta = metadata(tree());
    for mut r in [meta_of(raw(&meta)), meta_of(packed(&meta))] {
        r.hash = [3; 20];
        let p = write_temp("metahash.wim", &image(&[r, raw(HELLO)]));
        assert_eq!(code(&["list", &p, "--files"]), 2);
        // --no-verify is about the file's data, not the metadata
        let r = run(&["extract", &p, "--path", "hello.txt", "--no-verify"]);
        assert_eq!(r.status.code(), Some(2));
        assert_eq!(r.stdout.len(), 0);
    }
    for (original, want) in [((64u64 << 20) + 1, 3), (64 << 20, 2)] {
        let mut r = meta_of(packed(&meta));
        r.original = original;
        let p = write_temp("metabig.wim", &image(&[r]));
        let r = run(&["list", &p, "--files"]);
        assert_eq!(r.status.code(), Some(want), "{}", text(&r.stderr));
    }
}

#[test]
fn a_damaged_tree_is_invalid_and_prints_nothing() {
    let mut meta = metadata(tree());
    // the first child of the root points back at the root
    let first = usize::try_from(u64::from_le_bytes(meta[24..32].try_into().unwrap())).unwrap();
    put(&mut meta, first + 16, &8u64.to_le_bytes());
    let p = write_temp("loop.wim", &image(&[meta_of(raw(&meta))]));
    let r = run(&["list", &p, "--files"]);
    assert_eq!(r.status.code(), Some(2), "{}", text(&r.stderr));
    assert_eq!(r.stdout.len(), 0);
}

/// Every command must end with a documented exit code, never a panic (101) or a signal.
fn assert_survives(bytes: &[u8], what: &str) {
    let p = write_temp("hostile.wim", bytes);
    for args in [
        vec!["list", p.as_str(), "--files"],
        vec!["list", p.as_str(), "--files", "--json", "--image", "2"],
        vec!["extract", p.as_str(), "--path", "big.bin"],
        vec!["extract", p.as_str(), "--path", r"dir\inner.txt"],
    ] {
        let got = run(&args).status.code();
        assert!(
            matches!(got, Some(0 | 2 | 3 | 4 | 5)),
            "{what}: {args:?}: {got:?}"
        );
    }
}

#[test]
fn hostile_images_never_panic() {
    let img = good();
    for len in (0..img.len()).step_by(97) {
        assert_survives(&img[..len], &format!("cut at {len}"));
    }
    // flips in the header, the compressed streams and the lookup table
    for at in (0..img.len()).step_by(41) {
        let mut copy = img.clone();
        copy[at] ^= if at % 2 == 0 { 0xFF } else { 0x01 };
        assert_survives(&copy, &format!("byte {at}"));
    }
    // flips in the metadata itself, with its SHA-1 recomputed so that the tree reader sees them
    let meta = metadata(tree());
    for at in (0..meta.len() - 4096).step_by(5) {
        let mut copy = meta.clone();
        copy[at] ^= if at % 2 == 0 { 0xFF } else { 0x08 };
        let img = image(&[
            meta_of(raw(&copy)),
            raw(HELLO),
            packed(&inner()),
            packed(&big()),
        ]);
        assert_survives(&img, &format!("metadata byte {at}"));
    }
}

// --- the real sample ---------------------------------------------------------------------------------------------

const SAMPLE: &str = r"D:\data\wim-samples\drtm-4fcb5cbd7f45.wim";

#[test]
fn the_real_sample_lists_and_extracts() {
    let sample = std::env::var("WIMKIT_SAMPLE").unwrap_or_else(|_| SAMPLE.to_string());
    if !std::path::Path::new(&sample).exists() {
        eprintln!("skipped: no sample WIM at {sample}");
        return;
    }
    let out = text(&stdout(&["list", &sample, "--files", "--json"]));
    assert_eq!(out.matches("\"kind\":\"file\"").count(), 53, "{out}");
    assert!(out.contains("\"files\":53,"), "{out}");
    assert!(!out.contains("\"size\":null"), "{out}");
    let key = "DrtmAuth1KeyDelegate.bin\",\"kind\":\"file\",\"size\":";
    let at = out.find(key).expect("the delegate key is listed");
    let start = out[..at].rfind("\"path\":\"").unwrap() + 8;
    let path = out[start..at].replace(r"\\", r"\") + "DrtmAuth1KeyDelegate.bin";
    let hash = &out[at..][out[at..].find("\"hash\":\"").unwrap() + 8..][..40];
    let data = stdout(&["extract", &sample, "--path", &path]);
    assert_ne!(data, b"");
    assert_eq!(hex(&sha1(&data)), hash);
}

/// A file with alternate streams, as 7-Zip 26.00 writes it (a third-party writer: secondary evidence). The sample and
/// its source tree are described in the library's `tests/sevenzip.rs`; skips when they are absent.
#[test]
fn the_seven_zip_sample_extracts_files_that_have_streams() {
    let dir = std::env::var("WIMKIT_7Z_DIR")
        .unwrap_or_else(|_| r"D:\data\wim-samples\sevenzip".to_string());
    let wim = PathBuf::from(dir).join("full.wim");
    if !wim.is_file() {
        eprintln!("skipped: no 7-Zip sample at {}", wim.display());
        return;
    }
    let wim = wim.to_str().unwrap();
    assert_eq!(
        stdout(&["extract", wim, "--path", "ads.txt"]),
        b"main stream\n"
    );
    assert_eq!(stdout(&["extract", wim, "--path", "adsonly.txt"]), b"");
    let out = text(&stdout(&["list", wim, "--files", "--json"]));
    for want in [
        row(r"\\ads.txt", "file", "12", &sha1(b"main stream\n")),
        row(r"\\adsonly.txt", "file", "0", &[0; 20]),
        row(r"\\dir1", "dir", "0", &[0; 20]),
    ] {
        assert!(out.contains(&want), "{want}\n{out}");
    }
}
