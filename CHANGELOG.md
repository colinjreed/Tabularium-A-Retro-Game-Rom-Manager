# Changelog

## 0.3.9

### Security
- **Updated the library that talks to screen readers on Linux** (zbus),
  after a security notice. Another program on the same computer could send
  it a message that cut Tabularium off from the screen reader. Windows and
  Mac versions don't use it.

### Behind the scenes
- Updated two libraries (zip files and error messages) to their latest
  versions.

## 0.3.8

### Fixed
More fixes from the December code audit: things that gave wrong results,
froze the window or kept problems out of sight.
- **Checking BIOS files on an SD card no longer freezes the window.** It
  runs in the background with a Stop button, and only reads files the size
  of a known BIOS, so a card full of games is checked in moments.
- **Games in a folder called "msx2" are filed as MSX2**, not MSX.
- **Some PlayStation games got the wrong RetroAchievements fingerprint**
  and showed "No achievements" when they have some. The check now reads
  the game's start-up file the way RetroArch does.
- **Copying to a nearly full card again works.** The free-space check used
  to count games already on the card from the last copy, so a 64 GB card
  holding 50 GB of the collection was refused for lack of room.
- **Problems with single games are no longer hidden.** After a task, a
  *Details* button beside its result lists every game that couldn't be
  handled and why. Moving games to the Trash from Tidy up says how many
  couldn't be moved, and saving a genre, bringing back list ratings and
  deleting an SD card setup now say when they fail.
- **If a task crashes, the message says why**, so it can be reported.
- **Changes to the library can't be left half done.** If something goes
  wrong part way through saving a batch of changes (play history, genres,
  ratings, achievements, an import), the whole batch is undone cleanly
  instead of blocking later changes.
- **Fewer "database is locked" errors.** The library's database now lets
  the window read while a background task writes.
- **One unreadable setting no longer resets all your settings.** A theme
  from a newer version falls back to Standard, and if something else can't
  be read your library, recent libraries and devices are still kept.
- **Your choices on the Artwork, Import, Copy and Tidy up pages are
  remembered** when you quit (turning on ScreenScraper, for example).
  *Try it first* and *ignore free space* still reset each time.
- **ScreenScraper uses less of your daily allowance.** A game whose lookup
  fails is asked about once per run, not again for every kind of image.
- **An error page from ScreenScraper is no longer saved as artwork**: only
  real pictures are kept, and the game is tried again next time.
- **A playlist (.m3u) or cue sheet that points to itself** no longer hangs
  the import or the achievements check; it's reported as a problem.
- **Dreamcast .gdi files with extra spaces between columns** are read
  correctly, instead of each track becoming its own "game". The import,
  CHD and achievements code now read sheet lines the same way.
- **Checking achievements for zipped games uses far less memory.** Most
  are fingerprinted as they're unzipped, and only two big ones (such as DS
  games) are held in memory at a time.
- **A cut-short download of a name or genre list** is no longer kept as an
  empty list for one to two months; it's tried again next time.
- **More GameCube boot ROM (IPL) dumps are recognised**: all three
  revisions for each region. US and Japanese consoles share the same ones.

## 0.3.7

### Fixed
These come from the December code audit: each one could lose or damage
files in an unusual situation.
- **Fix names no longer trashes a good game on a name clash.** *Merge* now
  only keeps one copy when the two files are the same, or when exactly one
  of them matches the official list. Two different files that could both be
  real games (a USA and a Japan release, say) are left alone; *Trash* is
  still there if you know one is a spare.
- **Swapped names are sorted out.** When a USA dump carries the Japan name
  and the Japan dump the USA one, Fix names now swaps them round instead of
  reporting both as "name already taken". Likewise a name freed by another
  rename in the same run is taken, not reported.
- **Stop now stops Fix names**, including the renaming itself. A game that
  was part-way through a swap gets its own name back.
- **Copying to a card with Sync only ever deletes files on the card.** If the
  card's list of copied files was damaged or edited by hand, a path pointing
  elsewhere (such as `../` or a full path) is now skipped with a warning.
