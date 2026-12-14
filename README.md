# wimkit

Read-only, sans-I/O reader for Windows Imaging (WIM) files, in Rust. The caller supplies bytes; the library opens no
file, uses no clock or randomness, contains no `unsafe` and has no dependency. It is `#![no_std]` and allocates nothing.
It is the Rust sibling of the Python [`wimwire`](https://github.com/b1tninja-labs) reader and the file-format layer of
the image-to-file stack described in `diskkit/PLAN.md`.

**Status: pre-MVP, not yet published to crates.io.** Layouts come from Microsoft's October 2007 *Windows Imaging
File Format* paper, read for this project (`docs/sources.md`). **Only one real WIM file has been checked** (a small
XPRESS image), so what that image does not exercise is derived from the paper or taken from an implementer's headers, and
is marked unverified there.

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
table of a compressed resource), `compressed` (read one stored or XPRESS resource, whole or chunk by chunk), `metadata`
(the directory tree of an image), `security` (the security block), `xml` (a bounded, allocation-free reader of the XML
data), `integrity` (the integrity table, generic over the hash function), `split` (part bookkeeping for `.swm` sets),
`sha1`, and `xpress` (an [MS-XCA] 2.2 decoder).

## The command-line tool

`wimkit-cli` (a separate crate in this workspace, so the library stays I/O-free and the tool has no dependency either)
is read-only and bounded. Human output by default, `--json` for one line of JSON.

```text
wimkit-cli info path/to/install.wim [--json]
wimkit-cli list path/to/install.wim [--json] [--images | --resources] [--limit N]
wimkit-cli list path/to/install.wim --files [--image N] [--json] [--limit N]
wimkit-cli extract path/to/install.wim --path dir/file [--image N] [-o NEWFILE] [--max-bytes N]
wimkit-cli extract path/to/install.wim (--hash SHA1HEX | --index N) [-o NEWFILE] [--max-bytes N] [--no-verify]
wimkit-cli inspect path/to/install.wim
```

`extract` writes one file or resource to stdout or to a new file (never overwriting). Stored and XPRESS-compressed
resources are handled, the SHA-1 is checked before any byte is written (unless `--no-verify`), memory stays bounded and
anything above `--max-bytes` (default 1 GiB) is refused. LZX and solid resources, and a resource held in another part of a
split set, say they are not supported and exit 5. Exit codes:
0 ok, 2 invalid, 3 a size limit was hit, 4 usage or I/O, 5 not supported yet.

## What is verified, and what is not (rows `[open]` in `ROADMAP.md`)

One real WIM (XPRESS, 53 small files, written by Windows) has been read. It confirmed the header, the 50-byte lookup
entry, the **102**-byte directory entry (the paper says 98), and that an XPRESS chunk is an [MS-XCA] 2.2 stream. Not
covered by it:

- **Multi-chunk resources** (a compressed resource that expands to more than 32 KiB), split sets, integrity tables, alternate streams, short
  names, hard links, reparse points, and more than one image: built from the paper or left raw, unverified.
- **LZX in a WIM is not supported** (`wim.lzx`): a cabinet LZX decoder is built and tested against `makecab`, but it is
  unknown whether a WIM chunk uses that framing. **LZMS, solid resources and `.esd` are not specified by any Microsoft document** (`wim.lzms`, `wim.solid`):
  such files are refused as unsupported, never misread.
- The tests against a real image read a local Microsoft file and skip without it, so CI does not prove them.
- `docs/sources.md` lists every assumption.

## Develop

```text
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --no-deps
```

Minimum supported Rust version: 1.85 (see `docs/msrv.md`). Contributing: `CONTRIBUTING.md`. Licence: Apache-2.0.
