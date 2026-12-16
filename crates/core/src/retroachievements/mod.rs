//! RetroAchievements: which games in the library earn achievements.
//!
//! RetroAchievements recognises a game by a fingerprint of the file (see
//! [`hash`]). Each system's list of games, with the fingerprints of every
//! version that works, comes from the site's web API using the user's own
//! API key. Lists are kept in the library's cache for a week, as the API
//! asks, so a check of a big library costs one request per system.
//!
//! A game is then one of:
//! * **Has achievements**: its fingerprint is on the list.
//! * **Other version**: not this file, but a game with the same name has
//!   achievements, so a different dump (region, revision) would earn them.
//! * **None**: nothing on RetroAchievements for it.
//! * **Can't check**: a system or file kind the fingerprints don't cover.

pub mod hash;

use crate::http::Fetcher;
use crate::library::{Library, Rom};
use crate::progress::Reporter;
use crate::{metadata, naming, Error, Result};
use rayon::prelude::*;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const API: &str = "https://retroachievements.org/API/";

/// Game lists older than this are fetched again.
pub const LIST_MAX_AGE: f64 = 7.0 * 86400.0;

/// Where to get an API key, shown next to the key field.
pub const KEY_URL: &str = "https://retroachievements.org/settings";

/// RetroAchievements console ids for a system (from rcheevos' rc_consoles.h).
/// Empty when the site has no achievements for it.
pub fn consoles(system: &str) -> &'static [u32] {
    match system {
        "genesis" => &[1],
        "n64" => &[2],
        "snes" | "satellaview" | "sufami" => &[3],
        "gb" => &[4],
        "gba" => &[5],
        "gbc" => &[6],
        "nes" => &[7],
        // Disk System games were listed with the NES before they got their own console.
        "fds" => &[81, 7],
        "pcengine" | "supergrafx" => &[8],
        "segacd" => &[9],
        "sega32x" => &[10],
        "mastersystem" => &[11],
        "psx" => &[12],
        "atarilynx" => &[13],
        "ngp" | "ngpc" => &[14],
        "gamegear" => &[15],
        "atarijaguar" => &[17],
        "nds" => &[18],
        "ps2" => &[21],
        "odyssey2" | "videopac" => &[23],
        "pokemini" => &[24],
        "atari2600" => &[25],
        "arcade" | "mame" | "cps1" | "cps2" | "cps3" | "neogeo" => &[27],
        "virtualboy" => &[28],
        "msx" | "msx2" => &[29],
        "c64" => &[30],
        "zx81" => &[31],
        "oric" => &[32],
        "sg1000" => &[33],
        "vic20" => &[34],
        "amiga" => &[35],
        "atarist" => &[36],
        "amstradcpc" => &[37],
        "apple2" => &[38],
        "saturn" => &[39],
        "psp" => &[41],
        "colecovision" => &[44],
        "intellivision" => &[45],
        "vectrex" => &[46],
        "pc88" => &[47],
        "pc98" => &[48],
        "atari5200" => &[50],
        "atari7800" => &[51],
        "x68000" => &[52],
        "wonderswan" | "wonderswancolor" => &[53],
        "scv" => &[55],
        "channelf" => &[57],
        "zxspectrum" => &[59],
        "gameandwatch" => &[60],
        "supervision" => &[63],
        "x1" => &[64],
        "tic80" => &[65],
        "moto" => &[66],
        "megaduck" => &[69],
        "arduboy" => &[71],
        "wasm4" => &[72],
        "arcadia" => &[73],
        "uzebox" => &[80],
        _ => &[],
    }
}

/// Can games of this system be checked at all?
pub fn checkable(system: &str) -> bool {
    !consoles(system).is_empty() && hash::algorithm(system).is_some()
}

/// One game on RetroAchievements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RaGame {
    #[serde(rename = "ID")]
    pub id: u32,
    #[serde(rename = "Title")]
    pub title: String,
    #[serde(rename = "NumAchievements", default)]
    pub achievements: u32,
    #[serde(rename = "Points", default)]
    pub points: u32,
    #[serde(rename = "Hashes", default)]
    pub hashes: Vec<String>,
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn cache_path(lib: &Library, console: u32) -> PathBuf {
    metadata::cache_dir(lib)
        .join("retroachievements")
        .join(format!("{console}.json"))
}