- **Renaming an SD card setup by capitals only** (from "Miyoo" to "miyoo")
  no longer deletes it on Windows and Mac. Names that differ only in
  capitals now count as taken, and an error deleting the old name is shown.
- **Renaming a game by capitals only** no longer overwrites a different file
  with that name on Linux, where "Zelda.nes" and "zelda.nes" are two files.
- **A move that fails leaves no stray copy.** Copying and then deleting is
  now only used when moving to another drive; a file held open by an
  emulator now gives an error instead of a second copy in the library. A
  disc game (sheet plus tracks) that fails part way through an import is
  put back as it was.
- **BIOS import keeps BIOS files known only by name**, such as `neogeo.zip`:
  a different one already in the library (which may be the one that matches
  your games) is no longer replaced. Files that couldn't be copied are now
  listed, and a BIOS is copied through a temporary file so a failed copy
  never leaves half a file.
- **Restoring a game while the Trash is being emptied keeps it.** Restore,
  Move to trash and Empty trash are now off while another task runs, and
  emptying the Trash skips any game that is no longer in it. Moving several
  games to the Trash now says if some couldn't be moved.

### Behind the scenes
- The build on GitHub is read-only except for the step that publishes a
  release, and doesn't leave its access token on disk for later steps.
- Every outside build action is pinned to an exact version, and the AppImage
  tool and its runtime are fixed releases checked against their checksums
  before use, instead of the "latest" download.
- A release now stops if its tag doesn't match the app's version, if the
  changelog has no notes for it, or if the dependency check failed. Each
  release also gets `SHA256SUMS.txt`, the checksums of the downloads.

## 0.3.6

### Added
- **Collapsible sidebar.** The button beside the app's name narrows the
  sidebar to a strip of icons, and the same button widens it again. Each
  icon shows its page's name on hover, and the choice is remembered.

### Changed
- Each screen's main action (*Create*, *Open*, *Choose folders…*, *Check
  library*, *Copy to card*) is now a filled button in the theme's
  highlight colour, so it stands out from the others.
- Hints, subtitles and status lines in the Standard theme are brighter
  and easier to read (about 6:1 contrast instead of 2.7:1).
- The sidebar now shows an outline around the item that has keyboard
  focus.
- Switched-off buttons are fainter, and resting the pointer on one says
  what's needed first (for example, choosing the card's folder).
- A search or filter that matches nothing now says so, with a button to
  clear them, instead of showing an empty table. The SD cards page offers
  to set up *another* card when you already have one.
- The Library's filters wrap onto another line when space is short, the
  device filter is the same size as the others, and the Genre column is
  wider.
- Small print (notes, the library's path) is larger and easier to read.
- Every page's heading sits in the same place, and the Import and BIOS
  pages are named as in the sidebar.
- Counts read naturally ("1 game", "3 games") instead of "game(s)". The SD
  card's third tab is now *Copy*, and "Mark as, on" is now "Rate how it
  runs on".

### Fixed
- A game with a long file name, or a small window, no longer pushes the
  game's details under the game list. Long values in *Details* are cut
  short with "…" (the whole name shows on hover), rows wrap to fit, and
  the game list scrolls sideways instead of drawing over the panel.

### Behind the scenes
- `CLAUDE.md` holds working notes for AI coding sessions: how the project
  is built, tested and released, and the open items from the code audit.

## 0.3.5

### Fixed
- Putting back the oldest save backup no longer deletes that backup.
- A `.gdi` disc with a missing track file is refused instead of being
  turned into a CHD that's missing its data.
- Opening, creating or closing a library clears the lists, results and
  covers from the one before, so nothing from it can be acted on in the
  new one. Switching libraries waits until the current task is done.
- A moving import that's stopped partway now remembers every game it
  already moved, instead of leaving them in the library folder unlisted.
- An ES-DE `gamelist.xml` that can't be read is left as it is (with a
  warning) instead of being replaced by a fresh, nearly empty one. The
  file is also written in one step so an interruption can't cut it short.
- Importing BIOS files while another task runs now waits instead of
  taking that task's place.
