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
  - 4 assets are attached (Linux tar.gz, AppImage, Windows zip, macOS dmg);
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
in 0.3.5). The rest are listed here so the list survives. Line numbers were
right on Dec 16; check them again before fixing.

### Can lose or damage files (do these first, each with a test that reproduces it)

- 9. Merging on a name clash can trash a different, valid game
  (`rename.rs`).
- 10. Card sync deletes paths from the manifest even when they're outside
  the card (`collection.rs`).
- 11. Changing only the capitals of an SD card setup's name deletes it on
  Windows and Mac (`pages/collections.rs`).
- 12. Changing only the capitals of a game's name can overwrite a file on
  Linux (`library.rs`).
- 13. A failed move leaves a stray copy, and multi-file games aren't undone
  (`library.rs`).
- 14. BIOS import overwrites BIOS files that are known only by name, such as
  `neogeo.zip`, and skips failures silently (`bios.rs`).
- 15. Restoring a game while Empty Trash runs loses its record
  (`pages/library.rs`, `library.rs`).

### Wrong results, freezes, hidden errors

- 16. The BIOS SD-card check freezes the window.
- 17. MSX lists "msx2" (`systems.rs`).
- 18. PS1 RA hashing compares `&head[..7] == b"PS-X EXE"` (8 bytes), which is
  never true. rcheevos compares 7 bytes with `b"PS-X EX"`.
- 19. Stop doesn't stop Fix names.
- 20. The re-sync space check counts files already on the card.
- 21. Per-file errors are never shown.
- 22. A job that panics loses its message.
- 23. Bare begin/commit helpers can leave transactions half done.
- 24. No WAL mode, so "database is locked".
- 25. One bad setting resets all settings.
- 26. Artwork/import/export/Tidy options aren't saved.
- 27. ScreenScraper failures aren't remembered (about 18 requests each).
- 28. ScreenScraper's non-image replies are saved as art.
- 29. A `.m3u`/`.cue` that refers to itself recurses forever.
- 30. A `.gdi` with extra spaces is misread (`detect.rs`); the three cue/gdi
  readers disagree.
- 31. Zips are loaded whole into memory, in parallel, for RA.
- 32. Empty downloaded lists are cached for 30–60 days.
- 33. The GameCube JP IPL has the USA MD5 (`bios.rs`).

### Build, release, security

- 34. The workflow has `permissions: contents: write` everywhere; give it
  only to the release job.
- 35. Tools aren't pinned to versions, and the AppImage tool comes from its
  "latest" channel with no checksum.
- 36. Nothing checks that the tag matches the version, the release doesn't
  wait for deny, and there are no checksums.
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
- The owner chooses which audit items come next. The suggested order is
  9–15 together with 34–36, then the quick wins from 16–33.
