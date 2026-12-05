//! `wimkit-cli inspect <file.wim>`: print the header, the lookup table summary and the XML image list of one WIM as a
//! single line of JSON on stdout (diagnostics go to stderr).
//!
//! This crate does the file I/O so that `wimkit` itself does none. It opens the file read-only, reads only the ranges
//! it needs (the header, the lookup table and the XML data, each capped), never follows a part of a split set, and never
//! decompresses anything. Every layout it prints is the derived one in `wimkit`'s `docs/sources.md`: nothing here has
//! been checked against a real image yet.
//!
//! Exit codes: 0 ok, 2 the file is not a readable WIM, 3 a size limit was hit, 4 usage or I/O error.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::process::ExitCode;

use wimkit::xml::Xml;
use wimkit::{HEADER_LEN, Header, LookupTable, ResourceHeader};

/// The largest lookup table or XML resource the tool will read (16 MiB).
const MAX_RESOURCE: u64 = 16 << 20;
/// The most lookup entries listed in the output.
const MAX_LISTED: usize = 256;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [command, path] = args.as_slice() else {
        eprintln!("usage: wimkit-cli inspect <file.wim>");
        return ExitCode::from(4);
    };
    if command != "inspect" {
        eprintln!("usage: wimkit-cli inspect <file.wim>");
        return ExitCode::from(4);
    }
    match inspect(path) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(Failure::Invalid(why)) => {
            eprintln!("invalid: {why}");
            ExitCode::from(2)
        }
        Err(Failure::Limit(why)) => {
            eprintln!("limit: {why}");
            ExitCode::from(3)
        }
        Err(Failure::Io(why)) => {
            eprintln!("io: {why}");
            ExitCode::from(4)
        }
    }
}

enum Failure {
    Invalid(String),
    Limit(String),
    Io(String),
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

fn inspect(path: &str) -> Result<String, Failure> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let head_len = u64::try_from(HEADER_LEN).unwrap_or(u64::MAX).min(len);
    let head = read_range(&mut file, 0, head_len, len)?;
    let header = Header::parse(&head).map_err(|e| Failure::Invalid(e.to_string()))?;

    let mut out = String::new();
    out.push('{');
    let _ = write!(out, "\"file_length\":{len},\"header\":{{");
    let _ = write!(
        out,
        "\"version\":{},\"flags\":{},\"compression\":\"{:?}\",\"compression_size\":{},\"part_number\":{},\"total_parts\":{},\"image_count\":{},\"boot_index\":{},\"guid\":\"",
        header.version,
        header.flags.bits(),
        header.compression,
        header.compression_size,
        header.part_number,
        header.total_parts,
        header.image_count,
        header.boot_index
    );
    for b in header.guid {
        let _ = write!(out, "{b:02x}");
    }
    out.push_str("\",\"resources\":{");
    let named = [
        ("lookup_table", &header.offset_table),
        ("xml_data", &header.xml_data),
        ("boot_metadata", &header.boot_metadata),
        ("integrity", &header.integrity),
    ];
    for (i, (name, res)) in named.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "\"{name}\":");
        resource_json(&mut out, res, len);
    }
    out.push_str("}},\"notes\":[");
    let mut notes: Vec<&str> =
        vec!["layouts are derived from the paper and unverified against a real image"];

    out.push_str("],\"lookup\":");
    lookup_json(&mut file, &header, len, &mut out, &mut notes)?;
    out.push_str(",\"images\":");
    xml_json(&mut file, &header, len, &mut out, &mut notes)?;
    // notes were collected while writing the sections above; emit them last by rewriting the placeholder
    let list = notes
        .iter()
        .map(|n| format!("\"{}\"", json_escape(n)))
        .collect::<Vec<_>>()
        .join(",");
    let out = out.replacen("\"notes\":[],", &format!("\"notes\":[{list}],"), 1);
    Ok(format!("{out}}}"))
}

fn resource_json(out: &mut String, r: &ResourceHeader, file_len: u64) {
    let in_range = r.check_range(file_len, u64::MAX).is_ok();
    let _ = write!(
        out,
        "{{\"offset\":{},\"size\":{},\"original_size\":{},\"flags\":{},\"compressed\":{},\"metadata\":{},\"in_file\":{in_range}}}",
        r.offset(),
        r.size(),
        r.original_size(),
        r.flags(),
        r.is_compressed(),
        r.is_metadata()
    );
}

