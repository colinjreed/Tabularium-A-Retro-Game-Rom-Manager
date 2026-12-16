//! Output layouts for handheld firmwares: where ROMs, artwork and BIOS go on
//! the SD card, and whether a gamelist.xml is written.

use crate::systems::System;
use std::collections::BTreeMap;
use std::path::Path;
use xmltree::{Element, EmitterConfig, XMLNode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    pub id: &'static str,
    pub label: &'static str,
    pub devices: &'static str,
    pub roms_root: &'static str,
    pub gamelist: bool,
    /// Resize art to this width.
    pub art_width: Option<u32>,
    /// Copy artwork (servers like RomM fetch their own).
    pub art: bool,
    pub notes: &'static str,
}

pub static PROFILES: &[Profile] = &[
    Profile {
        id: "onion", label: "Onion OS", devices: "Miyoo Mini / Mini+ / Mini Flip",
        roms_root: "Roms", gamelist: false, art_width: Some(250), art: true,
        notes: "Refresh ROM lists from the GameSwitcher menu after copying.",
    },
    Profile {
        id: "muos", label: "muOS", devices: "Anbernic RG35XX / RG40XX / RG CubeXX, TrimUI",
        roms_root: "ROMS", gamelist: false, art_width: None, art: true,
        notes: "Assign cores to new folders in muOS if they aren't detected automatically.",
    },
    Profile {
        id: "emulationstation", label: "EmulationStation (ArkOS, ROCKNIX, AmberELEC)",
        devices: "Anbernic RG353, R36S, Powkiddy, Odroid Go", roms_root: "roms", gamelist: true,
        art_width: None, art: true,
        notes: "Two-card devices keep ROMs on the second card: copy the roms folder there.",
    },
    Profile {
        id: "batocera", label: "Knulli / Batocera", devices: "Knulli on Anbernic RG35XX family, Batocera",
        roms_root: "roms", gamelist: true, art_width: None, art: true,
        notes: "Uses Batocera folder names (megadrive, lynx, wswan, mame…).",
    },
    Profile {
        id: "nextui", label: "NextUI / MinUI", devices: "TrimUI Brick / Smart Pro, Miyoo (MinUI)",
        roms_root: "Roms", gamelist: false, art_width: Some(300), art: true,
        notes: "Folders are named 'Console (TAG)'. Plain MinUI ignores the .media artwork.",
    },
    Profile {
        id: "esde", label: "ES-DE (Android / Linux)", devices: "Retroid Pocket, AYN Odin, Ayaneo, Steam Deck",
        roms_root: "ROMs", gamelist: false, art_width: None, art: true,
        notes: "Point ES-DE's ROM directory at ROMs/ and its media directory at ES-DE/downloaded_media.",
    },
    Profile {
        id: "romm", label: "RomM (server library)", devices: "RomM on a NAS or home server",
        roms_root: "roms", gamelist: false, art_width: None, art: false,
        notes: "Point RomM's library at this folder (the one holding roms/ and bios/), then scan. \
                RomM fetches its own artwork.",
    },
];

pub fn get(id: &str) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.id == id)
}

/// Join path segments with '/' (card paths are always relative, '/'-separated).
pub fn join(parts: &[&str]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join("/")
}

