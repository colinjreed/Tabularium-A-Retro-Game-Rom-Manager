//! Which games run on which handhelds.
//!
//! Compatibility is worked out per chipset: many handhelds share a chip, so
//! one rating covers all of them. People pick a device by name; it brings
//! its chip and the folder layouts of the firmwares it runs.
//!
//! Two layers:
//! * whether a chip can run a system at all (built in, [`support`]);
//! * for systems it runs only in part, a rating per game: Playable, Some
//!   slowdown or Not compatible. Ratings come from the person (always
//!   winning), from community lists (CSV, imported or fetched from a link),
//!   and are suggested from play history read back from a card.

use crate::http::Fetcher;
use crate::library::{Library, Rom};
use crate::progress::Reporter;
use crate::{naming, systems, Error, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ------------------------------------------------------------------ hardware

#[derive(Debug)]
pub struct Chip {
    pub id: &'static str,
    pub name: &'static str,
    /// What it handles, in plain words.
    pub summary: &'static str,
    /// Other ways lists write it.
    aliases: &'static [&'static str],
}

pub static CHIPS: &[Chip] = &[
    Chip {
        id: "ssd202d",
        name: "SigmaStar SSD202D",
        summary: "Up to PlayStation",
        aliases: &["ssd202", "sigmastar"],
    },
    Chip {
        id: "rk3326",
        name: "Rockchip RK3326",
        summary: "Up to PlayStation; some N64, PSP and Dreamcast",
        aliases: &["rk3326"],
    },
    Chip {
        id: "h700",
        name: "Allwinner H700",
        summary: "Up to PlayStation and DS; some N64, PSP, Dreamcast and Saturn",
        aliases: &["allwinnerh700"],
    },
    Chip {
        id: "a133",
        name: "Allwinner A133",
        summary: "Up to PlayStation and DS; some N64, PSP, Dreamcast and Saturn",
        aliases: &["a133p", "a133plus", "allwinnera133"],
    },
    Chip {
        id: "rk3566",
        name: "Rockchip RK3566",
        summary: "Up to DS and Dreamcast; some N64, PSP and Saturn",
        aliases: &["rk3566"],
    },
    Chip {
        id: "t618",
        name: "Unisoc T618",
        summary: "Up to PSP and Dreamcast; some PS2, GameCube and 3DS",
        aliases: &["tiger618", "unisoct618", "unisoctigert618"],
    },
    Chip {
        id: "t820",
        name: "Unisoc T820",
        summary: "Up to PSP and Dreamcast; much PS2, GameCube and 3DS",
        aliases: &["unisoct820", "tigert820"],
    },
    Chip {
        id: "d1100",
        name: "MediaTek Dimensity 1100",
        summary: "Up to PSP and Dreamcast; much PS2, GameCube and 3DS",
        aliases: &["dimensity1100", "mediatekdimensity1100"],
    },
    Chip {
        id: "sd865",
        name: "Qualcomm Snapdragon 865",
        summary: "Up to PS2, GameCube and Wii; some Switch",
        aliases: &["snapdragon865", "865", "qualcommsnapdragon865"],
    },
    Chip {
        id: "sd8g2",
        name: "Qualcomm Snapdragon 8 Gen 2",
        summary: "Up to PS2, GameCube, Wii and 3DS; some Switch and Wii U",
        aliases: &[
            "snapdragon8gen2",
            "8gen2",
            "sd8gen2",
            "qualcommsnapdragon8gen2",
        ],
    },
    Chip {
        id: "x86",
        name: "PC (x86)",
        summary: "Up to PS2, GameCube, Wii and 3DS; some Switch, Wii U and PS3",
        aliases: &["steamdeck", "pc", "amdvangogh"],
    },
];

pub fn chip(id: &str) -> Option<&'static Chip> {
    CHIPS.iter().find(|c| c.id == id)
}

#[derive(Debug)]
pub struct Device {
    pub id: &'static str,
    pub brand: &'static str,
    pub name: &'static str,
    pub chip: &'static str,
    /// Card layouts (profile ids) for the firmwares it runs; the first is
    /// the usual one.
    pub firmwares: &'static [&'static str],
    aliases: &'static [&'static str],
}

impl Device {
    pub fn label(&self) -> String {
        if self.brand.is_empty() {
            self.name.to_string()
        } else {
            format!("{} {}", self.brand, self.name)
        }
    }

    pub fn chip(&self) -> &'static Chip {
        chip(self.chip).unwrap_or(&CHIPS[0])
    }
}

macro_rules! dev {
    ($id:expr, $brand:expr, $name:expr, $chip:expr, $fw:expr) => {
        dev!($id, $brand, $name, $chip, $fw, &[])
    };
    ($id:expr, $brand:expr, $name:expr, $chip:expr, $fw:expr, $al:expr) => {
        Device {
            id: $id,
            brand: $brand,
            name: $name,
            chip: $chip,
            firmwares: $fw,
            aliases: $al,
        }
    };
}

