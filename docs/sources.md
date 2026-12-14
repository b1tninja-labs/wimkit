# wimkit sources: the specification spine

Written 2026-12-04 (M0). **Read** means the text or figure was read from the corpus or the web for this project;
**derived** means computed here from read facts (the arithmetic is shown); **unverified** means not read from a
primary document, or read only from a secondary one, or contradicted. No row in `ROADMAP.md` rests on memory.
The paper's licence notice forbids reproducing it without Microsoft's permission, so nothing here quotes its prose:
field names, widths and flag values are facts about the format and are recorded as such, and a short `[MS-*]` fact is
cited by section.

The sections up to "Decisions and assumptions" were written at M0, before any real image. Where one says "unverified" and
"Real image observed" (at the end) records an observation, the observation is newer and wins.

## How the corpus was reached

- **The paper.** Microsoft, *Windows Imaging File Format (WIM)*, cover "Last Updated: October 2007", Download Center
  id 13096 (version 1.1, listed 2024-07-15). There is **no `[MS-WIM]`** in the Open Specifications catalogue
  (`openspecs_docs`, `openspecs_search "Windows Imaging WIM"` returns only [MS-WDSOSD] pages). It is held in two places,
  both SHA-256 `397772cca016508194d13ac860633b56b4f2f94cbf7476e2112f557ad61cfe0c`, 2,282,364 octets:
  `D:\data\primarysource\incoming\Windows-Imaging-File-Format.rtf` and
  `D:\reference\msos\wim\Windows Imaging File Format.rtf`; the latter's text is `D:\reference\msos\extracted\ms-wim.json`
  (extractor `rtf`, 1 page, 15 headings; designation `WIM`, so the name `ms-wim` there is the owner's file name, not a
  Microsoft document id).
- **How it was read.** The RTF was converted to text with a throwaway script in the session scratch directory
  (22,881 characters, all fifteen sections read in full), and its nine embedded PNG figures (the first is a Windows Vista banner; the others are, in order: file layout, header
  example, metadata resource, file-resource division, chunk table with offsets, lookup table, integrity table, split WIM
  parts) were decoded from the RTF hex and viewed. The paper numbers none of its figures, so this file names them by caption. The text of the `ms-wim.json` extraction matches in size and sections.
- **[MS-PATCH]** and **[MS-XCA]**: read with `openspecs_read` (corpus `D:\reference\openspecs`). A search of each for
  "WIM" returns no hit.
- **Secondary, wimlib** (Eric Biggers; headers fetched 2026-12-04 from the `master` branch of
  `https://raw.githubusercontent.com/ebiggers/wimlib/master/include/wimlib/`: `header.h`, `resource.h`, `dentry.h`,
  `integrity.h`, `blob_table.h`; and `https://wimlib.net/compression.html`; no commit id is shown by the raw files).
  These are an implementer's headers, not a citation. Each fact taken from them is marked **secondary**.
  `lookup_table.h` and `NEWS` returned 404.
- At M0 no WIM file of any kind was found under `D:\data`, `D:\reference` or `D:\code`, and **no fact had been checked
  against a real image** (see "Real image observed" for what has been since). `wimwire`'s only test image is built by its own test (see "wimwire" below).

## Documents