- Tidy up's *Move to Trash* re-checks each game first and leaves alone
  any that changed since the list was made (renamed, compressed or
  removed).
- One game per title (1G1R) no longer treats every game with a
  Japanese-only (or other non-Latin) title in a system as the same game
  and keeps just one of them. Compatibility lists no longer match those
  games to each other either.

### Behind the scenes
- The Mac version is now built on one of GitHub's Intel Macs, which are
  easier to get than its Apple Silicon ones. It's still a universal app
  for both kinds of Mac.
- Updated walkdir (3.1.1) and rusqlite (0.44), the libraries for reading
  folders and the library database.

## 0.3.4

### Added
- **Save backups.** Copying to a card now first copies its game saves and
  save states into the library (`saves/<card name>/`). A new backup is
  only made when a save has changed, and the last 10 are kept. The new
  *Saves* panel on a card's *Copy to card* tab can back up any time, list
  the backups, and put one back on the card. Anything on the card is
  backed up again before it's replaced, so a restore can be undone. Works
  with Onion OS, muOS, Knulli/Batocera (including a Batocera PC's
  network share), NextUI/MinUI, ArkOS/ROCKNIX/AmberELEC, and RetroArch on
  ES-DE cards.
- **RetroAchievements check.** With your RetroAchievements web API key
  in *Settings > Library*, Tidy up checks which games earn achievements.
  Each game is fingerprinted the same way RetroArch does it (cartridges,
  arcade sets, PlayStation 1 and 2, PSP, Sega CD and Saturn), then
  looked up in the site's list for that system, which is downloaded
  once a week. Games that only have achievements in another version
  (another region or revision) are listed with a link to the game's
  page. The Library shows a 🏆 and can filter by it, and a card can take
  only games with achievements. *Fix all* runs the check too.

- **Compress disc games to CHD.** The new *Disc images* line in Tidy
  up converts `.cue`/`.bin`, `.gdi` and PlayStation 2 `.iso` discs to
  single, smaller `.chd` files, system by system. Each CHD is read back
  and checked before the game switches over, and the original files go
  to the Trash. No extra tools needed: the CHDs are made in Tabularium
  and match what MAME's `chdman` makes.
- RetroAchievements now checks `.chd` discs too (PlayStation 1 and 2,
  PSP, Sega CD and Saturn).

### Behind the scenes
- Updated the web-request and folder-scanning libraries to their latest
  versions.

## 0.3.3

### Added
- **Time remaining.** Copying to a card now shows how much has been copied
  (e.g. "9.1 GB of 29.2 GB") and about how long is left, worked out from
  the recent copy speed, so it keeps up as big disc images and
  already-copied games go by. Other long jobs, like artwork downloads and
  imports, show time remaining too.

### Changed
- Large files (64 MB and up) are flushed to the card before the copy moves
  on, so progress matches what's really been written.

## 0.3.2

### Added
- **Stand-in art.** When no box art exists anywhere, Tabularium uses an
  arcade flyer, title screen or screenshot instead (ScreenScraper first,
  then libretro). It comes with the same ScreenScraper lookup, so it costs
  no extra quota. Turn it off in Settings > Artwork.
- **Look again for real box art.** A tick box in Settings > Artwork makes
  the next download check games using a stand-in for a real cover. One
  found replaces the stand-in; otherwise the stand-in stays.
- **Box art by system** in Tidy up: how many games each system has with
  box art, most missing first, with the games still without listed under
  each system. BIOS files are left out of the count.

### Behind the scenes
- Claude Code sessions on this repository can read and update the
  project's Notion page without asking each time.
- CONTRIBUTING.md asks for the README to be updated alongside each change.

## 0.3.1

### Security
- Updated the JSON library past three newly published security advisories
  (Tabularium only reads JSON it wrote itself or got from artwork sites,
  but the fixed version is safer).

