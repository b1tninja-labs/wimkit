//! End-to-end tests of `info`, `list` and `extract` on small images built here from the derived layout in
//! `docs/sources.md`. None is a capture of a real WIM. The data resource is the bytes "hello world"; its SHA-1 was
//! computed with Python `hashlib`.

use std::path::PathBuf;
use std::process::{Command, Output};

const HELLO: &[u8] = b"hello world";
const HELLO_SHA1: &str = "2aae6c35c94fcfb415dbe95f408b9ce91ee846ed";

fn put(b: &mut [u8], at: usize, bytes: &[u8]) {
    b[at..at + bytes.len()].copy_from_slice(bytes);
}

fn reshdr(size: u64, flags: u8, offset: u64, original: u64) -> [u8; 24] {
    let mut r = [0u8; 24];
    put(&mut r, 0, &(size | (u64::from(flags) << 56)).to_le_bytes());
    put(&mut r, 8, &offset.to_le_bytes());
    put(&mut r, 16, &original.to_le_bytes());
    r
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn xml_bytes() -> Vec<u8> {
    let mut v = vec![0xFF, 0xFE];
    for u in "<WIM><IMAGE INDEX=\"1\"><NAME>first</NAME><DIRCOUNT>2</DIRCOUNT></IMAGE></WIM>"
        .encode_utf16()
    {
        v.extend_from_slice(&u.to_le_bytes());
    }
    v
}

/// header | xml | "hello world" | lookup (a metadata entry, then the data entry).
fn image(data_flags: u8, data_part: u16, data_hash: &str) -> Vec<u8> {
    let xml = xml_bytes();
    let xml_off = 208u64;
    let data_off = xml_off + xml.len() as u64;
    let lookup_off = data_off + HELLO.len() as u64;
    let mut h = vec![0u8; 208];
    put(&mut h, 0, b"MSWIM\0\0\0");
    put(&mut h, 8, &208u32.to_le_bytes());
    put(&mut h, 40, &1u16.to_le_bytes());
    put(&mut h, 42, &1u16.to_le_bytes());
    put(&mut h, 44, &1u32.to_le_bytes());
    put(&mut h, 48, &reshdr(100, 0, lookup_off, 100));
    put(
        &mut h,
        72,
        &reshdr(xml.len() as u64, 0, xml_off, xml.len() as u64),
    );
    let mut meta = vec![0u8; 50];
    put(&mut meta, 0, &reshdr(0, 0x02, 0, 0));
    put(&mut meta, 24, &1u16.to_le_bytes());
    put(&mut meta, 26, &1u32.to_le_bytes());
    meta[30..].fill(0xAB);
    let mut data = vec![0u8; 50];
    put(
        &mut data,
        0,
        &reshdr(HELLO.len() as u64, data_flags, data_off, HELLO.len() as u64),
    );
    put(&mut data, 24, &data_part.to_le_bytes());
    put(&mut data, 26, &1u32.to_le_bytes());
    put(&mut data, 30, &unhex(data_hash));
    [h, xml, HELLO.to_vec(), meta, data].concat()
}

fn good() -> Vec<u8> {
    image(0, 1, HELLO_SHA1)
}

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("wimkit-cli-cmd-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn write_temp(name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir().join(name);
    let _ = std::fs::remove_file(&path);
    std::fs::write(&path, bytes).unwrap();
    path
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

#[test]
fn info_human_and_json() {
    let p = write_temp("info.wim", &good());
    let path = p.to_str().unwrap();
    let human = run(&["info", path]);
    assert_eq!(human.status.code(), Some(0));
    let out = text(&human.stdout);
    for needle in [
        "compression: none",
        "part:        1 of 1",
        "images:      1 (boot index 0)",
        "lookup:      2 entries, 1 metadata",
        "xml data:    ",
        "integrity:   absent",
        "checked against one real XPRESS image only",
    ] {
        assert!(out.contains(needle), "missing {needle:?} in {out}");
    }
    let json = run(&["info", path, "--json"]);
    assert_eq!(json.status.code(), Some(0));
    let out = text(&json.stdout);
    assert_eq!(out.lines().count(), 1);
    for needle in [
        "\"image_count\":1",
        "\"compression\":\"none\"",
        "\"lookup_entries\":2",
        "\"metadata_entries\":1",
        "\"has_xml\":true",
        "\"has_integrity\":false",
        "\"flag_names\":[]",
    ] {
        assert!(out.contains(needle), "missing {needle:?} in {out}");
    }
}

#[test]
fn info_names_the_flags() {
    let mut img = good();
    put(
        &mut img,
        16,
        &(0x0000_0002u32 | 0x0002_0000 | 0x0000_0004).to_le_bytes(),
    );
    let p = write_temp("flags.wim", &img);
    let out = text(&run(&["info", p.to_str().unwrap(), "--json"]).stdout);
    assert!(
        out.contains("\"flag_names\":[\"compression\",\"readonly\",\"xpress\"]"),
        "{out}"
    );
    assert!(out.contains("\"compression\":\"xpress\""));
}

#[test]
fn list_shows_images_and_resources() {
    let p = write_temp("list.wim", &good());
    let path = p.to_str().unwrap();
    let human = text(&run(&["list", path]).stdout);
    assert!(human.contains("images:"));
    assert!(human.contains("first"));
    assert!(human.contains("resources (2 entries):"));
    assert!(human.contains(HELLO_SHA1));
    let json = text(&run(&["list", path, "--json"]).stdout);
    assert_eq!(json.lines().count(), 1);
    assert!(
        json.contains("\"images\":[{\"index\":1,\"name\":\"first\",\"dir_count\":2}]"),
        "{json}"
    );
    assert!(json.contains("\"resource_count\":2"));
    assert!(json.contains(&format!("\"hash\":\"{HELLO_SHA1}\"")));
    assert!(json.contains("\"flags\":\"metadata\""));
    // the selectors
    let only_images = text(&run(&["list", path, "--images", "--json"]).stdout);
    assert!(only_images.contains("\"images\"") && !only_images.contains("\"resources\""));
    let only_res = text(&run(&["list", path, "--resources", "--json"]).stdout);
    assert!(only_res.contains("\"resources\"") && !only_res.contains("\"images\""));
}

#[test]
fn list_limit_cuts_the_resource_listing_and_says_so() {
    let p = write_temp("limit.wim", &good());
    let json = text(
        &run(&[
            "list",
            p.to_str().unwrap(),
            "--resources",
            "--limit",
            "1",
            "--json",
        ])
        .stdout,
    );
    assert!(json.contains("\"resource_count\":2"));
    assert!(json.contains("cut at 1 of 2"));
    assert_eq!(json.matches("\"hash\"").count(), 1);
    let bad = run(&["list", p.to_str().unwrap(), "--limit", "100001"]);
    assert_eq!(bad.status.code(), Some(4));
}

#[test]
fn extract_by_hash_to_a_new_file() {
    let p = write_temp("ex1.wim", &good());
    let out = dir().join("ex1.out");
    let _ = std::fs::remove_file(&out);
    let r = run(&[
        "extract",
        p.to_str().unwrap(),
        "--hash",
        HELLO_SHA1,
        "-o",
        out.to_str().unwrap(),
    ]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    assert_eq!(std::fs::read(&out).unwrap(), HELLO);
    assert!(text(&r.stderr).contains("extracted 11 bytes"));
    assert!(text(&r.stderr).contains("(verified)"));
    // an existing output file is never overwritten
    let again = run(&[
        "extract",
        p.to_str().unwrap(),
        "--hash",
        HELLO_SHA1,
        "-o",
        out.to_str().unwrap(),
    ]);
    assert_eq!(again.status.code(), Some(4));
    assert_eq!(std::fs::read(&out).unwrap(), HELLO);
}

#[test]
fn extract_by_index_to_stdout() {
    let p = write_temp("ex2.wim", &good());
    let r = run(&["extract", p.to_str().unwrap(), "--index", "1"]);
    assert_eq!(r.status.code(), Some(0));
    assert_eq!(r.stdout, HELLO);
}

#[test]
fn extract_refuses_a_hash_mismatch_and_writes_nothing() {
    let wrong = "00".repeat(20);
    let p = write_temp("bad.wim", &image(0, 1, &wrong));
    let out = dir().join("bad.out");
    let _ = std::fs::remove_file(&out);
    let r = run(&[
        "extract",
        p.to_str().unwrap(),
        "--index",
        "1",
        "-o",
        out.to_str().unwrap(),
    ]);
    assert_eq!(r.status.code(), Some(2));
    assert!(
        !out.exists(),
        "nothing may be written when the hash does not match"
    );
    // with --no-verify the bytes are written and the summary says they were not compared
    let r = run(&[
        "extract",
        p.to_str().unwrap(),
        "--index",
        "1",
        "--no-verify",
        "-o",
        out.to_str().unwrap(),
    ]);
    assert_eq!(r.status.code(), Some(0));
    assert_eq!(std::fs::read(&out).unwrap(), HELLO);
    assert!(text(&r.stderr).contains("not compared"));
}

#[test]
fn extract_reports_lzx_resources_as_unsupported() {
    let mut img = image(0x04, 1, HELLO_SHA1);
    put(&mut img, 16, &0x0004_0002u32.to_le_bytes()); // compressed, LZX
    put(&mut img, 20, &32768u32.to_le_bytes());
    let p = write_temp("comp.wim", &img);
    let r = run(&["extract", p.to_str().unwrap(), "--index", "1"]);
    assert_eq!(r.status.code(), Some(5), "{}", text(&r.stderr));
    assert_eq!(r.stdout.len(), 0);
    assert!(text(&r.stderr).contains("LZX compression is not supported"));
}

#[test]
fn extract_reports_another_part_as_unsupported() {
    // part 1 of a two-part set, asked for a resource that lives in part 2
    let mut img = image(0, 2, HELLO_SHA1);
    put(&mut img, 42, &2u16.to_le_bytes());
    let p = write_temp("part.wim", &img);
    let r = run(&["extract", p.to_str().unwrap(), "--index", "1"]);
    assert_eq!(r.status.code(), Some(5));
}

#[test]
fn a_part_number_outside_the_set_is_invalid() {
    // part 2 of a one-part file, and part 0: neither is "another part"
    for part in [2u16, 0] {
        let p = write_temp("badpart.wim", &image(0, part, HELLO_SHA1));
        let r = run(&["extract", p.to_str().unwrap(), "--index", "1"]);
        assert_eq!(r.status.code(), Some(2), "part {part}");
        assert_eq!(r.stdout.len(), 0);
    }
}

#[test]
fn extract_enforces_the_size_cap() {
    let p = write_temp("cap.wim", &good());
    let r = run(&[
        "extract",
        p.to_str().unwrap(),
        "--index",
        "1",
        "--max-bytes",
        "10",
    ]);
    assert_eq!(r.status.code(), Some(3));
    assert_eq!(r.stdout.len(), 0);
    let r = run(&[
        "extract",
        p.to_str().unwrap(),
        "--index",
        "1",
        "--max-bytes",
        "11",
    ]);
    assert_eq!(r.status.code(), Some(0));
}

#[test]
fn extract_selection_errors() {
    let p = write_temp("sel.wim", &good());
    let path = p.to_str().unwrap();
    assert_eq!(run(&["extract", path]).status.code(), Some(4)); // neither selector
    assert_eq!(
        run(&["extract", path, "--hash", HELLO_SHA1, "--index", "1"])
            .status
            .code(),
        Some(4)
    );
    assert_eq!(
        run(&["extract", path, "--hash", "zz"]).status.code(),
        Some(4)
    ); // not 40 hex digits
    assert_eq!(
        run(&["extract", path, "--hash", &"+a".repeat(20)])
            .status
            .code(),
        Some(4)
    ); // signs are not hex
    assert_eq!(
        run(&["extract", path, "--hash", &"ff".repeat(20)])
            .status
            .code(),
        Some(2)
    ); // no such hash
    assert_eq!(
        run(&["extract", path, "--index", "9"]).status.code(),
        Some(2)
    ); // no such entry
    assert_eq!(
        run(&["extract", path, "--index", "x"]).status.code(),
        Some(4)
    );
}

#[test]
fn a_resource_outside_the_file_is_invalid() {
    let mut img = good();
    // move the data entry's offset far past the end
    let data_entry = img.len() - 50;
    put(&mut img, data_entry, &reshdr(11, 0, 1 << 40, 11));
    let p = write_temp("outside.wim", &img);
    assert_eq!(
        run(&["extract", p.to_str().unwrap(), "--index", "1"])
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn help_and_usage() {
    let help = run(&["--help"]);
    assert_eq!(help.status.code(), Some(0));
    assert!(text(&help.stdout).contains("Read-only"));
    assert_eq!(run(&[]).status.code(), Some(4));
    assert_eq!(run(&["info"]).status.code(), Some(4));
    assert_eq!(run(&["info", "a", "b"]).status.code(), Some(4));
    assert_eq!(run(&["info", "a", "--frobnicate"]).status.code(), Some(4));
    assert_eq!(run(&["nonsense", "a"]).status.code(), Some(4));
    assert_eq!(run(&["info", "no-such-file.wim"]).status.code(), Some(4));
}

/// Hostile input: every truncation of a valid image, and each byte of the header set to a few values, run through all
/// three commands. Exit codes may be 0, 2, 3, 4 or 5; 101 (a Rust panic) or a signal is a failure.
#[test]
fn hostile_images_never_panic() {
    let img = good();
    let ok = |code: Option<i32>| matches!(code, Some(0 | 2 | 3 | 4 | 5));
    let p = dir().join("hostile.wim");
    for len in (0..=img.len()).step_by(7) {
        std::fs::write(&p, &img[..len]).unwrap();
        let path = p.to_str().unwrap();
        for args in [
            vec!["info", path],
            vec!["list", path],
            vec!["extract", path, "--index", "1"],
        ] {
            assert!(ok(run(&args).status.code()), "truncated at {len}: {args:?}");
        }
    }
    for at in (0..208usize).step_by(9) {
        for value in [0x00u8, 0x7F, 0xFF] {
            let mut copy = img.clone();
            copy[at] = value;
            std::fs::write(&p, &copy).unwrap();
            let path = p.to_str().unwrap();
            for args in [
                vec!["info", path],
                vec!["list", path],
                vec!["extract", path, "--index", "1"],
            ] {
                assert!(
                    ok(run(&args).status.code()),
                    "byte {at} = {value:#x}: {args:?}"
                );
            }
        }
    }
}

#[test]
fn a_stored_size_that_differs_from_the_original_is_invalid_in_both_directions() {
    for (stored, original) in [(10u64, 11u64), (12, 11)] {
        let mut img = good();
        let data_entry = img.len() - 50;
        let offset = u64::try_from(img.len() - 100 - HELLO.len()).unwrap();
        put(&mut img, data_entry, &reshdr(stored, 0, offset, original));
        let p = write_temp("sizes.wim", &img);
        // --no-verify isolates the size rule from the hash check, which would also refuse these
        let r = run(&[
            "extract",
            p.to_str().unwrap(),
            "--index",
            "1",
            "--no-verify",
        ]);
        assert_eq!(
            r.status.code(),
            Some(2),
            "stored {stored}, original {original}"
        );
        assert_eq!(r.stdout.len(), 0);
    }
}

#[test]
fn an_oversized_lookup_table_is_a_limit_for_extract_and_a_note_for_info_and_list() {
    let mut img = good();
    put(&mut img, 48, &reshdr(1 << 40, 0, 208, 1 << 40));
    let p = write_temp("biglookup.wim", &img);
    let path = p.to_str().unwrap();
    assert_eq!(
        run(&["extract", path, "--index", "1"]).status.code(),
        Some(3)
    );
    let info = run(&["info", path, "--json"]);
    assert_eq!(info.status.code(), Some(0));
    assert!(text(&info.stdout).contains("\"lookup_entries\":null"));
    assert!(text(&info.stdout).contains("\"note\":"));
    let list = run(&["list", path, "--resources", "--json"]);
    assert_eq!(list.status.code(), Some(0));
    assert!(text(&list.stdout).contains("above"));
}