| Document | Used for | State |
|---|---|---|
| Windows Imaging File Format (WIM), Oct 2007 | every `wim.hdr`, `wim.res`, `wim.lookup`, `wim.meta`, `wim.xml`, `wim.integrity`, `wim.split` row | **Read in full** (text and figures). Defines no compression bitstream (its Introduction says so) and says nothing of solid resources, LZMS or `.esd` |
| [MS-XCA] Xpress Compression Algorithm | `wim.xpress` | **Read**: 1.3, 1.4, 2.2.1, 2.2.3 ("None"), 2.2.4, 2.1.3 ("None"), 2.5.1.2. Does not name WIM (1.4: it "does not depend on any other algorithms or protocols") |
| [MS-PATCH] LZX DELTA | `wim.lzx` | **Read**: 1.4, 2.1.2, 2.2.1, 2.2.2. Names only the offline address book as a consumer (1.4). Does not name WIM |
| [MS-WDSOSD] 1.1, 4.4 | the XML data element names in `wim.xml` | **Read**. 4.4 prints an `<IMAGE>` element with `DIRCOUNT`, `FILECOUNT`, `TOTALBYTES`, `CREATIONTIME`, `LASTMODIFICATIONTIME`, `WINDOWS`, `NAME`, `DESCRIPTION`, `FLAGS`, `DISPLAYNAME`, `DISPLAYDESCRIPTION`; says images are WIM or VHD |
| Cabinet LZX chapter, `D:\code\cabread\docs\sources.md` | pointer for `wim.lzx` | **Read the sources table only.** The cabinet reader `cabread` has an LZX decoder in Python (`src/cabread/lzx.py`), **unread** here. wimwire records that wimlib says a WIM LZX chunk is not a cabinet block |
| LZMS | `wim.lzms`, `wim.solid` | **Not found.** No Microsoft document specifies it (wimwire searched Learn and Open Specifications on 2026-11-17; the Compression API names `COMPRESS_ALGORITHM_LZMS` and gives no bitstream). The wimlib page calls the format undocumented |
| SHA-1 | hashes in the lookup table, directory entries and integrity table | Algorithm not in this corpus for this project; FIPS 180-4 is a NIST document (`nist_*` tools) and was **not read**. Whether to implement it in-crate or take a dependency is `ROADMAP.md` D4 |

## WIM header (paper, "WIM Header", with its example figure)

Field order is the packed struct `WIMHEADER_V1_PACKED`. Offsets are **derived** by summing field widths in order;
the paper states no offset. wimlib's `struct wim_header_disk` (secondary) gives the same offsets for every field.

| Offset | Field | Width | State |
|---|---|---|---|
| 0 | ImageTag | 8 | read: the paper prints `"MSWIM\0\0"` (seven characters) for an 8-byte array. The eighth byte is not shown. Secondary: `MSWIM` then three zero bytes. **Unverified** until a real image |
| 8 | cbSize | 4 | read: "Size of the WIM header in bytes". The value is not stated. 208 is derived (below) and is secondary-confirmed (`WIM_HEADER_DISK_SIZE 208`, "requires that the header be exactly this size") |
| 12 | dwVersion | 4 | read: "will increase if the format changes". **No value is given**; the header example figure shows "TBD". Secondary: `0x10d00` default, `0xe00` for solid/LZMS ("not yet documented by Microsoft"). **Unverified** |
| 16 | dwFlags | 4 | read, flags below |
| 20 | dwCompressionSize | 4 | read, **contradictory**: the text says "size of the compressed .wim file in bytes" and the header example figure shows "TBD", yet chunks are fixed at 32 KiB and no other field carries the chunk size. Secondary: the field is `chunk_size`, "Uncompressed chunk size for non-solid compressed resources ... or 0 if the WIM is uncompressed". **Unverified**; treat as the chunk size only after a real image agrees |
| 24 | gWIMGuid | 16 | read; GUID byte order **not stated** (the vhdkit lesson, `D:\code\vhdkit\docs\sources.md` R7); a reader keeps the 16 bytes and does not interpret them |
| 40 | usPartNumber | 2 | read: 1 unless split into `.swm` parts |
| 42 | usTotalParts | 2 | read |
| 44 | dwImageCount | 4 | read |
| 48 | rhOffsetTable | 24 | read: location of the lookup table (a `RESHDR_DISK_SHORT`) |
| 72 | rhXmlData | 24 | read |
| 96 | rhBootMetadata | 24 | read: "the location of the metadata resource" (of the boot image) |
| 120 | dwBootIndex | 4 | read: 0 means no bootable image |
| 124 | rhIntegrity | 24 | read; 4-byte aligned. Secondary says the same in a comment |
| 148 | bUnused | 60 | read |
| 208 | (end) | | **derived**: 8+4+4+4+4+16+2+2+4 = 48, plus 3 x 24 = 120, plus 4 = 124, plus 24 = 148, plus 60 = 208 |