fn lookup_json(
    file: &mut File,
    header: &Header,
    file_len: u64,
    out: &mut String,
    notes: &mut Vec<&str>,
) -> Result<(), Failure> {
    let res = &header.offset_table;
    if res.is_compressed() {
        notes.push("the lookup table is compressed; it was not read");
        out.push_str("null");
        return Ok(());
    }
    if res.size() == 0 {
        out.push_str("{\"entries\":0,\"metadata\":0,\"listed\":[]}");
        return Ok(());
    }
    if res.size() > MAX_RESOURCE {
        return Err(Failure::Limit(format!(
            "lookup table is {} bytes, above {MAX_RESOURCE}",
            res.size()
        )));
    }
    if res.check_range(file_len, u64::MAX).is_err() {
        return Err(Failure::Invalid(
            "lookup table lies outside the file".into(),
        ));
    }
    let bytes = read_range(file, res.offset(), res.size(), file_len)?;
    let table = LookupTable::new(&bytes).map_err(|e| Failure::Invalid(e.to_string()))?;
    let metadata = table.metadata_entries().count();
    if u64::try_from(metadata).ok() != Some(u64::from(header.image_count)) {
        notes.push("the number of metadata entries differs from the header's image count");
    }
    let _ = write!(
        out,
        "{{\"entries\":{},\"metadata\":{metadata},\"listed\":[",
        table.len()
    );
    for (i, e) in table.iter().take(MAX_LISTED).enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"part\":{},\"ref_count\":{},\"hash\":\"",
            e.part_number, e.ref_count
        );
        for b in e.hash {
            let _ = write!(out, "{b:02x}");
        }
        out.push_str("\",\"resource\":");
        resource_json(out, &e.resource, file_len);
        out.push('}');
    }
    out.push_str("]}");
    if table.len() > MAX_LISTED {
        notes.push("the lookup listing was cut at 256 entries");
    }
    Ok(())
}

fn xml_json(
    file: &mut File,
    header: &Header,
    file_len: u64,
    out: &mut String,
    notes: &mut Vec<&str>,
) -> Result<(), Failure> {
    let res = &header.xml_data;
    if res.is_compressed() {
        notes.push("the XML data is marked compressed; it was not read");
        out.push_str("null");
        return Ok(());
    }
    if res.size() == 0 {
        out.push_str("[]");
        return Ok(());
    }
    if res.size() > MAX_RESOURCE {
        return Err(Failure::Limit(format!(
            "XML data is {} bytes, above {MAX_RESOURCE}",
            res.size()
        )));
    }
    if res.check_range(file_len, u64::MAX).is_err() {
        return Err(Failure::Invalid("XML data lies outside the file".into()));
    }
    let bytes = read_range(file, res.offset(), res.size(), file_len)?;
    let max = usize::try_from(MAX_RESOURCE).unwrap_or(usize::MAX);
    let xml = Xml::new(&bytes, max).map_err(|e| Failure::Invalid(e.to_string()))?;
    out.push('[');
    for (i, image) in xml.images().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let image = image.map_err(|e| Failure::Invalid(e.to_string()))?;
        let _ = write!(out, "{{\"index\":{}", image.index());
        if let Some(name) = image.name() {
            let text: String = name.chars().collect();
            let _ = write!(out, ",\"name\":\"{}\"", json_escape(&text));
        }
        for (key, value) in [
            ("dir_count", image.dir_count()),
            ("file_count", image.file_count()),
            ("total_bytes", image.total_bytes()),
            ("creation_time", image.creation_time()),
            ("last_modification_time", image.last_modification_time()),
        ] {
            if let Ok(Some(v)) = value {
                let _ = write!(out, ",\"{key}\":{v}");
            }
        }
        out.push('}');
    }
    out.push(']');
    Ok(())
}

/// Read `len` bytes at `offset`, after checking the range against the file length (callers also cap `len`).
fn read_range(file: &mut File, offset: u64, len: u64, file_len: u64) -> Result<Vec<u8>, Failure> {
    match offset.checked_add(len) {
        Some(end) if end <= file_len => {}
        _ => return Err(Failure::Invalid("range lies outside the file".into())),
    }
    let size =
        usize::try_from(len).map_err(|_| Failure::Limit("range does not fit in memory".into()))?;
    file.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; size];
    file.read_exact(&mut buf)?;
    Ok(buf)
}

/// Escape text for a JSON string: quotes, backslashes and control characters.
fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out
}