### Added
- **RomM as a destination.** Pick "RomM (server library)" as the firmware
  for a card, choose your RomM library folder (the one holding `roms/` and
  `bios/`), and Copy builds it the way RomM expects:
  - each system in RomM's own folder name (`psx`, `genesis`, `sms`,
    `ngc`…), so RomM recognises it on the first scan;
  - multi-disc games in one folder per game with an `.m3u` playlist, and
    `.cue`/`.bin` games in a folder of their own, so RomM sees one game,
    not one per file;
  - BIOS files in `bios/<system>/`;
  - no artwork or game lists, since RomM fetches its own.

### Behind the scenes
- Updated the checksum, file-locking and CRC libraries and the GitHub
  build actions (via Dependabot).

## 0.3.0

### Changed
- **A friendlier README** with new screenshots of the library, Tidy up,
  SD cards and the themes, and a section on how BIOS files are handled.
- The SD card name box can be read out by screen readers.

### Behind the scenes
- The README screenshots can be remade from any library with one command
  (see CONTRIBUTING.md).

## 0.2.20

### Security
- Updated the zip and SQLite libraries past several published security
  advisories (none affected how Tabularium reads zips, but the fixed
  versions are safer).

### Changed
- **Screen readers** can now name every sidebar page, drop-down and text
  box (they were painted without names before).
- Release notes on GitHub now come from this changelog.

### Behind the scenes
- UI tests click through every page, and screenshot tests compare every
  theme against saved pictures, so layout and theme glitches are caught
  before a release.
- Dependencies are checked for security advisories and licenses on every
  build, and Dependabot keeps them up to date.

## 0.2.19

### Fixed
- **Arcade games filed under consoles.** An arcade set can hold a chip dump
  whose file ending matches a console (.ngp, .int, .col, .a52), so sets
  like "esprade" or "blaster" went to Intellivision, ColecoVision, Neo Geo
  Pocket or Atari 5200. A zip that's mostly chip files is now treated as
  arcade, and a zip in an arcade folder stays arcade. Tidy up → Names &
  IDs moves sets that were filed wrongly before back to arcade.
- **"001 Contra" kept its list number** unless most of its folder was
  numbered. Numbers starting with zero ("01 ", "003 - ", "0042_") are now
  always removed by the name fix; "007" games are left alone.

### Added
- **Genres from ScreenScraper:** when ScreenScraper looks up a game for
  artwork and the game has no genre yet, its genre is saved too.

## 0.2.18

### Fixed
- **Genre lookup matched almost nothing** when file names weren't exactly
  the official ones. It now also matches by title alone, ignoring region
  and other tags and capitals, and with "001 " style list numbering
  removed: "001 Contra" and "0003 Mortal Kombat 3" now find their genres.

## 0.2.17

### Changed
- **Genre lookup shows what it did for each system:** how many games it
  matched, how big that system's list is, which systems have no list, and
  an example of a game it couldn't match. There's a button to copy it.

## 0.2.16

### Fixed
- **Genre lookup said there was no internet connection:** systems that
  have no genre list at all were counted as failed downloads. They're now
  skipped, and a real download problem shows what went wrong.
- **Artwork downloads tried BIOS files.** They're skipped now.

### Changed
- The artwork results list the games not found by system, so it's clear
  where the gaps are.

## 0.2.15

### Fixed
- **Reaching the ScreenScraper quota stopped all artwork downloads,**
  including the free libretro images. Now ScreenScraper is set aside for
  the rest of the run and the other sources carry on.
- **Genre lookup found nothing after a long artwork run:** a site that
  failed twice was skipped until the app was restarted, so the genre lists
  couldn't be downloaded. Now it's tried again after a minute, and a list
  that can't be downloaded is reported instead of finding no genres.

## 0.2.14

### Fixed
- **Downloading artwork again did almost nothing:** a game that wasn't
  found once was never tried again, so running it again finished at once.
  Now every game without art is tried each time, and matching against the
  image lists is much faster, so the retries don't take long.
- **Few games had genres:** genres were only looked up by checksum, and
  never for arcade games. Games are now also matched by name, and arcade
  games get their category from MAME's list (catver.ini). Disc-based
  systems still have no free genre list to use.

## 0.2.13

