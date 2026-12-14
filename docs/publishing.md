# Publishing to crates.io

Neither crate is published and no tag has been pushed. `publish = false` was removed from both manifests on 2026-12-05
(owner decision), so `cargo publish` would no longer refuse: do not run it, and do not push a `v*` tag, before the setup
below. The comment at the top of `.github/workflows/release.yml` still describes `publish = false` as a safety; it is gone.
This page prepares the setup so that a release is a tag push. It follows the page of the same name in
`rdpkit`'s release branch; the Trusted Publishing facts come from <https://crates.io/docs/trusted-publishing> as
recorded there on 2026-12-05 (RFC 3691 is the design). Re-read that page before relying on a detail.

## What would be published, in order

The workspace has two members. Publish order is dependency order:

1. `wimkit`, the library (no dependency of any kind).
2. `wimkit-cli`, the `wimkit-cli` binary. It depends on `wimkit` by path.

The CLI's dependency line already carries a version beside the path (`wimkit = { path = "..", version = "0.1.0" }`);
`cargo publish` strips the path and keeps the version. Decide whether `wimkit-cli` is published at all: the library is
the product, and an installable inspector is optional. If it stays unpublished, delete the second publish step from
`.github/workflows/release.yml` and the `wimkit-cli/Cargo.toml` check in the verify job.

## What would ship (checked 2026-12-05 with `cargo package`; nothing uploaded)

Both manifests carry an `include` allow-list, so a new file never ships by accident.

Re-checked 2026-12-13 (the date in the heading is the first check): the lists below are current.

**`wimkit`: ready to package.** `cargo package -p wimkit` packaged 55 files (about 353 KiB, about 99 KiB compressed) and the
verification build of the unpacked crate passed. The list: `.cargo_vcs_info.json`, `CHANGELOG.md`, `Cargo.lock`,
`Cargo.toml`, `Cargo.toml.orig`, `LICENSE`, `PLAN.md`, `README.md` (the crate docs include it), `ROADMAP.md`,
`clippy.toml`, `docs/layout.md`, `docs/msrv.md`, `docs/publishing.md`, `docs/sources.md`, `rust-toolchain.toml`,
`rustfmt.toml`, `src/*.rs` and `tests/*.rs` with `tests/common/mod.rs` and `tests/realsample/mod.rs`. Not shipped: `AGENTS.md`, `CONTRIBUTING.md`,
`.github/`, `.gitignore`. A search of the list for WIM, SWM, ESD, VHD, `.claude`, `hyperv`, `.env`, key and token names
finds nothing, and no binary test data exists (the tests build every image in code). `docs/sources.md` records facts
read from the paper and the Open Specifications pages (field names, widths, section numbers) and quotes none of their
prose; the paper's licence notice forbids reproduction, so keep it that way.

Some shipped files name local paths of the development machine (`D:\code`, `D:\data`, `D:\reference`): `ROADMAP.md`,
`docs/sources.md`, `tests/compressed.rs` and `tests/realsample/mod.rs` (and `tests/files.rs` in the CLI). None contains a
user name. The tests use them only as the default location of the real sample, which `WIMKIT_SAMPLE` overrides, and skip
when it is absent.

**`wimkit-cli`: cannot verify yet, by design.** `cargo package -p wimkit-cli` stops with "no matching package named
`wimkit` found" in the crates.io index, because its dependency is not published. It will verify after `wimkit` is
published (the release workflow publishes the library first). Its list was checked instead: `.cargo_vcs_info.json`,
`Cargo.lock`, `Cargo.toml`, `Cargo.toml.orig`, `README.md`, `src/args.rs`, `src/commands.rs`, `src/common.rs`,
`src/data.rs`, `src/files.rs`, `src/inspect.rs`, `src/main.rs`, `tests/commands.rs`, `tests/files.rs`,
`tests/inspect.rs`, `tests/robustness.rs`; no image or capture (its tests build theirs in code). It ships no `LICENSE` file of its own (the manifest names the licence); copy one in before publishing if the
owner wants it.

Re-run both commands before every release and read the lists.

`cargo package --list` and a local `cargo package` upload nothing and are the checks to use here.

## What Trusted Publishing is

A GitHub Actions workflow proves its identity to crates.io with an OpenID Connect token, and crates.io hands back a
publish token that expires after 30 minutes. No long-lived API token is stored in the repository. crates.io checks
the repository owner, the repository name, the workflow file name and, optionally, a GitHub environment.

## Prerequisites (from the crates.io page)

- The crate must **already be published**. The first publish uses an API token made by the owner, used once from a
  terminal with `cargo login`, never stored in a repository or given to an agent. Trusted Publishing is for every
  later release.
- You must be an owner of the crate on crates.io, and the repository must be on GitHub.

## One-time setup, in order (all of it is the owner's)

1. Check the names are still free (`https://crates.io/api/v1/crates/wimkit` answers 404 when free; likewise
   `wimkit-cli`). `diskkit/PLAN.md` recorded `wimkit` free on 2026-12-04; names are first come.
2. Make the manifests publishable. Done: `description`, `license`, `readme`, `repository`, `keywords` (five),
   `categories`, `rust-version`, `include`, the version beside the CLI's path dependency, and (2026-12-05) removing
   `publish = false`. Decide `ROADMAP.md` D1 (real images) first if the release should say more than "pre-MVP".
3. `cargo package --list -p wimkit` and `cargo package -p wimkit` (a local package, nothing uploaded); read the list.
4. The owner publishes `0.1.0` of each crate once with an API token.
5. On crates.io, for each crate: Settings, Trusted Publishing, Add, GitHub: owner `b1tninja-labs`, repository
   `wimkit`, workflow filename `release.yml`, environment `release`.
6. On GitHub: Settings, Environments, New environment `release`, with required reviewers and a tag rule. This is the
   human gate before any release.
7. Revoke the first API token on crates.io once Trusted Publishing works.

## A release

Bump `version` in both manifests (they must equal each other and the tag), commit, tag `v<version>` and push the tag.
`.github/workflows/release.yml` checks that the tag matches both versions, runs the same checks as `ci` over the
workspace, waits for the `release` environment approval, takes a short-lived token from
`rust-lang/crates-io-auth-action` and runs `cargo publish -p wimkit`, then `cargo publish -p wimkit-cli`. A published
version cannot be deleted from crates.io, only yanked, so the package list and the approval are the safety.

## Pinned actions

The workflow pins each action to a commit. Checked against the GitHub API on 2026-12-05: `actions/checkout`
`d23441a48e51` (the v6 line), `rust-lang/crates-io-auth-action` `3268eb413133` (tag v1.0.6 resolves to it) and
`dtolnay/rust-toolchain` `39008827e6b4` (the stable branch). Update a pin deliberately and re-read the action's change
log. `ci.yml` still uses floating tags; pin them the same way when `ci` is next edited.

## Not verified

- That crates.io accepts a workspace's second member from the same workflow entry: the setup is per crate, each with
  this same repository and `release.yml`.
- Whether the first-publish token or the trusted-publisher entry works as described: only the owner can try it.
- The workflow itself has never run (no tag has been pushed, by design).