const MIYOO_MINI: &[&str] = &["onion", "nextui"];
const H700_FW: &[&str] = &["muos", "batocera"];
const ARKOS: &[&str] = &["emulationstation", "batocera"];
const ANDROID: &[&str] = &["esde"];
const TRIMUI: &[&str] = &["nextui", "muos"];

pub static DEVICES: &[Device] = &[
    dev!(
        "miyoo-mini",
        "Miyoo",
        "Mini",
        "ssd202d",
        MIYOO_MINI,
        &["miyoomini", "mini v4"]
    ),
    dev!(
        "miyoo-mini-plus",
        "Miyoo",
        "Mini Plus",
        "ssd202d",
        MIYOO_MINI,
        &["miyoominiplus", "mini+", "mmp"]
    ),
    dev!(
        "miyoo-flip",
        "Miyoo",
        "Flip (V1 / V2)",
        "rk3566",
        &["onion", "nextui"],
        &["miyooflip", "flipv2", "miyooflipv2"]
    ),
    dev!("rg28xx", "Anbernic", "RG28XX", "h700", H700_FW),
    dev!(
        "rg34xx",
        "Anbernic",
        "RG34XX / RG34XXSP",
        "h700",
        H700_FW,
        &["rg34xxsp"]
    ),
    dev!(
        "rg35xx",
        "Anbernic",
        "RG35XX (2024) / Plus / H / SP / Pro",
        "h700",
        H700_FW,
        &[
            "rg35xxplus",
            "rg35xxh",
            "rg35xxsp",
            "rg35xxpro",
            "rg35xx2024"
        ]
    ),
    dev!(
        "rg40xx",
        "Anbernic",
        "RG40XX H / V",
        "h700",
        H700_FW,
        &["rg40xxh", "rg40xxv"]
    ),
    dev!(
        "rgcubexx",
        "Anbernic",
        "RG CubeXX",
        "h700",
        H700_FW,
        &["cubexx"]
    ),
    dev!(
        "rg351",
        "Anbernic",
        "RG351P / M / V / MP",
        "rk3326",
        ARKOS,
        &["rg351p", "rg351m", "rg351v", "rg351mp"]
    ),
    dev!("r36s", "", "R36S", "rk3326", ARKOS),
    dev!(
        "rg353",
        "Anbernic",
        "RG353V / VS / P / PS / M",
        "rk3566",
        ARKOS,
        &["rg353v", "rg353vs", "rg353p", "rg353ps", "rg353m"]
    ),
    dev!("rg503", "Anbernic", "RG503", "rk3566", ARKOS),
    dev!(
        "rgarc",
        "Anbernic",
        "RG ARC",
        "rk3566",
        ARKOS,
        &["rgarcd", "rgarcs"]
    ),
    dev!("rgb30", "Powkiddy", "RGB30", "rk3566", ARKOS),
    dev!("x55", "Powkiddy", "X55", "rk3566", ARKOS),
    dev!(
        "trimui-smart-pro",
        "TrimUI",
        "Smart Pro",
        "a133",
        TRIMUI,
        &["smartpro", "tsp"]
    ),
    dev!(
        "trimui-brick",
        "TrimUI",
        "Brick",
        "a133",
        TRIMUI,
        &["brick"]
    ),
    dev!(
        "rg-rotate",
        "Anbernic",
        "RG Rotate",
        "t618",
        ANDROID,
        &["rgrotate"]
    ),
    dev!(
        "rg405m",
        "Anbernic",
        "RG405M / RG405V",
        "t618",
        ANDROID,
        &["rg405v"]
    ),
    dev!("rg505", "Anbernic", "RG505", "t618", ANDROID),
    dev!("rg556", "Anbernic", "RG556", "t820", ANDROID),
    dev!(
        "rg406",
        "Anbernic",
        "RG406H / RG406V",
        "t820",
        ANDROID,
        &["rg406h", "rg406v"]
    ),
    dev!("rgcube", "Anbernic", "RG Cube", "t820", ANDROID),
    dev!(
        "rp4pro",
        "Retroid",
        "Pocket 4 Pro",
        "d1100",
        ANDROID,
        &["rp4pro", "retroidpocket4pro"]
    ),
    dev!(
        "rp5",
        "Retroid",
        "Pocket 5",
        "sd865",
        ANDROID,
        &["rp5", "retroidpocket5"]
    ),
    dev!(
        "rp-mini",
        "Retroid",
        "Pocket Mini / Mini V2",
        "sd865",
        ANDROID,
        &["rpmini", "retroidpocketmini"]
    ),
    dev!(
        "rp-flip2",
        "Retroid",
        "Pocket Flip 2",
        "sd865",
        ANDROID,
        &["rpflip2", "retroidpocketflip2"]
    ),
    dev!(
        "thor-lite",
        "AYN",
        "Thor Lite",
        "sd865",
        ANDROID,
        &["aynthorlite"]
    ),
    dev!(
        "thor",
        "AYN",
        "Thor (Base / Pro / Max)",
        "sd8g2",
        ANDROID,
        &["aynthor", "thorpro", "thormax", "thorbase"]
    ),
    dev!(
        "odin2",
        "AYN",
        "Odin 2 / Mini / Portal",
        "sd8g2",
        ANDROID,
        &["aynodin2", "odin2mini", "odin2portal"]
    ),
    dev!(
        "steam-deck",
        "Valve",
        "Steam Deck",
        "x86",
        ANDROID,
        &["steamdeck", "deck"]
    ),
    // For people who don't know their device's chip: plain performance levels.
    dev!(
        "other-basic",
        "",
        "Other: plays up to PlayStation",
        "ssd202d",
        &[
            "onion",
            "muos",
            "emulationstation",
            "batocera",
            "nextui",
            "esde"
        ]
    ),
    dev!(
        "other-mid",
        "",
        "Other: plays some N64, PSP and Dreamcast",
        "rk3566",
        &[
            "emulationstation",
            "muos",
            "batocera",
            "nextui",
            "onion",
            "esde"
        ]
    ),
    dev!(
        "other-high",
        "",
        "Other: plays PS2 and GameCube (Android)",
        "sd865",
        &["esde", "batocera", "emulationstation"]
    ),
];