Flags, read from the paper: header `0x01` reserved, `0x02` compression, `0x04` read-only, `0x08` spanned,
`0x10` resource-only, `0x20` metadata-only, `0x40` write-in-progress, `0x80` reparse-point fixup,
`0x00010000` compress-reserved, `0x00020000` XPRESS, `0x00040000` LZX. The two compression flags are valid only
with `0x02`. Secondary only, absent from the paper: `0x00080000` LZMS (valid only for the solid version) and
`0x00200000` ("XPRESS, with small chunk size???" in wimlib's own comment). Whether more than one bit may be set is not
stated by the paper; wimlib says exactly one. Header-flag table meanings for resource-only, metadata-only and spanned
are one sentence each.

## Resource header (paper, "File Resource Compression Process"; used in the header and the lookup table)

- `RESHDR_DISK_SHORT` = `RESHDR_BASE_DISK` (an 8-byte union of `ullSize` and `sizebytes[7]` + `bFlags`, then an 8-byte
  `liOffset`) followed by an 8-byte `liOriginalSize`: **24 bytes, derived**. The compressed size is the low 7 bytes and
  the flag byte is the eighth, so as a little-endian 64-bit word the flags are the top byte (derived from the union;
  the paper states no byte order, only that these are Windows structs on x86; **unverified**).
- Flags read: `0x01` free, `0x02` metadata, `0x04` compressed, `0x08` spanned. Secondary: `0x10` solid (only with the
  solid version), and a `liOriginalSize` of `0x100000000` marks the main entry of a solid resource (`resource.h`).
  The paper does not say what "free" or "spanned" mean for a reader; wimlib ignores both ("Unknown meaning").
- `liOffset` is from the start of the file (the paper says "the location of the resource within the .wim file").
- A compressed size larger than the file, or an offset plus size that overflows or passes the end, is not addressed.
  That is this crate's hostile-input stance.

## Lookup table (paper, "Lookup Table" and "Lookup Table Layout")

- An array of `RESHDR_DISK` = `RESHDR_DISK_SHORT` (24) + `usPartNumber` (2) + `dwRefCount` (4) + `bHash[HASH_SIZE]`
  (20): **50 bytes, derived**. `HASH_SIZE` is not defined in the paper; 20 follows from "SHA-1" in the lookup,
  directory-entry and integrity text.
- **Contradiction in the paper:** the struct has a `DWORD dwRefCount`; the "Lookup Table Layout" figure labels the field `wRefCount`. A WORD
  would make the entry 48 bytes. 50 is used by `wimwire`; **unverified** until a real image (wimlib's `lookup_table.h`
  returned 404, so no secondary figure was obtained).
- The table has **no entry count**: the count is the resource length (from `rhOffsetTable`) divided by the entry size.
  An uncompressed table is assumed (the paper says nothing of compressing it; the XML is stated as uncompressed, the
  table is not). **Unverified.**
- Images are found by entries with the metadata flag set; there is one per image, and the paper does not say the
  order matches image numbering. `wimwire` assumes lookup-table order = image order; **unverified**.
- `bHash` is the SHA-1 of the **uncompressed** data and is the key a directory entry's hash is matched against.

## File resources and the chunk table (paper, "File Resource", "File Resource Layout" and the chunk-table figure)

- Data is split into 32 KiB chunks; each is compressed alone; a chunk table sits at the start of a compressed
  resource. The paper fixes 32768; the header field above may override it (unverified).
- Number of entries: `ceil(liOriginalSize / 32768) - 1` (the paper prints it as a C expression). The first chunk is
  not listed because it starts at the end of the table.
- Entry width: DWORD, or LARGE_INTEGER "if the original file is >4GB". **Gap:** exactly 4 GiB (2^32 bytes) is not
  covered. Secondary (`resource.h`, `get_chunk_entry_size`): 4 bytes when the size is at most `UINT32_MAX`, else 8.
- **Entry meaning, from the chunk-table figure, which the text leaves open:** each entry is an offset of chunk *n* **relative to the
  end of the chunk table** (chunk-table figure: entries `0x748 0xe14 0x1830 0x2322` for chunks 2 to 5, with chunk 1 at resource
  offset `0x10`, chunk 2 at `0x758`, and so on; 4 entries x 4 bytes = `0x10`, and 0x748 + 0x10 = 0x758). So chunk 1's
  compressed size is the first entry, chunk *n*'s is entry *n* minus entry *n*-1, and the last chunk runs to the end of
  the resource (compressed size from the resource header). Read from that figure; **unverified** against an image.
- **Contradiction in the paper's text example:** entries `0x4000, 0x6000, 0x12000` are said to give block 3 a size of
  `0x6000`; the stated rule gives `0x12000 - 0x6000 = 0xC000` and the three entries imply four blocks, not three. The
  figure's numbers are self-consistent and are the ones used.
- All chunks but the last expand to 32768 bytes; the last to what remains (paper).
- **Gaps:** how a chunk that did not shrink is stored (raw), and how a reader distinguishes it, is not stated. An
  uncompressed resource has no chunk table (the flag is absent). Compressed metadata resources use the same layout
  (the header flag text says "both file and metadata"). What a zero-length resource looks like is not stated.
- The block decompressor "is determined by the WIM header's flag value" (paper): XPRESS or LZX per the header flag.

## Solid resources and `.esd` (not in the paper)

**Unverified, secondary only.** The paper does not mention them. wimlib (`resource.h`, `header.h`,
`compression.html`): a version number `0xe00`; resource flag `0x10`; a solid resource begins with a 16-byte header
(`le64` uncompressed size, `le32` chunk size, `le32` compression format with 0 none, 1 XPRESS, 2 LZX, 3 LZMS)
followed by 4-byte chunk-size entries; the LZMS chunk size is 64 MiB for solid resources in wimlib's and DISM's
recovery mode (`compression.html`: a compressor default, not a format constraint); non-solid LZMS defaults to 128 KiB.
**Not found in anything read:** how the blobs inside a solid resource are addressed (the in-resource offset), whether
the chunk table's first offset is omitted, the last-chunk rule, and every LZMS bit. LZMS has no primary document, so
`wim.lzms` and `wim.solid` are **blocked** on a document being supplied, as `wimwire`'s `wim.solid` is.

## Compression bitstreams

- **XPRESS.** [MS-XCA] defines three algorithms: LZ77+Huffman (2.1, 2.2), plain LZ77 (2.3, 2.4) and LZNT1 (2.5).
  2.2.4 reads (decoder pseudocode): a **256-byte** table of 512 four-bit code lengths, 15-bit maximum code length, a
  block of up to 65,536 output bytes, symbols 0 to 255 literals and 256 to 511 matches. Whether a WIM XPRESS chunk is
  exactly one such block is **not stated by any primary document**. The wimlib page describes a 512-symbol XPRESS
  Huffman variant, which is consistent (secondary). The plain LZ77 and LZNT1 variants are not claimed for WIM by
  anything read. 2.1.3 and 2.2.3 print "None".
- **LZX.** [MS-PATCH] defines LZXD (LZX DELTA), "a variant" of LZX (1.4): chunks of exactly 32 KiB of output, each
  preceded by a 16-bit little-endian compressed size and padded to a 16-bit boundary (2.2.1); optional E8 translation,
  announced by the first bit of the first chunk followed by a 32-bit file size, off after chunk 32,768 (2.2.2); a
  window of 2^17 to 2^25 bytes **not stored in the stream** (2.1.2). A WIM chunk is 32 KiB and WIM resources carry a
  chunk table rather than per-chunk size prefixes, and 2^17 exceeds a 32 KiB chunk. Whether a WIM LZX chunk is LZXD,
  cabinet LZX with a 15-bit window (the cabinet chapter, via `cabread`), or something else is therefore **not settled
  by a primary document**. wimlib's `lzx-decompress.c` (read by wimwire, not here) says it is not a cabinet block.
  The E8 file size and the window size a WIM implies are unknown and are the first thing a real image must answer.
- **Therefore**, at M0, the `wim.xpress` and `wim.lzx` rows were blocked on a WIM with known contents (see `ROADMAP.md`
  D1): a decoder written from [MS-XCA] / [MS-PATCH] alone would have been a guess about which variant WIM uses. A real
  image has since shown a single XPRESS chunk to be an [MS-XCA] 2.2 stream; LZX is still blocked.

## Metadata resource (paper, "WIM Metadata Resource", "Security Data", "Directory Entry")

- Order: a security block, then the root directory entry, at an address "quad-aligned after the security table".
- **Security block:** `dwTotalLength` (4), `dwNumEntries` (4), then `dwNumEntries` 8-byte lengths, then the
  descriptors (the metadata figure: "# of entries", "64-bit ID array", "security descriptor array"). Gaps: whether
  `dwTotalLength` includes the 8-byte head and the descriptors; the paper labels `NumEntries` "the number of directory
  entries", plainly a slip for descriptors; alignment of each descriptor; the value for an image with no descriptors.
  `wimwire` assumes the root begins at `(TotalLength + 7) & ~7`; **unverified**.
- **Directory entry** `DIRENTRY` fields in order: `liLength` 8, `dwAttributes` 4, `dwSecurityId` 4 (-1 means none),
  `liSubdirOffset` 8 (from the start of the metadata resource), two reserved 8s, creation / last-access / last-write
  times 3 x 8, `bHash` 20, a union of `{dwReparseTag 4, dwReparseReserved 4}` and `liHardLink 8`, `wStreams` 2,
  `wShortNameLength` 2, `wFileNameLength` 2, `FileName`. **Base size 98, derived.**
- **Discrepancy:** wimlib's `WIM_DENTRY_DISK_SIZE` is **102** ("up to and including the file name length"), four bytes
  more than the paper's struct sums to. `dentry.h` gives no field list, so the extra four bytes cannot be placed from
  anything read. `wimwire` uses 98 (`_ENTRY_FIXED`). **Settled 2026-12-13: a real image has 102** (see "Real image
  observed"), which makes 98 a defect in `wimwire`.
- The union is selected by `dwAttributes`: reparse tag and reserved when the attribute is `0x400` (read), hard-link id
  otherwise. The paper says "set to 0x400", not "has the 0x400 bit"; **ambiguous**.
- Times: 64-bit, the paper does not name the epoch (Windows FILETIME is the obvious reading; the XML sample in the
  paper splits a time into `HIGHPART` and `LOWPART` hex words). **Unverified.**
- `wShortNameLength` and `wFileNameLength` are in **bytes** (paper); both are UTF-16 (`WCHAR`). **Gap:** where the short
  name sits relative to the file name, any terminating NULs and padding. Each entry is four-byte aligned (paper bullet)
  yet the root is "quad-aligned" (8?) and a directory ends with a 64-bit zero; **the paper says both "four-byte
  aligned" and "quad-aligned"**. `wimwire` assumes 8.
- **Alternate stream entry** `STREAMENTRY`: `liLength` 8, reserved 8, `bHash` 20, `wStreamNameLength` 2, `StreamName`.
  **Base 38, derived.** `wStreams` of them directly follow a `DIRENTRY`. The paper calls the hash "a SHA-1 hash of the
  alternate stream entry" in one line and says the lookup is "done by the bHash field" in another: it is the stream's
  data hash, **ambiguous**. Whether the unnamed data stream is one of the `wStreams` or the `DIRENTRY` hash is not
  stated. **Unverified.**
- A directory's children are consecutive entries ending with a 64-bit zero; `liSubdirOffset` of a file is 0
  (**inferred**, `wimwire` assumes it).
- The file resource for an entry is found by its hash in the lookup table. Hard-link groups share `liHardLink`.
  The paper has no rule for a directory entry whose hash is all zero (empty files); **unverified**.

## XML data (paper, "XML Data"; [MS-WDSOSD] 4.4)

- An uncompressed XML resource, located by `rhXmlData`; it begins with a Unicode BOM `0xFEFF` (so UTF-16LE; the paper
  says "Unicode lead byte"). Root `<WIM>` with `<TOTALBYTES>` and one `<IMAGE INDEX="n">` per image holding
  `DIRCOUNT`, `FILECOUNT`, `TOTALBYTES`, `CREATIONTIME` and `LASTMODIFICATIONTIME` (each `HIGHPART` and `LOWPART`,
  `0x`-prefixed hex words). Optional: `NAME`, `DESCRIPTION`, `FLAGS`, `WINDOWS` (paper). [MS-WDSOSD] 4.4 adds `WINDOWS`
  children (`ARCH`, `PRODUCTNAME`, `EDITIONID`, `HAL`, `PRODUCTTYPE`, `PRODUCTSUITE`, `LANGUAGES`, `VERSION` with
  `MAJOR`, `MINOR`, `BUILD`, `SPBUILD`, `SYSTEMROOT`), `DISPLAYNAME` and `DISPLAYDESCRIPTION`. The set is open.
- Gaps: no schema; element order; encoding other than the BOM; a size that is not a multiple of 2. The reader treats
  the XML as untrusted text and never as a source of offsets.

## Integrity table (paper, "Integrity Table" and "Integrity Table Layout")

- `WIMHASH`: `cbSize` 4 ("the size of the entire integrity table resource"; the integrity figure labels this "Hash Size"),
  `dwNumElements` 4, `dwChunkSize` 4, then `abHashList` of 20-byte SHA-1 values. Located by `rhIntegrity`; optional
  (created by the `/check` capture switch).
- Each hash covers one chunk; "the calculation of each chunk begins at the end of the WIM header to the end of the
  lookup table"; the chunk size is "currently ... fixed at 10MB" (the integrity figure says 10MB; read as 10 x 2^20, **unverified**
  whether MB means 10,485,760 or 10,000,000).
- **Gaps:** the last chunk's length; what lies between the header end and the table (the XML data and the resources
  themselves are *not* named as covered, though the lookup table normally ends the file's resource area, **so the paper
  and common layouts disagree on whether the resources are hashed**); the mismatch behaviour (the paper says the table is
  "used to verify" during apply). wimlib's `integrity.h` gives no layout. **Unverified.**

