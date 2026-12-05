# Contributing to Tabularium

Thanks for helping. Bug reports, system or firmware requests, and pull
requests are all welcome.

## Reporting a problem

Open an issue with:

* what you did and what happened instead,
* your operating system and Tabularium version (Settings → About),
* for import or detection problems, the file names involved and the folder
  they were in. Please don't attach ROM or BIOS files.

## Building

You need Rust 1.95 or newer (`rustup update`).

```sh
cargo run --release          # run the app
cargo test --all             # run the tests (no network needed)
```

Before sending a pull request, please run:

```sh
cargo fmt --all
cargo clippy --all-targets
cargo test --all
```

The build on GitHub runs the same checks on Windows, macOS and Linux.

### Screenshot tests

`crates/app/src/tests.rs` also has screenshot tests of the library page in
every theme. They need a Vulkan driver; on Linux, Mesa's software one works
(`sudo apt install mesa-vulkan-drivers`):

```sh
cargo test -p tabularium --features snapshots
```

If a change to the look is on purpose, accept the new pictures with
`UPDATE_SNAPSHOTS=1` in front of that command and commit the updated files
in `crates/app/tests/snapshots`. When the check fails on GitHub, the
differences are attached to the build as `snapshot-differences`.

### Changelog and releases

Each pull request adds what it changes to `CHANGELOG.md` under the version
in `Cargo.toml` (the build checks that the section exists). Publishing a
release on GitHub with the tag `vX.Y.Z` builds the downloads and fills in
the release notes from the changelog.

### Dependencies

`cargo deny check` (run on every build) checks dependencies for security
advisories, licenses and sources; see `deny.toml`.

## Where things live

* `crates/core`: everything that isn't UI (system detection, the library
  database, cleaning, renaming, artwork, BIOS checks, SD card export), with
  tests in `crates/core/tests`.
* `crates/app`: the egui desktop app; each page is in `crates/app/src/pages`,
  and the themes are in `crates/app/src/themes`.
* `crates/core/src/systems.rs`: the list of supported systems, their folder
  names for each firmware, and their extensions. Most "please support system
  X" changes start here.

## Dependencies and licensing

Tabularium is licensed under the GPL-3.0 or later, and contributions are
accepted under the same license. New dependencies must use a license listed
in `about.toml` (MIT, Apache-2.0, BSD and similar); release packaging fails
otherwise.

Never commit ROMs, BIOS files, ScreenScraper credentials or any other
secrets.