### Changed
- **NES and Famicom themes:** the main window is now an old CRT TV
  screen, with rounded, curved glass set in the console's plastic. The
  sidebar is unchanged.

### Fixed
- **Artwork didn't show on Windows**, only a red warning triangle: the
  picture's location was passed in a form the image loader read as a
  network server named "C:". Box art shows again; nothing needs
  downloading.
- **Arcade games named like "1943kai (2)"** (a copy number Windows adds
  when copying a file next to one of the same name) couldn't be found by
  emulators, which need the bare set name, and didn't get their full title.
  Fix names (and Fix all) now takes the copy number off; if the bare name
  is already taken, the game is listed with the other taken names to merge
  or trash. New imports come in without it.
- **Arcade full titles** ("1943 Kai: Midway Kaisen (Japan)") are now filled
  in by Fix all and Fix names too, not only when importing.

## 0.2.12

### New
- **SD cards → What goes on the card:** click a system to see the games
  going on the card, A to Z with their sizes. Long names are shortened;
  hover for the full name.

### Fixed
- **Thousands of games could show up with missing files after fixing
  names or merging.** Those jobs recorded their changes only at the very
  end, while the files were renamed as they went, so an error or closing
  the app part way through left the files with their new names and the
  library still expecting the old ones. Each rename and merge is now
  recorded as it happens.
- **Repair finds those files.** Besides looking in the Trash, it now finds
  a game's file under a new name in the library (same size, and the same
  checksum where the game has one) and points the game at it.
- **Games Repair can't find are listed**, with **Remove them from the
  library** to clear them out (no files are touched); import copies you
  have elsewhere to bring them back.
- Renaming a game that has several files (a sheet and its tracks) kept
  only the main file in the library's list; it now keeps them all.
- **Emptying a big Trash froze the window** until it was done, which could
  take minutes: each game was forgotten in its own database write. It now
  runs in the background with a progress bar and can be stopped (what's
  left stays in the Trash). It's much faster, only ever deletes files inside
  the library's trash folder, and tidies away the empty folders. Games
  whose files can't be deleted (open in another program) stay in the Trash,
  and you're told which.
- **Tidy up's results panel could cover the whole window** after finding
  duplicates, and snapped back when dragged smaller. Long names pushed it
  wider than the window. Long names and reasons are now shortened (hover
  for the full text), and side panels (Tidy up, SD cards, Library details)
  can be resized freely but always leave room for the page.

## 0.2.11

### Fixed
- **SD cards → device list:** Anbernic handhelds were split across three
  headings (by chip). Each brand now has one heading with all its models,
  and unbranded devices are listed last under "Other".

### Changed
- **System lists are grouped** (SD cards → Games, and Tidy up): systems
  are listed under Nintendo, Sega, Sony, Microsoft, NEC, Atari, SNK,
  Arcade, Other consoles & handhelds, Home computers, and Game engines &
  PC, A to Z within each, with a count and All / None buttons per group.

## 0.2.10

### Fixed
- **Merging taken names could fail and misplace files.** Moving a game to
  the Trash when the Trash already held a file with the same name failed
  with "UNIQUE constraint failed: roms.path", after moving the file, so
  the game stayed in the Library with its file in the Trash (and the
  earlier file there was replaced). Now nothing is ever overwritten: a
  name that's already in the Trash goes in a numbered folder inside it,
  and if anything goes wrong the files are moved back. A merge that can't
  finish is undone.
- **Clean up's results list** no longer crams every reason into one line:
  they're counted by kind (exact duplicate, 1G1R, …), largest first.

### New
- **Clean up → Missing files:** checks every game's files are where the
  library expects them, and puts back games whose files ended up in the
  Trash because of the problem above. **If a merge reported "couldn't be
  done" errors, run this first**, then merge again.
- **Clean up → Trash:** shows how much is in the Trash, with an **Empty
  trash** button.

### Improved
- **A simpler SD card page.** The card editor is split into three tabs:
  **Device** (handheld, firmware, card size), **Games** (hand-picked games
  and rules) and **Copy to card** (where to copy, options, artwork). The
  summary of what goes on the card stays on the right.
