//! The master library: an organised folder of ROMs plus a SQLite index.
//!
//! ```text
//! LIBRARY/
//!   library.db                 index of every ROM, hashes and parsed tags
//!   roms/<system>/<file>       organised ROMs
//!   media/<system>/<kind>/     cached artwork (boxart, snap, title, mix, wheel)
//!   bios/                      verified BIOS files
//!   trash/<system>/<file>      ROMs removed by cleaning (restorable)
//!   unsorted/                  files whose system couldn't be identified
//!   collections/<name>.json    collection definitions
//! ```

use crate::detect::RomSet;
use crate::{naming, Error, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS roms (
    id INTEGER PRIMARY KEY,
    system TEXT NOT NULL,
    path TEXT NOT NULL UNIQUE,
    files TEXT NOT NULL,
    stem TEXT NOT NULL,
    title TEXT NOT NULL,
    key TEXT NOT NULL,
    regions TEXT NOT NULL,
    languages TEXT NOT NULL,
    revision TEXT NOT NULL,
    disc INTEGER,
    flags TEXT NOT NULL,
    verified INTEGER NOT NULL DEFAULT 0,
    crc TEXT,
    content_size INTEGER,
    total_size INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'active',
    status_reason TEXT,
    source TEXT,
    added REAL NOT NULL
);
CREATE INDEX IF NOT EXISTS roms_system ON roms(system, status);
CREATE INDEX IF NOT EXISTS roms_crc ON roms(crc);
CREATE TABLE IF NOT EXISTS media (
    rom_id INTEGER NOT NULL REFERENCES roms(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    path TEXT,
    source TEXT,
    fetched REAL NOT NULL,
    PRIMARY KEY (rom_id, kind)
);
";

const SUBDIRS: &[&str] = &["roms", "media", "trash", "unsorted", "collections", "bios"];

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rom {
    pub id: i64,
    pub system: String,
    /// Main file, relative to the library root (always '/'-separated).
    pub path: String,
    pub files: Vec<String>,
    pub stem: String,
    pub title: String,
    pub key: String,
    pub regions: Vec<String>,
    pub languages: Vec<String>,
    pub revision: Vec<u32>,
    pub disc: Option<u32>,
    pub flags: BTreeSet<String>,
    pub verified: bool,
    pub crc: Option<String>,
    pub content_size: Option<u64>,
    pub total_size: u64,
    pub status: String,
    pub status_reason: Option<String>,
    /// Full name for arcade sets ("Street Fighter II …" for sf2.zip).
    pub alt_name: Option<String>,
    /// Where the file was imported from.
    pub source: Option<String>,
    /// Genre from libretro's genre lists (or set by hand).
    pub genre: Option<String>,
    /// 0 = not played, 1 = played, 2 = finished.
    pub played: u8,
    pub play_count: u32,
    /// Unix time of the last play we know of.
    pub last_played: Option<f64>,
    pub tags: BTreeSet<String>,
}

pub const NOT_PLAYED: u8 = 0;
pub const PLAYED: u8 = 1;
pub const FINISHED: u8 = 2;

pub fn played_label(state: u8) -> &'static str {
    match state {
        PLAYED => "Played",
        FINISHED => "Finished",
        _ => "Not played",
    }
}

impl Rom {
    fn from_row(r: &Row) -> rusqlite::Result<Rom> {
        let js = |i: &str| -> rusqlite::Result<String> { r.get(i) };
        let list = |s: String| serde_json::from_str::<Vec<String>>(&s).unwrap_or_default();
        Ok(Rom {
            id: r.get("id")?,
            system: r.get("system")?,
            path: r.get("path")?,
            files: list(js("files")?),
            stem: r.get("stem")?,
            title: r.get("title")?,
            key: r.get("key")?,
            regions: list(js("regions")?),
            languages: list(js("languages")?),
            revision: serde_json::from_str(&js("revision")?).unwrap_or_default(),
            disc: r.get::<_, Option<i64>>("disc")?.map(|d| d as u32),
            flags: list(js("flags")?).into_iter().collect(),
            verified: r.get::<_, i64>("verified")? != 0,
            crc: r.get("crc")?,
            content_size: r.get::<_, Option<i64>>("content_size")?.map(|n| n as u64),
            total_size: r.get::<_, i64>("total_size")? as u64,
            status: r.get("status")?,
            status_reason: r.get("status_reason")?,
            alt_name: r.get("alt_name").unwrap_or(None),
            source: r.get("source").unwrap_or(None),
            genre: r.get("genre").unwrap_or(None),
            played: r.get::<_, i64>("played").unwrap_or(0) as u8,
            play_count: r.get::<_, i64>("play_count").unwrap_or(0) as u32,
            last_played: r.get("last_played").unwrap_or(None),
            tags: BTreeSet::new(),
        })
    }

    pub fn source_path(&self) -> Option<&str> {
        self.source.as_deref()
    }

    /// What to show people: the arcade full name, else the file name.
    pub fn display_name(&self) -> &str {
        self.alt_name.as_deref().unwrap_or(&self.stem)
    }

    pub fn file_name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddOutcome {
    Added(String),
    Duplicate(String),
    Conflict(String),
}

#[derive(Debug, Clone, Default)]
pub struct SystemStats {
    pub count: u64,
    pub bytes: u64,
    pub trashed: u64,
}

/// What `find_lost_files` found.
#[derive(Debug, Clone, Default)]
pub struct LostFiles {
    /// Games whose files were found in the trash and put back.
    pub restored: usize,
    /// Games found under another name (their file had been renamed) and
    /// pointed at it.
    pub found: usize,
    /// Games whose files are still missing.
    pub missing: Vec<String>,
    /// Their ids, in the same order.
    pub missing_ids: Vec<i64>,
}

pub struct Library {
    pub root: PathBuf,
    pub(crate) db: Connection,
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Split a ROM path into (stem, ".ext"). Game folders only lose a known
/// suffix, so "Mr. Bones" stays whole.
pub fn split_name(p: &Path) -> (String, String) {
    let name = p
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    if p.is_dir() {
        for (suf, _) in crate::systems::FOLDER_SUFFIXES {
            let suf = format!(".{suf}");
            if name.to_ascii_lowercase().ends_with(&suf) && name.len() > suf.len() {
                let cut = name.len() - suf.len();
                return (name[..cut].to_string(), name[cut..].to_string());
            }
        }
        return (name, String::new());
    }
    match name.rfind('.') {
        Some(i) if i > 0 => (name[..i].to_string(), name[i..].to_string()),
        _ => (name, String::new()),
    }
}

/// Copy a file, or a whole folder (DOS / ScummVM games).
pub fn copy_path(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        fs::create_dir_all(dst)?;
        for e in fs::read_dir(src)? {
            let e = e?;
            copy_path(&e.path(), &dst.join(e.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(src, dst).map(|_| ())
    }
}

/// Move a file or folder. Only a move to another drive copies and then
/// deletes; any other failure (a file held open by an emulator, say) is
/// returned as it is, so no stray copy is left behind. If the copy or the
/// delete fails, the original is kept whole and the copy is removed.
pub(crate) fn move_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => copy_then_delete(src, dst),
        Err(e) => Err(e),
    }
}

fn copy_then_delete(src: &Path, dst: &Path) -> std::io::Result<()> {
    if let Err(e) = copy_path(src, dst) {
        let _ = remove_path(dst);
        return Err(e);
    }
    if let Err(e) = remove_path(src) {
        // A file that can't be deleted is still whole. A folder may have
        // lost some of its files: put those back from the copy first.
        if src.is_dir() {
            put_back_missing(dst, src)?;
        }
        let _ = remove_path(dst);
        return Err(e);
    }
    Ok(())
}

/// Copy anything under `from` that's missing under `to`.
fn put_back_missing(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        fs::create_dir_all(to)?;
        for e in fs::read_dir(from)? {
            let e = e?;
            put_back_missing(&e.path(), &to.join(e.file_name()))?;
        }
    } else if !to.exists() {
        fs::copy(from, to)?;
    }
    Ok(())
}

/// Move or copy a game's files to their places. If one fails, the ones
/// already done are put back (or their copies removed), so a game with a
/// sheet and tracks is never left half moved.
fn place_files(pairs: &[(PathBuf, PathBuf)], move_files: bool) -> std::io::Result<()> {
    for (i, (src, dst)) in pairs.iter().enumerate() {
        let res = if move_files {
            move_file(src, dst)
        } else {
            copy_path(src, dst).inspect_err(|_| {
                let _ = remove_path(dst);
            })
        };
        if let Err(e) = res {
            for (src, dst) in pairs[..i].iter().rev() {
                if move_files {
                    let _ = move_file(dst, src);
                } else {
                    let _ = remove_path(dst);
                }
            }
            return Err(e);
        }
    }
    Ok(())
}

/// What emptying the Trash did.
#[derive(Debug, Clone, Default)]
pub struct EmptyTrash {
    pub deleted: usize,
    /// Games left in the Trash because a file couldn't be deleted.
    pub kept: usize,
    /// The first few files that couldn't be deleted, with why.
    pub failed: Vec<String>,
}

/// Remove empty folders under `dir`, keeping `dir` itself.
fn remove_empty_dirs(dir: &Path) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            remove_empty_dirs(&p);
            let _ = fs::remove_dir(&p); // only succeeds when empty
        }
    }
}

