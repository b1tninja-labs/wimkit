//! The `info`, `list` and `extract` subcommands. Read-only: nothing here writes, repairs or reformats an image.
//! `extract` streams a resource in pieces of at most 64 KiB, so memory stays bounded whatever the resource size.

use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use wimkit::sha1::Sha1;
use wimkit::xml::Xml;
use wimkit::{Compression, Flags, LookupEntry, LookupTable, ResourceHeader};

use crate::args::{Extract, Selector};
use crate::common::{Failure, MAX_RESOURCE, Wim, hex, json_escape, parse_hash, table_of};
use crate::data::for_each_piece;
use crate::files::{find_file, printable};

const FLAG_NAMES: [(u32, &str); 9] = [
    (Flags::COMPRESSION, "compression"),
    (Flags::READONLY, "readonly"),
    (Flags::SPANNED, "spanned"),
    (Flags::RESOURCE_ONLY, "resource-only"),
    (Flags::METADATA_ONLY, "metadata-only"),
    (Flags::WRITE_IN_PROGRESS, "write-in-progress"),
    (Flags::RP_FIX, "reparse-point-fixup"),
    (Flags::COMPRESS_XPRESS, "xpress"),
    (Flags::COMPRESS_LZX, "lzx"),
];

fn flag_names(bits: u32) -> Vec<&'static str> {
    FLAG_NAMES
        .iter()
        .filter(|(mask, _)| bits & mask == *mask)
        .map(|(_, name)| *name)
        .collect()
}

fn resource_flags(r: &ResourceHeader) -> String {
    let mut names = Vec::new();
    if r.is_compressed() {
        names.push("compressed");
    }
    if r.is_metadata() {
        names.push("metadata");
    }
    if r.flags() & ResourceHeader::FREE != 0 {
        names.push("free");
    }
    if r.flags() & ResourceHeader::SPANNED != 0 {
        names.push("spanned");
    }
    if r.unknown_flags() != 0 {
        names.push("unknown-bits");
    }
    names.join(",")
}

/// `info`: the header in a few lines (or one JSON line).
pub fn info(path: &str, json: bool) -> Result<String, Failure> {
    let mut wim = Wim::open(path)?;
    let h = wim.header;
    // Entry counts need the lookup table; a compressed or oversized table is reported, not fatal.
    let (entries, metadata, table_note) = match wim.lookup_bytes() {
        Ok(Some(bytes)) => {
            let table = table_of(&bytes)?;
            (
                Some(table.len()),
                Some(table.metadata_entries().count()),
                None,
            )
        }
        Ok(None) => (Some(0), Some(0), None),
        Err(Failure::Unsupported(m) | Failure::Limit(m)) => (None, None, Some(m)),
        Err(other) => return Err(other),
    };
    let names = flag_names(h.flags.bits());
    let compression = match h.compression {
        Compression::None => "none",
        Compression::Xpress => "xpress",
        Compression::Lzx => "lzx",
    };
    let mut out = String::new();
    if json {
        let _ = write!(
            out,
            "{{\"file\":\"{}\",\"file_length\":{},\"version\":{},\"flags\":{},\"flag_names\":[{}],\"compression\":\"{compression}\",\"part_number\":{},\"total_parts\":{},\"image_count\":{},\"boot_index\":{},\"guid\":\"{}\",\"lookup_entries\":{},\"metadata_entries\":{},\"has_xml\":{},\"has_integrity\":{}",
            json_escape(path),
            wim.len,
            h.version,
            h.flags.bits(),
            names
                .iter()
                .map(|n| format!("\"{n}\""))
                .collect::<Vec<_>>()
                .join(","),
            h.part_number,
            h.total_parts,
            h.image_count,
            h.boot_index,
            hex(&h.guid),
            entries.map_or("null".to_string(), |n| n.to_string()),
            metadata.map_or("null".to_string(), |n| n.to_string()),
            h.xml_data.size() != 0,
            h.integrity.size() != 0,
        );
        if let Some(note) = table_note {
            let _ = write!(out, ",\"note\":\"{}\"", json_escape(&note));
        }
        out.push('}');
    } else {
        let _ = writeln!(out, "file:        {path}");
        let _ = writeln!(out, "length:      {} bytes", wim.len);
        let _ = writeln!(
            out,
            "version:     {:#x} (reported, not interpreted)",
            h.version
        );
        let _ = writeln!(
            out,
            "flags:       {:#x} [{}]",
            h.flags.bits(),
            names.join(", ")
        );
        let _ = writeln!(out, "compression: {compression}");
        let _ = writeln!(out, "part:        {} of {}", h.part_number, h.total_parts);
        let _ = writeln!(
            out,
            "images:      {} (boot index {})",
            h.image_count, h.boot_index
        );
        let _ = writeln!(out, "guid:        {}", hex(&h.guid));
        match (entries, metadata) {
            (Some(e), Some(m)) => {
                let _ = writeln!(out, "lookup:      {e} entries, {m} metadata");
            }
            _ => {
                let _ = writeln!(
                    out,
                    "lookup:      not read ({})",
                    table_note.unwrap_or_default()
                );
            }
        }
        let _ = writeln!(out, "xml data:    {}", present(h.xml_data.size()));
        let _ = writeln!(out, "integrity:   {}", present(h.integrity.size()));
        let _ = write!(
            out,
            "note:        layouts are derived from the paper and unverified against a real image"
        );
    }
    Ok(out)
}

