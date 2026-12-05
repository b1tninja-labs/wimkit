//! `inspect`: the whole-file JSON report (header, resource headers, lookup summary, XML image list) on one line.

use std::fmt::Write as _;
use std::fs::File;

use wimkit::xml::Xml;
use wimkit::{Header, LookupTable, ResourceHeader};

use crate::common::{Failure, MAX_RESOURCE, Wim, json_escape, read_range};

/// The most lookup entries listed in the output.
const MAX_LISTED: usize = 256;

pub fn inspect(path: &str) -> Result<String, Failure> {
    let Wim {
        mut file,
        len,
        header,
    } = Wim::open(path)?;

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
