# Crate layout

A workspace of two crates: the library at the root (`Cargo.toml`, `src/lib.rs`, `tests/`) and the command-line tool in
`wimkit-cli/` (`src/main.rs`, `tests/`), which does all the file I/O.

- Library code lives under `src/`; keep `lib.rs` to module declarations and re-exports.
- Integration tests live in `tests/` and use only the public API. Unit tests sit beside the code in
  `#[cfg(test)]` modules.
- Lints are configured in the manifest (`[lints]`), not with `#![...]` attributes scattered in files.
