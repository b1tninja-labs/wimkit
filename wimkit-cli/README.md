# wimkit-cli

Read-only command-line tool for Windows Imaging (WIM) files, built on [`wimkit`](https://github.com/b1tninja-labs/wimkit), its only dependency
(no third-party crate); the library does no I/O and this tool does the file reading.

```text
wimkit-cli info <file> [--json]
wimkit-cli list <file> [--json] [--images | --resources] [--limit N]
wimkit-cli list <file> --files [--image N] [--json] [--limit N]
wimkit-cli extract <file> (--hash SHA1HEX | --index N | --path PATH [--image N]) [-o NEWFILE] [--max-bytes N] [--no-verify]
wimkit-cli inspect <file>
```

`list --files` walks the directory tree of one image (default 1) and prints each entry's path, kind, size and SHA-1. An
entry is a directory when it is the root or has a non-zero subdirectory offset. The size is the original size of the
first data resource in the lookup table with that hash: 0 for an all-zero hash, `?` (`null`) when the table lacks it, or
when the hash is zero but the entry has stream entries. `--limit` (default 256, at most 100,000) and a 16 MiB cap on the
rows cut the listing, and it says so. Control and direction-changing characters in names are written as `<U+XXXX>` (JSON
keeps them as `\u` escapes); a `\`, `/` or NUL inside a name is written as `<U+XXXX>` in both.

`extract` writes one resource to stdout or to a new file (never overwriting). It reads stored resources and XPRESS ones
with 32768-byte chunks, checks the SHA-1 in a first pass before writing any byte, and refuses data that expands to more
than `--max-bytes` (default 1 GiB). `--path` names a file inside an image, with `\` or `/` between names, matched case-sensitively;
empty, `.` and `..` parts are refused. LZX, solid and LZMS data, and a resource held in another part of a split set,
report that they are not supported (exit 5). Exit codes:
0 ok, 2 invalid, 3 a size limit was hit, 4 usage or I/O, 5 not supported yet.

The metadata resource is read into memory (at most 64 MiB) and checked against its SHA-1, even with `--no-verify`.
Image N is taken to be the Nth metadata entry of the lookup table, which is **unverified** for more than one image.

Pre-MVP: one real image (XPRESS, single-chunk resources) has been checked; see the `wimkit` README for what is open.
