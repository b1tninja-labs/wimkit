# wimkit

Read-only, sans-I/O reader for Windows Imaging (WIM) files, in Rust. The caller supplies bytes; the library opens no
file, uses no clock or randomness, contains no `unsafe` and has no dependency. It is `#![no_std]` and allocates nothing.
It is the Rust sibling of the Python [`wimwire`](https://github.com/b1tninja-labs) reader and the file-format layer of
the image-to-file stack described in `diskkit/PLAN.md`.

**Status: pre-MVP, not published (`publish = false`).** Layouts come from Microsoft's October 2007 *Windows Imaging
File Format* paper, read for this project (`docs/sources.md`). **No real WIM file has been available**, so every offset
and width is derived from the paper or taken from an implementer's headers, and is marked unverified there.

## Use

```rust
use wimkit::{Compression, Header, HEADER_LEN};

// A 208-byte header with the image tag, one part and one image (built by hand here; read the first
// 208 bytes of a file the same way).
let mut bytes = [0u8; HEADER_LEN];
bytes[..8].copy_from_slice(b"MSWIM\0\0\0");
bytes[8..12].copy_from_slice(&208u32.to_le_bytes()); // cbSize
bytes[40..42].copy_from_slice(&1u16.to_le_bytes()); // part number
bytes[42..44].copy_from_slice(&1u16.to_le_bytes()); // total parts
bytes[44..48].copy_from_slice(&1u32.to_le_bytes()); // image count

let header = Header::parse(&bytes).unwrap();
assert_eq!(header.image_count, 1);
assert_eq!(header.compression, Compression::None);

// A resource header says where a resource is; an uncompressed one can be sliced out of the file bytes.
assert!(header.offset_table.check_range(bytes.len() as u64, u64::MAX).is_ok());
assert_eq!(wimkit::sha1::sha1(b"abc")[0], 0xa9);
```

Other pieces, each in its own module: `LookupTable` (50-byte entries, find a resource by SHA-1), `chunks` (the chunk
table of a compressed resource), `security` (the security block), `xml` (a bounded, allocation-free reader of the XML
data), `integrity` (the integrity table, generic over the hash function), `split` (part bookkeeping for `.swm` sets),
`sha1`, and `xpress` (an [MS-XCA] 2.2 decoder).

## The command-line tool

`wimkit-cli` (a separate crate in this workspace, so the library stays I/O-free and the tool has no dependency either)
is read-only and bounded. Human output by default, `--json` for one line of JSON.

```text
wimkit-cli info path/to/install.wim [--json]
wimkit-cli list path/to/install.wim [--json] [--images | --resources] [--limit N]
wimkit-cli extract path/to/install.wim (--hash SHA1HEX | --index N) [-o NEWFILE] [--max-bytes N] [--no-verify]
wimkit-cli inspect path/to/install.wim
```

`extract` writes one *uncompressed* resource to stdout or to a new file (never overwriting), checks its SHA-1 first,
streams it in 64 KiB pieces and refuses anything above `--max-bytes` (default 1 GiB). A compressed resource says so and
exits 5. Exit codes: 0 ok, 2 invalid, 3 a size limit was hit, 4 usage or I/O, 5 not supported yet. It cannot list or
extract *files* by path yet: that needs the directory entry, which waits on a real image (below).

## What is not done (rows `[open]` in `ROADMAP.md`)

- **No real WIM has been checked.** `wim.spec.realimage` is open; the script that builds sample images
  (`make-samples.ps1`, DISM, elevated) has not been run. Two values are in doubt: the directory-entry base size (98 bytes
  derived from the paper, 102 in wimlib) and the lookup entry width (50 bytes; the paper's struct and figure disagree).
- **The directory entry and the file tree** (`wim.meta.dirent` and the rows after it) are not built: they wait on the
  real image. You cannot yet list files or extract one.
- **LZX is not built** (`wim.lzx`): no specification fixes which LZX variant a WIM chunk uses, and none has test vectors.
  **LZMS, solid resources and `.esd` are not specified by any Microsoft document** (`wim.lzms`, `wim.solid`): such files
  are refused as unsupported, never misread.
- **XPRESS** is decoded exactly as [MS-XCA] 2.2 describes, but that a WIM chunk is such a stream is unverified
  (`wim.xpress`).
- Rows built on an assumption stay `[open]`: the chunk table's 4 GiB entry width, the security block's alignment, the
  integrity table's covered span, split-set GUIDs, the 8th image-tag byte. `docs/sources.md` lists every assumption.

## Develop

```text
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --no-deps
```

Minimum supported Rust version: 1.85 (see `docs/msrv.md`). Contributing: `CONTRIBUTING.md`. Licence: Apache-2.0.
