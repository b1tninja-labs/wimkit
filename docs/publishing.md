# Publishing to crates.io

Nothing here has been run. Neither crate is published, `publish = false` is still set in both manifests, and no tag
has been pushed. This page prepares the setup so that a release is a tag push. It follows the page of the same name in
`rdpkit`'s release branch; the Trusted Publishing facts come from <https://crates.io/docs/trusted-publishing> as
recorded there on 2026-12-05 (RFC 3691 is the design). Re-read that page before relying on a detail.

## What would be published, in order

The workspace has two members. Publish order is dependency order:

1. `wimkit`, the library (no dependency of any kind).
2. `wimkit-cli`, the `wimkit-cli` binary. It depends on `wimkit` by path.

Before `wimkit-cli` can be packaged, its dependency line must carry a version as well as the path, which is a change
to make at publish time and **has not been made**:

    wimkit = { path = "..", version = "0.1.0" }

(`cargo publish` strips the path and keeps the version.) Decide at the same time whether `wimkit-cli` is published at
all: the library is the product, and an installable inspector is optional. If it stays unpublished, delete the second
publish step from `.github/workflows/release.yml` and the `wimkit-cli/Cargo.toml` check in the verify job.

## What `cargo package --list` shows for `wimkit` (checked 2026-12-05, nothing uploaded)

`.cargo_vcs_info.json`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `.gitignore`, `AGENTS.md`,
`CHANGELOG.md`, `CONTRIBUTING.md`, `Cargo.lock`, `Cargo.toml`, `Cargo.toml.orig`, `LICENSE`, `PLAN.md`, `README.md`,
`ROADMAP.md`, `clippy.toml`, `docs/*.md`, `rust-toolchain.toml`, `rustfmt.toml`, `src/*.rs`, `tests/*.rs`,
`tests/common/mod.rs`. No WIM, capture or image, nothing from `D:\hyperv` or `D:\data`, no `.claude` folder, and no
`wimkit-cli/` (the manifest's `exclude` list removes it, and it ships as its own package). The tests build every image
in code, so no binary test data exists. `docs/sources.md` records facts read from the paper and the Open
Specifications pages (field names, widths, section numbers) and quotes none of their prose; the paper's licence notice
forbids reproduction, so keep it that way. Re-run the list before every release and read it.

`cargo package --list -p wimkit-cli` (same day): `.cargo_vcs_info.json`, `Cargo.lock`, `Cargo.toml`, `Cargo.toml.orig`,
`README.md`, `src/args.rs`, `src/commands.rs`, `src/common.rs`, `src/inspect.rs`, `src/main.rs`, `tests/commands.rs`,
`tests/inspect.rs`. Its tests build their images in code, so no binary data ships.

`cargo publish --dry-run` refuses a manifest with `publish = false`, so it is not a check here. `cargo package --list`
and a local `cargo package` upload nothing and are.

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
2. Make the manifests publishable. Done already: `description`, `license`, `readme`, `repository`, `keywords` (five),
   `categories`, `rust-version`, `exclude`. Not done on purpose: removing `publish = false`, and the version on the
   path dependency above. Decide `ROADMAP.md` D1 (real images) first if the release should say more than "pre-MVP".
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
