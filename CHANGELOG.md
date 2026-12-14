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
- Files with alternate streams list and extract: when a directory entry's hash is all zero the data is the unnamed
  stream entry's (`DirEntry::data_hash`, `DirEntry::unnamed_stream`), as 7-Zip writes it; no Microsoft-written image
  with streams has been seen. `tests/sevenzip.rs` compares 7-Zip-written images with their source tree.
- Release workflow and `docs/publishing.md` prepared (nothing published, no tag pushed).
- Cabinet LZX block decoder (`wimkit::lzx`), checked against `makecab` output. It is **not** wired to WIM: whether a WIM
  chunk uses that framing is unknown.
- Not done: LZX, LZMS and solid resources in a WIM; multi-chunk, split and integrity samples; Microsoft-written streams.
  See `ROADMAP.md`.
