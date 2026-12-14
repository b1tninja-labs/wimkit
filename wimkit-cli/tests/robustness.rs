//! Defects found by an adversarial review: how the tool ends when its output cannot be written, when an argument is not
//! Unicode, and when one of the library's caps is hit. Every image is built here.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use wimkit::sha1::sha1;

const METADATA: u8 = 0x02;

fn put(b: &mut [u8], at: usize, bytes: &[u8]) {
    b[at..at + bytes.len()].copy_from_slice(bytes);
}

fn reshdr(size: u64, flags: u8, offset: u64) -> [u8; 24] {
    let mut r = [0u8; 24];
    put(&mut r, 0, &(size | (u64::from(flags) << 56)).to_le_bytes());
    put(&mut r, 8, &offset.to_le_bytes());
    put(&mut r, 16, &size.to_le_bytes());
    r
}

/// Header, the stored resources `(flags, part, data)` in order, then their lookup table and, if given, the XML data.
fn image(resources: &[(u8, u16, &[u8])], xml: Option<&str>) -> Vec<u8> {
    let mut body = vec![0u8; 208];
    let mut lookup = Vec::new();
    for &(flags, part, data) in resources {
        let mut e = vec![0u8; 50];
        put(
            &mut e,
            0,
            &reshdr(data.len() as u64, flags, body.len() as u64),
        );
        put(&mut e, 24, &part.to_le_bytes());
        put(&mut e, 30, &sha1(data));
        lookup.extend(e);
        body.extend_from_slice(data);
    }
    let (at, len) = (body.len() as u64, lookup.len() as u64);
    body.extend(lookup);
    put(&mut body, 0, b"MSWIM\0\0\0");
    put(&mut body, 8, &208u32.to_le_bytes());
    put(&mut body, 40, &1u16.to_le_bytes());
    put(&mut body, 42, &1u16.to_le_bytes());
    put(&mut body, 48, &reshdr(len, 0, at));
    if let Some(xml) = xml {
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
        let at = body.len() as u64;
        put(&mut body, 72, &reshdr(bytes.len() as u64, 0, at));
        body.extend(bytes);
    }
    body
}

/// An unnamed or one-letter directory entry with `streams` empty stream entries after it.
fn entry(named: bool, subdir: u64, streams: u16) -> Vec<u8> {
    let mut e = vec![0u8; 112];
    put(&mut e, 0, &112u64.to_le_bytes());
    put(&mut e, 16, &subdir.to_le_bytes());
    put(&mut e, 96, &streams.to_le_bytes());
    if named {
        put(&mut e, 100, &2u16.to_le_bytes());
        put(&mut e, 102, &u16::from(b'd').to_le_bytes());
    }
    for _ in 0..streams {
        let mut s = vec![0u8; 40];
        put(&mut s, 0, &38u64.to_le_bytes());
        e.extend(s);
    }
    e
}

/// An empty security block and a root whose list starts at 128.
fn rooted() -> Vec<u8> {
    let mut out = vec![0u8; 8];
    put(&mut out, 0, &8u32.to_le_bytes());
    out.extend(entry(false, 128, 0));
    out.extend_from_slice(&[0; 8]);
    assert_eq!(out.len(), 128);
    out
}

/// A chain of `depth` directories below the root.
fn chain(depth: usize) -> Vec<u8> {
    let mut out = rooted();
    for level in 0..depth {
        let next = if level + 1 == depth {
            0
        } else {
            out.len() as u64 + 120
        };
        out.extend(entry(true, next, 0));
        out.extend_from_slice(&[0; 8]);
    }
    out
}

/// 70 directories sharing one list, whose single entry has 65535 streams: more than the walk's 2^22 visits.
fn shared() -> Vec<u8> {
    let mut out = rooted();
    let list = 128 + 70 * 112 + 8;
    for _ in 0..70 {
        out.extend(entry(true, list, 0));
    }
    out.extend_from_slice(&[0; 8]);
    assert_eq!(out.len() as u64, list);
    out.extend(entry(true, 0, u16::MAX));
    out.extend_from_slice(&[0; 8]);
    out
}