pub fn remove_path(p: &Path) -> std::io::Result<()> {
    if p.is_dir() {
        fs::remove_dir_all(p)
    } else {
        fs::remove_file(p)
    }
}

/// Size of a file, or of everything in a folder.
pub fn path_size(p: &Path) -> u64 {
    if p.is_dir() {
        walkdir::WalkDir::new(p)
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file())
            .filter_map(|e| e.metadata().ok())
            .map(|m| m.len())
            .sum()
    } else {
        fs::metadata(p).map(|m| m.len()).unwrap_or(0)
    }
}

impl Library {
    pub fn is_library(path: &Path) -> bool {
        path.join("library.db").is_file()
    }

    pub fn open(root: &Path) -> Result<Library> {
        let root = dunce::canonicalize(root).map_err(|_| Error::NoLibrary(root.to_path_buf()))?;
        if !Self::is_library(&root) {
            return Err(Error::NoLibrary(root));
        }
        let db = Connection::open(root.join("library.db"))?;
        // WAL lets the window read while a background job writes, instead
        // of waiting and then failing with "database is locked".
        db.execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000; PRAGMA journal_mode = WAL;",
        )?;
        db.execute_batch(SCHEMA)?;
        // Added in 0.3: full names for arcade sets (from the MAME/FBNeo lists).
        // Columns added in later versions; older libraries are upgraded in place.
        for (col, decl) in [
            ("alt_name", "TEXT"),
            ("genre", "TEXT"),
            ("played", "INTEGER NOT NULL DEFAULT 0"),
            ("play_count", "INTEGER NOT NULL DEFAULT 0"),
            ("last_played", "REAL"),
            // 2: disc games are checksummed by their tracks, not the sheet
            // file (see `recheck_disc_games`). 0: added by an older version.
            ("crc_v", "INTEGER NOT NULL DEFAULT 0"),
        ] {
            let exists: bool = db
                .prepare("SELECT 1 FROM pragma_table_info('roms') WHERE name = ?1")?
                .exists([col])?;
            if !exists {
                db.execute_batch(&format!("ALTER TABLE roms ADD COLUMN {col} {decl}"))?;
            }
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS rom_tags (
                rom_id INTEGER NOT NULL REFERENCES roms(id) ON DELETE CASCADE,
                tag TEXT NOT NULL,
                PRIMARY KEY (rom_id, tag)
            );
            CREATE TABLE IF NOT EXISTS rom_compat (
                rom_id INTEGER NOT NULL REFERENCES roms(id) ON DELETE CASCADE,
                chip TEXT NOT NULL,
                rating TEXT NOT NULL,
                source TEXT NOT NULL,
                PRIMARY KEY (rom_id, chip)
            );
            CREATE TABLE IF NOT EXISTS compat_lists (
                name TEXT PRIMARY KEY,
                url TEXT,
                chip TEXT,
                data TEXT NOT NULL,
                updated REAL NOT NULL
            );",
        )?;
        db.execute_batch(crate::retroachievements::SCHEMA)?;
        for d in SUBDIRS {
            let _ = fs::create_dir_all(root.join(d));
        }
        Ok(Library { root, db })
    }

    pub fn create(root: &Path) -> Result<Library> {
        fs::create_dir_all(root)?;
        for d in SUBDIRS {
            fs::create_dir_all(root.join(d))?;
        }
        Connection::open(root.join("library.db"))?.execute_batch(SCHEMA)?;
        Self::open(root)
    }

    /// Open a second handle (for a background job).
    pub fn reopen(&self) -> Result<Library> {
        Self::open(&self.root)
    }

    // ------------------------------------------------------------ queries
    pub fn roms(&self, systems: &[String], status: &str) -> Result<Vec<Rom>> {
        let mut sql = "SELECT * FROM roms WHERE status = ?1".to_string();
        if !systems.is_empty() {
            let list: Vec<String> = systems
                .iter()
                .map(|s| format!("'{}'", s.replace('\'', "")))
                .collect();
            sql += &format!(" AND system IN ({})", list.join(","));
        }
        sql += " ORDER BY system, COALESCE(alt_name, stem) COLLATE NOCASE";
        let mut st = self.db.prepare(&sql)?;
        let rows = st.query_map([status], Rom::from_row)?;
        let mut roms = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let tags = self.tag_map()?;
        for r in &mut roms {
            if let Some(t) = tags.get(&r.id) {
                r.tags = t.clone();
            }
        }
        Ok(roms)
    }

    fn tag_map(&self) -> Result<std::collections::HashMap<i64, BTreeSet<String>>> {
        let mut st = self.db.prepare("SELECT rom_id, tag FROM rom_tags")?;
        let mut out: std::collections::HashMap<i64, BTreeSet<String>> = Default::default();
        for row in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (id, tag) = row?;
            out.entry(id).or_default().insert(tag);
        }
        Ok(out)
    }

    // ------------------------------------------------------------ tags & play state
    pub fn add_tag(&self, ids: &[i64], tag: &str) -> Result<()> {
        let tag = tag.trim();
        if tag.is_empty() {
            return Ok(());
        }
        for id in ids {
            self.db.execute(
                "INSERT OR IGNORE INTO rom_tags VALUES (?1, ?2)",
                params![id, tag],
            )?;
        }
        Ok(())
    }

    pub fn remove_tag(&self, ids: &[i64], tag: &str) -> Result<()> {
        for id in ids {
            self.db.execute(
                "DELETE FROM rom_tags WHERE rom_id = ?1 AND tag = ?2",
                params![id, tag],
            )?;
        }
        Ok(())
    }

    /// Every tag in use, with how many active ROMs carry it.
    pub fn all_tags(&self) -> Result<Vec<(String, u64)>> {
        let mut st = self.db.prepare(
            "SELECT t.tag, COUNT(*) FROM rom_tags t JOIN roms r ON r.id = t.rom_id \
             WHERE r.status = 'active' GROUP BY t.tag ORDER BY t.tag COLLATE NOCASE",
        )?;
        let rows = st.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn all_genres(&self) -> Result<Vec<(String, u64)>> {
        let mut st = self.db.prepare(
            "SELECT genre, COUNT(*) FROM roms WHERE status = 'active' AND genre IS NOT NULL \
             GROUP BY genre ORDER BY genre COLLATE NOCASE",
        )?;
        let rows = st.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_genre(&self, id: i64, genre: Option<&str>) -> Result<()> {
        let g = genre.map(str::trim).filter(|g| !g.is_empty());
        self.db
            .execute("UPDATE roms SET genre = ?1 WHERE id = ?2", params![g, id])?;
        Ok(())
    }

    pub fn set_played(&self, ids: &[i64], state: u8) -> Result<()> {
        for id in ids {
            self.db.execute(
                "UPDATE roms SET played = ?1 WHERE id = ?2",
                params![state as i64, id],
            )?;
        }
        Ok(())
    }

    /// Merge play history read from a device: never lowers what we know.
    pub fn record_play(&self, id: i64, count: u32, last: Option<f64>) -> Result<bool> {
        let changed = self.db.execute(
            "UPDATE roms SET played = MAX(played, 1), play_count = MAX(play_count, ?1), \
             last_played = CASE WHEN ?2 IS NULL THEN last_played ELSE MAX(COALESCE(last_played, 0), ?2) END \
             WHERE id = ?3 AND (played = 0 OR play_count < ?1 OR COALESCE(last_played, 0) < COALESCE(?2, 0))",
            params![count as i64, last, id],
        )?;
        Ok(changed > 0)
    }

    pub fn active(&self) -> Result<Vec<Rom>> {
        self.roms(&[], "active")
    }

    pub fn get(&self, id: i64) -> Result<Rom> {
        self.db
            .query_row("SELECT * FROM roms WHERE id = ?1", [id], Rom::from_row)
            .optional()?
            .map(|mut r| {
                r.tags = self
                    .tag_map()
                    .ok()
                    .and_then(|m| m.get(&id).cloned())
                    .unwrap_or_default();
                r
            })
            .ok_or_else(|| Error::Other(format!("No ROM with id {id}")))
    }

    pub fn abspath(&self, relpath: &str) -> PathBuf {
        self.root.join(relpath)
    }

    pub fn abspaths(&self, rom: &Rom) -> Vec<PathBuf> {
        rom.files.iter().map(|f| self.root.join(f)).collect()
    }

    pub fn stats(&self) -> Result<BTreeMap<String, SystemStats>> {
        let mut st = self.db.prepare(
            "SELECT system, status, COUNT(*), COALESCE(SUM(total_size),0) FROM roms GROUP BY system, status",
        )?;
        let mut out: BTreeMap<String, SystemStats> = BTreeMap::new();
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        for row in rows {
            let (sys, status, n, b) = row?;
            let e = out.entry(sys).or_default();
            if status == "active" {
                e.count = n as u64;
                e.bytes = b as u64;
            } else {
                e.trashed = n as u64;
            }
        }
        Ok(out)
    }

    // ------------------------------------------------------------ media
    pub fn media(&self, rom_id: i64) -> Result<BTreeMap<String, PathBuf>> {
        let mut st = self
            .db
            .prepare("SELECT kind, path FROM media WHERE rom_id = ?1 AND path IS NOT NULL")?;
        let rows = st.query_map([rom_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = BTreeMap::new();
        for row in rows {
            let (k, p) = row?;
            let abs = self.root.join(p);
            if abs.exists() {
                out.insert(k, abs);
            }
        }
        Ok(out)
    }

    pub fn media_attempted(&self, rom_id: i64, kind: &str) -> Result<bool> {
        Ok(self
            .db
            .query_row(
                "SELECT 1 FROM media WHERE rom_id = ?1 AND kind = ?2",
                params![rom_id, kind],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Ids of the ROMs that have art of this kind on disk.
    pub fn roms_with_media_on_disk(&self, kind: &str) -> Result<std::collections::HashSet<i64>> {
        let mut st = self
            .db
            .prepare("SELECT rom_id, path FROM media WHERE kind = ?1 AND path IS NOT NULL")?;
        let rows = st.query_map([kind], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = std::collections::HashSet::new();
        for row in rows {
            let (id, path) = row?;
            if self.abspath(&path).exists() {
                out.insert(id);
            }
        }
        Ok(out)
    }

    pub fn set_media(
        &self,
        rom_id: i64,
        kind: &str,
        path: Option<&Path>,
        source: Option<&str>,
    ) -> Result<()> {
        let relp = path.map(|p| rel(&self.root, p));
        self.db.execute(
            "INSERT OR REPLACE INTO media VALUES (?1, ?2, ?3, ?4, ?5)",
            params![rom_id, kind, relp, source, now()],
        )?;
        Ok(())
    }

    pub fn media_dir(&self, system: &str, kind: &str) -> PathBuf {
        self.root.join("media").join(system).join(kind)
    }

    /// Count of active ROMs that have art of this kind.
    pub fn media_count(&self, kind: &str) -> Result<u64> {
        Ok(self.db.query_row(
            "SELECT COUNT(*) FROM media m JOIN roms r ON r.id = m.rom_id \
             WHERE m.kind = ?1 AND m.path IS NOT NULL AND r.status = 'active'",
            [kind],
            |r| r.get::<_, i64>(0),
        )? as u64)
    }

    /// Ids of the ROMs whose art of this kind is a stand-in (a flyer, title
    /// screen or screenshot used because no box art was found). Their source
    /// is recorded as e.g. "screenscraper (flyer)".
    pub fn roms_with_stand_in(&self, kind: &str) -> Result<std::collections::HashSet<i64>> {
        let mut st = self.db.prepare(
            "SELECT rom_id FROM media WHERE kind = ?1 AND path IS NOT NULL AND source LIKE '%(%)'",
        )?;
        let rows = st.query_map([kind], |r| r.get::<_, i64>(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Ids of active ROMs that have art of this kind.
    pub fn roms_with_media(&self, kind: &str) -> Result<std::collections::HashSet<i64>> {
        let mut st = self
            .db
            .prepare("SELECT rom_id FROM media WHERE kind = ?1 AND path IS NOT NULL")?;
        let rows = st.query_map([kind], |r| r.get::<_, i64>(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ------------------------------------------------------------ import
    fn find_by_crc(&self, system: &str, crc: &str, size: u64) -> Result<Option<Rom>> {
        Ok(self
            .db
            .query_row(
                "SELECT * FROM roms WHERE system = ?1 AND crc = ?2 AND content_size = ?3 AND status = 'active'",
                params![system, crc, size as i64],
                Rom::from_row,
            )
            .optional()?)
    }

    /// Copy (or move) a detected RomSet into the library.
    pub fn add(&self, rs: &RomSet, move_files: bool, dry_run: bool) -> Result<AddOutcome> {
        self.add_inner(rs, move_files, dry_run, true)
    }

    /// Move a game the library already has into its trash (marked as a
    /// duplicate of `of`), so a "move" import empties the source folder
    /// without losing anything. Returns false if it couldn't be placed.
    pub fn add_duplicate_to_trash(&self, rs: &RomSet, of: &str) -> Result<bool> {
        match self.add_inner(rs, true, false, false)? {
            AddOutcome::Added(_) => {
                let rom = self.get(self.db.last_insert_rowid())?;
                self.trash(&rom, &format!("duplicate of {of}"))?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn add_inner(
        &self,
        rs: &RomSet,
        move_files: bool,
        dry_run: bool,
        check_duplicates: bool,
    ) -> Result<AddOutcome> {
        let sys = rs
            .system
            .ok_or_else(|| Error::Other("ROM has no system".into()))?;
        let (crc, csize) = match &rs.crc {
            Some(c) => c.clone(),
            None => crate::hashing::set_crc(&rs.main, &rs.companions)?,
        };
        if check_duplicates {
            if let Some(existing) = self.find_by_crc(sys.id, &crc, csize)? {
                return Ok(AddOutcome::Duplicate(existing.path));
            }
        }
        let dest_dir = self.root.join("roms").join(sys.id);
        let (stem, ext) = match (&rs.rename, rs.companions.is_empty() && rs.main.is_file()) {
            (Some(new), true) => (naming::safe_filename(new), split_name(&rs.main).1),
            _ => split_name(&rs.main),
        };
        let name = format!("{stem}{ext}");
        let mut main_dest = dest_dir.join(&name);
        if main_dest.exists() {
            if !rs.companions.is_empty() {
                return Ok(AddOutcome::Conflict(format!(
                    "{name} already exists with different data"
                )));
            }
            let mut n = 2;
            while dest_dir.join(format!("{stem} ({n}){ext}")).exists() {
                n += 1;
            }
            main_dest = dest_dir.join(format!("{stem} ({n}){ext}"));
        }
        let comp_dests: Vec<PathBuf> = rs
            .companions
            .iter()
            .map(|c| dest_dir.join(c.file_name().unwrap_or_default()))
            .collect();
        if let Some(c) = comp_dests.iter().find(|c| c.exists()) {
            return Ok(AddOutcome::Conflict(format!(
                "companion file {} already exists",
                c.file_name().unwrap_or_default().to_string_lossy()
            )));
        }
        if dry_run {
            return Ok(AddOutcome::Added(rel(&self.root, &main_dest)));
        }
        fs::create_dir_all(&dest_dir)?;
        let dests: Vec<PathBuf> = std::iter::once(main_dest.clone())
            .chain(comp_dests)
            .collect();
        let pairs: Vec<(PathBuf, PathBuf)> = rs.files().into_iter().zip(dests.clone()).collect();
        place_files(&pairs, move_files)?;
        let stem = split_name(&main_dest).0;
        if sys.id == "scummvm" && main_dest.is_dir() {
            crate::folder_games::ensure_scummvm_id(&main_dest, &stem, Some(&rs.main));
        }
        let p = naming::parse(&stem);
        let files: Vec<String> = dests.iter().map(|d| rel(&self.root, d)).collect();
        let total: u64 = dests.iter().map(|d| path_size(d)).sum();
        let flags: Vec<&String> = p.flags.iter().collect();
        self.db.execute(
            "INSERT INTO roms (system, path, files, stem, title, key, regions, languages, revision, disc, \
             flags, verified, crc, content_size, total_size, source, added, crc_v) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,2)",
            params![
                sys.id,
                files[0],
                serde_json::to_string(&files).unwrap(),
                stem,
                p.title,
                p.key,
                serde_json::to_string(&p.regions).unwrap(),
                serde_json::to_string(&p.languages).unwrap(),
                serde_json::to_string(&p.revision).unwrap(),
                p.disc.map(|d| d as i64),
                serde_json::to_string(&flags).unwrap(),
                p.verified as i64,
                crc,
                csize as i64,
                total as i64,
                rs.main.to_string_lossy(),
                now()
            ],
        )?;
        Ok(AddOutcome::Added(files[0].clone()))
    }

    /// Disc games (sheet plus track files) added by an older version, whose
    /// checksum came from the sheet file and so misses duplicates.
    pub fn disc_games_to_recheck(&self) -> Result<Vec<Rom>> {
        let mut st = self.db.prepare(
            "SELECT * FROM roms WHERE crc_v < 2 AND \
             (lower(path) LIKE '%.cue' OR lower(path) LIKE '%.gdi' OR lower(path) LIKE '%.ccd')",
        )?;
        let rows = st.query_map([], Rom::from_row)?;
        Ok(rows
            .collect::<std::result::Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|r| r.files.len() > 1)
            .collect())
    }

    /// Re-checksum older disc games by their track data, so the duplicate
    /// check finds the same disc under different file names. Returns how
    /// many were updated. Safe to stop part-way and run again.
    pub fn recheck_disc_games(&self, rep: &dyn crate::progress::Reporter) -> Result<usize> {
        let roms = self.disc_games_to_recheck()?;
        let total = roms.len();
        let mut done = 0;
        for (i, r) in roms.iter().enumerate() {
            if rep.cancelled() {
                break;
            }
            rep.progress(i, total, &format!("Checking {}", r.stem));
            let paths = self.abspaths(r);
            let Some((main, tracks)) = paths.split_first() else {
                continue;
            };
            match crate::hashing::set_crc(main, tracks) {
                Ok((crc, size)) => {
                    self.db.execute(
                        "UPDATE roms SET crc = ?1, content_size = ?2, crc_v = 2 WHERE id = ?3",
                        params![crc, size as i64, r.id],
                    )?;
                    done += 1;
                }
                Err(e) => rep.log(format!("Couldn't read {}: {e}", r.stem)),
            }
        }
        rep.progress(total, total, "Done");
        Ok(done)
    }

    pub fn add_unsorted(&self, rs: &RomSet, move_files: bool) -> Result<()> {
        let dir = self.root.join("unsorted");
        fs::create_dir_all(&dir)?;
        for src in rs.files() {
            let d = dir.join(src.file_name().unwrap_or_default());
            if !d.exists() {
                if move_files {
                    move_file(&src, &d)?
                } else {
                    copy_path(&src, &d)?
                }
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ trash
    /// Whether another ROM's main file is at this path (relative to the root).
    fn path_taken(&self, relpath: &str, except: i64) -> Result<bool> {
        Ok(self
            .db
            .prepare("SELECT 1 FROM roms WHERE path = ?1 COLLATE NOCASE AND id != ?2")?
            .exists(params![relpath, except])?)
    }

    /// Move a ROM's files to `dir` and record it there with a new status.
    /// Nothing is overwritten: in the trash, a name that's already there
    /// goes in a numbered subfolder (keeping file names, so .cue sheets
    /// still find their tracks). If the database can't be updated, the
    /// files are moved back.
    fn relocate(&self, rom: &Rom, dir: &Path, status: &str, reason: Option<&str>) -> Result<()> {
        let names: Vec<(PathBuf, std::ffi::OsString)> = rom
            .files
            .iter()
            .map(|f| {
                let src = self.root.join(f);
                let name = src.file_name().unwrap_or_default().to_os_string();
                (src, name)
            })
            .collect();
        let free = |d: &Path| -> Result<bool> {
            for (i, (src, name)) in names.iter().enumerate() {
                let dst = d.join(name);
                if dst.exists() && dst != *src {
                    return Ok(false);
                }
                if i == 0 && self.path_taken(&rel(&self.root, &dst), rom.id)? {
                    return Ok(false);
                }
            }
            Ok(true)
        };
        let mut target = dir.to_path_buf();
        if !free(&target)? {
            if status == "active" {
                return Err(Error::Other(format!(
                    "Can't restore: {} already exists",
                    dir.join(&names[0].1).display()
                )));
            }
            let mut n = 2;
            loop {
                target = dir.join(n.to_string());
                if free(&target)? {
                    break;
                }
                n += 1;
            }
        }
        fs::create_dir_all(&target)?;
        let mut moved: Vec<(PathBuf, PathBuf)> = vec![];
        let mut new_files = vec![];
        let undo = |moved: &[(PathBuf, PathBuf)]| {
            for (src, dst) in moved.iter().rev() {
                let _ = move_file(dst, src);
            }
        };
        for (src, name) in &names {
            let dst = target.join(name);
            if src.exists() && *src != dst {
                if let Err(e) = move_file(src, &dst) {
                    undo(&moved);
                    return Err(e.into());
                }
                moved.push((src.clone(), dst.clone()));
            }
            new_files.push(rel(&self.root, &dst));
        }
        let res = self.db.execute(
            "UPDATE roms SET status=?1, status_reason=?2, path=?3, files=?4 WHERE id=?5",
            params![
                status,
                reason,
                new_files[0],
                serde_json::to_string(&new_files).unwrap(),
                rom.id
            ],
        );
        if let Err(e) = res {
            undo(&moved);
            return Err(e.into());
        }
        Ok(())
    }

    pub fn trash(&self, rom: &Rom, reason: &str) -> Result<()> {
        self.relocate(
            rom,
            &self.root.join("trash").join(&rom.system),
            "trashed",
            Some(reason),
        )
    }

    pub fn restore(&self, rom: &Rom) -> Result<()> {
        self.relocate(
            rom,
            &self.root.join("roms").join(&rom.system),
            "active",
            None,
        )
    }

    pub fn empty_trash(&self) -> Result<usize> {
        Ok(self.empty_trash_with(&crate::progress::Silent)?.deleted)
    }

    /// Permanently delete everything in the Trash, reporting progress. The
    /// library forgets games in batches, each in one transaction: one at a
    /// time took minutes for a big Trash. Only files inside the trash folder
    /// are ever deleted. Stopping keeps what's left in the Trash.
    pub fn empty_trash_with(&self, rep: &dyn crate::progress::Reporter) -> Result<EmptyTrash> {
        let trashed = self.roms(&[], "trashed")?;
        let trash = self.root.join("trash");
        let n = trashed.len();
        let mut out = EmptyTrash::default();
        let mut gone: Vec<i64> = Vec::new();
        let forget = |ids: &mut Vec<i64>| -> Result<()> {
            if ids.is_empty() {
                return Ok(());
            }
            let tx = self.db.unchecked_transaction()?;
            {
                // Only games still in the Trash: one restored meanwhile
                // keeps its record.
                let mut st =
                    tx.prepare_cached("DELETE FROM roms WHERE id = ?1 AND status = 'trashed'")?;
                for id in ids.iter() {
                    st.execute([id])?;
                }
            }
            tx.commit()?;
            ids.clear();
            Ok(())
        };
        for (i, r) in trashed.iter().enumerate() {
            if rep.cancelled() {
                break;
            }
            rep.progress(i, n, &r.stem);
            // The list was made when emptying started. A game restored (or
            // moved) since then is left alone, files and record.
            // (A plain query: `get` loads every tag, too slow for a big Trash.)
            let now = self
                .db
                .query_row(
                    "SELECT * FROM roms WHERE id = ?1 AND status = 'trashed'",
                    [r.id],
                    Rom::from_row,
                )
                .optional()?;
            let Some(r) = now else { continue };
            let mut left = false;
            for f in &r.files {
                let p = self.root.join(f);
                if !p.starts_with(&trash) || !p.exists() {
                    continue;
                }
                if let Err(e) = remove_path(&p) {
                    left = true;
                    if out.failed.len() < 20 {
                        out.failed.push(format!("{}: {e}", p.display()));
                    }
                }
            }
            if left {
                out.kept += 1;
                continue;
            }
            gone.push(r.id);
            out.deleted += 1;
            if gone.len() >= 200 {
                forget(&mut gone)?;
            }
        }
        forget(&mut gone)?;
        rep.progress(n, n, "Tidying the trash folder…");
        remove_empty_dirs(&trash);
        Ok(out)
    }

    /// Move a ROM to another system and/or give it a new file name stem,
    /// renaming its artwork too. Returns false if the target name is taken.
    /// Record where a game's files are and the name that goes with them.
    fn set_location(&self, id: i64, system: &str, files: &[String], stem: &str) -> Result<()> {
        let p = naming::parse(stem);
        let flags: Vec<&String> = p.flags.iter().collect();
        self.db.execute(
            "UPDATE roms SET system=?1, path=?2, files=?3, stem=?4, title=?5, key=?6, regions=?7, languages=?8, \
             revision=?9, disc=?10, flags=?11, verified=?12 WHERE id=?13",
            params![
                system,
                files[0],
                serde_json::to_string(files).unwrap(),
                stem,
                p.title,
                p.key,
                serde_json::to_string(&p.regions).unwrap(),
                serde_json::to_string(&p.languages).unwrap(),
                serde_json::to_string(&p.revision).unwrap(),
                p.disc.map(|d| d as i64),
                serde_json::to_string(&flags).unwrap(),
                p.verified as i64,
                id
            ],
        )?;
        // An arcade game's title comes from its full name, not its set name.
        let alt: Option<String> = self
            .db
            .query_row("SELECT alt_name FROM roms WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .flatten();
        if let Some(full) = alt {
            self.set_alt_name(id, &full)?;
        }
        Ok(())
    }

    /// Remove games from the library without touching any files (for games
    /// whose files are gone). Returns how many were removed.
    pub fn forget(&self, ids: &[i64]) -> Result<usize> {
        let tx = self.db.unchecked_transaction()?;
        let mut n = 0;
        {
            let mut st = tx.prepare_cached("DELETE FROM roms WHERE id = ?1")?;
            for id in ids {
                n += st.execute([id])?;
            }
        }
        tx.commit()?;
        Ok(n)
    }

    pub fn relocate_rom(&self, rom: &Rom, system: &str, new_stem: &str) -> Result<bool> {
        let new_stem = naming::safe_filename(new_stem);
        let src = self.root.join(&rom.path);
        let (_, ext) = split_name(&src);
        let dir = self.root.join("roms").join(system);
        let dest = dir.join(format!("{new_stem}{ext}"));
        if dest == src {
            return Ok(true);
        }
        // A rename that only changes capitals: on a disk that ignores case,
        // the "new" name already exists because it *is* this file. On one
        // that doesn't (Linux), it may be another file, which must not be
        // overwritten.
        let case_only =
            dest.to_string_lossy().to_lowercase() == src.to_string_lossy().to_lowercase();
        let same_file = case_only && same_file::is_same_file(&src, &dest).unwrap_or(false);
        if (dest.exists() && !same_file) || self.path_taken(&rel(&self.root, &dest), rom.id)? {
            return Ok(false);
        }
        fs::create_dir_all(&dir)?;
        if case_only {
            let tmp = dir.join(format!(".renaming-{}", rom.id));
            fs::rename(&src, &tmp)?;
            fs::rename(&tmp, &dest)?;
        } else {
            move_file(&src, &dest)?;
        }
        let rel_main = rel(&self.root, &dest);
        // A game with more files (a sheet and its tracks) keeps them listed:
        // only the main file is renamed.
        let mut files = vec![rel_main.clone()];
        files.extend(rom.files.iter().skip(1).cloned());
        let res = self.set_location(rom.id, system, &files, &new_stem);
        if let Err(e) = res {
            // Put the file back so it matches the database.
            let _ = move_file(&dest, &src);
            return Err(e);
        }
        // Rename cached artwork to match.
        for (kind, path) in self.media(rom.id)? {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_string())
                .unwrap_or_default();
            let target = self
                .media_dir(system, &kind)
                .join(format!("{new_stem}.{ext}"));
            if target != path {
                fs::create_dir_all(target.parent().unwrap())?;
                if move_file(&path, &target).is_ok() {
                    self.set_media(rom.id, &kind, Some(&target), None)?;
                }
            }
        }
        Ok(true)
    }

    /// Find active games whose files are missing, and put back the ones whose
    /// files ended up in the trash (an earlier version could move a file
    /// there and then fail to record it). A file is only put back if its
    /// checksum (or, failing that, its size) matches the game.
    pub fn find_lost_files(&self, rep: &dyn crate::progress::Reporter) -> Result<LostFiles> {
        let mut out = LostFiles::default();
        let roms = self.active()?;
        let n = roms.len();
        let mut lost = vec![];
        for (i, r) in roms.into_iter().enumerate() {
            if i % 500 == 0 {
                rep.progress(i, n, "Checking files…");
            }
            if rep.cancelled() {
                return Ok(out);
            }
            if !self.root.join(&r.path).exists() {
                lost.push(r);
            }
        }
        let trash = self.root.join("trash");
        let mut still: Vec<&Rom> = vec![];
        for (i, r) in lost.iter().enumerate() {
            rep.progress(i, lost.len(), &r.stem);
            let sys_trash = trash.join(&r.system);
            let mut dirs = vec![sys_trash.clone()];
            if let Ok(rd) = fs::read_dir(&sys_trash) {
                dirs.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
            }
            let names: Vec<std::ffi::OsString> = r
                .files
                .iter()
                .map(|f| Path::new(f).file_name().unwrap_or_default().to_os_string())
                .collect();
            let found = dirs.iter().find(|d| {
                let main = d.join(&names[0]);
                if !main.exists() || !names.iter().all(|nm| d.join(nm).exists()) {
                    return false;
                }
                let size_matches =
                    || names.iter().map(|nm| path_size(&d.join(nm))).sum::<u64>() == r.total_size;
                match &r.crc {
                    // Disc games are checksummed by their tracks, so a sheet
                    // file's checksum can differ: fall back to the size.
                    Some(want) => match crate::hashing::content_crc(&main) {
                        Ok((got, _)) if want.eq_ignore_ascii_case(&got) => true,
                        _ => r.files.len() > 1 && size_matches(),
                    },
                    None => size_matches(),
                }
            });
            let Some(d) = found else {
                still.push(r);
                continue;
            };
            let mut ok = true;
            for (f, nm) in r.files.iter().zip(&names) {
                let dst = self.root.join(f);
                if dst.exists() {
                    continue;
                }
                if let Some(parent) = dst.parent() {
                    fs::create_dir_all(parent)?;
                }
                if move_file(&d.join(nm), &dst).is_err() {
                    ok = false;
                }
            }
            if ok {
                out.restored += 1;
            } else {
                still.push(r);
            }
        }
        if !still.is_empty() && !rep.cancelled() {
            self.find_renamed(&mut still, &mut out, rep)?;
        }
        for r in &still {
            out.missing.push(r.stem.clone());
            out.missing_ids.push(r.id);
        }
        rep.progress(1, 1, "Done");
        Ok(out)
    }

    /// Second look for games whose files are missing: a file under `roms/`
    /// that no game claims, with the same size (and checksum, where the game
    /// has one) is the game's file under another name. That's what a rename
    /// left behind when an earlier version lost the database's record of it.
    /// Games found are pointed at their file and taken out of `lost`.
    fn find_renamed(
        &self,
        lost: &mut Vec<&Rom>,
        out: &mut LostFiles,
        rep: &dyn crate::progress::Reporter,
    ) -> Result<()> {
        rep.progress(0, 1, "Looking for renamed files…");
        let mut claimed: std::collections::HashSet<String> = std::collections::HashSet::new();
        {
            let mut st = self.db.prepare("SELECT files FROM roms")?;
            let rows = st.query_map([], |row| row.get::<_, String>(0))?;
            for f in rows.flatten() {
                for p in serde_json::from_str::<Vec<String>>(&f).unwrap_or_default() {
                    claimed.insert(p.to_lowercase());
                }
            }
        }
        // Unclaimed files by size.
        let mut by_size: std::collections::HashMap<u64, Vec<PathBuf>> =
            std::collections::HashMap::new();
        for e in walkdir::WalkDir::new(self.root.join("roms"))
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file())
        {
            let relp = rel(&self.root, e.path());
            if claimed.contains(&relp.to_lowercase()) {
                continue;
            }
            if let Ok(m) = e.metadata() {
                by_size
                    .entry(m.len())
                    .or_default()
                    .push(e.path().to_path_buf());
            }
        }
        if by_size.is_empty() {
            return Ok(());
        }
        let ext_of = |p: &Path| {
            p.extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        };
        let n = lost.len();
        let mut found_ids = std::collections::HashSet::new();
        for (i, r) in lost.iter().enumerate() {
            if rep.cancelled() {
                break;
            }
            if i % 50 == 0 {
                rep.progress(i, n, "Looking for renamed files…");
            }
            // The main file's size: the game's size less its other files,
            // which must all be where the library expects them.
            let mut size = r.total_size;
            let mut others_ok = true;
            for f in r.files.iter().skip(1) {
                let p = self.root.join(f);
                if p.exists() {
                    size = size.saturating_sub(path_size(&p));
                } else {
                    others_ok = false;
                }
            }
            if !others_ok {
                continue;
            }
            let want_ext = ext_of(Path::new(&r.path));
            let Some(cands) = by_size.get_mut(&size) else {
                continue;
            };
            let same_ext: Vec<usize> = (0..cands.len())
                .filter(|&k| ext_of(&cands[k]) == want_ext)
                .collect();
            // With a checksum, the file must match it. Without one (or for a
            // disc game, checksummed by its tracks), only a single file of
            // that size and type will do.
            let pick = match &r.crc {
                Some(want) if r.files.len() == 1 => same_ext.iter().copied().find(|&k| {
                    crate::hashing::content_crc(&cands[k])
                        .is_ok_and(|(got, _)| want.eq_ignore_ascii_case(&got))
                }),
                _ if same_ext.len() == 1 => Some(same_ext[0]),
                _ => None,
            };
            let Some(k) = pick else {
                continue;
            };
            let file = cands.swap_remove(k);
            let relp = rel(&self.root, &file);
            // Its system is the folder it's in: roms/<system>/...
            let system = relp
                .strip_prefix("roms/")
                .and_then(|x| x.split('/').next())
                .filter(|sys| crate::systems::get(sys).is_some())
                .unwrap_or(&r.system)
                .to_string();
            let stem = file
                .file_stem()
                .map(|x| x.to_string_lossy().to_string())
                .unwrap_or_else(|| r.stem.clone());
            let mut files = vec![relp];
            files.extend(r.files.iter().skip(1).cloned());
            self.set_location(r.id, &system, &files, &stem)?;
            out.found += 1;
            found_ids.insert(r.id);
        }
        lost.retain(|r| !found_ids.contains(&r.id));
        Ok(())
    }

    /// Where `relocate_rom` would put this ROM, relative to the library root.
    pub fn target_path(&self, rom: &Rom, system: &str, new_stem: &str) -> String {
        let (_, ext) = split_name(Path::new(&rom.path));
        format!("roms/{system}/{}{ext}", naming::safe_filename(new_stem))
    }

    /// The ROM whose main file is at this path (relative to the root), if any.
    pub fn find_by_path(&self, relpath: &str) -> Result<Option<Rom>> {
        let found = self
            .db
            .query_row(
                "SELECT id FROM roms WHERE path = ?1 COLLATE NOCASE ORDER BY status = 'active' DESC",
                [relpath],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        found.map(|id| self.get(id)).transpose()
    }

    /// Give `keep` what we know about `other`, a copy of the same game: its
    /// tags, play history, genre, and artwork `keep` doesn't have.
    pub fn merge_details(&self, keep: i64, other: &Rom) -> Result<()> {
        for t in &other.tags {
            self.add_tag(&[keep], t)?;
        }
        self.db.execute(
            "UPDATE roms SET played = MAX(played, ?1), play_count = MAX(play_count, ?2), \
             last_played = CASE WHEN ?3 IS NULL THEN last_played ELSE MAX(COALESCE(last_played, 0), ?3) END, \
             genre = COALESCE(genre, ?4) WHERE id = ?5",
            params![
                other.played as i64,
                other.play_count as i64,
                other.last_played,
                other.genre,
                keep
            ],
        )?;
        let kept = self.get(keep)?;
        let have = self.media(keep)?;
        for (kind, path) in self.media(other.id)? {
            if have.contains_key(&kind) {
                continue;
            }
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_string())
                .unwrap_or_default();
            let target = self
                .media_dir(&kept.system, &kind)
                .join(format!("{}.{ext}", kept.stem));
            fs::create_dir_all(target.parent().unwrap())?;
            if move_file(&path, &target).is_ok() {
                self.set_media(keep, &kind, Some(&target), None)?;
            }
        }
        Ok(())
    }

    /// Record an arcade set's full name and re-derive its title, region and flags.
    pub fn set_alt_name(&self, rom_id: i64, full_name: &str) -> Result<()> {
        let mut p = naming::parse_arcade(full_name);
        p.flags.remove("bios"); // arcade BIOS sets (neogeo.zip) must stay with the games
        let flags: Vec<&String> = p.flags.iter().collect();
        self.db.execute(
            "UPDATE roms SET alt_name=?1, title=?2, key=?3, regions=?4, revision=?5, flags=?6 WHERE id=?7",
            params![
                full_name,
                p.title,
                p.key,
                serde_json::to_string(&p.regions).unwrap(),
                serde_json::to_string(&p.revision).unwrap(),
                serde_json::to_string(&flags).unwrap(),
                rom_id
            ],
        )?;
        Ok(())
    }

    /// Point a game at a new main file (a CHD made from its disc, say) that
    /// replaces all its files. The old files go to the Trash as an entry of
    /// their own, which is returned. Tags, play state, artwork and ratings
    /// stay with the game.
    pub fn switch_to_file(&self, rom: &Rom, new_main: &Path, reason: &str) -> Result<i64> {
        let new_rel = rel(&self.root, new_main);
        let size = path_size(new_main) as i64;
        let files_json = serde_json::to_string(&rom.files).unwrap_or_default();
        let cols: Vec<String> = self
            .db
            .prepare("SELECT name FROM pragma_table_info('roms') WHERE name != 'id'")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<_>>()?;
        let select: Vec<String> = cols
            .iter()
            .map(|c| match c.as_str() {
                "path" => "?2".to_string(),
                "files" => "?3".to_string(),
                "total_size" => "?4".to_string(),
                "status" => "'active'".to_string(),
                "status_reason" => "NULL".to_string(),
                other => other.to_string(),
            })
            .collect();
        self.db.execute(
            "UPDATE roms SET path = ?1, files = ?2, total_size = ?3 WHERE id = ?4",
            params![
                new_rel,
                serde_json::to_string(&[&new_rel]).unwrap_or_default(),
                size,
                rom.id
            ],
        )?;
        let undo = || {
            let _ = self.db.execute(
                "UPDATE roms SET path = ?1, files = ?2, total_size = ?3 WHERE id = ?4",
                params![rom.path, files_json, rom.total_size as i64, rom.id],
            );
        };
        let copied = self.db.execute(
            &format!(
                "INSERT INTO roms ({}) SELECT {} FROM roms WHERE id = ?1",
                cols.join(", "),
                select.join(", ")
            ),
            params![rom.id, rom.path, files_json, rom.total_size as i64],
        );
        if let Err(e) = copied {
            undo();
            return Err(e.into());
        }
        let old_id = self.db.last_insert_rowid();
        let old = self.get(old_id)?;
        if let Err(e) = self.trash(&old, reason) {
            let _ = self.db.execute("DELETE FROM roms WHERE id = ?1", [old_id]);
            undo();
            return Err(e);
        }
        Ok(old_id)
    }

    /// Start a batch of changes, saved together by [`Batch::commit`]. If
    /// anything goes wrong first, dropping the batch undoes all of it, so a
    /// failure can't leave the database half changed or a change left open.
    pub fn batch(&self) -> Result<Batch<'_>> {
        self.db.execute_batch("BEGIN")?;
        Ok(Batch {
            db: &self.db,
            open: true,
        })
    }
}

/// Changes being made together; see [`Library::batch`].
pub struct Batch<'a> {
    db: &'a Connection,
    open: bool,
}

impl Batch<'_> {
    /// Save the changes so far.
    pub fn commit(mut self) -> Result<()> {
        self.db.execute_batch("COMMIT")?;
        self.open = false;
        Ok(())
    }

    /// Save the changes so far and carry on in a new batch.
    pub fn checkpoint(&mut self) -> Result<()> {
        self.db.execute_batch("COMMIT")?;
        self.open = false;
        self.db.execute_batch("BEGIN")?;
        self.open = true;
        Ok(())
    }
}

impl Drop for Batch<'_> {
    fn drop(&mut self) {
        if self.open {
            let _ = self.db.execute_batch("ROLLBACK");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(p: &Path, data: &[u8]) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, data).unwrap();
    }

    /// A batch that fails part way is undone, and the next one works.
    #[test]
    fn a_failed_batch_is_undone() {
        let tmp = tempfile::tempdir().unwrap();
        let lib = Library::create(&tmp.path().join("lib")).unwrap();
        let mode: String = lib
            .db
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode.to_lowercase(), "wal");
        let count = |lib: &Library| -> i64 {
            lib.db
                .query_row("SELECT COUNT(*) FROM compat_lists", [], |r| r.get(0))
                .unwrap()
        };
        let add = |lib: &Library, name: &str| {
            lib.db
                .execute(
                    "INSERT INTO compat_lists VALUES (?1, NULL, NULL, '', 0)",
                    [name],
                )
                .unwrap();
        };
        let failing = || -> Result<()> {
            let tx = lib.batch()?;
            add(&lib, "half");
            Err(Error::Other("went wrong".into()))?;
            tx.commit()
        };
        assert!(failing().is_err());
        assert_eq!(count(&lib), 0);
        let tx = lib.batch().unwrap();
        add(&lib, "whole");
        tx.commit().unwrap();
        assert_eq!(count(&lib), 1);
    }

    // Audit item 13: a move that fails for any reason other than crossing
    // drives isn't turned into copy-then-delete, which left a stray copy.
    #[test]
    fn a_failed_move_leaves_no_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Game");
        write(&src.join("game.exe"), b"game");
        // A folder that's already there, with something in it: the rename
        // fails ("not empty"), and nothing may be copied into it.
        let dst = tmp.path().join("Taken");
        write(&dst.join("other.txt"), b"other");
        assert!(move_file(&src, &dst).is_err());
        assert!(src.join("game.exe").exists());
        assert!(!dst.join("game.exe").exists());
    }

    // Audit item 13: a game of several files that fails part way is put
    // back as it was.
    #[test]
    fn a_game_that_fails_part_way_is_put_back() {
        let tmp = tempfile::tempdir().unwrap();
        let cue = tmp.path().join("src/Game.cue");
        write(&cue, b"cue");
        let missing = tmp.path().join("src/Game (Track 2).bin");
        let lib = tmp.path().join("lib");
        fs::create_dir_all(&lib).unwrap();
        let pairs = vec![
            (cue.clone(), lib.join("Game.cue")),
            (missing, lib.join("Game (Track 2).bin")),
        ];
        assert!(place_files(&pairs, true).is_err());
        assert!(cue.exists(), "the moved sheet is moved back");
        assert!(!lib.join("Game.cue").exists());
        assert!(place_files(&pairs, false).is_err());
        assert!(
            !lib.join("Game.cue").exists(),
            "the copied sheet is removed"
        );
    }
}