pub fn device(id: &str) -> Option<&'static Device> {
    DEVICES.iter().find(|d| d.id == id)
}

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

/// A chip id from a chip or device name as lists write it ("H700",
/// "Snapdragon 865", "RG35XX Plus", "Retroid Pocket 5").
pub fn chip_from_name(name: &str) -> Option<&'static str> {
    let n = norm(name);
    if n.is_empty() {
        return None;
    }
    for c in CHIPS {
        if n == c.id || n == norm(c.name) || c.aliases.iter().any(|a| norm(a) == n) {
            return Some(c.id);
        }
    }
    for d in DEVICES {
        if n == norm(d.id)
            || n == norm(d.name)
            || n == norm(&d.label())
            || d.aliases.iter().any(|a| norm(a) == n)
        {
            return Some(d.chip);
        }
    }
    None
}

// ------------------------------------------------------------------ systems

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// Runs (nearly) every game.
    Full,
    /// Runs some games: per-game ratings decide.
    Partial,
    /// Doesn't run.
    None,
}

/// How demanding a system is to emulate, from 0 (8/16-bit) to 4 (Switch).
fn demand(system: &str) -> u8 {
    match system {
        "switch" | "wiiu" | "ps3" | "xbox360" => 4,
        "ps2" | "gamecube" | "wii" | "n3ds" | "psvita" | "model3" | "triforce" | "naomi2"
        | "xbox" | "windows9x" => 3,
        "n64" | "n64dd" | "nds" | "dreamcast" | "naomi" | "atomiswave" | "psp" | "saturn"
        | "stv" | "model2" | "3do" | "atarijaguarcd" => 2,
        "psx" | "segacd" | "sega32x" | "pcenginecd" | "neogeocd" | "pcfx" | "amigacd32"
        | "cdimono1" | "atarijaguar" | "dos" | "mame" | "cps3" | "x68000" | "fmtowns"
        | "openbor" | "windows3x" => 1,
        _ => 0,
    }
}

/// Whether a chip runs a system.
pub fn support(chip: &str, system: &str) -> Support {
    use Support::*;
    let d = demand(system);
    match chip {
        "ssd202d" => match (d, system) {
            (0, _) => Full,
            (1, "psx" | "segacd" | "pcenginecd" | "neogeocd") => Full,
            (1, "atarijaguar" | "pcfx" | "x68000" | "fmtowns" | "windows3x") => None,
            (1, _) => Partial,
            (2, "nds") => Partial,
            _ => None,
        },
        "rk3326" => match (d, system) {
            (0 | 1, "atarijaguar" | "fmtowns" | "windows3x") => Partial,
            (0 | 1, _) => Full,
            (2, "model2" | "stv" | "atarijaguarcd") => None,
            (2, _) => Partial,
            _ => None,
        },
        "h700" | "a133" => match (d, system) {
            (0 | 1, "fmtowns" | "windows3x") => Partial,
            (0 | 1, _) => Full,
            (2, "nds") => Full,
            (2, "model2" | "atarijaguarcd") => None,
            (2, _) => Partial,
            _ => None,
        },
        "rk3566" => match (d, system) {
            (0 | 1, _) => Full,
            (2, "nds" | "dreamcast" | "naomi" | "atomiswave") => Full,
            (2, _) => Partial,
            _ => None,
        },
        "t618" => match (d, system) {
            (0 | 1, _) => Full,
            (2, "saturn" | "stv" | "model2" | "n64" | "n64dd") => Partial,
            (2, _) => Full,
            (3, "ps2" | "gamecube" | "wii" | "n3ds") => Partial,
            _ => None,
        },
        "t820" | "d1100" => match (d, system) {
            (0..=1, _) => Full,
            (2, "saturn" | "stv" | "model2") => Partial,
            (2, _) => Full,
            (3, "ps2" | "gamecube" | "wii" | "n3ds" | "psvita") => Partial,
            _ => None,
        },
        "sd865" => match (d, system) {
            (0..=2, _) => Full,
            (3, "xbox" | "windows9x" | "triforce" | "model3") => Partial,
            (3, _) => Partial,
            (4, "switch") => Partial,
            _ => None,
        },
        "sd8g2" => match (d, system) {
            (0..=2, _) => Full,
            (3, "ps2" | "gamecube" | "wii" | "n3ds" | "naomi2") => Full,
            (3, _) => Partial,
            (4, "switch" | "wiiu") => Partial,
            _ => None,
        },
        "x86" => match d {
            0..=3 => Full,
            _ => Partial,
        },
        _ => Full,
    }
}

