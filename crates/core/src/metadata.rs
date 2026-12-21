//! Name lists from libretro-database, downloaded once and cached:
//!
//! * arcade: MAME / FBNeo short name ("sf2") -> full name
//!   ("Street Fighter II - The World Warrior (World 910522)");
//! * ScummVM: game title -> ScummVM game ID ("monkey2").

use crate::folder_games;
use crate::http::Fetcher;
use crate::library::Library;
use crate::naming::title_key;
use crate::progress::Reporter;
use crate::{systems, Result};
use regex::Regex;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const DB: &str = "https://raw.githubusercontent.com/libretro/libretro-database/master";
const ARCADE_DATS: &[&str] = &[
    "metadat/fbneo-split/FBNeo%20-%20Arcade%20Games.dat",
    "metadat/mame/MAME.dat",
];
const SCUMMVM_DAT: &str = "dat/ScummVM.dat";
const MAX_AGE: Duration = Duration::from_secs(60 * 86400);

pub fn cache_dir(lib: &Library) -> PathBuf {
    lib.root.join("media").join(".cache")
}

/// (full name, short name) pairs from a clrmamepro DAT of zipped sets.
pub fn parse_arcade_dat(text: &str) -> Vec<(String, String)> {
    let re =
        Regex::new(r#"(?s)game \(\s*name "((?:[^"\\]|\\.)*)".*?rom \( name "?([^"\s]+)\.zip"?"#)
            .unwrap();
    re.captures_iter(text)
        .map(|c| (c[1].replace("\\\"", "\""), c[2].to_lowercase()))
        .collect()
}

/// (title, game id) pairs from libretro's ScummVM DAT.
pub fn parse_scummvm_dat(text: &str) -> Vec<(String, String)> {
    let re = Regex::new(r#"(?s)game \(\s*name "((?:[^"\\]|\\.)*)".*?code "([^"]+)""#).unwrap();
    re.captures_iter(text)
        .map(|c| (c[1].to_string(), c[2].to_string()))
        .collect()
}

fn fresh(p: &Path) -> bool {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < MAX_AGE)
}

fn load_or_fetch(
    cache: &Path,
    file: &str,
    urls: &[&str],
    fetch: &Fetcher,
    parse: fn(&str) -> Vec<(String, String)>,
    key: fn(&(String, String)) -> String,
    value: fn(&(String, String)) -> String,
) -> Option<HashMap<String, String>> {
    let path = cache.join(file);
    if fresh(&path) {
        if let Some(m) = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
        {
            return Some(m);
        }
    }
    let mut map: HashMap<String, String> = HashMap::new();
    let mut any = false;
    for u in urls {
        if let Ok(Some(body)) = fetch(&format!("{DB}/{u}")) {
            any = true;
            for pair in parse(&String::from_utf8_lossy(&body)) {
                map.entry(key(&pair)).or_insert_with(|| value(&pair)); // first list wins
            }
        }
    }
    if !any || map.is_empty() {
        // Offline, or a download cut short: fall back to a stale cache if
        // there is one, and don't save an empty list for weeks.
        return fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
    }
    let _ = fs::create_dir_all(cache);
    let _ = fs::write(&path, serde_json::to_vec(&map).unwrap());
    Some(map)
}

/// Arcade short name -> full name.
pub fn arcade_names(cache: &Path, fetch: &Fetcher) -> Option<HashMap<String, String>> {
    load_or_fetch(
        cache,
        "arcade-names.json",
        ARCADE_DATS,
        fetch,
        parse_arcade_dat,
        |p| p.1.clone(),
        |p| p.0.clone(),
    )
}

/// title_key(ScummVM title) -> game id.
pub fn scummvm_ids(cache: &Path, fetch: &Fetcher) -> Option<HashMap<String, String>> {
    load_or_fetch(
        cache,
        "scummvm-ids.json",
        &[SCUMMVM_DAT],
        fetch,
        parse_scummvm_dat,
        |p| title_key(p.0.trim_start_matches('_')),
        |p| p.1.clone(),
    )
}

/// Guess a ScummVM ID from a folder's title.
pub fn guess_scummvm_id(ids: &HashMap<String, String>, title: &str) -> Option<String> {
    let parsed = crate::naming::parse(title);
    ids.get(&parsed.key).cloned()
}

/// Fill in arcade full names and missing ScummVM IDs for library games,
/// downloading the name lists if needed. Network problems are logged, not fatal.
pub fn enrich(lib: &Library, fetch: &Fetcher, rep: &dyn Reporter) -> Result<()> {
    let roms = lib.active()?;
    let arcade = roms
        .iter()
        .any(|r| systems::is_arcade(&r.system) && r.alt_name.is_none());
    let scumm: Vec<_> = roms
        .iter()
        .filter(|r| r.system == "scummvm")
        .filter(|r| {
            let p = lib.abspath(&r.path);
            p.is_dir() && folder_games::scummvm_id(&p).is_none()
        })
        .collect();
    if arcade {
        fill_arcade_names(lib, fetch, rep)?;
    }
    if !scumm.is_empty() {
        identify_scummvm(lib, Some(fetch), rep)?;
    }
    // A missing genre list mustn't fail an import.
    if let Err(e) = enrich_genres(lib, fetch, rep) {
        rep.log(e.to_string());
    }
    Ok(())
}

/// Give arcade games without one their full name ("1943kai" -> "1943 Kai:
/// Midway Kaisen (Japan)"), downloading the name list if needed. A copy
/// number on the set name ("1943kai (2)") doesn't stop the match. Returns
/// how many were named; a failed download is logged, not an error.
pub fn fill_arcade_names(lib: &Library, fetch: &Fetcher, rep: &dyn Reporter) -> Result<usize> {
    let arcade: Vec<_> = lib
        .active()?
        .into_iter()
        .filter(|r| systems::is_arcade(&r.system) && r.alt_name.is_none())
        .collect();
    if arcade.is_empty() {
        return Ok(0);
    }
    rep.progress(0, 0, "Fetching arcade game names…");
    let Some(names) = arcade_names(&cache_dir(lib), fetch) else {
        rep.log(
            "Couldn't download the arcade name list; arcade games keep their short names.".into(),
        );
        return Ok(0);
    };
    let mut n = 0;
    for r in &arcade {
        let base = crate::naming::strip_copy_number(&r.stem);
        let full = names
            .get(&r.stem.to_lowercase())
            .or_else(|| base.and_then(|b| names.get(&b.to_lowercase())));
        if let Some(full) = full {
            lib.set_alt_name(r.id, full)?;
            n += 1;
        }
    }
    rep.log(format!("Named {n} of {} arcade sets.", arcade.len()));
    Ok(n)
}

// ------------------------------------------------------------------ genres

/// Genres from a libretro genre DAT, by CRC and by game name.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct GenreMap {
    /// Lower-case CRC -> genre.
    pub crc: HashMap<String, String>,
    /// Lower-case game name ("3 ninjas kick back (usa)") -> genre.
    pub name: HashMap<String, String>,
    /// Title key ("3ninjaskickback") -> genre, built after loading: matches
    /// names without region tags or with different capitals.
    #[serde(skip)]
    pub key: HashMap<String, String>,
}