/// RomM's platform folder name for a system, from the Supported Platforms
/// list in RomM's docs (aliases resolved to the canonical slug, so RomM
/// matches the folder on its first try).
pub fn romm_slug(s: &System) -> &'static str {
    match s.id {
        "nes" => "nes",
        "fds" => "fds",
        "snes" => "snes",
        "gb" => "gb",
        "gbc" => "gbc",
        "gba" => "gba",
        "n64" => "n64",
        "nds" => "nds",
        "virtualboy" => "virtualboy",
        "pokemini" => "pokemon-mini",
        "genesis" => "genesis",
        "sega32x" => "sega32",
        "mastersystem" => "sms",
        "gamegear" => "gamegear",
        "sg1000" => "sg1000",
        "segacd" => "segacd",
        "saturn" => "saturn",
        "dreamcast" => "dc",
        "psx" => "psx",
        "psp" => "psp",
        "pcengine" => "tg16",
        "pcenginecd" => "turbografx-cd",
        "atari2600" => "atari2600",
        "atari7800" => "atari7800",
        "atarilynx" => "lynx",
        "ngp" => "neo-geo-pocket",
        "ngpc" => "neo-geo-pocket-color",
        "wonderswan" => "wonderswan",
        "wonderswancolor" => "wonderswan-color",
        "colecovision" => "colecovision",
        "msx" => "msx",
        "vectrex" => "vectrex",
        "pico8" => "pico",
        "ps2" => "ps2",
        "gamecube" => "ngc",
        "n3ds" => "3ds",
        "xbox" => "xbox",
        "dos" => "dos",
        "scummvm" => "scummvm",
        "arcade" => "fbneo",
        "mame" => "mame",
        "cps1" | "cps2" | "cps3" => "arcade",
        "3do" => "3do",
        "adam" => "colecoadam",
        "amiga" => "amiga",
        "amigacd32" => "amiga-cd32",
        "amstradcpc" => "acpc",
        "apple2" => "appleii",
        "apple2gs" => "apple-iigs",
        "arcadia" => "arcadia-2001",
        "archimedes" => "acorn-archimedes",
        "arduboy" => "arduboy",
        "astrocde" => "astrocade",
        "atari5200" => "atari5200",
        "atari800" => "atari800",
        "atarijaguar" => "jaguar",
        "atarijaguarcd" => "atari-jaguar-cd",
        "atarist" => "atari-st",
        "atomiswave" => "atomiswave",
        "bbcmicro" => "bbcmicro",
        "c64" => "c64",
        "cdimono1" => "philips-cd-i",
        "cdtv" => "commodore-cdtv",
        "channelf" => "fairchild-channel-f",
        "coco" => "trs-80-color-computer",
        "crvision" => "creativision",
        "doom" => "doom",
        "dragon32" => "dragon-32-slash-64",
        "easyrpg" => "rpg-maker",
        "electron" => "acorn-electron",
        "flash" => "browser",
        "fm7" => "fm-7",
        "fmtowns" => "fm-towns",
        "fpinball" | "vpinball" => "pinball",
        "gamate" => "gamate",
        "gameandwatch" => "g-and-w",
        "gamecom" => "game-dot-com",
        "gmaster" => "hartung",
        "gx4000" => "amstrad-gx4000",
        "intellivision" => "intellivision",
        "j2me" => "j2me",
        "laserdisc" => "daphne",
        "macintosh" => "mac",
        "megaduck" => "mega-duck-slash-cougar-boy",
        "model2" => "model2",
        "model3" => "model3",
        "moto" => "thomson-mo5",
        "msx2" => "msx2",
        "msxturbor" => "msx-turbo",
        "mugen" => "mugen",
        "multivision" => "multivision",
        "n64dd" => "64dd",
        "naomi" => "naomi",
        "naomi2" => "naomi2",
        "neogeo" => "neogeoaes",
        "neogeocd" => "neo-geo-cd",
        "ngage" => "ngage",
        "odyssey2" | "videopac" => "odyssey-2",
        "openbor" => "openbor",
        "oric" => "oric",
        "palm" => "palm-os",
        "pc88" => "pc-8800-series",
        "pc98" => "pc-9800-series",
        "pcfx" => "pc-fx",
        "plus4" => "c-plus-4",
        "ps3" => "ps3",
        "psvita" => "psvita",
        "pv1000" => "casio-pv-1000",
        "samcoupe" => "sam-coupe",
        "satellaview" => "satellaview",
        "scv" => "epoch-super-cassette-vision",
        "spectravideo" => "spectravideo",
        "stv" => "stv",
        "sufami" => "sufami-turbo",
        "supergrafx" => "supergrafx",
        "supervision" => "supervision",
        "supracan" => "super-acan",
        "switch" => "switch",
        "symbian" => "symbian",
        "ti99" => "ti-99",
        "tic80" => "tic-80",
        "triforce" => "triforce",
        "trs80" => "trs-80",
        "uzebox" => "uzebox",
        "vic20" => "vic-20",
        "vsmile" => "vsmile",
        "wasm4" => "wasm-4",
        "wii" => "wii",
        "wiiu" => "wiiu",
        "windows3x" => "win3x",
        "windows9x" => "win9x",
        "x1" => "x1",
        "x68000" => "sharp-x68000",
        "xbox360" => "xbox360",
        "zmachine" => "z-machine",
        "zx81" => "zx81",
        "zxnext" => "zx-spectrum-next",
        "zxspectrum" => "zxs",
        // Not in RomM's list (ChaiLove, LowRes NX, Lutro, MESS, Quake, Solarus,
        // Vircon32): keep the usual name; RomM adds it as a custom platform.
        _ => s.es,
    }
}