fn present(size: u64) -> String {
    if size == 0 {
        "absent".into()
    } else {
        format!("{size} bytes")
    }
}

/// What `list` shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The XML image list and the lookup resources.
    Both,
    /// The XML image list only.
    Images,
    /// The lookup resources only.
    Resources,
}

/// One rendered section of `list`: its JSON array, its text lines and any notes.
struct Section {
    json: String,
    text: String,
    count: usize,
    notes: Vec<String>,
}

fn images_section(wim: &mut Wim) -> Result<Section, Failure> {
    let mut sec = Section {
        json: String::from("["),
        text: String::new(),
        count: 0,
        notes: Vec::new(),
    };
    match wim.xml_bytes() {
        Ok(Some(bytes)) => {
            let max = usize::try_from(MAX_RESOURCE).unwrap_or(usize::MAX);
            let xml = Xml::new(&bytes, max).map_err(|e| Failure::Invalid(e.to_string()))?;
            for (i, image) in xml.images().enumerate() {
                let image = image.map_err(|e| Failure::Invalid(e.to_string()))?;
                let name: String = image
                    .name()
                    .map(|n| n.chars().collect())
                    .unwrap_or_default();
                let counts = [
                    ("dir_count", image.dir_count().ok().flatten()),
                    ("file_count", image.file_count().ok().flatten()),
                    ("total_bytes", image.total_bytes().ok().flatten()),
                ];
                if i > 0 {
                    sec.json.push(',');
                }
                let _ = write!(
                    sec.json,
                    "{{\"index\":{},\"name\":\"{}\"",
                    image.index(),
                    json_escape(&name)
                );
                for (k, v) in counts {
                    if let Some(v) = v {
                        let _ = write!(sec.json, ",\"{k}\":{v}");
                    }
                }
                sec.json.push('}');
                let shown = |v: Option<u64>| v.map_or("?".to_string(), |v| v.to_string());
                let _ = writeln!(
                    sec.text,
                    "  {:>3}  {}  dirs {}  files {}  bytes {}",
                    image.index(),
                    if name.is_empty() {
                        "(no name)".to_string()
                    } else {
                        printable(&name)
                    },
                    shown(counts[0].1),
                    shown(counts[1].1),
                    shown(counts[2].1),
                );
                sec.count += 1;
            }
        }
        Ok(None) => {}
        Err(Failure::Unsupported(m) | Failure::Limit(m)) => sec.notes.push(m),
        Err(other) => return Err(other),
    }
    sec.json.push(']');
    Ok(sec)
}

fn resources_section(wim: &mut Wim, limit: usize) -> Result<Section, Failure> {
    let mut sec = Section {
        json: String::from("["),
        text: String::new(),
        count: 0,
        notes: Vec::new(),
    };
    match wim.lookup_bytes() {
        Ok(Some(bytes)) => {
            let table = table_of(&bytes)?;
            sec.count = table.len();
            for (i, e) in table.iter().take(limit).enumerate() {
                if i > 0 {
                    sec.json.push(',');
                }
                let flags = resource_flags(&e.resource);
                let _ = write!(
                    sec.json,
                    "{{\"index\":{i},\"hash\":\"{}\",\"size\":{},\"original_size\":{},\"offset\":{},\"part\":{},\"ref_count\":{},\"flags\":\"{flags}\"}}",
                    hex(&e.hash),
                    e.resource.size(),
                    e.resource.original_size(),
                    e.resource.offset(),
                    e.part_number,
                    e.ref_count,
                );
                let _ = writeln!(
                    sec.text,
                    "  {i:>4}  {}  {:>12} -> {:>12}  part {}  refs {}  {flags}",
                    hex(&e.hash),
                    e.resource.size(),
                    e.resource.original_size(),
                    e.part_number,
                    e.ref_count,
                );
            }
            if sec.count > limit {
                sec.notes.push(format!(
                    "the resource listing was cut at {limit} of {} entries",
                    sec.count
                ));
            }
        }
        Ok(None) => {}
        Err(Failure::Unsupported(m) | Failure::Limit(m)) => sec.notes.push(m),
        Err(other) => return Err(other),
    }
    sec.json.push(']');
    Ok(sec)
}