impl GenreMap {
    pub fn with_keys(mut self) -> Self {
        for (n, g) in &self.name {
            let k = crate::naming::parse(n).key;
            if !k.is_empty() {
                self.key.entry(k).or_insert_with(|| g.clone());
            }
        }
        self
    }

    pub fn get(&self, crcs: &[String], names: &[&str]) -> Option<&String> {
        if let Some(g) = crcs.iter().find_map(|c| self.crc.get(c)) {
            return Some(g);
        }
        if let Some(g) = names.iter().find_map(|n| self.name.get(&n.to_lowercase())) {
            return Some(g);
        }
        // By title alone, then without "003 - " style list numbering.
        names.iter().find_map(|n| {
            let by_key = |s: &str| {
                let k = crate::naming::parse(s).key;
                (!k.is_empty()).then(|| self.key.get(&k)).flatten()
            };
            by_key(n).or_else(|| crate::dats::strip_numbering(n).and_then(|s| by_key(&s)))
        })
    }
}

/// Read a libretro genre DAT.
pub fn parse_genre_dat(text: &str) -> GenreMap {
    let genre = Regex::new(r#"\n\s*genre "([^"]+)""#).unwrap();
    let name = Regex::new(r#"\n\s*(?:comment|name) "([^"]+)""#).unwrap();
    let crc = Regex::new(r#"crc ([0-9A-Fa-f]{8})"#).unwrap();
    let mut out = GenreMap::default();
    let text = format!("\n{text}");
    for block in text.split("\ngame (").skip(1) {
        let block = format!("\n{block}");
        let Some(g) = genre.captures(&block) else {
            continue;
        };
        let g = g[1].to_string();
        for c in crc.captures_iter(&block) {
            out.crc
                .entry(c[1].to_lowercase())
                .or_insert_with(|| g.clone());
        }
        for n in name.captures_iter(&block) {
            out.name
                .entry(n[1].to_lowercase())
                .or_insert_with(|| g.clone());
        }
    }
    out
}

/// Arcade categories from catver.ini, by set name: "Shooter / Flying
/// Vertical" becomes "Shooter", and the "* Mature *" marks come off.
pub fn parse_catver(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut in_cat = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_cat = line.eq_ignore_ascii_case("[Category]");
            continue;
        }
        if !in_cat || line.starts_with(';') {
            continue;
        }
        let Some((set, cat)) = line.split_once('=') else {
            continue;
        };
        let cat = cat.replace("* Mature *", "");
        let main = cat.split(" / ").next().unwrap_or("").trim();
        if !main.is_empty() {
            out.insert(set.trim().to_lowercase(), main.to_string());
        }
    }
    out
}

const CATVER: &str =
    "https://raw.githubusercontent.com/AntoPISA/MAME_SupportFiles/main/catver.ini/catver.ini";

fn genre_url(system: &str) -> Option<String> {
    let s = systems::get(system)?;
    if s.disc_based || systems::is_arcade(system) || systems::folder_games(system) {
        return None;
    }
    let enc =
        percent_encoding::utf8_percent_encode(s.libretro?, percent_encoding::NON_ALPHANUMERIC);
    Some(format!("{DB}/metadat/genre/{enc}.dat"))
}

/// Lists that can come back empty from a bad download.
trait IsEmpty {
    fn is_empty(&self) -> bool;
}

impl<K, V> IsEmpty for HashMap<K, V> {
    fn is_empty(&self) -> bool {
        HashMap::is_empty(self)
    }
}

impl IsEmpty for GenreMap {
    fn is_empty(&self) -> bool {
        self.crc.is_empty() && self.name.is_empty()
    }
}

/// Download (or read from the cache) a list, parsed. Falls back to an old
/// cached copy when the download fails. Ok(None): there is no such list.
fn cached<T: serde::Serialize + serde::de::DeserializeOwned + IsEmpty>(
    path: &Path,
    url: &str,
    fetch: &Fetcher,
    parse: impl Fn(&str) -> T,
) -> std::result::Result<Option<T>, String> {
    let read = || {
        fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
    };
    if fresh(path) {
        if let Some(m) = read() {
            return Ok(Some(m));
        }
    }
    match fetch(url) {
        Ok(Some(body)) => {
            let map = parse(&String::from_utf8_lossy(&body));
            if map.is_empty() {
                // Cut short, or not the list: keep any older copy, and
                // don't save this one, so the next run tries again.
                return Ok(Some(read().unwrap_or(map)));
            }
            let _ = fs::create_dir_all(path.parent().unwrap());
            let _ = fs::write(path, serde_json::to_vec(&map).unwrap());
            Ok(Some(map))
        }
        Ok(None) => Ok(None),
        Err(e) => read().map(Some).ok_or_else(|| e.to_string()),
    }
}

fn genre_map(
    cache: &Path,
    system: &str,
    fetch: &Fetcher,
) -> std::result::Result<Option<GenreMap>, String> {
    let Some(url) = genre_url(system) else {
        return Ok(None);
    };
    let path = cache.join("genre").join(format!("{system}.v2.json"));
    let map = cached(&path, &url, fetch, parse_genre_dat).or_else(|e| {
        // An older app's copy: by checksum only, but better than nothing.
        let old = fs::read(cache.join("genre").join(format!("{system}.json")))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or(e)?;
        Ok::<_, String>(Some(GenreMap {
            crc: old,
            ..Default::default()
        }))
    })?;
    Ok(map.map(GenreMap::with_keys))
}

/// Fill in genres for ROMs that don't have one yet. Returns how many were found.
/// ScummVM game folders in the library that have no game ID yet.
pub fn scummvm_missing_ids(lib: &Library) -> Result<Vec<crate::library::Rom>> {
    Ok(lib
        .active()?
        .into_iter()
        .filter(|r| r.system == "scummvm")
        .filter(|r| {
            let p = lib.abspath(&r.path);
            p.is_dir() && folder_games::scummvm_id(&p).is_none()
        })
        .collect())
}

/// Give every ScummVM game folder without one a game ID, writing the
/// `<Game>.scummvm` file firmware launches. Tries well-known files, then an
/// installed ScummVM (which knows every supported game by its files), then
/// libretro's ScummVM list by title. Returns (identified, still missing).
pub fn identify_scummvm(
    lib: &Library,
    fetch: Option<&Fetcher>,
    rep: &dyn Reporter,
) -> Result<(usize, usize)> {
    let todo = scummvm_missing_ids(lib)?;
    if todo.is_empty() {
        return Ok((0, 0));
    }
    let exe = folder_games::find_scummvm();
    match &exe {
        Some(p) => rep.log(format!(
            "Asking ScummVM ({}) to identify games.",
            p.display()
        )),
        None => rep.log(
            "ScummVM isn't installed (or wasn't found), so games are matched by name only. \
             Install ScummVM and run this again to identify more."
                .into(),
        ),
    }
    rep.progress(0, 0, "Fetching ScummVM game list…");
    let ids = fetch.and_then(|f| scummvm_ids(&cache_dir(lib), f));
    let valid: Option<std::collections::HashSet<String>> =
        ids.as_ref().map(|m| m.values().cloned().collect());
    let (mut found, mut missing) = (0, 0);
    for (i, r) in todo.iter().enumerate() {
        if rep.cancelled() {
            break;
        }
        rep.progress(i, todo.len(), &format!("Identifying {}", r.stem));
        let dir = lib.abspath(&r.path);
        let id = folder_games::detect_scummvm_id(&dir, valid.as_ref())
            .or_else(|| {
                exe.as_deref()
                    .and_then(|e| folder_games::scummvm_detect(e, &dir))
            })
            .or_else(|| ids.as_ref().and_then(|m| guess_scummvm_id(m, &r.stem)));
        match id {
            Some(id) => {
                folder_games::write_scummvm_id(&dir, &r.stem, &id)?;
                rep.log(format!("ScummVM: {} -> {id}", r.stem));
                found += 1;
            }
            None => {
                rep.log(format!(
                    "ScummVM: couldn't identify '{}'. Set its game ID in the Library.",
                    r.stem
                ));
                missing += 1;
            }
        }
    }
    Ok((found, missing))
}

/// What a genre lookup did, system by system.
#[derive(Debug, Clone, Default)]
pub struct GenreReport {
    pub found: usize,
    /// One line per system, e.g. "Super Nintendo: 120 of 300 (list of 3851)".
    pub lines: Vec<String>,
}

pub fn enrich_genres(lib: &Library, fetch: &Fetcher, rep: &dyn Reporter) -> Result<usize> {
    enrich_genres_report(lib, fetch, rep).map(|r| r.found)
}

/// Fill in genres for games that don't have one, reporting per system.
pub fn enrich_genres_report(
    lib: &Library,
    fetch: &Fetcher,
    rep: &dyn Reporter,
) -> Result<GenreReport> {
    let roms: Vec<_> = lib
        .active()?
        .into_iter()
        .filter(|r| r.genre.is_none())
        .collect();
    let cache = cache_dir(lib);
    let mut by_sys: HashMap<String, Vec<&crate::library::Rom>> = HashMap::new();
    for r in &roms {
        by_sys.entry(r.system.clone()).or_default().push(r);
    }
    let mut by_sys: Vec<_> = by_sys.into_iter().collect();
    by_sys.sort_by_key(|(_, l)| std::cmp::Reverse(l.len()));
    let mut out = GenreReport::default();
    let mut catver: Option<std::result::Result<Option<HashMap<String, String>>, String>> = None;
    // Lists that couldn't be downloaded: (system, why).
    let mut failed: Vec<(String, String)> = vec![];
    for (sys, list) in by_sys {
        if rep.cancelled() {
            break;
        }
        let name = systems::name_of(&sys).to_string();
        rep.progress(0, 0, &format!("Looking up genres: {name}"));
        let n = list.len();
        // A game that wasn't matched, to show what the names look like.
        let mut example: Option<String> = None;
        let mut matched = 0;
        if systems::is_arcade(&sys) {
            // Arcade sets: MAME's category list, by set name.
            let map = catver.get_or_insert_with(|| {
                cached(
                    &cache.join("genre").join("catver.json"),
                    CATVER,
                    fetch,
                    parse_catver,
                )
            });
            let map = match map {
                Ok(Some(m)) => m,
                Ok(None) => {
                    out.lines
                        .push(format!("{name}: MAME's category list wasn't found online"));
                    continue;
                }
                Err(e) => {
                    out.lines.push(format!(
                        "{name}: couldn't download MAME's category list ({e})"
                    ));
                    failed.push((name, e.clone()));
                    continue;
                }
            };
            let tx = lib.batch()?;
            for r in list {
                let set = crate::naming::strip_copy_number(&r.stem)
                    .unwrap_or_else(|| r.stem.clone())
                    .to_lowercase();
                match map.get(&set) {
                    Some(g) => {
                        lib.set_genre(r.id, Some(g))?;
                        matched += 1;
                    }
                    None => {
                        example.get_or_insert_with(|| r.stem.clone());
                    }
                }
            }
            tx.commit()?;
            out.found += matched;
            let mut line = format!("{name}: {matched} of {n} (MAME list of {})", map.len());
            if let (Some(e), true) = (&example, matched < n) {
                line += &format!(", e.g. not found: {e}");
            }
            out.lines.push(line);
            continue;
        }
        let map = match genre_map(&cache, &sys, fetch) {
            Ok(Some(m)) => m,
            Ok(None) => {
                out.lines.push(format!(
                    "{name}: {}, no free genre list for this system",
                    crate::count(n, "game", "games")
                ));
                continue;
            }
            Err(e) => {
                out.lines
                    .push(format!("{name}: couldn't download the genre list ({e})"));
                failed.push((name, e));
                continue;
            }
        };
        let tx = lib.batch()?;
        for r in list {
            let crcs = match r.crc.as_deref() {
                Some(c) => crate::dats::candidate_crcs(&lib.abspath(&r.path), c),
                None => vec![],
            };
            match map.get(&crcs, &[&r.stem, r.display_name()]) {
                Some(g) => {
                    lib.set_genre(r.id, Some(g))?;
                    matched += 1;
                }
                None => {
                    example.get_or_insert_with(|| r.stem.clone());
                }
            }
        }
        tx.commit()?;
        out.found += matched;
        let mut line = format!(
            "{name}: {matched} of {n} (list of {})",
            map.name.len().max(map.crc.len())
        );
        if let (Some(e), true) = (&example, matched < n) {
            line += &format!(", e.g. not found: {e}");
        }
        out.lines.push(line);
    }
    if out.found > 0 {
        rep.log(format!(
            "Found genres for {}.",
            crate::count(out.found, "game", "games")
        ));
    }
    if out.found == 0 && !failed.is_empty() {
        let (sys, why) = &failed[0];
        return Err(crate::Error::Other(format!(
            "Couldn't download the genre lists for {} ({sys}: {why}).",
            crate::count(failed.len(), "system", "systems")
        )));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dats() {
        let arcade = r#"
game (
	name "Street Fighter II - The World Warrior (World 910522)"
	year "1991"
	rom ( name sf2.zip size 1 crc 0 )
)
game (
	name "Final Fight (US, rev 1)"
	rom ( name ffightu1.zip size 1 crc 0 )
)
"#;
        let a = parse_arcade_dat(arcade);
        assert_eq!(
            a[0],
            (
                "Street Fighter II - The World Warrior (World 910522)".into(),
                "sf2".into()
            )
        );
        assert_eq!(a[1].1, "ffightu1");
        let scumm = r#"
game (
	name "Monkey Island 2: LeChuck's Revenge"
	code "monkey2"
	rom ( name "monkey2.scummvm" size 7 crc 0 )
)
"#;
        let g = parse_genre_dat(
            "game (\n\tcomment \"007 - The World Is Not Enough (USA, Europe)\"\n\tgenre \"Shooter\"\n\trom ( crc 11111111 )\n)\n\
             game (\n\tcomment \"Contra (USA)\"\n\tgenre \"Run & Gun\"\n\trom ( crc 22222222 )\n)\n",
        )
        .with_keys();
        assert_eq!(
            g.get(&[], &["007 - The World is Not Enough"]).unwrap(),
            "Shooter"
        );
        assert_eq!(g.get(&[], &["001 Contra"]).unwrap(), "Run & Gun");
        assert_eq!(g.get(&[], &["Contra (Japan)"]).unwrap(), "Run & Gun");
        assert!(g.get(&[], &["Super Contra"]).is_none());
        let g = parse_genre_dat(
            "game (\n\tcomment \"3 Ninjas Kick Back (USA)\"\n\tgenre \"Platform\"\n\trom ( crc F2EE11F9 )\n)\n",
        );
        assert_eq!(g.crc["f2ee11f9"], "Platform");
        assert_eq!(g.name["3 ninjas kick back (usa)"], "Platform");
        let cv = parse_catver(
            "[FOLDER_SETTINGS]\nx=1\n[Category]\nsf2=Fighter / Versus\n1941=Shooter / Flying Vertical * Mature *\n[VerAdded]\nsf2=.37\n",
        );
        assert_eq!(cv["sf2"], "Fighter");
        assert_eq!(cv["1941"], "Shooter");
        assert_eq!(cv.len(), 2);
        let s = parse_scummvm_dat(scumm);
        assert_eq!(s[0].1, "monkey2");
        let ids: HashMap<String, String> =
            s.iter().map(|p| (title_key(&p.0), p.1.clone())).collect();
        assert_eq!(
            guess_scummvm_id(&ids, "Monkey Island 2 - LeChuck's Revenge").as_deref(),
            Some("monkey2")
        );
    }
}