// ------------------------------------------------------------------ ratings

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Rating {
    Playable,
    Slowdown,
    NotCompatible,
}

impl Rating {
    pub const ALL: [Rating; 3] = [Rating::Playable, Rating::Slowdown, Rating::NotCompatible];

    pub fn label(self) -> &'static str {
        match self {
            Rating::Playable => "Playable",
            Rating::Slowdown => "Some slowdown",
            Rating::NotCompatible => "Not compatible",
        }
    }

    fn code(self) -> &'static str {
        match self {
            Rating::Playable => "playable",
            Rating::Slowdown => "slowdown",
            Rating::NotCompatible => "broken",
        }
    }

    fn from_code(s: &str) -> Option<Rating> {
        Rating::ALL.into_iter().find(|r| r.code() == s)
    }

    /// Read a rating the way community lists write them: words, stars,
    /// numbers (5 best) or emoji.
    pub fn parse(s: &str) -> Option<Rating> {
        let t = s.trim().to_lowercase();
        let n = norm(&t);
        if t.contains('✅') || t.contains('🟢') {
            return Some(Rating::Playable);
        }
        if t.contains('⚠') || t.contains('🟡') || t.contains('🟠') {
            return Some(Rating::Slowdown);
        }
        if t.contains('❌') || t.contains('🔴') || t.contains('⛔') {
            return Some(Rating::NotCompatible);
        }
        let stars = t.chars().filter(|c| *c == '★' || *c == '⭐').count();
        if stars > 0 {
            return Some(match stars {
                4.. => Rating::Playable,
                3 => Rating::Slowdown,
                _ => Rating::NotCompatible,
            });
        }
        match n.as_str() {
            "playable" | "perfect" | "great" | "good" | "works" | "working" | "yes" | "full"
            | "fullspeed" | "excellent" | "runs" | "runswell" | "ok" | "y" | "5" | "4" | "a"
            | "b" => Some(Rating::Playable),
            "slowdown" | "someslowdown" | "slow" | "minorissues" | "issues" | "mostly"
            | "mostlyplayable" | "playablewithissues" | "poor" | "fair" | "partial" | "meh"
            | "3" | "c" => Some(Rating::Slowdown),
            "notcompatible" | "broken" | "no" | "n" | "unplayable" | "doesntrun" | "doesnotrun"
            | "doesntwork" | "notworking" | "fails" | "crash" | "crashes" | "ingame" | "intro"
            | "menus" | "loadable" | "nothing" | "boots" | "black" | "blackscreen" | "2" | "1"
            | "0" | "d" | "f" => Some(Rating::NotCompatible),
            _ => None,
        }
    }
}

/// Where a rating came from.
pub const BY_YOU: &str = "you";

#[derive(Debug, Clone, PartialEq)]
pub struct Rated {
    pub rating: Rating,
    /// "you", or "list:<name>".
    pub source: String,
}

/// Every rating, by game then chip.
pub fn all_ratings(lib: &Library) -> Result<HashMap<i64, HashMap<String, Rated>>> {
    let mut st = lib
        .db
        .prepare("SELECT rom_id, chip, rating, source FROM rom_compat")?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    let mut out: HashMap<i64, HashMap<String, Rated>> = HashMap::new();
    for row in rows {
        let (id, chip, rating, source) = row?;
        if let Some(rating) = Rating::from_code(&rating) {
            out.entry(id)
                .or_default()
                .insert(chip, Rated { rating, source });
        }
    }
    Ok(out)
}

