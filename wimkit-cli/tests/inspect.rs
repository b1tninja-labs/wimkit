//! End-to-end tests of `wimkit-cli inspect` on small images built here from the derived layout in
//! `docs/sources.md`. None is a capture of a real WIM.

use std::path::PathBuf;
use std::process::Command;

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

fn xml_bytes() -> Vec<u8> {
    let mut v = vec![0xFF, 0xFE];
    for u in "<WIM><IMAGE INDEX=\"1\"><NAME>test \"q\"</NAME><DIRCOUNT>3</DIRCOUNT></IMAGE></WIM>"
        .encode_utf16()
    {
        v.extend_from_slice(&u.to_le_bytes());
    }
    v
}

/// header (208) + xml + one 50-byte lookup entry (a metadata resource), offsets chosen here.
fn image() -> Vec<u8> {
    let xml = xml_bytes();
    let xml_off = 208u64;
    let lookup_off = xml_off + xml.len() as u64;
    let mut h = vec![0u8; 208];
    put(&mut h, 0, b"MSWIM\0\0\0");
    put(&mut h, 8, &208u32.to_le_bytes());
    put(&mut h, 40, &1u16.to_le_bytes());
    put(&mut h, 42, &1u16.to_le_bytes());
    put(&mut h, 44, &1u32.to_le_bytes());
    put(&mut h, 48, &reshdr(50, 0, lookup_off, 50));
    put(
        &mut h,
        72,
        &reshdr(xml.len() as u64, 0, xml_off, xml.len() as u64),
    );
    let mut entry = vec![0u8; 50];
    put(&mut entry, 0, &reshdr(0, 0x02, 0, 0));
    put(&mut entry, 24, &1u16.to_le_bytes());
    put(&mut entry, 26, &1u32.to_le_bytes());
    entry[30..].fill(0xAB);
    [h, xml, entry].concat()
}

fn write_temp(name: &str, bytes: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("wimkit-cli-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn run(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_wimkit-cli"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn inspect_prints_one_line_of_json() {
    let path = write_temp("ok.wim", &image());
    let (code, stdout, _) = run(&["inspect", path.to_str().unwrap()]);
    assert_eq!(code, 0);
    assert_eq!(stdout.lines().count(), 1);
    for needle in [
        "\"image_count\":1",
        "\"part_number\":1",
        "\"resources\":{\"lookup_table\":{\"offset\":",
        "\"xml_data\":{\"offset\":208",
        "\"in_file\":true",
        "\"compression\":\"None\"",
        "\"entries\":1",
        "\"metadata\":1",
        "\"hash\":\"abababababababababababababababababababab\"",
        "\"index\":1",
        "\"name\":\"test \\\"q\\\"\"",
        "\"dir_count\":3",
        "checked against one real XPRESS image only",
    ] {
        assert!(stdout.contains(needle), "missing {needle} in {stdout}");
    }
    // the metadata count matches the image count, so no mismatch note
    assert!(!stdout.contains("differs from the header"));
}

#[test]
fn a_file_that_is_not_a_wim_exits_2() {
    let path = write_temp("junk.bin", &[0u8; 300]);
    let (code, stdout, stderr) = run(&["inspect", path.to_str().unwrap()]);
    assert_eq!(code, 2);
    assert_eq!(stdout, "");
    assert!(stderr.starts_with("invalid:"));
}

#[test]
fn a_lookup_table_outside_the_file_exits_2() {
    let mut img = image();
    put(&mut img, 48, &reshdr(50, 0, 1 << 40, 50));
    let path = write_temp("outside.wim", &img);
    let (code, _, stderr) = run(&["inspect", path.to_str().unwrap()]);
    assert_eq!(code, 2, "{stderr}");
}

#[test]
fn an_oversized_lookup_table_exits_3() {
    let mut img = image();
    put(&mut img, 48, &reshdr(1 << 40, 0, 208, 1 << 40));
    let path = write_temp("big.wim", &img);
    let (code, _, _) = run(&["inspect", path.to_str().unwrap()]);
    assert_eq!(code, 3);
}

#[test]
fn a_mismatched_metadata_count_is_noted_not_fatal() {
    let mut img = image();
    put(&mut img, 44, &2u32.to_le_bytes());
    let path = write_temp("count.wim", &img);
    let (code, stdout, _) = run(&["inspect", path.to_str().unwrap()]);
    assert_eq!(code, 0);
    assert!(stdout.contains("differs from the header"));
}

#[test]
fn usage_and_missing_files_exit_4() {
    assert_eq!(run(&[]).0, 4);
    assert_eq!(run(&["frobnicate", "x"]).0, 4);
    assert_eq!(run(&["inspect", "no-such-file.wim"]).0, 4);
}

#[test]
fn a_compressed_lookup_table_is_noted_and_not_read() {
    let mut img = image();
    // the lookup table's resource header flags: compressed
    put(
        &mut img,
        48,
        &reshdr(50, 0x04, 208 + xml_bytes().len() as u64, 50),
    );
    let path = write_temp("compressed.wim", &img);
    let (code, stdout, _) = run(&["inspect", path.to_str().unwrap()]);
    assert_eq!(code, 0);
    assert!(stdout.contains("\"lookup\":null"), "{stdout}");
    assert!(stdout.contains("the lookup table is compressed"));
}

#[test]
fn an_oversized_xml_resource_exits_3() {
    let mut img = image();
    put(&mut img, 72, &reshdr(1 << 40, 0, 208, 1 << 40));
    let path = write_temp("bigxml.wim", &img);
    let (code, _, _) = run(&["inspect", path.to_str().unwrap()]);
    assert_eq!(code, 3);
}