/// `list`: the images (from the XML data) and the resources (from the lookup table).
pub fn list(path: &str, json: bool, part: Part, limit: usize) -> Result<String, Failure> {
    let mut wim = Wim::open(path)?;
    let images = if part == Part::Resources {
        None
    } else {
        Some(images_section(&mut wim)?)
    };
    let resources = if part == Part::Images {
        None
    } else {
        Some(resources_section(&mut wim, limit)?)
    };
    let notes: Vec<&String> = images
        .iter()
        .chain(resources.iter())
        .flat_map(|s| &s.notes)
        .collect();
    let mut out = String::new();
    if json {
        let _ = write!(out, "{{\"file\":\"{}\"", json_escape(path));
        if let Some(s) = &images {
            let _ = write!(out, ",\"images\":{}", s.json);
        }
        if let Some(s) = &resources {
            let _ = write!(
                out,
                ",\"resources\":{},\"resource_count\":{}",
                s.json, s.count
            );
        }
        let list = notes
            .iter()
            .map(|n| format!("\"{}\"", json_escape(n)))
            .collect::<Vec<_>>()
            .join(",");
        let _ = write!(out, ",\"notes\":[{list}]}}");
    } else {
        if let Some(s) = &images {
            out.push_str("images:\n");
            out.push_str(&s.text);
        }
        if let Some(s) = &resources {
            let _ = writeln!(out, "resources ({} entries):", s.count);
            out.push_str(&s.text);
        }
        for n in notes {
            let _ = writeln!(out, "note: {n}");
        }
        while out.ends_with('\n') {
            out.pop();
        }
    }
    Ok(out)
}

/// What `extract` did, for the summary line on stderr.
pub struct Extracted {
    /// Bytes written.
    pub bytes: u64,
    /// The SHA-1 of the data (hex), computed whether or not it was compared.
    pub sha1: String,
    /// Whether the digest was compared with the lookup table's hash.
    pub verified: bool,
}

/// The entry to extract; `None` is an empty file, which has none.
fn select(
    wim: &mut Wim,
    table: &LookupTable<'_>,
    sel: &Selector,
) -> Result<Option<LookupEntry>, Failure> {
    match sel {
        Selector::Hash(text) => {
            let hash = parse_hash(text)
                .ok_or_else(|| Failure::Io("--hash needs 40 hexadecimal digits".into()))?;
            table
                .find_by_hash(&hash)
                .map(Some)
                .map_err(|_| Failure::Invalid("no data resource has that hash".into()))
        }
        Selector::Index(i) => table
            .get(*i)
            .map(Some)
            .ok_or_else(|| Failure::Invalid("there is no lookup entry with that index".into())),
        Selector::Path { path, image } => find_file(wim, table, path, *image),
    }
}

fn sink_for(out: Option<&Path>) -> Result<Box<dyn Write>, Failure> {
    Ok(match out {
        Some(p) => Box::new(OpenOptions::new().write(true).create_new(true).open(p)?),
        None => Box::new(std::io::stdout().lock()),
    })
}

/// `extract`: write one resource, decompressed if it is XPRESS, to stdout or a new file, with a size cap and a hash
/// check.
pub fn extract(path: &str, opts: &Extract) -> Result<Extracted, Failure> {
    let mut wim = Wim::open(path)?;
    let bytes = wim
        .lookup_bytes()?
        .ok_or_else(|| Failure::Invalid("the lookup table is empty".into()))?;
    let table = table_of(&bytes)?;
    let Some(entry) = select(&mut wim, &table, &opts.selector)? else {
        sink_for(opts.out.as_deref())?.flush()?;
        return Ok(Extracted {
            bytes: 0,
            sha1: hex(&Sha1::new().finalize()),
            verified: false,
        });
    };
    let size = entry.resource.original_size();
    if size > opts.max_bytes {
        return Err(Failure::Limit(format!(
            "the resource is {size} bytes, above --max-bytes {}",
            opts.max_bytes
        )));
    }

    // Pass 1: read (and decompress) everything, hash and compare, before any byte is written.
    let mut sha = Sha1::new();
    for_each_piece(&mut wim, &entry, |piece| {
        sha.update(piece);
        Ok(())
    })?;
    let digest = sha.finalize();
    if opts.verify && digest != entry.hash {
        return Err(Failure::Invalid(
            "the resource does not match its SHA-1 in the lookup table; nothing was written".into(),
        ));
    }

    // Pass 2: the same again, writing.
    let mut sink = sink_for(opts.out.as_deref())?;
    for_each_piece(&mut wim, &entry, |piece| Ok(sink.write_all(piece)?))?;
    sink.flush()?;
    Ok(Extracted {
        bytes: size,
        sha1: hex(&digest),
        verified: opts.verify,
    })
}
