# Changelog

## Unreleased (pre-MVP, `publish = false`)

The `publish = false` in the heading above is out of date: it was removed from both manifests on 2026-12-05 (owner
decision). Nothing has been published.

- Both crates are marked publishable.
- Robustness: the CLI no longer panics on a closed pipe or a non-Unicode argument; library caps exit 3; a part number
  outside the split set exits 2.

- Header, resource header, lookup table (50-byte entries, lookup by SHA-1, metadata count), range checks.
- In-crate SHA-1; chunk table of a compressed resource; security block; bounded XML data reader; integrity table; split
  set bookkeeping; uncompressed resource read with optional hash check.
- XPRESS decoder per [MS-XCA] 2.2 (the WIM mapping is confirmed for single-chunk resources only).
- Checked against a real XPRESS WIM: 102-byte directory entry (the paper says 98), chunk-size header field, XPRESS
  chunks. Added the directory tree reader, the compressed-resource reader, `list --files` and `extract --path` with XPRESS
  expansion.
- `wimkit-cli`: `info`, `list` and `extract` (stored and XPRESS resources, size-capped, hash-checked) plus `inspect`, all
  read-only with no third-party dependency; LZX and solid resources report that they are not supported yet.
- Release workflow and `docs/publishing.md` prepared (nothing published, no tag pushed).
- Not done: LZX, LZMS and solid resources; multi-chunk, split, integrity and stream samples.
  See `ROADMAP.md`.
