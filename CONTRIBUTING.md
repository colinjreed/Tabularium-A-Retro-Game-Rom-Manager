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

### Build notes

* On Linux the app needs the usual desktop libraries (X11 or Wayland,
  `libxkbcommon-x11`, OpenGL), and file dialogs use the XDG desktop portal.
  Without a portal, type or paste paths into the folder boxes instead.
* A library can be opened from the command line: `tabularium /path/to/LIBRARY`.
* ScreenScraper needs developer credentials. Release downloads have them
  built in from the `SCREENSCRAPER_DEVID` and `SCREENSCRAPER_DEVPASSWORD`
  repository secrets. For your own builds, request credentials on the
  ScreenScraper forum and enter them in Settings, or set those variables
  while building or running. `SCREENSCRAPER_USER` and
  `SCREENSCRAPER_PASSWORD` fill in the account. Requests stay at least 1.1
  seconds apart and stop on quota errors; please keep it that way.
* Each download includes the licenses of the libraries and fonts it's
  built with (`packaging/licenses.sh`, using cargo-about).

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

The README pictures in `docs/screenshots` are made the same way, from a
library of your own (it's copied first, so it isn't changed):

```sh
TABULARIUM_DEMO_LIBRARY="/path/to/ROM Library" \
    cargo test -p tabularium --features snapshots -- --ignored readme_screenshots
```

### Changelog and releases

Each pull request adds what it changes to `CHANGELOG.md` under the version
in `Cargo.toml` (the build checks that the section exists). Publishing a
release on GitHub with the tag `vX.Y.Z` builds the downloads and fills in
the release notes from the changelog. The release step stops if the tag
doesn't match the version in `Cargo.toml`, if the changelog has no notes for
it, or if any build or the dependency check failed. It adds
`SHA256SUMS.txt`, the checksums of the downloads.

The workflow is read-only except for that release step. Outside actions are
pinned to a commit (with the version in a comment, which Dependabot keeps
up to date), and the AppImage tool and runtime are fixed releases checked
against their SHA-256 before use. To update those two, download the new
files, run `sha256sum` on them, and change the URLs and sums together.

Keep `README.md` in step: when a pull request adds or changes something a
user would notice, update the README section it belongs to (and its
screenshots if they no longer match) in the same pull request.

### Dependencies

`cargo deny check` (run on every build) checks dependencies for security
advisories, licenses and sources; see `deny.toml`.

Dependabot opens weekly pull requests for library updates, and a weekly
scheduled check merges the ones whose build passes. Those updates also ride
along with other work: when opening a pull request, merge any open
Dependabot pull requests first (each one green and mergeable, one at a time),
then bring `main` into your branch so it's built and tested with them, and
mention them in the changelog under *Behind the scenes* (or *Security* for an
advisory fix). Leave one open if it needs a large or risky code change, and
say why in your pull request.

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