fn parent(p: &str) -> &str {
    p.rsplit_once('/').map(|(a, _)| a).unwrap_or("")
}

fn stem(p: &str) -> &str {
    let name = p.rsplit('/').next().unwrap_or(p);
    name.rsplit_once('.').map(|(a, _)| a).unwrap_or(name)
}

impl Profile {
    pub fn system_folder(&self, s: &System, overrides: &BTreeMap<String, String>) -> String {
        if let Some(o) = overrides.get(s.id).filter(|o| !o.is_empty()) {
            return o.clone();
        }
        match self.id {
            "batocera" => s.batocera,
            "onion" => s.onion,
            "nextui" => s.nextui,
            "romm" => romm_slug(s),
            _ => s.es,
        }
        .to_string()
    }

    pub fn rom_dir(&self, s: &System, overrides: &BTreeMap<String, String>) -> String {
        join(&[self.roms_root, &self.system_folder(s, overrides)])
    }

    /// Where artwork for a ROM (given its path on the card) goes.
    pub fn art_path(
        &self,
        s: &System,
        rom_rel: &str,
        overrides: &BTreeMap<String, String>,
        kind: &str,
    ) -> String {
        let st = stem(rom_rel);
        let dir = parent(rom_rel);
        let file = format!("{st}.png");
        match self.id {
            "emulationstation" | "batocera" => join(&[dir, "images", &file]),
            "onion" => join(&[dir, "Imgs", &file]),
            "nextui" => join(&[dir, ".media", &file]),
            "esde" => {
                let sub = match kind {
                    "snap" => "screenshots",
                    "title" => "titlescreens",
                    "mix" => "miximages",
                    "wheel" => "marquees",
                    _ => "covers",
                };
                join(&[
                    "ES-DE/downloaded_media",
                    &self.system_folder(s, overrides),
                    sub,
                    &file,
                ])
            }
            _ => {
                let sub = match kind {
                    "snap" | "title" => "preview",
                    _ => "box",
                };
                join(&["MUOS/info/catalogue", s.muos_catalogue, sub, &file])
            }
        }
    }

    /// Where the firmware looks for BIOS files for a system.
    pub fn bios_dir(&self, s: &System) -> String {
        match self.id {
            "nextui" => join(&["Bios", s.nextui_tag()]),
            "emulationstation" => "roms/bios".into(),
            "batocera" => "bios".into(),
            "esde" => "RetroArch/system".into(),
            "muos" => "MUOS/bios".into(),
            "onion" => "BIOS".into(),
            "romm" => join(&["bios", romm_slug(s)]),
            _ => "bios".into(),
        }
    }

    /// Where a BIOS file named as RetroArch's system folder has it
    /// ("dc/dc_boot.bin") goes inside `bios_dir`. RomM only reads the
    /// top of each platform's folder, so it gets the bare file name.
    pub fn bios_file<'a>(&self, name: &'a str) -> &'a str {
        match self.id {
            "romm" => name.rsplit('/').next().unwrap_or(name),
            _ => name,
        }
    }

    /// Whether every game, not just multi-disc ones, gets a folder of its own
    /// when it is more than one file (a .cue and its .bin tracks). RomM
    /// would count each loose file in a platform folder as a game.
    pub fn folder_per_game(&self) -> bool {
        self.id == "romm"
    }

    /// Whether this is a FAT/exFAT SD card rather than a server's disk.
    pub fn is_card(&self) -> bool {
        self.id != "romm"
    }
}

// ------------------------------------------------------------------ gamelist

pub struct GamelistEntry {
    pub path: String,
    pub name: String,
    pub image: Option<String>,
}

fn child_text(e: &Element, name: &str) -> Option<String> {
    e.get_child(name)
        .and_then(|c| c.get_text())
        .map(|t| t.into_owned())
}

fn set_child(e: &mut Element, name: &str, value: &str) {
    if e.get_child(name).is_none() {
        e.children.push(XMLNode::Element(Element::new(name)));
    }
    let c = e.get_mut_child(name).unwrap();
    c.children = vec![XMLNode::Text(value.to_string())];
}