/// Read the API's answer: a list of games, or an error message.
fn parse_list(body: &[u8]) -> std::result::Result<Vec<RaGame>, String> {
    if let Ok(list) = serde_json::from_slice::<Vec<RaGame>>(body) {
        return Ok(list);
    }
    let v: serde_json::Value = serde_json::from_slice(body)
        .map_err(|_| "RetroAchievements sent something unexpected".to_string())?;
    let msg = ["Error", "error", "message"]
        .iter()
        .find_map(|k| v.get(k).and_then(|m| m.as_str()))
        .unwrap_or("RetroAchievements sent something unexpected");
    Err(msg.to_string())
}

/// What went wrong talking to RetroAchievements, in words for the user.
/// Never includes the request address, which carries the key.
fn explain(e: &crate::http::HttpError) -> String {
    match e {
        crate::http::HttpError::Status(401 | 403) => {
            "RetroAchievements didn't accept the API key; check it in Settings".into()
        }
        crate::http::HttpError::Status(429) => {
            "RetroAchievements asked us to slow down; try again in a few minutes".into()
        }
        other => format!("Couldn't reach RetroAchievements ({other})"),
    }
}

/// The games (with achievements) for one console, from the cache when it's
/// fresh, else from the API. A stale cache is used, with a warning, when
/// the site can't be reached.
pub fn game_list(
    lib: &Library,
    fetch: &Fetcher,
    key: &str,
    console: u32,
    warnings: &mut Vec<String>,
) -> Result<Vec<RaGame>> {
    let path = cache_path(lib, console);
    let cached = fs::read(&path).ok().and_then(|b| parse_list(&b).ok());
    let age = fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| now() - d.as_secs_f64())
        .unwrap_or(f64::INFINITY);
    if let Some(list) = &cached {
        if age < LIST_MAX_AGE {
            return Ok(list.clone());
        }
    }
    if key.trim().is_empty() {
        return match cached {
            Some(list) => Ok(list),
            None => Err(Error::Other(
                "Add your RetroAchievements API key in Settings first".into(),
            )),
        };
    }
    let enc = |s: &str| {
        percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
    };
    let url = format!(
        "{API}API_GetGameList.php?i={console}&h=1&f=1&y={}",
        enc(key.trim())
    );
    let fetched = match fetch(&url) {
        Ok(Some(body)) => parse_list(&body).map(|l| (l, body)),
        Ok(None) => Err("RetroAchievements has no list for this system".to_string()),
        Err(e) => Err(explain(&e)),
    };
    match fetched {
        Ok((list, body)) => {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            let tmp = path.with_extension("json.partial");
            fs::write(&tmp, &body)?;
            fs::rename(&tmp, &path)?;
            Ok(list)
        }
        Err(msg) => match cached {
            Some(list) => {
                warnings.push(format!(
                    "{msg}; using the list from {}",
                    crate::utc_date(now() - age)
                ));
                Ok(list)
            }
            None => Err(Error::Other(msg)),
        },
    }
}

/// Where a game stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Status {
    /// This file earns achievements.
    Yes,
    /// Another version of the game does.
    OtherVersion,
    /// Nothing on RetroAchievements for it.
    No,
    /// Couldn't be fingerprinted (system, file kind, unreadable file).
    CantCheck,
}

impl Status {
    fn code(self) -> &'static str {
        match self {
            Status::Yes => "yes",
            Status::OtherVersion => "other",
            Status::No => "no",
            Status::CantCheck => "cant",
        }
    }

    fn from_code(s: &str) -> Option<Status> {
        Some(match s {
            "yes" => Status::Yes,
            "other" => Status::OtherVersion,
            "no" => Status::No,
            "cant" => Status::CantCheck,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Status::Yes => "Has achievements",
            Status::OtherVersion => "Another version has achievements",
            Status::No => "No achievements",
            Status::CantCheck => "Can't check",
        }
    }
}

/// What the library knows about one game.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub status: Status,
    pub game_id: Option<u32>,
    /// The game's name on RetroAchievements.
    pub ra_title: Option<String>,
    pub achievements: u32,
    pub points: u32,
    /// Why it couldn't be checked.
    pub note: Option<String>,
}

