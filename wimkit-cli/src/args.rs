//! Hand-rolled argument parsing (std only, no dependency). Unknown options and missing values are usage errors.

use std::path::PathBuf;

use crate::commands::Part;

/// The usage text, printed for `--help` (exit 0) and after a usage error (exit 4).
pub const USAGE: &str = "usage:
  wimkit-cli info <file> [--json]
  wimkit-cli list <file> [--json] [--images | --resources] [--limit N]
  wimkit-cli list <file> --files [--image N] [--json] [--limit N]
  wimkit-cli extract <file> (--hash SHA1HEX | --index N | --path PATH [--image N])
                     [-o FILE] [--max-bytes N] [--no-verify]
  wimkit-cli inspect <file>            (the full report as one line of JSON)

Read-only: no command writes, repairs or reformats an image. extract writes the resource to stdout, or to a NEW file
given with -o (an existing file is never overwritten). XPRESS resources are decompressed; LZX and solid ones are
reported as not supported yet. --path is a file inside image N (default 1), with \\ or / between names, matched
case-sensitively.
Exit codes: 0 ok, 2 invalid file or structure, 3 a size limit was hit, 4 usage or I/O error, 5 not supported yet.";

/// Default cap on `extract` output.
const DEFAULT_MAX_BYTES: u64 = 1 << 30;
/// Default and largest `--limit` for `list`.
const DEFAULT_LIMIT: usize = 256;
const MAX_LIMIT: usize = 100_000;

/// Which lookup entry `extract` takes.
pub enum Selector {
    /// By SHA-1 (40 hex digits), data resources only.
    Hash(String),
    /// By position in the lookup table.
    Index(usize),
    /// By the path of a file inside an image.
    Path { path: String, image: usize },
}

/// Options of `extract`.
pub struct Extract {
    /// The entry to extract.
    pub selector: Selector,
    /// A new file to write, or `None` for stdout.
    pub out: Option<PathBuf>,
    /// The output size cap in bytes.
    pub max_bytes: u64,
    /// Whether to compare the SHA-1 with the lookup table's (on by default).
    pub verify: bool,
}

/// A parsed command line.
pub enum Command {
    /// `--help`.
    Help,
    /// `inspect <file>`.
    Inspect { path: String },
    /// `info <file>`.
    Info { path: String, json: bool },
    /// `list <file>`.
    List {
        path: String,
        json: bool,
        part: Part,
        limit: usize,
    },
    /// `list <file> --files`.
    ListFiles {
        path: String,
        json: bool,
        image: usize,
        limit: usize,
    },
    /// `extract <file> ...`.
    Extract { path: String, opts: Extract },
}

fn number(flag: &str, value: Option<&String>) -> Result<u64, String> {
    let text = value.ok_or_else(|| format!("{flag} needs a value"))?;
    text.parse::<u64>()
        .map_err(|_| format!("{flag} needs a whole number, got {text:?}"))
}

/// The one selector `extract` was given.
fn selector(
    hash: Option<String>,
    index: Option<usize>,
    path: Option<String>,
    image: Option<usize>,
) -> Result<Selector, String> {
    if image.is_some() && path.is_none() {
        return Err("--image needs --path".into());
    }
    match (hash, index, path) {
        (Some(h), None, None) => Ok(Selector::Hash(h)),
        (None, Some(i), None) => Ok(Selector::Index(i)),
        (None, None, Some(path)) => Ok(Selector::Path {
            path,
            image: image.unwrap_or(1),
        }),
        (None, None, None) => Err("extract needs --hash, --index or --path".into()),
        _ => Err("give only one of --hash, --index and --path".into()),
    }
}

/// Parse the arguments after the program name.
pub fn parse(args: &[String]) -> Result<Command, String> {
    let Some(command) = args.first() else {
        return Err("no command given".into());
    };
    if command == "--help" || command == "-h" || command == "help" {
        return Ok(Command::Help);
    }
    let mut path: Option<String> = None;
    let mut json = false;
    let mut part = Part::Both;
    let mut limit = DEFAULT_LIMIT;
    let mut hash: Option<String> = None;
    let mut index: Option<usize> = None;
    let mut out: Option<PathBuf> = None;
    let mut max_bytes = DEFAULT_MAX_BYTES;
    let mut verify = true;
    let mut files = false;
    let mut image: Option<usize> = None;
    let mut file_path: Option<String> = None;

    let mut it = args[1..].iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" if matches!(command.as_str(), "info" | "list") => json = true,
            "--images" if command == "list" => part = Part::Images,
            "--resources" if command == "list" => part = Part::Resources,
            "--files" if command == "list" => files = true,
            "--image" if matches!(command.as_str(), "list" | "extract") => {
                let n = number("--image", it.next())?;
                let n = usize::try_from(n).ok().filter(|n| *n > 0);
                image = Some(n.ok_or("--image counts from 1")?);
            }
            "--path" if command == "extract" => {
                file_path = Some(it.next().ok_or("--path needs a value")?.clone());
            }
            "--limit" if command == "list" => {
                let n = number("--limit", it.next())?;
                limit = usize::try_from(n)
                    .ok()
                    .filter(|n| *n <= MAX_LIMIT)
                    .ok_or_else(|| format!("--limit is at most {MAX_LIMIT}"))?;
            }
            "--hash" if command == "extract" => {
                hash = Some(it.next().ok_or("--hash needs a value")?.clone());
            }
            "--index" if command == "extract" => {
                let n = number("--index", it.next())?;
                index = Some(usize::try_from(n).map_err(|_| "--index is too large".to_string())?);
            }
            "-o" | "--out" if command == "extract" => {
                out = Some(PathBuf::from(it.next().ok_or("-o needs a file name")?));
            }
            "--max-bytes" if command == "extract" => max_bytes = number("--max-bytes", it.next())?,
            "--no-verify" if command == "extract" => verify = false,
            other if other.starts_with('-') && other.len() > 1 => {
                return Err(format!("unknown option {other:?} for {command}"));
            }
            other => {
                if path.replace(other.to_string()).is_some() {
                    return Err("more than one file given".into());
                }
            }
        }
    }
    let path = path.ok_or("no file given")?;
    match command.as_str() {
        "inspect" => Ok(Command::Inspect { path }),
        "info" => Ok(Command::Info { path, json }),
        "list" if files => {
            if part != Part::Both {
                return Err("--files does not go with --images or --resources".into());
            }
            Ok(Command::ListFiles {
                path,
                json,
                image: image.unwrap_or(1),
                limit,
            })
        }
        "list" if image.is_some() => Err("--image needs --files".into()),
        "list" => Ok(Command::List {
            path,
            json,
            part,
            limit,
        }),
        "extract" => {
            let selector = selector(hash, index, file_path, image)?;
            Ok(Command::Extract {
                path,
                opts: Extract {
                    selector,
                    out,
                    max_bytes,
                    verify,
                },
            })
        }
        other => Err(format!("unknown command {other:?}")),
    }
}