- **Simpler rules** (on SD cards and in Clean up):
  - unwanted releases are a choice of **Keep everything**, **Leave out
    junk** or **Custom**; the individual checkboxes only show under
    Custom;
  - one version of each game is one switch, with the region order on a
    single line and an **Edit** button;
  - genres, tags, played, regions, languages and titles are under **More
    filters**, closed until needed, with a count of the ones in use.
- **Clean up is now Tidy up: one checklist.** Each line says how something
  stands, with one button: names & ScummVM IDs, artwork, genres, BIOS,
  device compatibility, duplicates & unwanted versions, and the trash
  (plus missing files or disc rechecks, only when needed).
  - **Check library** looks for names to fix and missing files without
    changing anything.
  - **Fix all** does the safe things (official names, ScummVM IDs, genres,
    missing artwork, compatibility ratings), then lists what it did and
    anything that needs your OK. Nothing goes to the trash without it.
  - Review lists appear on the right only when there's something to review.
- **A shorter menu:** Library, Import, Tidy up, SD cards, BIOS, Settings.
  Themes and the artwork sources moved into **Settings**, which has tabs:
  Appearance, Handhelds, Artwork (with the ScreenScraper account), Library
  and About. Artwork downloads and genre lookups are in Tidy up.
- **Import:** a large drop area for folders and files, with the copy/move
  choice and the options below once something's added.
- **One folder control everywhere:** type or paste a path, or Browse,
  instead of separate buttons and path boxes.
- Shorter descriptions, with the detail in tooltips.

## 0.2.9

### New
- **Build SD cards for a specific device.** Choose the handheld a card is
  for by name (searchable, with your own handhelds first) and games it
  can't run are left out. Tabularium knows each device's chip, so ratings
  for one device cover every device with the same chip. Switching a card
  to another device keeps the games and changes the folder layout to suit.
  - Systems a device can't run at all (N64 on a Miyoo Mini, say) are left
    out; for systems it runs only in part, each game is rated **Playable**,
    **Some slowdown** or **Not compatible**.
  - Choose what goes on the card: leave out games that won't run (the
    default), only games known to run, only games that run well, or ignore
    compatibility. Hand-picked games always go on, with a warning if they
    won't run.
  - The card's preview says what was left out, what runs with slowdown,
    and which games aren't rated for the device yet, with a button to leave
    those out too.
- **Compatibility ratings.**
  - **Community lists:** add a spreadsheet of games and how they run, from
    a CSV file or a link (Google Sheets links work if shared with anyone),
    in **Clean up → Device compatibility**. Lists can name the device or
    chip on each row, or be for one device. **Find compatibility ratings**
    downloads linked lists again and rates your games.
  - **On import:** new games are rated from your lists straight away.
  - **By hand:** select games in the Library and use **Runs on → Mark as**.
    Your ratings always win over the lists.
  - **From play history:** after copying to a card, games you've played on
    it that aren't rated yet can be marked Playable in one click.
- **Library filter by device:** show the games that run well, run with
  slowdown, aren't rated yet, or won't run on a chosen handheld. Each
  game's ratings show in its details.
- **My handhelds** in Settings: the devices you build cards for, listed
  first wherever you choose a device.

### Improved
- **The computer stays awake while Tabularium is working.** Imports, artwork
  downloads, exports and other long tasks no longer stall halfway because
  the computer went to sleep. The screen can still turn off, and once the
  task finishes the computer sleeps as usual. Closing a laptop's lid or
  choosing Sleep yourself still puts it to sleep.

## 0.2.8

### New
- **Names already taken.** When **Clean up → Find names to fix** can't rename
  a ROM because another ROM already has that name, Clean up now lists them,
  saying whether the two are identical files, with:
  - **Merge**: keeps one copy and gives it the other's tags, play history,
    genre and artwork. It keeps the copy that's already named, unless only
    the other one matches the official list;
  - **Trash**: moves the ROM that couldn't be renamed to the Trash.

  Each works on one ROM or all of them. Nothing is deleted until you empty
  the Trash.