/// Ratings for one chip, by game.
pub fn ratings_for(lib: &Library, chip: &str) -> Result<HashMap<i64, Rated>> {
    let mut st = lib
        .db
        .prepare("SELECT rom_id, rating, source FROM rom_compat WHERE chip = ?1")?;
    let rows = st.query_map([chip], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut out = HashMap::new();
    for row in rows {
        let (id, rating, source) = row?;
        if let Some(rating) = Rating::from_code(&rating) {
            out.insert(id, Rated { rating, source });
        }
    }
    Ok(out)
}

/// Rate games by hand (None clears the rating). Hand ratings beat lists.
pub fn set_rating(lib: &Library, ids: &[i64], chip: &str, rating: Option<Rating>) -> Result<()> {
    let tx = lib.batch()?;
    for id in ids {
        match rating {
            Some(r) => lib.db.execute(
                "INSERT OR REPLACE INTO rom_compat VALUES (?1, ?2, ?3, ?4)",
                params![id, chip, r.code(), BY_YOU],
            )?,
            None => lib.db.execute(
                "DELETE FROM rom_compat WHERE rom_id = ?1 AND chip = ?2",
                params![id, chip],
            )?,
        };
    }
    tx.commit()
}

/// What a device makes of a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Rated(Rating),
    /// The system runs only in part and this game isn't rated yet.
    Untested,
    /// The chip doesn't run this system.
    Unsupported,
    /// The chip runs the whole system.
    Runs,
}

pub fn verdict(chip: &str, rom: &Rom, rated: Option<&Rated>) -> Verdict {
    match (rated, support(chip, &rom.system)) {
        (Some(r), _) => Verdict::Rated(r.rating),
        (None, Support::Full) => Verdict::Runs,
        (None, Support::Partial) => Verdict::Untested,
        (None, Support::None) => Verdict::Unsupported,
    }
}

/// Which games to put on a card for a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CardRule {
    /// Leave out games that won't run; include untested ones.
    #[default]
    LeaveOutBroken,
    /// Only games known to run: whole systems the device runs, and games
    /// rated Playable or Some slowdown.
    OnlyKnown,
    /// Only games that run well: as above, without Some slowdown.
    OnlyPlayable,
    /// Pay no attention to compatibility.
    Ignore,
}

impl CardRule {
    pub const ALL: [CardRule; 4] = [
        CardRule::LeaveOutBroken,
        CardRule::OnlyKnown,
        CardRule::OnlyPlayable,
        CardRule::Ignore,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CardRule::LeaveOutBroken => "Leave out games that won't run",
            CardRule::OnlyKnown => "Only games known to run",
            CardRule::OnlyPlayable => "Only games that run well",
            CardRule::Ignore => "Ignore compatibility",
        }
    }

    /// Why a game is left off, or None to keep it.
    pub fn reject(self, v: Verdict) -> Option<&'static str> {
        match (self, v) {
            (CardRule::Ignore, _) => None,
            (_, Verdict::Unsupported) => Some("the device can't run this system"),
            (_, Verdict::Rated(Rating::NotCompatible)) => Some("rated Not compatible"),
            (CardRule::OnlyKnown | CardRule::OnlyPlayable, Verdict::Untested) => {
                Some("not rated for this device yet")
            }
            (CardRule::OnlyPlayable, Verdict::Rated(Rating::Slowdown)) => {
                Some("rated Some slowdown")
            }
            _ => None,
        }
    }
}

// ------------------------------------------------------------------ lists

#[derive(Debug, Clone)]
pub struct List {
    pub name: String,
    /// Fetched again by "Find compatibility ratings".
    pub url: Option<String>,
    /// The chip ratings are for, when the list has no chip/device column.
    pub chip: Option<String>,
    pub rows: usize,
    pub updated: f64,
}

/// One rating read from a list.
#[derive(Debug, Clone, PartialEq)]
pub struct ListRow {
    pub system: Option<String>,
    pub title: Option<String>,
    pub crc: Option<String>,
    pub chip: String,
    pub rating: Rating,
}

/// Split CSV (or tab-separated) text into records, honouring quotes.
fn records(text: &str) -> Vec<Vec<String>> {
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().unwrap_or("");
    let sep = if first.matches('\t').count() > first.matches(',').count() {
        '\t'
    } else if first.matches(';').count() > first.matches(',').count() {
        ';'
    } else {
        ','
    };
    let mut out = vec![];
    let mut rec = vec![];
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => rec.push(std::mem::take(&mut field)),
            '\n' if !quoted => {
                rec.push(std::mem::take(&mut field));
                out.push(std::mem::take(&mut rec));
            }
            '\r' if !quoted => {}
            c => field.push(c),
        }
    }
    if !field.is_empty() || !rec.is_empty() {
        rec.push(field);
        out.push(rec);
    }
    out.retain(|r| r.iter().any(|f| !f.trim().is_empty()));
    out
}

