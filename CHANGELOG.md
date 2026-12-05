# Changelog

## Unreleased (pre-MVP, `publish = false`)

- Header, resource header, lookup table (50-byte entries, lookup by SHA-1, metadata count), range checks.
- In-crate SHA-1; chunk table of a compressed resource; security block; bounded XML data reader; integrity table; split
  set bookkeeping; uncompressed resource read with optional hash check.
- XPRESS decoder per [MS-XCA] 2.2 (the WIM mapping is unverified).
- `wimkit-cli inspect`: one line of JSON for a file's header, resources and XML image list.
- Not done: directory entries and the file tree, LZX, LZMS and solid resources, any check against a real image.
  See `ROADMAP.md`.
