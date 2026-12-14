//! `wimkit-cli`: inspect a Windows Imaging (WIM) file with `wimkit`. Commands: `info`, `list`, `extract` and `inspect`
//! (see `USAGE` in `args.rs`, or run with `--help`).
//!
//! This crate does the file I/O so that `wimkit` itself does none. It opens the file read-only, reads only the ranges
//! it needs (each capped), never follows a part of a split set and decompresses only XPRESS resources (the data
//! `extract` writes and the metadata `list --files` reads). The layouts are those of `wimkit`'s `docs/sources.md`;
//! one real image has been seen.
//!
//! Exit codes: 0 ok, 2 invalid file or structure, 3 a size limit was hit, 4 usage or I/O error, 5 not supported yet.

mod args;
mod commands;
mod common;
mod data;
mod files;
mod inspect;

use std::io::Write as _;
use std::process::ExitCode;

use args::{Command, USAGE, parse};
use common::Failure;

/// Write `text` and a newline to standard output. A closed or full output is an I/O failure, where `println!` would
/// panic.
fn emit(text: &str) -> Result<(), Failure> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{text}")?;
    Ok(out.flush()?)
}

/// A line for standard error. If that is closed too, there is nobody to tell, and the exit code still has to be right.
fn warn(text: &str) {
    let _ = writeln!(std::io::stderr(), "{text}");
}

fn main() -> ExitCode {
    // `std::env::args` panics on an argument that is not Unicode.
    let argv: Result<Vec<String>, _> = std::env::args_os()
        .skip(1)
        .map(std::ffi::OsString::into_string)
        .collect();
    let parsed = argv
        .map_err(|bad| format!("an argument is not Unicode: {bad:?}"))
        .and_then(|argv| parse(&argv));
    let command = match parsed {
        Ok(c) => c,
        Err(why) => {
            warn(&format!("{why}\n{USAGE}"));
            return ExitCode::from(4);
        }
    };
    let result: Result<(), Failure> = match command {
        Command::Help => emit(USAGE),
        Command::Inspect { path } => inspect::inspect(&path).and_then(|s| emit(&s)),
        Command::Info { path, json } => commands::info(&path, json).and_then(|s| emit(&s)),
        Command::List {
            path,
            json,
            part,
            limit,
        } => commands::list(&path, json, part, limit).and_then(|s| emit(&s)),
        Command::ListFiles {
            path,
            json,
            image,
            limit,
        } => files::list_files(&path, json, image, limit).and_then(|s| emit(&s)),
        Command::Extract { path, opts } => commands::extract(&path, &opts).map(|done| {
            warn(&format!(
                "extracted {} bytes, sha1 {}{}",
                done.bytes,
                done.sha1,
                if done.verified {
                    " (verified)"
                } else {
                    " (not compared)"
                }
            ));
        }),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(f) => {
            warn(&f.message());
            ExitCode::from(f.code())
        }
    }
}