/// Read a community list. Columns are found by their headings: a title
/// (title / game / name), a rating (rating / status / compatibility /
/// performance), and optionally a system, a CRC, and the chip or device.
/// Lists for one device can leave the chip out and give `default_chip`.
pub fn parse_list(text: &str, default_chip: Option<&str>) -> Result<Vec<ListRow>> {
    let recs = records(text);
    let Some(head) = recs.first() else {
        return Err(Error::Other("The list is empty.".into()));
    };
    let find = |names: &[&str]| {
        head.iter()
            .position(|h| names.iter().any(|n| norm(h) == *n))
            .or_else(|| {
                head.iter()
                    .position(|h| names.iter().any(|n| norm(h).contains(n)))
            })
    };
    let title = find(&["title", "game", "name", "gametitle", "gamename"]);
    let rating = find(&[
        "rating",
        "status",
        "compatibility",
        "performance",
        "playable",
        "works",
        "result",
    ]);
    let system = find(&["system", "platform", "console"]);
    let crc = find(&["crc", "crc32"]);
    let chip_col = find(&["chip", "chipset", "soc", "processor", "cpu"]);
    let device_col = find(&["device", "handheld", "model", "hardware"]);
    let (Some(rating), true) = (rating, title.is_some() || crc.is_some()) else {
        return Err(Error::Other(
            "Couldn't find the columns: the list needs a heading row with a title (or CRC) \
             column and a rating column."
                .into(),
        ));
    };
    if chip_col.is_none() && device_col.is_none() && default_chip.is_none() {
        return Err(Error::Other(
            "This list doesn't say which device it's for: choose the device it rates.".into(),
        ));
    }
    let get = |r: &Vec<String>, i: Option<usize>| {
        i.and_then(|i| r.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let mut out = vec![];
    for r in recs.iter().skip(1) {
        let Some(rt) = get(r, Some(rating)).and_then(|s| Rating::parse(&s)) else {
            continue;
        };
        let chip = get(r, chip_col)
            .and_then(|s| chip_from_name(&s))
            .or_else(|| get(r, device_col).and_then(|s| chip_from_name(&s)))
            .or(default_chip.and_then(|c| chip(c).map(|c| c.id)));
        let Some(chip) = chip else { continue };
        let row = ListRow {
            system: get(r, system),
            title: get(r, title),
            crc: get(r, crc).map(|c| c.trim_start_matches("0x").to_uppercase()),
            chip: chip.to_string(),
            rating: rt,
        };
        if row.title.is_some() || row.crc.is_some() {
            out.push(row);
        }
    }
    Ok(out)
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn lists(lib: &Library) -> Result<Vec<List>> {
    let mut st = lib.db.prepare(
        "SELECT name, url, chip, data, updated FROM compat_lists ORDER BY name COLLATE NOCASE",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, f64>(4)?,
        ))
    })?;
    let mut out = vec![];
    for row in rows {
        let (name, url, chip, data, updated) = row?;
        let rows = parse_list(&data, chip.as_deref())
            .map(|r| r.len())
            .unwrap_or(0);
        out.push(List {
            name,
            url,
            chip,
            rows,
            updated,
        });
    }
    Ok(out)
}

/// Add (or replace) a list and rate the library from it. Returns how many
/// ratings it holds.
pub fn add_list(
    lib: &Library,
    name: &str,
    url: Option<&str>,
    chip: Option<&str>,
    text: &str,
) -> Result<usize> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::Other("Give the list a name.".into()));
    }
    let rows = parse_list(text, chip)?;
    if rows.is_empty() {
        return Err(Error::Other(
            "No ratings found in the list: check it has a rating for each game.".into(),
        ));
    }
    lib.db.execute(
        "INSERT OR REPLACE INTO compat_lists VALUES (?1, ?2, ?3, ?4, ?5)",
        params![name, url, chip, text, now()],
    )?;
    Ok(rows.len())
}

pub fn remove_list(lib: &Library, name: &str) -> Result<()> {
    lib.db
        .execute("DELETE FROM compat_lists WHERE name = ?1", [name])?;
    lib.db.execute(
        "DELETE FROM rom_compat WHERE source = ?1",
        [format!("list:{name}")],
    )?;
    Ok(())
}

/// Download a list from a link. Google Sheets links are turned into their
/// CSV export.
pub fn fetch_list(fetch: &Fetcher, url: &str) -> Result<String> {
    let url = sheets_csv_url(url).unwrap_or_else(|| url.trim().to_string());
    match fetch(&url) {
        Ok(Some(bytes)) => {
            let text = String::from_utf8_lossy(&bytes).to_string();
            if text.trim_start().starts_with('<') {
                return Err(Error::Other(
                    "That link gives a web page, not a list. For a Google Sheet, share it so \
                     anyone with the link can view it."
                        .into(),
                ));
            }
            Ok(text)
        }
        Ok(None) => Err(Error::Other("Nothing found at that link.".into())),
        Err(e) => Err(Error::Other(format!("Couldn't download the list: {e}"))),
    }
}