fn write_temp(name: &str, bytes: &[u8]) -> String {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("wimkit-cli-robust-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().to_string()
}

fn tool() -> Command {
    Command::new(env!("CARGO_BIN_EXE_wimkit-cli"))
}

fn run(args: &[&str]) -> Output {
    tool().args(args).output().unwrap()
}

fn exit_of(args: &[&str]) -> (Option<i32>, String) {
    let r = run(args);
    (
        r.status.code(),
        String::from_utf8_lossy(&r.stderr).into_owned(),
    )
}

#[test]
fn a_closed_standard_output_is_an_io_error_not_a_panic() {
    // enough rows that the text cannot all sit in a pipe buffer
    let resources = vec![(0u8, 1u16, &b"x"[..]); 4000];
    let p = write_temp("pipe.wim", &image(&resources, None));
    for args in [
        vec!["list", p.as_str(), "--resources", "--limit", "100000"],
        vec!["list", p.as_str(), "--json", "--limit", "100000"],
        vec!["inspect", p.as_str()],
    ] {
        let mut child = tool()
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        drop(child.stdout.take());
        let r = child.wait_with_output().unwrap();
        let stderr = String::from_utf8_lossy(&r.stderr);
        assert_eq!(r.status.code(), Some(4), "{args:?}: {stderr}");
        assert!(!stderr.contains("panicked"), "{stderr}");
    }
}

#[test]
fn an_argument_that_is_not_unicode_is_a_usage_error_not_a_panic() {
    #[cfg(windows)]
    let odd: OsString = std::os::windows::ffi::OsStringExt::from_wide(&[0x61, 0xD800]);
    #[cfg(unix)]
    let odd: OsString = std::os::unix::ffi::OsStringExt::from_vec(vec![0x61, 0xFF]);
    let r = tool().arg("info").arg(odd).output().unwrap();
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert_eq!(r.status.code(), Some(4), "{stderr}");
    assert!(stderr.contains("usage:"), "{stderr}");
}

#[test]
fn a_tree_deeper_than_the_cap_is_a_limit() {
    let fits = chain(255);
    let p = write_temp("deep-ok.wim", &image(&[(METADATA, 1, &fits)], None));
    let (code, err) = exit_of(&["list", &p, "--files", "--limit", "100000"]);
    assert_eq!(code, Some(0), "{err}");
    let deep = chain(300);
    let p = write_temp("deep.wim", &image(&[(METADATA, 1, &deep)], None));
    let (code, err) = exit_of(&["list", &p, "--files", "--limit", "100000"]);
    assert_eq!(code, Some(3), "{err}");
}

#[test]
fn a_walk_past_the_entry_cap_is_a_limit() {
    let p = write_temp("many.wim", &image(&[(METADATA, 1, &shared())], None));
    let (code, err) = exit_of(&["list", &p, "--files", "--limit", "100000"]);
    assert_eq!(code, Some(3), "{err}");
}

#[test]
fn xml_nested_deeper_than_the_cap_is_a_limit() {
    let xml = format!("<WIM>{}{}</WIM>", "<a>".repeat(100), "</a>".repeat(100));
    let p = write_temp("xmldeep.wim", &image(&[], Some(&xml)));
    for args in [vec!["list", p.as_str()], vec!["inspect", p.as_str()]] {
        let (code, err) = exit_of(&args);
        assert_eq!(code, Some(3), "{args:?}: {err}");
    }
}

#[test]
fn more_images_than_the_cap_is_a_limit() {
    let mut img = image(&[], None);
    put(&mut img, 44, &((1u32 << 16) + 1).to_le_bytes());
    let p = write_temp("images.wim", &img);
    let (code, err) = exit_of(&["info", &p]);
    assert_eq!(code, Some(3), "{err}");
}

#[test]
fn closed_standard_output_and_error_still_give_the_exit_code() {
    // what `wimkit-cli ... 2>&1 | head` leaves behind
    let p = write_temp(
        "both.wim",
        &image(&vec![(0u8, 1u16, &b"x"[..]); 4000], None),
    );
    for (args, want) in [
        (vec!["list", p.as_str(), "--limit", "100000"], 4),
        (vec!["info", "no-such-file.wim"], 4),
        (vec!["nonsense"], 4),
        (vec!["extract", p.as_str(), "--index", "9999"], 2),
    ] {
        let mut child = tool()
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        drop(child.stdout.take());
        drop(child.stderr.take());
        assert_eq!(child.wait().unwrap().code(), Some(want), "{args:?}");
    }
}