## Split (spanned) WIM (paper, "Split (Spanned) WIM" and "Sample Split WIM layout")

- A `.swm` set: the first part holds the header copy and all metadata resources; later parts hold file resources, and
  per the sample figure each part also holds an offset table and XML data. `usPartNumber` and `usTotalParts` in the header
  and `usPartNumber` in each lookup entry say where a resource lives; the header flag `0x08` marks it.
- **Gaps:** how parts are named or found (the paper does not say; that is a caller question in a sans-I/O crate), whether
  the `gWIMGuid` is equal across parts, and what the spanned resource flag means. **Unverified.**

## wimwire's secondary findings

`D:\code\wimwire\docs\sources.md` (read in full) records the same fetch and hash, that no Microsoft document identifies
the bytes of an XPRESS, LZX or LZMS resource as a published bitstream, and that wimlib calls LZMS undocumented.
Its reader (`src/wimwire/wim.py`, read to line 330) hard-codes the values this file derives: header 208, resource header
24, lookup entry 50, directory-entry base 98, magic of eight bytes, UTF-16 XML. Its single test builds its image by
hand from the paper, so the derived values are **self-confirmed, not confirmed by a real image**, and the
98-versus-102 discrepancy above means the Python reader may misplace a file name on a real image. That is a finding for
the owner and `wimwire`'s ROADMAP, not for this crate; nothing in `D:\code\wimwire` was changed.