fn load(path: &Path) -> Element {
    std::fs::read(path)
        .ok()
        .and_then(|b| Element::parse(b.as_slice()).ok())
        .unwrap_or_else(|| Element::new("gameList"))
}

/// Read a gamelist.xml to change it. A missing one starts empty, but one
/// that exists and can't be read is an error, and is left as it is:
/// writing over it would wipe every other game's descriptions, play counts
/// and favourites (another scraper's stray `&` is enough to cause this).
fn load_for_edit(path: &Path) -> std::io::Result<Element> {
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Element::new("gameList")),
        Err(e) => return Err(e),
    };
    Element::parse(data.as_slice()).map_err(|e| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "{} couldn't be read, so it was left as it is ({e})",
                path.display()
            ),
        )
    })
}

fn save(path: &Path, root: &Element) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let mut out = vec![];
    root.write_with_config(&mut out, EmitterConfig::new().perform_indent(true))
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    // Write beside it, then swap, so a pulled card never holds half a file.
    let tmp = path.with_extension("xml.tabularium-tmp");
    std::fs::write(&tmp, out)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Write or merge an EmulationStation gamelist.xml. Existing entries and
/// fields we don't manage (play counts, favourites…) are kept.
pub fn write_gamelist(path: &Path, entries: &[GamelistEntry]) -> std::io::Result<()> {
    let mut root = load_for_edit(path)?;
    for e in entries {
        let idx = root.children.iter().position(|n| {
            n.as_element().is_some_and(|g| {
                g.name == "game" && child_text(g, "path").as_deref() == Some(&e.path)
            })
        });
        let idx = match idx {
            Some(i) => i,
            None => {
                let mut g = Element::new("game");
                set_child(&mut g, "path", &e.path);
                root.children.push(XMLNode::Element(g));
                root.children.len() - 1
            }
        };
        if let XMLNode::Element(g) = &mut root.children[idx] {
            set_child(g, "name", &e.name);
            if let Some(img) = &e.image {
                set_child(g, "image", img);
                set_child(g, "thumbnail", img);
            }
        }
    }
    save(path, &root)
}

pub fn remove_from_gamelist(path: &Path, rom_paths: &[String]) -> std::io::Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let mut root = load_for_edit(path)?;
    root.children.retain(|n| {
        !n.as_element().is_some_and(|g| {
            g.name == "game" && child_text(g, "path").is_some_and(|p| rom_paths.contains(&p))
        })
    });
    save(path, &root)
}

pub fn gamelist_games(path: &Path) -> Vec<(String, Option<String>, Option<String>)> {
    load(path)
        .children
        .iter()
        .filter_map(|n| n.as_element())
        .filter(|g| g.name == "game")
        .map(|g| {
            (
                child_text(g, "path").unwrap_or_default(),
                child_text(g, "name"),
                child_text(g, "image"),
            )
        })
        .collect()
}

/// (path, play count, last played) for every game in a gamelist.xml.
pub fn gamelist_play_info(path: &Path) -> Vec<(String, u32, Option<String>)> {
    load(path)
        .children
        .iter()
        .filter_map(|n| n.as_element())
        .filter(|g| g.name == "game")
        .map(|g| {
            let count = child_text(g, "playcount")
                .and_then(|c| c.trim().parse().ok())
                .unwrap_or(0);
            (
                child_text(g, "path").unwrap_or_default(),
                count,
                child_text(g, "lastplayed"),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems;

    fn slug(id: &str) -> &'static str {
        romm_slug(systems::get(id).unwrap())
    }

    #[test]
    fn romm_folders_use_romms_slugs() {
        assert_eq!(slug("psx"), "psx");
        assert_eq!(slug("genesis"), "genesis");
        assert_eq!(slug("mastersystem"), "sms");
        assert_eq!(slug("gamecube"), "ngc");
        assert_eq!(slug("cps2"), "arcade");
        assert_eq!(slug("atari800"), "atari800");
        // Not in RomM's list: the usual folder, which RomM makes a custom platform.
        assert_eq!(slug("quake"), "quake");
        let romm = get("romm").unwrap();
        assert_eq!(romm.bios_dir(systems::get("psx").unwrap()), "bios/psx");
        assert_eq!(romm.bios_file("dc/dc_boot.bin"), "dc_boot.bin");
        assert_eq!(
            get("esde").unwrap().bios_file("dc/dc_boot.bin"),
            "dc/dc_boot.bin"
        );
    }
}
