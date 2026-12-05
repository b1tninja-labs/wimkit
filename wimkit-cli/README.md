# wimkit-cli

Read-only command-line inspector for Windows Imaging (WIM) files, built on [`wimkit`](https://github.com/b1tninja-labs/wimkit). No dependency of
any kind; the library does no I/O and this tool does the file reading.

```text
wimkit-cli info <file> [--json]
wimkit-cli list <file> [--json] [--images | --resources] [--limit N]
wimkit-cli extract <file> (--hash SHA1HEX | --index N) [-o NEWFILE] [--max-bytes N] [--no-verify]
wimkit-cli inspect <file>
```

`extract` writes one uncompressed resource to stdout or to a new file (never overwriting), after checking its SHA-1, and
refuses anything above `--max-bytes`. A compressed resource reports that it is not supported yet (exit 5). Exit codes:
0 ok, 2 invalid, 3 a size limit was hit, 4 usage or I/O, 5 not supported yet.

Pre-MVP: not published, and no real WIM has been checked yet; see the `wimkit` README for what is open.
