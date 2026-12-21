# Notes for Claude sessions

Working notes for AI coding sessions on Tabularium, so a new session can
carry on without the history of earlier ones. People are welcome to read
them too. `CONTRIBUTING.md` is the main guide (building, tests, screenshot
tests, changelog, Dependabot, where things live). This file adds the habits
and decisions that aren't written down there.

Never put secrets, keys, passwords, email addresses or other personal details
in this file or anywhere else in the repo. The repo is public.

## The project

- A desktop ROM manager in Rust. `crates/core` (`tabularium-core`) holds all
  the logic, with integration tests in `crates/core/tests`. `crates/app`
  (`tabularium`) is the eframe/egui 0.37 app, with UI tests in
  `crates/app/src/tests.rs` (egui_kittest).
- The owner is a single user who manages a real library of about 45,000 ROMs
  and copies them to SD cards for handhelds. Batocera runs on a mini PC.
  Design for that scale: anything that touches every game must be fast, show
  progress, and be stoppable.
- Text in the app is plain and friendly. Say "game", not "ROM", where a user
  would. Don't write "(s)" plurals: use `widgets::count` / `widgets::agree`
  in the app and `tabularium_core::count` in core.

## Checks to run before pushing

```sh
cargo fmt --all
cargo clippy --all-targets --features tabularium/snapshots --locked
cargo test --all --locked
cargo test -p tabularium --features snapshots --locked   # needs mesa-vulkan-drivers
```

- If a change to the look is deliberate, accept the new pictures with
  `UPDATE_SNAPSHOTS=1` and commit them.
- The CHD tests compare our output with `chdman` (`apt install mame-tools`).
  A test skips itself if `chdman` is missing or too old to have that command.
- Big CHD/compression crates have `opt-level = 3` in the dev profile;
  otherwise tests that make CHDs time out on Windows.

## CI (`.github/workflows/build.yml`)

- **Jobs:**
  - **linux:** fmt, the changelog-has-this-version check, clippy, tests,
    build and packaging.
  - **deny:** cargo-deny run in Docker.
  - **snapshots:** lavapipe.
  - **windows**
  - **macos:** runs on `macos-15-intel`, because the Apple Silicon runners
    were often cancelled for lack of capacity. It builds both arches and
    joins them with `lipo` into a universal dmg.
  - **release:** runs only on a published release. It writes the notes with
    `packaging/release-notes.sh`.
- **Each push to a PR branch is built twice** (push and pull_request).
- **Known outside failures (re-run the job once):**
  - Docker Hub 401 in deny.
  - macOS runner capacity.
  - Microsoft's apt repo returning 403. The apt steps use
    `(sudo apt-get update -q || true)` because of this.

## Workflow the owner has agreed to

- **Branches:** work on a `claude/...` branch and open a PR to `main`.
  - Squash-merge it yourself when linux, windows, macos, deny and snapshots
    are all green. The owner said "merge whenever it's ready".
  - Exceptions: PRs the owner asks to review first, and PRs from other
    sessions or people, unless the owner asks you to merge them.
  - Never force-push.
- **Screenshots:** for visual changes, show the owner screenshots before
  pushing.
- **Changelog and README:**
  - Each PR adds its user-visible changes to `CHANGELOG.md` under the version
    in `Cargo.toml`.
  - The release notes are built from the `## X.Y.Z` section. Anything under
    any other heading, such as "Unreleased", is left out of the notes.
  - Keep `README.md`, including its screenshots, in step in the same PR.
- **After a release:** the next PR bumps the version:
  1. `version` in the root `Cargo.toml`;
  2. the `tabularium-core = { version = ... }` line in
     `crates/app/Cargo.toml`;
  3. run `cargo update -w`;
  4. add a new `## X.Y.Z` section to `CHANGELOG.md`.
- **Checking a release:** when the owner publishes one, check it about 10
  minutes later:
  - the tag points at main's latest merge;
  - `Cargo.toml` has that version;
  - every job, including release, passed;
  - 5 assets are attached (Linux tar.gz, AppImage, Windows zip, macOS dmg,
    and `SHA256SUMS.txt`);
  - the body is the changelog section plus a compare link.
- **Dependabot:** follow CONTRIBUTING.
  - Before opening a PR, merge the green Dependabot PRs one at a time, then
    bring `main` in.
  - Note them in the changelog under *Behind the scenes*, or under
    *Security* for an advisory fix.
  - A weekly scheduled session (Mondays) does the same.
- **Commits and PR text:**
  - No AI model names in commits, PRs or code comments.
  - Write for the owner, who isn't a programmer: say what changed for them
    first, then the technical detail.

## Decisions and why

- **CHD conversion is built in**, using the `chd` crate (pure Rust, with its
  encode feature), not by shelling out to chdman.
  - The track layout is ported from MAME's `cdrom.cpp`/`chdman.cpp`
    (BSD-3; the notice is in `crates/core/src/chd/LICENSE-mame.txt`).
  - The output is checked to be byte-identical to chdman's (data and
    metadata SHA1s).
  - Conversion writes `X.partial.chd`, verifies it, renames it, then
    switches the game to the new file. The old files go to the library's
    Trash.
- **RetroAchievements hashing** is a port of rcheevos (MIT; the licence is
  next to `retroachievements/hash.rs`).
  - It reads `.chd` files through `chd::read::first_track`.
  - retroachievements.org can't be reached from the cloud sandbox, so test
    against the fixtures' known hashes.
- **Artwork:** ScreenScraper, with libretro thumbnails and stand-in images as
  fallbacks. Keep ScreenScraper requests at least 1.1 s apart and stop on
  quota errors.
- **Save backups:** muOS and NextUI save locations are the least certain;
  the owner still needs to test them on real cards.

## Open work

The code audit of Dec 16, 2026 found 42 problems. Items 1–8 are fixed (PR #59,
in 0.3.5), items 9–15, 19 and 34–36 in 0.3.7, and items 16–18 and 20–33 in
0.3.8. The rest are listed here so the list survives. Line numbers were right
on Dec 16; check them again before fixing.

### Build, release, security

- 37. Signing and notarisation; the README's Mac instructions are out of date
  for macOS 15; the bundle ID is `io.github.tabularium`. This one needs the
  owner (accounts and money).
- 38. Clippy runs without `-D warnings` and `--all-features`.
- 39. The chdman test skips itself on Windows and Mac, and skips the DVD
  comparison where chdman is old.
- 40. `.claude/settings.json` pre-approves Notion edits.
- 41. Keys are stored as plain text when "Remember passwords" is on; branch
  builds have the dev password built in; HTTPS isn't enforced
  (`http.rs`). Ask the owner before changing this.
- 42. `install.sh` breaks on paths with spaces; MSRV isn't declared;
  CONTRIBUTING mentions an auto-merge check that doesn't exist; PRs are
  built twice.

### Other

- The README screenshots in `docs/screenshots` still show the look from
  before the Dec 2026 design changes (PRs #62 and #63). Remake them with the
  `readme_screenshots` test and a demo library (see CONTRIBUTING).
- The owner chooses which audit items come next. Left: 37–42 (37 and 41
  need the owner first) and the tidiness items in the audit's Part 4.
- Item 30 was fixed by sharing one line reader (`chd::toc::tokens` and
  `cue_file_name`); the three cue/gdi parsers are still separate.