## Not found

- An `[MS-WIM]` document, and any Microsoft text defining WIM's XPRESS, LZX, LZMS or solid-resource bitstreams.
- A real `.wim`, `.swm` or `.esd` file on this machine at M0 (searched `D:\data`, `D:\reference`, `D:\code`). One `.wim`
  has been read since; no `.swm` or `.esd`.
- The paper's byte order, an on-disk version value, the ImageTag's eighth byte, the chunk-size field's meaning and the
  security-block length rule: **none stated**; see the tables above.

## Unverified (summary)

Version values other than `0x00010d00`; flag bits above `0x40000`; entry alignment where a length is not already a
multiple of 8; the chunk table of a multi-chunk resource (entry meaning from the figure, not the text); stored-raw chunks;
the integrity table's coverage; alternate streams, short names, hard links, reparse points and empty files; split-part
rules; image order with more than one image; whether 10 MB means MiB; GUID byte order; which LZX variant WIM uses;
everything about solid and LZMS.
Names: `wimkit` was reported free by `D:\code\diskkit\PLAN.md` on 2026-12-04 (trademarks unchecked).

## Decisions and assumptions made while building (2026-12-04)

Facts the code relies on that no source states; each is a choice of this crate, named in one place so a real image can
reverse it. None is a fact about the format.

