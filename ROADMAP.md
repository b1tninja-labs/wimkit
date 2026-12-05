# wimkit roadmap: the obligation matrix and the open decisions

Written 2026-12-04 (M0). `wimkit` is a Rust library crate, a planned read-only, sans-I/O reader for Windows Imaging
(WIM) files, the Rust sibling of the Python `D:\code\wimwire` (which reads uncompressed WIM only). The scaffold exists
and no parser code does. `PLAN.md` points at `../diskkit/PLAN.md` for the stack. Rows are
`Status | Obligation | Anchor | Test`, the grammar `projecthub sync` reads for Rust projects; the row id leads the
Obligation cell and the milestone closes it.

Status:

- `[ok]` the named tests exist and passed on 2026-12-04, and each was shown to fail when the behaviour it checks was
  broken once (mutation run, then reverted). A row built on a derived but unconfirmed value stays `[open]`.
- `[open]` not built; every named test is an `#[ignore]` stub under `tests/` whose reason names the row id (never
  deleted, filled in when the row is built).

Anchors cite the October 2007 paper by its section captions (it numbers nothing), [MS-XCA] and [MS-PATCH] by section,
and wimlib's headers where only a secondary source exists; `docs/sources.md` says which facts were read, which are
derived and which are unverified. **No real WIM file was available at M0**, so every layout below is derived from the
paper's structs and figures and is not confirmed by an image (D1).

## Milestones

| Milestone | Ends with | Rows |
|---|---|---|
| M0 | The paper, [MS-PATCH], [MS-XCA] read; gaps and discrepancies recorded; owner decisions D1 to D8 asked | `wim.spec.*` |
| M1 | A header, resource entries and byte source open: nothing decoded yet | `wim.hdr.*`, `wim.res.entry`, `wim.res.range`, `wim.src.*` |
| M2 | An uncompressed WIM: lookup table, resources, chunk table, hostile-input suite | `wim.lookup.*`, `wim.hash.*`, `wim.res.uncompressed`, `wim.res.chunktable`, `wim.hostile.*` |
| M3 | Images listed: metadata, directory tree, names, XML | `wim.meta.*`, `wim.xml` |
| M4 | Integrity table and split sets | `wim.integrity`, `wim.split` |
| M5 | Compression (XPRESS, LZX per D1 and D5), parity with `wimwire`, a consumer | `wim.xpress`, `wim.lzx`, `wim.lzms`, `wim.solid`, `wim.parity`, `wim.consumer` |

M0 is done except the owner decisions. M1 and parts of M2 were built on 2026-12-04 (owner said to resume on the rows that need only specification text); 36 single-line mutations of `src/` were run, one survived the first time (the integrity offset) and a test was added. The most important M0 finding: the paper leaves the compression bitstreams
undefined, [MS-XCA] and [MS-PATCH] name no WIM, and LZMS has no document at all, so the `wim.xpress`, `wim.lzx`,
`wim.lzms` and `wim.solid` rows are blocked and the uncompressed reader is the only part that can be built from
primary text. Two discrepancies need a real image before code: the directory-entry base size (98 derived from the
paper, 102 in wimlib) and the lookup entry's reference-count width (the paper's struct and its figure disagree).

## Obligations