impl Entry {
    /// The game's page on RetroAchievements.
    pub fn url(&self) -> Option<String> {
        self.game_id
            .map(|id| format!("https://retroachievements.org/game/{id}"))
    }
}

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS rom_ra (
    rom_id INTEGER PRIMARY KEY REFERENCES roms(id) ON DELETE CASCADE,
    hash TEXT,
    size INTEGER NOT NULL,
    status TEXT NOT NULL,
    game_id INTEGER,
    ra_title TEXT,
    achievements INTEGER NOT NULL DEFAULT 0,
    points INTEGER NOT NULL DEFAULT 0,
    note TEXT,
    checked REAL NOT NULL
);";

/// Everything the last check found, by ROM id.
pub fn entries(lib: &Library) -> Result<HashMap<i64, Entry>> {
    let mut st = lib.db.prepare(
        "SELECT rom_id, status, game_id, ra_title, achievements, points, note FROM rom_ra",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<i64>>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, Option<String>>(6)?,
        ))
    })?;
    let mut out = HashMap::new();
    for row in rows {
        let (id, status, game_id, ra_title, ach, pts, note) = row?;
        if let Some(status) = Status::from_code(&status) {
            out.insert(
                id,
                Entry {
                    status,
                    game_id: game_id.map(|g| g as u32),
                    ra_title,
                    achievements: ach as u32,
                    points: pts as u32,
                    note,
                },
            );
        }
    }
    Ok(out)
}

/// The fingerprints already worked out, by ROM id, with the size they were
/// worked out for.
fn known_hashes(lib: &Library) -> Result<HashMap<i64, (String, u64)>> {
    let mut st = lib
        .db
        .prepare("SELECT rom_id, hash, size FROM rom_ra WHERE hash IS NOT NULL")?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    let mut out = HashMap::new();
    for row in rows {
        let (id, h, size) = row?;
        out.insert(id, (h, size as u64));
    }
    Ok(out)
}

/// A name to compare across naming styles: "Legend of Zelda, The - A Link
/// to the Past" and "The Legend of Zelda: A Link to the Past" match.
pub fn name_key(title: &str) -> String {
    let mut t = title.to_lowercase();
    for art in ["the", "a", "an"] {
        for sep in [" - ", ": ", " ("] {
            let pat = format!(", {art}{sep}");
            if let Some(i) = t.find(&pat) {
                t = format!("{art} {}{}", &t[..i], &t[i + pat.len() - sep.len()..]);
            }
        }
        let tail = format!(", {art}");
        if t.ends_with(&tail) {
            t = format!("{art} {}", &t[..t.len() - tail.len()]);
        }
    }
    naming::title_key(&t.replace(": ", " - "))
}

/// RetroAchievements titles that are not the plain game: hacks, homebrew,
/// demos, prototypes ("~Hack~ …") and subsets ("… [Subset - Bonus]").
fn is_special(title: &str) -> bool {
    title.starts_with('~') || title.contains("[Subset")
}

/// What a check found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CheckReport {
    pub checked: usize,
    pub yes: usize,
    pub other_version: usize,
    pub no: usize,
    pub cant_check: usize,
    /// Systems whose list couldn't be had, and why.
    pub failed_systems: BTreeMap<String, String>,
    pub warnings: Vec<String>,
    pub cancelled: bool,
}

impl CheckReport {
    pub fn summary(&self) -> String {
        let mut s = format!(
            "Checked {} games: {} have achievements, {} could with another version, {} have none",
            self.checked, self.yes, self.other_version, self.no
        );
        if self.cant_check > 0 {
            s += &format!(", {} couldn't be checked", self.cant_check);
        }
        if !self.failed_systems.is_empty() {
            s += &format!(". {} systems were skipped", self.failed_systems.len());
        }
        if self.cancelled {
            s += " (stopped early)";
        }
        s
    }
}

/// Lookup tables for one system's lists.
#[derive(Default)]
struct Lists {
    by_hash: HashMap<String, RaGame>,
    by_name: HashMap<String, RaGame>,
}

impl Lists {
    fn add(&mut self, games: Vec<RaGame>) {
        for g in games {
            if g.achievements == 0 {
                continue;
            }
            for h in &g.hashes {
                self.by_hash
                    .entry(h.to_ascii_lowercase())
                    .or_insert_with(|| g.clone());
            }
            if !is_special(&g.title) {
                self.by_name.entry(name_key(&g.title)).or_insert(g);
            }
        }
    }
}