- **SHA-1 is in the crate** (`src/sha1.rs`), per the recommendation in `ROADMAP.md` D4; no dependency was added. FIPS 180-4
  was not read: the vectors were computed with Python `hashlib`.
- **Security block:** `dwTotalLength` is taken to include the 8-byte head, the length table and the descriptors; the root
  entry follows at `dwTotalLength` rounded up to a multiple of 8 (`security::round_up_to_root_alignment`). The paper says
  only "the total length of the table", and "quad-aligned" and "four-byte aligned" in two places.
- **Chunk table:** entries are 4 bytes up to an original size of `u32::MAX` and 8 above it (`chunks::wide_entries`, wimlib's
  rule, secondary); offsets are relative to the end of the table (the chunk-table figure); equal offsets are accepted.
- **Integrity table:** the covered span is a caller parameter; the chunk size is read from the table, never assumed.
- **Split sets:** a lookup entry's part number is between 1 and the total even in an unsplit WIM (not stated).
- **Lookup table:** when a hash appears twice the first entry wins; metadata entries that are not free are the images.
- **XML:** `HIGHPART` and `LOWPART` carry a `0x` prefix; nesting is capped at 16; CDATA, DOCTYPE and entities other than
  the five predefined and numeric references are refused.
- **Caps:** `MAX_IMAGE_COUNT` is 65,536; the compression-type flag range is `0x00FF0000`.
- **XPRESS decoder (`src/xpress.rs`, [MS-XCA] 2.2 as read through `openspecs`):** it decodes the algorithm as written and
  makes no claim about WIM chunks. Where the pseudocode is silent: a 16-bit read or length byte past the input is an
  error; symbol 256 ends the stream only when all input is consumed and the output is exactly full (otherwise
  `XpressBadEnd`); a stream that would overflow the caller's output is an error. Tests: both [MS-XCA] 3.2 examples
  (rebuilt from the nonzero bytes at their offsets) plus a test-side encoder. Decoding is canonical by length counts, so no
  2^15-entry table is allocated. One real single-chunk resource has since opened with it (see below).