| Status | Obligation | Anchor | Test |
|---|---|---|---|
| [open] | `wim.spec.realimage`: obtain real images and check every derived layout in `docs/sources.md` against them: an uncompressed WIM, an XPRESS WIM, an LZX WIM, a split set and an `.esd`, each with known contents. No WIM exists on this machine (owner decision D1). Until this closes, every layout row below is built from a derivation, not an observation (M0) | docs/sources.md "Unverified (summary)" | `real_images::derived_layouts_match_a_real_image` (stubs) |
| [open] | `wim.hdr.magic`: the first 8 bytes are `MSWIM` and three zero bytes (the paper prints seven characters; the eighth byte is secondary); anything else is not a WIM and the error says so without reading further (M1) | paper "WIM Header" ImageTag; wimlib `header.h` (secondary) | `header::wrong_magic_is_rejected`; `header::short_file_is_rejected` (filled in and shown to fail under mutations; **row stays open**: the eighth tag byte is from wimlib only, unverified until a real image) |
| [ok] | `wim.hdr.size`: the header is 208 bytes (derived: 148 bytes of fields plus 60 unused); `cbSize` below 208 or past the file is refused; the 60 unused bytes are not interpreted (M1) | paper "WIM Header", `docs/sources.md` header table | `header::header_length_is_208`; `header::cbsize_below_208_is_refused`; `header::cbsize_past_the_input_is_refused`; `header::short_file_is_rejected`; `header::the_four_resource_headers_are_at_their_derived_offsets`; `header::unused_bytes_are_not_interpreted` (filled in, each shown to fail under a mutation 2026-12-04) |
| [ok] | `wim.hdr.version`: the version word is recorded and never interpreted; the paper gives no value. A version the crate does not know to be supported is reported, not guessed at (the solid version is wimlib-only, see `wim.solid`) (M1) | paper "WIM Header" Version; wimlib `header.h` (secondary) | `header::version_is_reported_not_interpreted` (filled in, shown to fail under a mutation) |
| [ok] | `wim.hdr.flags`: header flags decode per the paper (`0x02` compression, `0x08` spanned, `0x00020000` XPRESS, `0x00040000` LZX, and the others); a compression bit without `0x02`, both compression bits, or an unknown compression bit is refused as unsupported, never read as uncompressed (M1) | paper "WIM Header" flags; wimlib `header.h` (secondary, for the bits above `0x40000`) | `header::compression_flags_select_the_type`; `header::compression_bit_without_compression_flag_refused`; `header::compression_flag_without_a_type_is_refused`; `header::both_compression_bits_are_refused`; `header::unknown_compression_bit_refused` (filled in, each shown to fail under a mutation; the compression-type range `0x00FF0000` is this crate's reading, see `docs/sources.md`) |
| [open] | `wim.hdr.chunk`: the meaning of the `dwCompressionSize` field (the paper says compressed file size; wimlib says chunk size): blocked on `wim.spec.realimage`. Until then chunk size is 32768 as the paper says for resource chunk tables (M1) | paper "WIM Header", "File Resource"; wimlib `header.h` (secondary) | `header::chunk_size_field_agrees_with_a_real_image` (stubs) |
| [ok] | `wim.hdr.parts`: part number is at least 1 and at most total parts, image count is capped, boot index is at most image count (0 means none); the GUID is kept as 16 bytes and not interpreted (byte order is not stated) (M1) | paper "WIM Header" | `header::part_number_outside_total_is_refused`; `header::image_count_is_capped`; `header::boot_index_past_image_count_is_refused`; `header::guid_is_kept_as_bytes` (filled in, each shown to fail under a mutation; the cap `MAX_IMAGE_COUNT` = 65,536 is this crate's, not the paper's) |
| [ok] | `wim.res.entry`: the 24-byte resource header: compressed size in the low 7 bytes, flag byte on top, 8-byte offset and 8-byte original size; flags free, metadata, compressed, spanned decode; unknown flag bits are kept and reported (M1) | paper "File Resource Compression Process" | `resource::size_and_flags_split_the_first_word`; `resource::unknown_flag_bits_are_reported` (filled in, each shown to fail under a mutation; byte order is unverified) |
| [ok] | `wim.res.range`: a resource whose offset plus size overflows or passes the end of the source, or whose original size is above a cap, is refused before anything is allocated or read (M1) | PLAN.md hostile-input stance; paper "File Resource" | `resource::range_inside_the_source_is_accepted`; `resource::range_past_end_is_refused`; `resource::offset_plus_size_overflow_is_refused`; `resource::original_size_above_the_cap_is_refused` (filled in, each shown to fail under a mutation) |
| [open] | `wim.src.bytesource`: the reader reads through the `ByteSource` of `diskkit` (owner decision D7), never a whole file at once; a `&[u8]` implementation serves tests (M1) | `D:\code\diskkit\PLAN.md` owner decision 1 | `source::reads_through_a_byte_source` (stubs) |
| [open] | `wim.hash.sha1`: SHA-1 of uncompressed data, to check resources and directory hashes against the lookup table; implemented in-crate or taken as a dependency per D4; vectors from FIPS 180-4 (unread) (M2) | paper "Lookup Table" bHash; FIPS 180-4 (NIST corpus, unread) | `hash::sha1_published_vectors` (stubs) |
| [open] | `wim.lookup.table`: the lookup table is 50-byte entries (24 + 2 + 4 + 20, derived); the count is the resource length over 50 and a remainder is refused; entry width must be confirmed against a real image (the paper struct says DWORD, its figure says WORD for the reference count) (M2) | paper "Lookup Table" and figure | `lookup::entry_is_50_bytes`; `lookup::table_count_is_length_over_entry_size`; `lookup::length_not_a_multiple_of_entry_is_refused` (filled in and shown to fail under mutations; **row stays open**: the 50-byte width is unverified, `lookup::entry_width_agrees_with_a_real_image` is a stub) |
| [open] | `wim.lookup.metadata`: images are the lookup entries with the metadata flag, one per image; their count must equal the header image count; the order is image order (unverified assumption) (M2) | paper "Lookup Table" last line, "WIM Header" ImageCount | `lookup::metadata_entries_equal_image_count`; `lookup::metadata_order_is_image_order` (stubs) |
| [open] | `wim.lookup.hash`: resources are found by SHA-1; a missing hash is an error, not an empty file; duplicate hashes in one table follow a stated rule (first wins, or refused: decided when built); reference counts are reported, not trusted (M2) | paper "Directory Entry" last paragraph, "Lookup Table" | `lookup::missing_hash_is_an_error`; `lookup::duplicate_hash_follows_the_stated_rule` (stubs) |
| [open] | `wim.res.uncompressed`: an uncompressed resource is read at its offset for its size; the SHA-1 may be verified on request (off by default, never silent) (M2) | paper "File Resource" | `resource::uncompressed_resource_round_trips`; `resource::verification_catches_a_flipped_byte` (stubs) |
| [open] | `wim.res.chunktable`: a compressed resource starts with a chunk table of `ceil(original / 32768) - 1` entries, 4 bytes each (8 when the original size is at least 2^32; the paper says "over 4GB" and wimlib says above `UINT32_MAX`), each the offset of that chunk from the end of the table; the first chunk follows the table; the last runs to the end of the resource; entries must be nondecreasing and inside the resource; no allocation is sized by the original size (M2) | paper "File Resource" and chunk-table figure; wimlib `resource.h` (secondary, width) | `chunks::entry_count_for_sizes_around_32k`; `chunks::offsets_are_relative_to_the_end_of_the_table`; `chunks::decreasing_offsets_are_refused`; `chunks::four_gib_boundary_width` (stubs) |
| [open] | `wim.meta.security`: the security block: total length, entry count, 8-byte lengths, descriptors; the entry count and lengths are checked against the resource before use; the root entry starts after the block rounded up to 8 (unverified). Descriptors are returned as bytes and never parsed here (M3) | paper "Security Data"; `docs/sources.md` gaps | `meta::security_block_overrun_is_refused`; `meta::root_follows_the_rounded_security_block` (stubs) |
| [open] | `wim.meta.dirent`: directory entry fields in the paper order; **blocked** on the 98 versus 102 byte base-size discrepancy (`docs/sources.md`): no offset inside the entry is coded until a real image settles it. Entry length must be at least the base and inside the resource (M3) | paper "Directory Entry"; wimlib `dentry.h` (secondary) | `meta::base_size_agrees_with_a_real_image`; `meta::entry_length_below_base_is_refused` (stubs) |
| [open] | `wim.meta.streams`: alternate stream entries follow their directory entry (`wStreams` of them, base 38 bytes derived); stream names are UTF-16; whether the unnamed data stream is among them is blocked on a real image (M3) | paper "Alternate Stream Entry" | `meta::stream_count_past_resource_is_refused`; `meta::unnamed_stream_rule_agrees_with_a_real_image` (stubs) |
| [open] | `wim.meta.walk`: the directory tree is walked iteratively with a depth cap, a seen-set of subdirectory offsets and an entry cap; a repeated offset or a child offset outside the resource is an error; a directory ends with a 64-bit zero (M3) | paper "Directory Entry" (subdir offset, end marker) | `meta::directory_loop_is_refused`; `meta::missing_end_marker_is_refused`; `meta::depth_cap_is_enforced` (stubs) |
| [open] | `wim.meta.names`: file and stream names are length-checked UTF-16LE; unpaired surrogates are kept or refused by a stated rule; a name containing a path separator or NUL is reported, never joined into a host path by this crate (M3) | paper "Directory Entry" FileName | `meta::odd_name_length_is_refused`; `meta::name_with_separator_is_reported` (stubs) |
| [open] | `wim.meta.attrs`: attributes, reparse tag versus hard-link id (selected by `dwAttributes` equal to or containing `0x400`, ambiguous in the paper), timestamps as raw 64-bit values; no epoch conversion until the paper or a real image states it (M3) | paper "Directory Entry" | `meta::reparse_union_selected_by_attribute`; `meta::times_are_raw_values` (stubs) |
| [open] | `wim.xml`: the XML data is read as UTF-16LE with a BOM, capped, and parsed by a small bounded reader (no entity expansion, no external references); image index, name, description, counts and creation time are returned; unknown elements are skipped; it never supplies an offset (M3) | paper "XML Data"; MS-WDSOSD 4.4 | `xml::paper_sample_parses`; `xml::entity_bomb_is_refused`; `xml::missing_bom_is_reported` (stubs) |
| [open] | `wim.integrity`: the integrity table: cbSize, element count, chunk size, 20-byte hashes; count checked against the resource; verification on request over the range the paper names, whose coverage and last-chunk rule are blocked on a real image (M4) | paper "Integrity Table" | `integrity::table_count_past_resource_is_refused`; `integrity::coverage_agrees_with_a_real_image` (stubs) |
| [open] | `wim.split`: a part of a split set: part and total numbers, resource part numbers in the lookup table, a resource in another part reported as such; the caller supplies the other parts through `ByteSource` (no file names are guessed) (M4) | paper "Split (Spanned) WIM" | `split::resource_in_other_part_is_reported`; `split::part_guid_rule_agrees_with_a_real_image` (stubs) |
| [open] | `wim.xpress`: XPRESS Huffman chunk decoder from [MS-XCA] 2.2; **blocked**: which XPRESS variant and block layout a 32 KiB WIM chunk uses is not stated by a primary document (`docs/sources.md`). Built only after a real XPRESS WIM exists; bounded output, input and table checks (M5) | MS-XCA 2.2.4 (read); paper "WIM Header" flags | `xpress::decodes_a_real_xpress_chunk`; `xpress::invalid_table_is_refused` (stubs) |
| [open] | `wim.lzx`: LZX chunk decoder; **blocked**: [MS-PATCH] LZXD has a 2^17 minimum window and a 16-bit size prefix per chunk, a WIM chunk is 32 KiB with an external chunk table, and the cabinet chapter is a third candidate. Which one WIM uses, the E8 file size and the window are unknown until a real LZX WIM exists (M5) | MS-PATCH 1.4, 2.1.2, 2.2.1, 2.2.2 (read); cabinet LZX via `cabread` (unread) | `lzx::decodes_a_real_lzx_chunk`; `lzx::e8_translation_is_reversed` (stubs) |
| [open] | `wim.lzms`: LZMS decoder; **blocked indefinitely**: no primary document exists in the corpus or on Learn. Marker only, not pending work, until a document is supplied (owner decision D5) (M5) | not found (`docs/sources.md`) | `lzms::lzms_is_refused_as_unsupported` (stubs) |
| [open] | `wim.solid`: solid resources and `.esd`: version, resource flag `0x10`, 16-byte solid header, in-resource blob addressing; **blocked**: wimlib-only, and the blob addressing was not found in anything read. A solid or LZMS file is refused as unsupported, never misread (M5) | wimlib `resource.h`, `header.h`, `compression.html` (secondary) | `solid::solid_wim_is_refused_as_unsupported` (stubs) |
| [open] | `wim.hostile.alloc`: no header, table or resource field sizes an allocation before it is checked against the source and a cap; a table of crafted images (counts at 0xFFFFFFFF, sizes at 2^56, offsets that wrap, a chunk count for an original size of 2^63) fails with an error, not an abort (M2) | PLAN.md hostile-input stance | `hostile::crafted_counts_never_allocate_unbounded`; `hostile::huge_original_size_does_not_size_the_chunk_table` (stubs) |
| [open] | `wim.hostile.truncate`: truncating a valid image at every structure boundary and flipping each byte of each fixed structure never panics (M2) | paper (all structures) | `hostile::truncation_and_bitflip_sweep_never_panics` (filled in for the header, resource header and lookup entry, shown to fail when a bounds check is removed; **row stays open** until the later structures join the sweep) |
| [ok] | `wim.hostile.noio`: the core has no `std::fs`, `std::net`, clock or randomness and no `unsafe`; enforced by the lint table and a grep test (M2) | PLAN.md; `Cargo.toml` lint table | `lint::core_has_no_io_and_no_unsafe` (filled in, shown to fail with a forbidden token added and with `#![no_std]` removed) |
| [open] | `wim.parity`: on every image the Python `wimwire` reads (uncompressed), `wimkit` lists the same paths and bytes; a disagreement is a finding for both projects (M5) | `D:\code\wimwire\ROADMAP.md` `wim.uncompressed` | `parity::agrees_with_wimwire_on_an_uncompressed_image` (stubs) |
| [open] | `wim.consumer`: a consumer (`authroots`, `winhive` or an installer-media tool) reads one named file from a real `install.wim` through `wimkit`; the file-system walk is the consumer's (M5) | `D:\code\wimwire\PLAN.md` "Where it sits" | `consumer::consumer_reads_a_file_from_a_real_wim` (stubs) |

A section caption appears in an Anchor only after it was read; "unread" or "not found" is said where it applies.

## Owner decisions

- **D1, real images.** Recommendation: **supply, or authorise generating, a small set of WIM files with known contents**:
  one uncompressed, one XPRESS, one LZX, a two-part `.swm` set and one `.esd`, from `wimlib-imagex` or `dism`
  (`wimlib` is GPLv3 or LGPL as a tool; using it to make test data does not make this crate a derivative). Without them
  `wim.spec.realimage` cannot close and the rows blocked on it stay open.
- **D2, whether `wimkit` is built at all while `wimwire` reads uncompressed WIM** (`D:\code\diskkit\PLAN.md` owner
  decision 2). Recommendation in the M0 report: **not now**; see that report. Until the owner decides, only M0 exists.
- **D3, the name.** `diskkit/PLAN.md` records `wimkit` free on crates.io, PyPI, npm and the org on 2026-12-04 (checked
  by that session, not here). `publish = false` stays until the owner decides to publish. Trademarks unchecked.
- **D4, SHA-1.** Recommendation: **implement it in the crate** (about 60 lines, FIPS 180-4 vectors), because the crate is
  dependency-free like `vhdkit`. Alternative: the RustCrypto `sha1` crate (MIT or Apache-2.0, compatible with this
  crate's Apache-2.0) behind a feature. It is used only for integrity checks, never for security decisions. Either way
  the commit message says why.
- **D5, compression scope.** Recommendation: **uncompressed only until D1 is answered**, then XPRESS and LZX decoders
  in this crate (the specs are in the corpus; `cabread`'s Python LZX may inform the LZX one), and **LZMS, solid and
  `.esd` out of scope** until a primary document exists (the row stays as a marker, not pending work).
- **D6, patents.** The paper's disclaimer reserves Microsoft's patent and copyright rights without a promise. Whether
  a Microsoft patent promise covers the paper has not been checked (same open question as `vhdkit` D7 and `rdpkit` D5).
- **D7, `ByteSource`.** Follows `diskkit/PLAN.md` owner decision 1; `wim.src.bytesource` waits for it.
- **D8, split sets.** Recommendation: **the caller supplies each part as its own `ByteSource`**; the crate guesses no
  file names.