### Improved
- **Atomic Purple** is easier to read: the page is frosted more heavily
  over the circuit board, and cards (including the theme picker's) have a
  more solid backing. The sidebar still shows the board.

## 0.2.7

### Improved
- **NES theme:** worn, gritty console plastic all the way through:
  - scuffs, scratches, gouges and grime on every surface;
  - a ribbed black sidebar with the case's light grey along its edge and
    behind the logo;
  - the console's front panel at the bottom of the sidebar, with the power
    light, POWER and RESET buttons and both controller ports;
  - the main area set into the grey case like an inset, and a grey status
    bar.
- **Game Boy, Commodore 64, Arcade CRT, Virtual Boy, Famicom and GameCube
  themes** get the same treatment, each built from its own hardware:
  - Game Boy: grey case, the green dot-matrix screen in its bezel with the
    pinstripes and battery light, and the D-pad, A/B, Select/Start and
    speaker slots;
  - Commodore 64: the breadbin case, its blue screen on a TV, the rainbow
    badge, power light and a corner of the keyboard;
  - Arcade CRT: black laminate with T-molding, a backlit marquee, the
    monitor behind black glass, the control panel and a lit coin door;
  - Virtual Boy: red and black plastic, the view through the visor with its
    wireframe floor, and the two-D-pad controller;
  - Famicom: cream case, maroon trim, the gold label and controller I;
  - GameCube: indigo plastic with the disc lid's rim, the controller and
    the four controller ports.

## 0.2.6

### New
- **Autoscroll with the middle mouse button.** Hold the scroll wheel and move
  the mouse to scroll any list or page; the further you move, the faster it
  goes. A quick middle-click keeps it on until your next click, and that click
  only stops scrolling.
- **ScummVM game IDs from ScummVM itself.** If ScummVM is installed,
  Tabularium asks it to recognise each game from its files, as ScummVM's "Add
  Game" does, before falling back to matching names. Clean up shows how many
  ScummVM games still lack an ID, with a **Find ScummVM IDs** button. Any
  that remain can be set by hand in the Library.

### Improved
- **Numbers in front of names are found more reliably.** Clean up now judges
  whether names are numbered by the folder they were imported from, not the
  whole system, so numbered games are fixed even when others for the same
  system already have official names. Four-digit numbers with a leading zero
  ("0042 - ") are always removed. "007" is never treated as numbering, so the
  Bond games keep their names.
- **More NES games get official names.** Games are also looked up without the
  16-byte header most .nes files start with.
- **Folders of DOS and ScummVM games are searched.** A folder inside a DOS,
  ScummVM or similar system folder that only holds other folders (for example
  `DOS/Sierra/…`) is now searched for games, instead of being imported as one
  game.
- **Move imports empty the source folder.** With "Move into the library",
  games the library already has now go to the library's Trash, marked
  "duplicate of …", instead of being left behind. Restore or empty them from
  Library → Trash. Copy imports still leave the source untouched.
- **Imports go in alphabetical order**, so which copy of a duplicate is kept is
  the same on every computer.
- **Atomic Purple theme:**
  - a detailed see-through circuit board inspired by translucent handhelds,
    with copper ribbon cables, chips, button contacts and screw posts;
  - frosted, matte plastic in place of the glassy look;
  - a speaker grille in the sidebar, with a speaker wired to the board
    underneath.

### Fixed
- The Linux build failed intermittently because of the import-order issue
  above.

### After updating
1. **Clean up → Find names to fix** to remove leftover numbers from names.
2. If a grouping folder (such as "Sierra") was imported as a single game
   before, move it to the Trash and import that folder again so the games
   inside are found.
3. **Clean up → Find ScummVM IDs**, with ScummVM installed, for ScummVM games
   without an ID.
4. To empty a folder you imported earlier with Move, import it again with
   Move: the games left over go to the Trash.

## Earlier versions

See the [Releases page](https://github.com/colinjreed/Tabularium-A-Retro-Game-Rom-Manager/releases).