- **Resource reader (`src/compressed.rs`):** a chunk whose stored length equals the length it expands to is taken to be
  stored raw (not stated by any source, not seen in an image); only 32768-byte chunks are read.
- **Directory tree (`src/metadata.rs`):** the next entry starts at the length rounded up to 8; a subdirectory offset of 0
  means no children; stream entries follow their directory entry; the 12 bytes at 84 to 95 are exposed uninterpreted;
  `MAX_DEPTH` 256 and `MAX_ENTRIES` 2^22 are this crate's caps.
- **Command-line tool:** image N is the Nth metadata entry of the lookup table.

## Real image observed (2026-12-13)

The first real WIM read for this project: `C:\Windows\System32\DrtmAuthTxt.wim`, written by Windows, 25,087 bytes,
SHA-256 `4fcb5cbd7f458847548a3caa0cf53a390f85a0bdd107c57a69c4cdda573d819e`, a local copy at
`D:\data\wim-samples\drtm-4fcb5cbd7f45.wim`. It is Microsoft's file: **never committed or redistributed**. Tests read it
from that path or `WIMKIT_SAMPLE` and skip when it is absent. One XPRESS image, 54 lookup entries, 53 files, no
integrity table, no split, no alternate streams, no short names, no hard links, no reparse points, and no resource above
32 KiB.

