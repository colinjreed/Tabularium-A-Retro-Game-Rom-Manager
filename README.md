# Tabularium

**Your retro game collection, finally in order.** Tabularium is a desktop
app for Windows, macOS and Linux that takes a heap of ROM folders, sorts it
into one tidy library, dresses it up with box art, and packs just the right
games onto the SD card for each of your handhelds.

> **Heads up: this is a vibe-coded project.** The code was written by an
> AI assistant (Claude) from my descriptions and feedback. I steer, test it
> on my own collection and handhelds, and decide what goes in, but I didn't
> write the code by hand and haven't reviewed every line. It has automated
> tests, but expect rough edges. Keep backups of your ROMs and SD cards,
> and judge for yourself whether that's something you want to use.

![The library, with box art and game details](docs/screenshots/library.png)

<details>
<summary><b>Why "Tabularium"?</b></summary>

The Tabularium was ancient Rome's records office, built in 78 BC to keep
the state's official tablets (*tabulae*) safe. This is the same idea for
your games: one carefully kept archive, from which you take copies out to
each handheld.
</details>

## Download

Grab the latest version from the
[**Releases page**](../../releases/latest).

| Your computer | Download | First launch |
|---|---|---|
| Windows 10/11 | `tabularium-windows-x86_64.zip` | Unzip and run `Tabularium.exe`. If SmartScreen grumbles, choose *More info → Run anyway*. |
| macOS 11+ | `tabularium-macos-universal.dmg` | Drag it to Applications. The first time, right-click the app → *Open* → *Open*. |
| Linux | `Tabularium-x86_64.AppImage` | Make it executable and run it. Or unpack the `.tar.gz` and run `./install.sh` to add it to your menu. |

The warnings are because the app isn't signed with a paid certificate,
not because anything is wrong. Each release also lists `SHA256SUMS.txt`,
the checksum of every download, if you'd like to check yours is the file
that was built.

## How it works

```
 your messy folders ──Import──▶  📚 LIBRARY  ──Copy to card──▶  🎮 microSD
                                    │
                    Tidy up · Artwork · Genres · BIOS
```

1. **Make a library.** Pick a folder with room to spare. Everything you
   import is copied (or moved) in and sorted by system.
2. **Import.** Drop in your folders. Tabularium figures out what each file
   is (from its extension, what's inside the zip, the folder it was in, or
   the game data itself) and skips copies it already has, even when one is
   zipped and one isn't. Files get their **official names** too:
   `003 sonic.md` becomes `Sonic The Hedgehog (USA, Europe).md`. Not sure?
   Press *Preview* first.
3. **Tidy up.** One checklist shows what needs attention: names, artwork,
   genres, BIOS files, achievements, disc images, duplicates. *Fix all* sorts out most of it in one
   go, then lists the duplicates, betas and other bits you might not want,
   so you decide what goes. Removed games wait in the Trash until you
   empty it.
4. **Build SD cards.** Make one card per handheld, pick what goes on it,
   and press *Copy to card*.

![Tidy up: everything that needs attention, in one list](docs/screenshots/tidy-up.png)

## SD cards that just work

Tell Tabularium which handheld a card is for and it handles the fiddly bits:

* **The right folders.** Each firmware wants its own layout. Tabularium
  knows them all, and switching a card to another handheld moves
  everything to suit.
* **Games that actually run.** Your Miyoo Mini can't do N64, so N64 stays
  off its card. For systems a device only half manages, games can be rated
  *Playable*, *Some slowdown* or *Not compatible*: by you, or from
  community spreadsheets. A rating for one handheld counts for every
  handheld with the same chip.
* **It fits.** Choose the card size. If everything won't fit, games are
  shared fairly between systems, with your favourites first.
* **The extras.** Box art at the right size, playlists for multi-disc
  games, the game lists your firmware reads, and the BIOS files your
  systems need.
* **Quick updates.** Copying again only sends what changed, and clearing
  out old games never touches your saves.
* **Saves backed up.** Before each copy, the card's saves and save states
  are copied into your library, so a lost or broken card doesn't take your
  progress with it. A progress bar shows how much is
  copied and about how long is left.