/// `https://docs.google.com/spreadsheets/d/<id>/edit#gid=<gid>` → its CSV export.
fn sheets_csv_url(url: &str) -> Option<String> {
    let rest = url.split("docs.google.com/spreadsheets/d/").nth(1)?;
    let id = rest.split(['/', '?', '#']).next()?;
    if id.is_empty() {
        return None;
    }
    let gid = url
        .split("gid=")
        .nth(1)
        .map(|g| {
            g.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
        })
        .filter(|g| !g.is_empty());
    Some(match gid {
        Some(g) => format!("https://docs.google.com/spreadsheets/d/{id}/export?format=csv&gid={g}"),
        None => format!("https://docs.google.com/spreadsheets/d/{id}/export?format=csv"),
    })
}

#[derive(Debug, Clone, Default)]
pub struct ApplyReport {
    /// Ratings set from lists.
    pub rated: usize,
    /// Games with at least one rating from a list.
    pub games: usize,
    pub lists: usize,
    pub errors: Vec<String>,
}

/// Rate the library from every list. Hand ratings are never touched; list
/// ratings are rebuilt, so removed rows and lists stop counting.
pub fn apply_lists(lib: &Library) -> Result<ApplyReport> {
    let mut report = ApplyReport::default();
    let mut st = lib
        .db
        .prepare("SELECT name, chip, data FROM compat_lists ORDER BY updated")?;
    let lists: Vec<(String, Option<String>, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    drop(st);
    let roms = lib.active()?;
    let mut by_crc: HashMap<String, Vec<&Rom>> = HashMap::new();
    let mut by_key: HashMap<String, Vec<&Rom>> = HashMap::new();
    for r in &roms {
        if let Some(c) = &r.crc {
            by_crc.entry(c.to_uppercase()).or_default().push(r);
        }
        if !r.key.is_empty() {
            by_key.entry(r.key.clone()).or_default().push(r);
        }
    }
    let tx = lib.batch()?;
    lib.db
        .execute("DELETE FROM rom_compat WHERE source LIKE 'list:%'", [])?;
    let mut games = std::collections::HashSet::new();
    for (name, chip, data) in &lists {
        let rows = match parse_list(data, chip.as_deref()) {
            Ok(r) => r,
            Err(e) => {
                report.errors.push(format!("{name}: {e}"));
                continue;
            }
        };
        report.lists += 1;
        let source = format!("list:{name}");
        for row in rows {
            let sys = row
                .system
                .as_deref()
                .and_then(systems::from_folder_name)
                .map(|s| s.id);
            let mut hits: Vec<&Rom> = vec![];
            if let Some(c) = &row.crc {
                hits = by_crc.get(c).cloned().unwrap_or_default();
            }
            if hits.is_empty() {
                if let Some(t) = &row.title {
                    let key = naming::parse(t).key;
                    hits = by_key.get(&key).cloned().unwrap_or_default();
                }
            }
            for r in hits {
                if sys.is_some_and(|s| s != r.system) {
                    continue;
                }
                // Lists don't override a hand rating.
                let mine: Option<String> = lib
                    .db
                    .query_row(
                        "SELECT source FROM rom_compat WHERE rom_id = ?1 AND chip = ?2",
                        params![r.id, row.chip],
                        |x| x.get(0),
                    )
                    .optional()?;
                if mine.as_deref() == Some(BY_YOU) {
                    continue;
                }
                lib.db.execute(
                    "INSERT OR REPLACE INTO rom_compat VALUES (?1, ?2, ?3, ?4)",
                    params![r.id, row.chip, row.rating.code(), source],
                )?;
                report.rated += 1;
                games.insert(r.id);
            }
        }
    }
    tx.commit()?;
    report.games = games.len();
    Ok(report)
}

/// Download the lists that came from links again, then rate the library.
pub fn refresh_lists(lib: &Library, fetch: &Fetcher, rep: &dyn Reporter) -> Result<ApplyReport> {
    let linked: Vec<List> = lists(lib)?
        .into_iter()
        .filter(|l| l.url.is_some())
        .collect();
    let mut errors = vec![];
    for (i, l) in linked.iter().enumerate() {
        if rep.cancelled() {
            break;
        }
        rep.progress(i, linked.len(), &format!("Downloading {}…", l.name));
        let url = l.url.as_deref().unwrap_or_default();
        match fetch_list(fetch, url).and_then(|text| {
            parse_list(&text, l.chip.as_deref())?;
            Ok(text)
        }) {
            Ok(text) => {
                lib.db.execute(
                    "UPDATE compat_lists SET data = ?1, updated = ?2 WHERE name = ?3",
                    params![text, now(), l.name],
                )?;
            }
            Err(e) => errors.push(format!("{}: {e}", l.name)),
        }
    }
    rep.progress(linked.len(), linked.len().max(1), "Rating games…");
    let mut report = apply_lists(lib)?;
    report.errors.extend(errors);
    Ok(report)
}

/// Games played on a card for `chip` that have no rating yet there, in
/// systems the chip runs only in part: likely Playable.
pub fn suggestions_from_play(lib: &Library, chip: &str, played: &[i64]) -> Result<Vec<Rom>> {
    let rated = ratings_for(lib, chip)?;
    let mut out = vec![];
    for id in played {
        if rated.contains_key(id) {
            continue;
        }
        if let Ok(r) = lib.get(*id) {
            if r.status == "active" && support(chip, &r.system) == Support::Partial {
                out.push(r);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_from_names() {
        assert_eq!(chip_from_name("H700"), Some("h700"));
        assert_eq!(chip_from_name("Allwinner H700"), Some("h700"));
        assert_eq!(chip_from_name("Snapdragon 8 Gen 2"), Some("sd8g2"));
        assert_eq!(chip_from_name("RG35XX Plus"), Some("h700"));
        assert_eq!(chip_from_name("Retroid Pocket 5"), Some("sd865"));
        assert_eq!(chip_from_name("Miyoo Mini Plus"), Some("ssd202d"));
        assert_eq!(chip_from_name("AYN Thor"), Some("sd8g2"));
        assert_eq!(chip_from_name("Thor Lite"), Some("sd865"));
        assert_eq!(chip_from_name("RG Rotate"), Some("t618"));
        assert_eq!(chip_from_name("nonsense"), None);
        for d in DEVICES {
            assert!(chip(d.chip).is_some(), "{} has an unknown chip", d.id);
            for f in d.firmwares {
                assert!(crate::profiles::get(f).is_some(), "{}: no layout {f}", d.id);
            }
        }
    }

    #[test]
    fn system_support() {
        assert_eq!(support("ssd202d", "psx"), Support::Full);
        assert_eq!(support("ssd202d", "n64"), Support::None);
        assert_eq!(support("h700", "n64"), Support::Partial);
        assert_eq!(support("h700", "nds"), Support::Full);
        assert_eq!(support("h700", "ps2"), Support::None);
        assert_eq!(support("sd8g2", "ps2"), Support::Full);
        assert_eq!(support("sd865", "switch"), Support::Partial);
        assert_eq!(support("rk3566", "gba"), Support::Full);
    }

    #[test]
    fn ratings_as_lists_write_them() {
        for (s, r) in [
            ("Playable", Rating::Playable),
            ("Perfect", Rating::Playable),
            ("✅", Rating::Playable),
            ("Some slowdown", Rating::Slowdown),
            ("⚠️ minor", Rating::Slowdown),
            ("3", Rating::Slowdown),
            ("Not compatible", Rating::NotCompatible),
            ("Doesn't run", Rating::NotCompatible),
            ("★☆☆☆☆", Rating::NotCompatible),
        ] {
            assert_eq!(Rating::parse(s), Some(r), "{s}");
        }
        assert_eq!(Rating::parse("untested"), None);
    }

    #[test]
    fn lists_by_heading() {
        let csv = "Game,Platform,Device,Status\n\
                   Super Mario 64,N64,RG35XX Plus,Playable\n\
                   \"Zelda, The - Ocarina of Time\",N64,RG35XX H,Some slowdown\n\
                   Conker's Bad Fur Day,N64,Miyoo Flip,No\n\
                   Unknown Thing,N64,Toaster,Playable\n";
        let rows = parse_list(csv, None).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows[1].title.as_deref(),
            Some("Zelda, The - Ocarina of Time")
        );
        assert_eq!(rows[1].chip, "h700");
        assert_eq!(rows[2].chip, "rk3566");
        // A one-device list without a device column.
        let one = "Title\tWorks\nMario Kart 64\tyes\n";
        assert!(parse_list(one, None).is_err());
        assert_eq!(parse_list(one, Some("h700")).unwrap()[0].chip, "h700");
    }

    #[test]
    fn sheets_links() {
        assert_eq!(
            sheets_csv_url("https://docs.google.com/spreadsheets/d/AbC123/edit#gid=42").unwrap(),
            "https://docs.google.com/spreadsheets/d/AbC123/export?format=csv&gid=42"
        );
        assert!(sheets_csv_url("https://example.com/list.csv").is_none());
    }

    #[test]
    fn card_rules() {
        let untested = Verdict::Untested;
        assert_eq!(CardRule::LeaveOutBroken.reject(untested), None);
        assert!(CardRule::OnlyKnown.reject(untested).is_some());
        assert!(CardRule::LeaveOutBroken
            .reject(Verdict::Rated(Rating::NotCompatible))
            .is_some());
        assert!(CardRule::OnlyPlayable
            .reject(Verdict::Rated(Rating::Slowdown))
            .is_some());
        assert_eq!(CardRule::Ignore.reject(Verdict::Unsupported), None);
        assert!(CardRule::LeaveOutBroken
            .reject(Verdict::Unsupported)
            .is_some());
    }
}