| Fact observed | Value | Replaces |
|---|---|---|
| Image tag | `MSWIM` and three zero bytes | the unverified eighth byte |
| `cbSize`, version | 208 (`0xd0`), `0x00010d00` | derived 208; wimlib's `0x10d00` |
| Header flags | `0x20082`: compression, reparse-point fixup, XPRESS | |
| `dwCompressionSize` | `0x8000` = 32768: **the chunk size**, not the file size | the paper's "size of the compressed file" |
| Lookup table | uncompressed, 54 x **50** bytes; its own resource header carries the metadata flag (`0x02`) | the derived 50; the paper figure's `wRefCount` |
| Metadata resource | flags `0x06`, 2676 stored, 8616 original: **a single XPRESS chunk with no chunk table, and `xpress::decompress` ([MS-XCA] 2.2) opens it; the SHA-1 matches the lookup entry** | the unverified XPRESS mapping |
| Files that did not shrink | compressed flag clear, stored size equals original (all 53) | |
| Security block | `dwTotalLength` 460 = 8 + 2 x 8 + 252 + 184, so it includes head, table and descriptors; the root entry is at 464 (rounded up to 8) | two assumptions |
| Directory entry | **102 bytes base** (wimlib), not the paper's 98. Offsets: length 0 (8), attributes 8 (4), security id 12 (4), subdir offset 16 (8), reserved 24 and 32, times 40/48/56, SHA-1 64 (20), then 12 bytes 84 to 95 that are all zero here (the reparse/hard-link union and four more bytes whose position is **not** settled), stream count 96 (2), short-name length 98 (2), name length 100 (2), name from **102** (UTF-16LE, lengths in bytes), a 2-byte NUL | the 98-versus-102 doubt |
| Entry length | (102 + name + 2) rounded up to 8, for all 53 files and the root (name length 0, length 104) | "four-byte aligned" |
| Directory | the root's subdir offset points to its first child from the start of the metadata; children are consecutive; 8 zero bytes end them (here exactly at the end of the resource) | |
| Times | 64-bit values consistent with Windows FILETIME in 2026 | (still not proof of the epoch) |

**Still unverified:** chunk tables (no multi-chunk resource), alternate streams, short names, hard links, reparse points,
split sets, integrity coverage, more than one image (ordering), LZX, LZMS and solid resources. `wimwire` hard-codes 98
for the directory entry, so it misreads file names in a real image; that is a finding for `wimwire`, not changed here.

## 7-Zip images (secondary, 2026-12-13)

Uncompressed WIMs written by 7-Zip 26.00, a third party, from synthetic trees (`D:\data\wim-samples\sevenzip\`, not
committed; `tests/sevenzip.rs` skips without them). Secondary evidence: it shows what one other writer does, not what
Windows does. A stream entry is 38 bytes before its name (SHA-1 at 16, name length at 36, name at 38), then a 2-byte NUL
even for an empty name, length rounded up to 8 (the rounding and NUL are from a raw dump, not asserted). A file with
streams has an all-zero hash in the directory entry and an unnamed stream first; a directory with a stream has none. A
hard-link pair shares 8 bytes at offset 88 (bytes 84 to 87 zero). A security block with no descriptors is total length 8,
count 0. Metadata entries stayed in image order.

## Cabinet LZX against `makecab` output (2026-12-13)

`src/lzx.rs` reproduces vectors compressed by Windows' own `makecab` (window 2^15, synthetic content, committed under
`tests/lzx_vectors/`). Where [MS-PATCH] and the 1997 cabinet chapter differ, the real output decided: an aligned block
carries the aligned tree first and keeps the length tree; a length delta is `(previous - code) mod 17`; code 19 takes one
value for the whole run; the aligned tree is used from 3 footer bits up; an odd-length uncompressed block has a pad byte;
E8 reversal leaves the last 10 bytes and skips the 4 operand bytes. **None of this is a statement about WIM**: whether a
WIM LZX chunk uses this framing is unknown.