* **Or a server.** Pick *RomM* as the firmware and a "card" becomes a
  ready-made [RomM](https://github.com/rommapp/romm) library on your NAS,
  with RomM's folder names and one folder per multi-disc game.

![Setting up an SD card](docs/screenshots/sd-card.png)

## Saves, kept safe

Your progress only lives on the card, and cards get lost, wear out or
get wiped by a firmware update. Tabularium keeps a copy:

* **Every time you copy to a card,** its saves and save states are
  copied into the library first, under `saves/<card name>/`. A new backup
  is only made when something changed, and the last 10 are kept.
* **Back up any time** with *Back up saves now* on the card's *Copy to
  card* tab, even without copying games.
* **Put saves back** by picking a backup and pressing *Restore*. Whatever
  is on the card is backed up first, so you can undo it, and saves for
  other games are left alone.
* **Knows where each firmware keeps them:** `Saves/` on Onion OS and
  NextUI, `MUOS/save/` on muOS, `saves/` on Knulli and Batocera (a
  Batocera PC's `\\BATOCERA\share` works too), next to the games on ArkOS,
  ROCKNIX and AmberELEC, and RetroArch's folders on ES-DE cards.
  Standalone Android emulators keep saves elsewhere and aren't covered.

A backup goes back to a card with the same firmware; moving saves between
firmwares isn't supported yet.

## Which games have achievements

[RetroAchievements](https://retroachievements.org) adds achievements to
classic games, and RetroArch on most handhelds can earn them. But they
only work with the exact versions the site knows, so a Europe release or
an odd dump of a game that has achievements can earn nothing. Tabularium
tells you which of your games work:

* **Add your web API key** (free account, *Settings > Authentication* on
  the site) under *Settings > Library*, then press *Check* on the
  RetroAchievements line in *Tidy up*. *Fix all* checks too.
* **Each game is recognised the way RetroArch does it.** Tabularium works
  out the same fingerprint the handheld sends (the rules come from
  rcheevos, RetroAchievements' own library) and looks it up in the site's
  list for that system. Cartridges, arcade sets, PlayStation 1 and 2, PSP,
  Sega CD and Saturn discs are covered, `.chd` files included; Dreamcast,
  GameCube and PC Engine CD aren't yet.
* **Another version would work.** Games that have achievements, just not
  for your copy, are listed with a link to the game's page, which names
  the versions that do.
* **🏆 in the Library** marks games with achievements, and a filter shows
  just those. A card can take *Only games with achievements* too.

Game lists are downloaded once a week per system and kept in the library,
so a second check is quick. Your games never leave your computer.

![The RetroAchievements check in Tidy up, with the games that need another version](docs/screenshots/achievements.png)

## Smaller disc games

Disc games are big, and a `.cue` with a pile of `.bin` tracks is fiddly
to copy. CHD is a compressed disc format that RetroArch, DuckStation,
Flycast, PCSX2 and most handheld firmware play directly. Tabularium can
convert your discs to it:

* **One file per disc**, often a third to half smaller. Nothing is lost:
  the CHD holds every byte of the original disc.
* **Press *Compress…*** on the *Disc images* line in *Tidy up*, choose the
  systems, and go. PlayStation 1 and 2, Sega CD, Saturn, Dreamcast,
  PC Engine CD, PC-FX, Neo Geo CD, 3DO, CD-i and Amiga CD discs
  (`.cue`, `.gdi`, and PS2 `.iso`) are converted.
* **Checked before anything moves.** Each new CHD is read back and
  compared with the original before the game switches over, and the
  original files wait in the Trash until you empty it.
* **Nothing extra to install.** The CHDs are made inside Tabularium and
  are the same as MAME's `chdman` would make (the tests compare them).

![Compress disc games: the systems to convert and how much space they take](docs/screenshots/compress-discs.png)

## BIOS files, sorted

Some systems won't start a single game without a copy of the original
console's startup software, its BIOS: PlayStation, Sega CD, Saturn,
Dreamcast, Neo Geo and about 45 others. They're the fussiest files in the
hobby. The name has to be exact, the version has to be one the emulator
accepts, and the folder it goes in changes from firmware to firmware.
Tabularium sorts out all three:

* **Recognised by what's inside, not by name.** Point *Import BIOS files*
  at a folder of files called whatever. Each one is fingerprinted (its MD5
  checksum) and compared with libretro's list of known-good dumps, then
  filed under the exact name emulators look for, so `ps1 bios usa.bin`
  becomes `scph5501.bin`. A file with the right name but the wrong
  fingerprint (a bad dump or the wrong revision) is flagged and left out.
  The handful of files that have no single correct version, like the Xbox
  files xemu needs, are matched by name.
* **Needed, or just nice to have?** The BIOS page lists the systems in
  your library that use a BIOS and whether you have it. *Required* means
  games won't boot without it. *Optional* means the emulator has a
  built-in stand-in, but the real thing is more compatible.
* **Onto the card, in the right place.** *Copy to card* adds the BIOS
  files for the systems on that card, in the folder its firmware expects:
  `BIOS/` on Onion OS, `MUOS/bios/` on muOS, `bios/` on Knulli and
  Batocera, and so on.
* **Check a card you already have.** Choose any SD card and its firmware,
  and Tabularium tells you what's there, what's missing, what's the wrong
  version, and what's sitting in the wrong folder.

Tabularium doesn't include or download BIOS files: dump them from consoles
you own.

## Playing, not just organising

* **🎲 Surprise me** picks a random game you haven't played yet.
* **Mixtape cards:** hand-pick a dozen favourites, or mix them with rules
  like "30 random unplayed RPGs". *Reshuffle* deals a new set.
* **Played and finished:** mark games yourself, or let Tabularium read
  your play history back from the card.
* **Genres and tags:** genres are filled in for you; tags (`#co-op`,
  `#short`, `#comfort`…) are yours to invent. Filter by either, or use them
  to choose what goes on a card.

## Ten looks

Standard (follows your light or dark mode), Game Boy, NES, Commodore 64,
Arcade CRT, Virtual Boy, Famicom, Atomic Purple, GameCube and Cyberpunk.
The retro themes come with their own fonts, pixel icons, hardware line art
and a start-up screen, and the NES and Famicom ones put your library inside
an old CRT telly. Add scanlines or an LCD grid to any theme, or turn the
animations off if you'd rather keep it calm.

![NES, Game Boy, Atomic Purple and Cyberpunk themes](docs/screenshots/themes.png)

## Handhelds and firmware

| Firmware | For example |
|---|---|
| Onion OS | Miyoo Mini, Mini+, Mini Flip |
| muOS | Anbernic RG35XX / RG40XX / CubeXX, TrimUI |
| EmulationStation (ArkOS, ROCKNIX, AmberELEC) | Anbernic RG353, R36S, Powkiddy, Odroid Go |
| Knulli / Batocera | Anbernic RG35XX family, PCs |
| NextUI / MinUI | TrimUI Brick and Smart Pro, Miyoo |
| ES-DE | Retroid Pocket, AYN Odin, Ayaneo, Steam Deck |

Firmware updates sometimes rename folders; every folder name can be
changed per card if yours differs.

## What it can sort

**149 systems**, every one ES-DE knows about. That covers the obvious
(NES to Switch, Master System to Dreamcast, PS1 to PS3), the home computers
(C64, Amiga, ZX Spectrum, MSX, DOS and plenty more), arcade, and the
delightfully obscure (Gamate, Mega Duck, Arcadia 2001…). A few need more
muscle than a handheld has, but your library can still hold them.

Some games need special care, and get it:

* **Discs** are identified from what's on them, so a PS2 game sitting in a
  "PS1" folder still ends up in the right place. Multi-disc games stay
  together.
* **Arcade games** (`sf2.zip`) get their full names ("Street Fighter II:
  The World Warrior"), and Tabularium can tell an arcade set from a
  console game even when they look alike.
* **DOS and ScummVM games** are whole folders, and each folder is treated
  as one game. ScummVM games get the game ID ScummVM needs, worked out for
  you.
* **System names your way:** Genesis or Mega Drive, TurboGrafx-16 or PC
  Engine. Pick US, European or Japanese names in Settings.

## Artwork

Box art, screenshots and title screens come from two places:

* **libretro thumbnails:** free, no account needed, and matched by name.
* **ScreenScraper:** with a free account, it recognises games from the
  file itself, so it finds art for oddly named files and arcade games too.
  It also adds genres for games that don't have one yet.

Use both and each fills the other's gaps. Your ScreenScraper login goes in
Settings and is forgotten when you quit, unless you ask Tabularium to
remember it.

Some games were never sold in a box, or nobody has scanned one. When no box
art exists anywhere, Tabularium uses the next best thing: an arcade flyer,
a title screen or a screenshot. Box art databases keep growing, so you can
ask it to look again for real covers later. Tidy up's **By system** shows how much art
each system has and lists the games still without, so you can see where the
gaps are.

## Your library folder

It's all plain files, so nothing is locked away:

```
ROM Library/
  roms/<system>/     your games, neatly sorted
  media/             artwork
  bios/              checked BIOS files
  trash/             removed games, until you empty it
  unsorted/          files Tabularium couldn't place
  collections/       your SD card setups
  saves/             save backups from each card
  library.db         the index
```

## Building it yourself

You'll need [Rust](https://rustup.rs) 1.95 or newer, then
`cargo run --release`. See [CONTRIBUTING.md](CONTRIBUTING.md) for the
tests, the screenshot checks and how releases are made.

## Thanks

Artwork and game data from [ScreenScraper](https://www.screenscraper.fr)
and [libretro](https://github.com/libretro); official names from
[No-Intro](https://no-intro.org); achievement lists from
[RetroAchievements](https://retroachievements.org), and how games are
recognised from its [rcheevos](https://github.com/RetroAchievements/rcheevos)
library (MIT); disc layouts for CHDs from
[MAME](https://www.mamedev.org)'s `chdman` (BSD-3-Clause), written with the
[chd](https://github.com/SnowflakePowered/chd-rs) crate; built with
[egui](https://github.com/emilk/egui).

## License

Tabularium is free software under the [GNU GPL v3 or later](LICENSE): use
it, share it, change it. The bundled fonts (Press Start 2P, VT323, Rubik,
Orbitron and Share Tech Mono) are under the SIL Open Font License; see
`assets/fonts`. Contributions are welcome.