/// The names to try for a game: its title, and an arcade set's full name.
fn names_for(rom: &Rom) -> Vec<String> {
    let mut v = vec![name_key(&rom.title)];
    if let Some(a) = &rom.alt_name {
        v.push(name_key(&naming::strip_disc(a)));
        // "Street Fighter II: The World Warrior (World 910522)" -> without the brackets.
        if let Some(i) = a.find(" (") {
            v.push(name_key(&a[..i]));
        }
    }
    v.retain(|k| !k.is_empty());
    v
}

/// Fingerprint the games of `systems` (all checkable systems when empty)
/// and look them up. Fingerprints are kept, so a second check only reads
/// games that are new or changed.
pub fn check_library(
    lib: &Library,
    fetch: &Fetcher,
    key: &str,
    systems: &[String],
    rep: &dyn Reporter,
) -> Result<CheckReport> {
    let mut report = CheckReport::default();
    let roms: Vec<Rom> = lib
        .active()?
        .into_iter()
        .filter(|r| systems.is_empty() || systems.contains(&r.system))
        .filter(|r| !consoles(&r.system).is_empty())
        .collect();
    let mut by_system: BTreeMap<String, Vec<Rom>> = BTreeMap::new();
    for r in roms {
        by_system.entry(r.system.clone()).or_default().push(r);
    }

    // One list (or two) per system.
    let mut lists: HashMap<String, Lists> = HashMap::new();
    let total_lists = by_system.len();
    for (i, system) in by_system.keys().enumerate() {
        if rep.cancelled() {
            report.cancelled = true;
            return Ok(report);
        }
        rep.progress(i, total_lists, &format!("Getting the {system} list"));
        if hash::algorithm(system).is_none() {
            continue;
        }
        let mut l = Lists::default();
        let mut failed = None;
        for &c in consoles(system) {
            match game_list(lib, fetch, key, c, &mut report.warnings) {
                Ok(games) => l.add(games),
                Err(e) => failed = Some(e.to_string()),
            }
        }
        if l.by_hash.is_empty() {
            if let Some(why) = failed {
                // A wrong key fails every system the same way: stop at once.
                if why.contains("API key") {
                    return Err(Error::Other(why));
                }
                rep.log(format!("{system}: {why}"));
                report.failed_systems.insert(system.clone(), why);
                continue;
            }
        }
        lists.insert(system.clone(), l);
    }

    // Fingerprint what's new or changed, several at a time.
    let known = known_hashes(lib)?;
    let todo: Vec<&Rom> = by_system
        .iter()
        .filter(|(s, _)| lists.contains_key(*s) || hash::algorithm(s).is_none())
        .flat_map(|(_, v)| v)
        .collect();
    let total = todo.len();
    let done = std::sync::atomic::AtomicUsize::new(0);
    let root = lib.root.clone();
    let results: Vec<(i64, std::result::Result<String, hash::HashError>)> = todo
        .par_iter()
        .map(|rom| {
            if rep.cancelled() {
                return (rom.id, Err(hash::HashError::Bad("stopped".into())));
            }
            let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if n.is_multiple_of(25) {
                rep.progress(n, total, rom.display_name());
            }
            let r = match known.get(&rom.id) {
                Some((h, size)) if *size == rom.total_size => Ok(h.clone()),
                _ => hash::hash_file(&rom.system, &root.join(&rom.path)),
            };
            (rom.id, r)
        })
        .collect();
    if rep.cancelled() {
        report.cancelled = true;
        return Ok(report);
    }
    let rom_of: HashMap<i64, &Rom> = todo.iter().map(|r| (r.id, *r)).collect();

    let t = now();
    lib.begin()?;
    let write = (|| -> Result<()> {
        for (id, res) in &results {
            let rom = rom_of[id];
            let (hash, entry) = match res {
                Ok(h) => {
                    let l = &lists[&rom.system];
                    let entry = if let Some(g) = l.by_hash.get(h) {
                        found(Status::Yes, g)
                    } else if let Some(g) = names_for(rom).iter().find_map(|k| l.by_name.get(k)) {
                        found(Status::OtherVersion, g)
                    } else {
                        Entry {
                            status: Status::No,
                            game_id: None,
                            ra_title: None,
                            achievements: 0,
                            points: 0,
                            note: None,
                        }
                    };
                    (Some(h.clone()), entry)
                }
                Err(e) => (
                    None,
                    Entry {
                        status: Status::CantCheck,
                        game_id: None,
                        ra_title: None,
                        achievements: 0,
                        points: 0,
                        note: Some(e.to_string()),
                    },
                ),
            };
            match entry.status {
                Status::Yes => report.yes += 1,
                Status::OtherVersion => report.other_version += 1,
                Status::No => report.no += 1,
                Status::CantCheck => report.cant_check += 1,
            }
            report.checked += 1;
            lib.db.execute(
                "INSERT OR REPLACE INTO rom_ra VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    id,
                    hash,
                    rom.total_size as i64,
                    entry.status.code(),
                    entry.game_id,
                    entry.ra_title,
                    entry.achievements,
                    entry.points,
                    entry.note,
                    t
                ],
            )?;
        }
        Ok(())
    })();
    match write {
        Ok(()) => lib.commit()?,
        Err(e) => {
            let _ = lib.db.execute_batch("ROLLBACK");
            return Err(e);
        }
    }
    rep.progress(total, total, "Done");
    Ok(report)
}

