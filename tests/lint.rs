//! No I/O and no unsafe in the core (wim.hostile.noio).

use std::path::Path;

/// Tokens that mean file, network, clock, randomness, process or unsafe use. The core is `#![no_std]`, so `std::`
/// would not compile anyway; this keeps the intent visible and catches an `extern crate std` or a dependency.
const FORBIDDEN: &[&str] = &[
    "std::",
    "extern crate",
    "unsafe",
    "SystemTime",
    "Instant",
    "rand",
    "File::",
    "TcpStream",
    "UdpSocket",
    "env::var",
    "Command::",
];

fn source_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            source_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn core_has_no_io_and_no_unsafe() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    source_files(&src, &mut files);
    assert!(
        files.len() >= 5,
        "expected the crate's modules, found {files:?}"
    );
    let mut hits = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        for (n, line) in text.lines().enumerate() {
            // doc and line comments may name these words; code may not
            let code = line.split("//").next().unwrap();
            for token in FORBIDDEN {
                if code.contains(token) {
                    hits.push(format!("{}:{}: {token}", file.display(), n + 1));
                }
            }
        }
    }
    assert!(hits.is_empty(), "forbidden tokens in the core: {hits:#?}");
    let lib = std::fs::read_to_string(src.join("lib.rs")).unwrap();
    assert!(lib.contains("#![no_std]"), "the core must stay no_std");
    let manifest =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    assert!(
        manifest.contains("unsafe_code = \"forbid\""),
        "the lint table must forbid unsafe"
    );
}
