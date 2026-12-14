# Instructions for coding agents

`wimkit` is a Rust crate (edition 2024, MSRV 1.85): a planned read-only, sans-I/O reader for Windows Imaging (WIM)
files, the Rust sibling of the Python `D:\code\wimwire`. `PLAN.md` points at `../diskkit/PLAN.md` (the stack, the names,
the owner decisions), `ROADMAP.md` is the obligation matrix and the open owner decisions, `docs/sources.md` is the
specification spine and what is still unverified. This file takes precedence over `D:\code\AGENTS.md` for work in this
project. Read `docs/layout.md` before adding modules. It is not registered in `PORTFOLIO.md` or `projecthub`; the
coordinator does that.

State on 2026-12-13: M0 (reading the specifications) is done. The header, resource header, lookup table, SHA-1, chunk
table, security block, XML reader, integrity table, split-set bookkeeping, XPRESS decoder, resource reader and directory
tree exist in `src/`, and `wimkit-cli/` has `info`, `list`, `extract` and `inspect`. `ROADMAP.md` has 26 rows `[ok]` and
14 `[open]` (built but resting on an unverified value, or an unbuilt `#[ignore]` stub). One real image (XPRESS) has been
read (`docs/sources.md` "Real image observed"); it settled the 102-byte directory entry and the 50-byte lookup entry, so
where the invariants below say nothing is confirmed or that compression is blocked, that section is newer. LZX, LZMS and
solid resources are not supported. `publish = false` was removed from both manifests on 2026-12-05; nothing is published.
`ROADMAP.md` D2 is decided (build it, owner, 2026-12-04); D1 (a set of real images) is still open. `docs/sources.md`
lists the assumptions the code makes.

## Commands

Run from this directory, never from `D:\code`; all four must pass before a change is done:

    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    cargo doc --no-deps

`wimkit-cli/` is a separate crate in the workspace that does the file I/O (the library keeps none); `README.md` is
included in the crate docs, so its example is compiled by `cargo test`.

## Invariants

1. **No layout, number or section from memory.** The October 2007 paper is
   `D:\data\primarysource\incoming\Windows-Imaging-File-Format.rtf` (also `D:\reference\msos\wim\`; text in
   `D:\reference\msos\extracted\ms-wim.json`; SHA-256 in `docs/sources.md`). There is no `[MS-WIM]`. [MS-XCA] and
   [MS-PATCH] are in the `openspecs` tools. Cite the caption or section in `docs/sources.md` in the same change as the
   row that uses it, and mark each fact read, derived or unverified. Do not quote the paper's prose (its notice forbids
   reproduction); record facts.
2. **Nothing here is confirmed against a real image.** Every offset and width in `docs/sources.md` is derived from the
   paper's structs and figures or taken from wimlib's headers (secondary). Two are in doubt: the directory-entry base
   size (98 derived, 102 in wimlib) and the lookup entry's reference-count width. Do not code a field offset marked
   unverified without a real image; `wim.spec.realimage` says what to obtain.
3. **Compression is blocked.** The paper defines no bitstream, [MS-XCA] and [MS-PATCH] name no WIM, and LZMS (solid
   resources, `.esd`) has no primary document. A compressed or solid resource is refused as unsupported, never misread;
   do not write a decoder from `wimlib` source or memory.
4. **Sans-I/O, no `unsafe`.** The caller supplies bytes through `ByteSource` (`diskkit` owns it, D7). `unsafe` is
   forbidden by the lint table in `Cargo.toml`; do not relax it. No `std::fs`, `std::net`, clock or randomness in the
   core.
5. **Read-only and hostile-input first.** No length, count or offset from the file sizes an allocation or a loop before
   it is checked against the source and a cap. The XML is untrusted text and never supplies an offset.
6. **The matrix and the code agree.** `ROADMAP.md` rows are `Status | Obligation | Anchor | Test`; a row is `[ok]` only
   when its tests exist and would fail if the behaviour regressed (break the code once, watch it fail, revert). Tests
   for unbuilt rows are `#[ignore]` stubs under `tests/` whose reason names the row id; fill them in, never delete them.
7. **No third-party WIM implementation is wrapped or copied from.** Reading `wimwire` or wimlib to find a discrepancy is
   allowed; the paper stays the source of truth and a real image settles disputes.
8. Do not raise `rust-version` without updating `clippy.toml`, `docs/msrv.md` and CI together.
9. Do not add a dependency without saying why in the commit message, and read its licence first (`ROADMAP.md` D4).

## Rules

- Never run `cargo fmt` or `cargo clippy --fix` outside this directory; never run a formatter, linter or cache cleaner
  from `D:\code`.
- Write scratch output outside the repository; `git add -A` will commit it. Check `git rev-parse --show-toplevel`
  before committing.
- Do not delete a markdown heading; the pre-commit hook refuses it.
- A test that cannot fail is not a test: break the code once, watch it fail, revert.
- Commit messages carry no AI attribution trailer.