fn found(status: Status, g: &RaGame) -> Entry {
    Entry {
        status,
        game_id: Some(g.id),
        ra_title: Some(g.title.clone()),
        achievements: g.achievements,
        points: g.points,
        note: None,
    }
}

/// How many games are in each state, from the last check.
pub fn counts(lib: &Library) -> Result<BTreeMap<&'static str, usize>> {
    let mut out = BTreeMap::new();
    let mut st = lib.db.prepare(
        "SELECT a.status, COUNT(*) FROM rom_ra a JOIN roms r ON r.id = a.rom_id \
         WHERE r.status = 'active' GROUP BY a.status",
    )?;
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (s, n) = row?;
        if let Some(s) = Status::from_code(&s) {
            out.insert(s.code(), n as usize);
        }
    }
    Ok(out)
}

/// Active games that miss out: another version has achievements.
pub fn other_versions(lib: &Library) -> Result<Vec<(Rom, Entry)>> {
    let e = entries(lib)?;
    Ok(lib
        .active()?
        .into_iter()
        .filter_map(|r| {
            let en = e.get(&r.id)?;
            (en.status == Status::OtherVersion).then(|| (r, en.clone()))
        })
        .collect())
}

/// Active games never checked, among the systems that can be.
pub fn unchecked_count(lib: &Library) -> Result<usize> {
    let e = entries(lib)?;
    Ok(lib
        .active()?
        .iter()
        .filter(|r| checkable(&r.system) && !e.contains_key(&r.id))
        .count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_across_styles() {
        assert_eq!(
            name_key("Legend of Zelda, The - A Link to the Past"),
            name_key("The Legend of Zelda: A Link to the Past")
        );
        assert_eq!(
            name_key("Adventures of Batman & Robin, The"),
            name_key("The Adventures of Batman and Robin")
        );
        assert_ne!(
            name_key("Sonic the Hedgehog"),
            name_key("Sonic the Hedgehog 2")
        );
    }

    #[test]
    fn api_errors_are_read() {
        assert_eq!(
            parse_list(br#"{"Error":"Invalid API Key"}"#),
            Err("Invalid API Key".to_string())
        );
        let l = parse_list(
            br#"[{"Title":"Pac-Man","ID":1,"ConsoleID":7,"NumAchievements":20,"Points":100,"Hashes":["ABC"]}]"#,
        )
        .unwrap();
        assert_eq!(l[0].achievements, 20);
        assert_eq!(l[0].hashes, vec!["ABC"]);
    }

    #[test]
    fn every_listed_system_exists() {
        for s in crate::systems::SYSTEMS {
            let _ = consoles(s.id);
        }
        for id in ["fds", "psx", "arcade", "gbc"] {
            assert!(crate::systems::get(id).is_some(), "{id}");
            assert!(checkable(id), "{id}");
        }
        assert!(!checkable("dreamcast"));
        assert!(!checkable("switch"));
    }
}
