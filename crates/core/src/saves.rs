//! Save backups: copy a card's game saves into the library, keep the last
//! few versions, and put one back when a card fails or a save goes wrong.
//!
//! Each firmware keeps saves somewhere different:
//!
//! * Onion OS: `Saves/CurrentProfile/saves/` and `…/states/`
//! * muOS: `MUOS/save/file/` and `MUOS/save/state/`
//! * Knulli / Batocera: `saves/` (the share, so also `\\BATOCERA\share`)
//! * NextUI / MinUI: `Saves/`
//! * EmulationStation (ArkOS, ROCKNIX, AmberELEC): next to the games in
//!   `roms/<system>/`, so only save-looking files are picked up there
//! * ES-DE: RetroArch's `RetroArch/saves/` and `…/states/` when they're on
//!   the card; standalone emulators keep their own and aren't covered
//!
//! Backups live in `LIBRARY/saves/<card name>/<date time>/`, holding the
//! files at the same paths as on the card plus a `backup.json`. A backup is
//! only made when something changed since the last one, files that didn't
//! change are hard links to the previous copy where the disk allows it, and
//! the newest [`KEEP`] are kept.

use crate::profiles::{self, Profile};
use crate::progress::Reporter;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// How many backups to keep per card.
pub const KEEP: usize = 10;
pub const SAVES_DIR: &str = "saves";
const MANIFEST: &str = "backup.json";
const PARTIAL: &str = ".partial";

/// A folder on the card that holds saves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveDir {
    /// Relative to the card's top folder, '/'-separated.
    pub dir: &'static str,
    /// The folder also holds games: take only files that look like saves.
    pub only_save_files: bool,
}

const fn all(dir: &'static str) -> SaveDir {
    SaveDir {
        dir,
        only_save_files: false,
    }
}

/// Where a firmware keeps saves and save states.
pub fn save_dirs(profile: &Profile) -> Vec<SaveDir> {
    match profile.id {
        "onion" => vec![
            all("Saves/CurrentProfile/saves"),
            all("Saves/CurrentProfile/states"),
        ],
        "muos" => vec![all("MUOS/save/file"), all("MUOS/save/state")],
        "batocera" => vec![all("saves")],
        "nextui" => vec![all("Saves")],
        "emulationstation" => vec![SaveDir {
            dir: profile.roms_root,
            only_save_files: true,
        }],
        "esde" => vec![all("RetroArch/saves"), all("RetroArch/states")],
        _ => vec![],
    }
}

/// Where saves are, in words, for the UI.
pub fn where_saves_are(profile: &Profile) -> String {
    let dirs = save_dirs(profile);
    if dirs.is_empty() {
        return "This layout has no saves to back up.".into();
    }
    if dirs.iter().any(|d| d.only_save_files) {
        return format!(
            "Saves sit next to the games in {}/ on this firmware.",
            profiles::join(&[profile.roms_root])
        );
    }
    let list = dirs
        .iter()
        .map(|d| format!("{}/", d.dir))
        .collect::<Vec<_>>()
        .join(" and ");
    format!("Saves are in {list} on this firmware.")
}

/// A file a game saved into: battery saves, memory cards, save states.
pub fn looks_like_save(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some((stem, ext)) = lower.rsplit_once('.') else {
        return false;
    };
    if stem.is_empty() {
        return false;
    }
    const EXTS: &[&str] = &[
        "srm", "sav", "rtc", "eep", "fla", "sra", "mpk", "mcd", "mcr", "dsv", "nv", "sv",
    ];
    EXTS.contains(&ext)
        // RetroArch states: .state, .state1 … .state99, .state.auto
        || ext.strip_prefix("state").is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))
        || (ext == "auto" && stem.ends_with(".state"))
}

/// Junk operating systems leave on cards.
fn is_junk(name: &str) -> bool {
    name.starts_with("._")
        || name.eq_ignore_ascii_case(".DS_Store")
        || name.eq_ignore_ascii_case("Thumbs.db")
        || name.eq_ignore_ascii_case("desktop.ini")
}

/// A save file on a card or in a backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveFile {
    /// Relative to the card's top folder, '/'-separated.
    pub path: String,
    pub size: u64,
}

/// The save files on a card, sorted by path.
pub fn find_saves(card: &Path, profile: &Profile) -> Vec<SaveFile> {
    let mut out = Vec::new();
    for sd in save_dirs(profile) {
        let base = card.join(sd.dir);
        if !base.is_dir() {
            continue;
        }
        for e in WalkDir::new(&base).into_iter().filter_map(|e| e.ok()) {
            if !e.file_type().is_file() {
                continue;
            }
            let name = e.file_name().to_string_lossy();
            if is_junk(&name) || (sd.only_save_files && !looks_like_save(&name)) {
                continue;
            }
            let Ok(rel) = e.path().strip_prefix(card) else {
                continue;
            };
            let path = rel.to_string_lossy().replace('\\', "/");
            // Never back up the card's own Tabularium bookkeeping.
            if path.starts_with(crate::collection::MANIFEST_DIR) {
                continue;
            }
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            out.push(SaveFile { path, size });
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out.dedup_by(|a, b| a.path == b.path);
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Manifest {
    card: String,
    profile: String,
    /// Unix seconds.
    created: f64,
    files: Vec<SaveFile>,
}

/// One backup of a card's saves.
#[derive(Debug, Clone, PartialEq)]
pub struct Backup {
    /// The folder name, e.g. "2026-12-16 14-32-05".
    pub id: String,
    pub path: PathBuf,
    pub profile: String,
    /// Unix seconds.
    pub created: f64,
    pub files: usize,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default)]
pub struct BackupReport {
    /// Save files found on the card.
    pub found: usize,
    pub bytes: u64,
    /// The backup made, or None when nothing was found or nothing changed.
    pub created: Option<String>,
    /// Nothing changed since the last backup.
    pub unchanged: bool,
    /// Old backups removed to stay at [`KEEP`].
    pub pruned: usize,
}

impl BackupReport {
    /// A one-line summary for the UI.
    pub fn summary(&self) -> String {
        if self.found == 0 {
            "Saves: none found on the card.".into()
        } else if self.unchanged {
            format!(
                "Saves: {}, no changes since the last backup.",
                crate::count(self.found, "file", "files")
            )
        } else {
            format!(
                "Saves: backed up {}, {}.",
                crate::count(self.found, "file", "files"),
                crate::human_size(self.bytes)
            )
        }
    }
}

/// Where a card's backups are kept.
pub fn card_dir(lib_root: &Path, card_name: &str) -> PathBuf {
    lib_root.join(SAVES_DIR).join(card_name)
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// "2026-12-16 14-32-05" (UTC; safe in file names everywhere).
fn stamp(t: f64) -> String {
    let secs = t.max(0.0) as i64;
    let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
    format!("{} {h:02}-{m:02}-{s:02}", crate::utc_date(t))
}

/// A card's backups, newest first.
pub fn list(lib_root: &Path, card_name: &str) -> Vec<Backup> {
    let dir = card_dir(lib_root, card_name);
    let Ok(rd) = fs::read_dir(&dir) else {
        return vec![];
    };
    let mut out: Vec<Backup> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            if id.ends_with(PARTIAL) {
                return None;
            }
            let m: Manifest =
                serde_json::from_slice(&fs::read(e.path().join(MANIFEST)).ok()?).ok()?;
            Some(Backup {
                id,
                path: e.path(),
                profile: m.profile,
                created: m.created,
                files: m.files.len(),
                bytes: m.files.iter().map(|f| f.size).sum(),
            })
        })
        .collect();
    out.sort_by(|a, b| b.created.total_cmp(&a.created).then(b.id.cmp(&a.id)));
    out
}

fn read_manifest(backup: &Path) -> Result<Manifest> {
    let data = fs::read(backup.join(MANIFEST))?;
    serde_json::from_slice(&data).map_err(|e| Error::Other(format!("Backup list unreadable: {e}")))
}

/// Whether two files hold the same bytes.
fn same_file(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (fs::metadata(a), fs::metadata(b)) else {
        return false;
    };
    if ma.len() != mb.len() {
        return false;
    }
    let (Ok(mut fa), Ok(mut fb)) = (fs::File::open(a), fs::File::open(b)) else {
        return false;
    };
    let mut ba = vec![0u8; 64 * 1024];
    let mut bb = vec![0u8; 64 * 1024];
    loop {
        let na = match fa.read(&mut ba) {
            Ok(n) => n,
            Err(_) => return false,
        };
        if na == 0 {
            return true;
        }
        if fb.read_exact(&mut bb[..na]).is_err() || ba[..na] != bb[..na] {
            return false;
        }
    }
}

fn copy_into(src: &Path, dest: &Path) -> std::io::Result<()> {
    if let Some(p) = dest.parent() {
        fs::create_dir_all(p)?;
    }
    fs::copy(src, dest).map(|_| ())
}

/// Copy the card's saves into a new backup, unless nothing changed since
/// the last one. Older backups beyond [`KEEP`] are removed.
pub fn backup(
    lib_root: &Path,
    card_name: &str,
    profile: &Profile,
    card: &Path,
    rep: &dyn Reporter,
) -> Result<BackupReport> {
    backup_keeping(lib_root, card_name, profile, card, None, rep)
}

/// [`backup`], but never removing the backup named `keep`, even when it's
/// one of the oldest. A restore uses this so its safety backup can't prune
/// the very backup being put back.
fn backup_keeping(
    lib_root: &Path,
    card_name: &str,
    profile: &Profile,
    card: &Path,
    keep: Option<&str>,
    rep: &dyn Reporter,
) -> Result<BackupReport> {
    let files = find_saves(card, profile);
    let mut report = BackupReport {
        found: files.len(),
        bytes: files.iter().map(|f| f.size).sum(),
        ..Default::default()
    };
    if files.is_empty() {
        return Ok(report);
    }
    let dir = card_dir(lib_root, card_name);
    let latest = list(lib_root, card_name).into_iter().next();
    let previous = latest
        .as_ref()
        .and_then(|b| read_manifest(&b.path).ok().map(|m| (b.path.clone(), m)));

    // Unchanged when the same files hold the same bytes.
    if let Some((prev_dir, m)) = &previous {
        if m.profile == profile.id
            && m.files.len() == files.len()
            && m.files.iter().zip(&files).all(|(a, b)| {
                a.path == b.path && same_file(&prev_dir.join(&a.path), &card.join(&b.path))
            })
        {
            report.unchanged = true;
            return Ok(report);
        }
    }

    let created = now();
    let mut id = stamp(created);
    let mut n = 2;
    while dir.join(&id).exists() {
        id = format!("{} ({n})", stamp(created));
        n += 1;
    }
    let partial = dir.join(format!("{id}{PARTIAL}"));
    if partial.exists() {
        fs::remove_dir_all(&partial)?;
    }
    fs::create_dir_all(&partial)?;
    rep.log(format!(
        "Backing up {}",
        crate::count(files.len(), "save file", "save files")
    ));
    let total = files.len();
    for (i, f) in files.iter().enumerate() {
        if rep.cancelled() {
            let _ = fs::remove_dir_all(&partial);
            return Err(Error::Other("Save backup cancelled.".into()));
        }
        rep.progress(i, total, &f.path);
        let src = card.join(&f.path);
        let dest = partial.join(&f.path);
        // Share unchanged files with the previous backup to save space.
        let linked = previous.as_ref().is_some_and(|(prev_dir, _)| {
            let old = prev_dir.join(&f.path);
            same_file(&old, &src)
                && dest.parent().is_some_and(|p| fs::create_dir_all(p).is_ok())
                && fs::hard_link(&old, &dest).is_ok()
        });
        if !linked {
            copy_into(&src, &dest)?;
        }
    }
    let manifest = Manifest {
        card: card_name.to_string(),
        profile: profile.id.to_string(),
        created,
        files,
    };
    fs::write(
        partial.join(MANIFEST),
        serde_json::to_vec_pretty(&manifest).map_err(|e| Error::Other(e.to_string()))?,
    )?;
    fs::rename(&partial, dir.join(&id))?;
    rep.progress(total, total, "");
    report.created = Some(id);
    report.pruned = prune(lib_root, card_name, keep)?;
    Ok(report)
}

/// Remove backups beyond the newest [`KEEP`], and any left half-made.
/// The backup named `keep`, if any, is left alone; the next backup trims it.
fn prune(lib_root: &Path, card_name: &str, keep: Option<&str>) -> Result<usize> {
    let dir = card_dir(lib_root, card_name);
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.filter_map(|e| e.ok()) {
            if e.file_name().to_string_lossy().ends_with(PARTIAL) {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }
    let mut removed = 0;
    for b in list(lib_root, card_name).into_iter().skip(KEEP) {
        if keep == Some(b.id.as_str()) {
            continue;
        }
        fs::remove_dir_all(&b.path)?;
        removed += 1;
    }
    Ok(removed)
}

#[derive(Debug, Clone, Default)]
pub struct RestoreReport {
    /// What was on the card, backed up before restoring.
    pub safety: BackupReport,
    /// Files written to the card.
    pub restored: usize,
    /// Files already the same on the card.
    pub unchanged: usize,
}

/// Put a backup's saves back on the card. The card's current saves are
/// backed up first, files are overwritten only where the backup has them,
/// and nothing else on the card is touched.
pub fn restore(
    lib_root: &Path,
    card_name: &str,
    backup_id: &str,
    profile: &Profile,
    card: &Path,
    rep: &dyn Reporter,
) -> Result<RestoreReport> {
    let src_dir = card_dir(lib_root, card_name).join(backup_id);
    let m = read_manifest(&src_dir)?;
    if m.profile != profile.id {
        let from = profiles::get(&m.profile)
            .map(|p| p.label)
            .unwrap_or(&m.profile);
        return Err(Error::Other(format!(
            "That backup came from a card set up for {from}, but this card is set up for {}. \
             Their save folders differ, so it can't be put back here.",
            profile.label
        )));
    }
    if !card.is_dir() {
        return Err(Error::Other(format!(
            "Can't find the card at {}.",
            card.display()
        )));
    }
    let mut report = RestoreReport {
        safety: backup_keeping(lib_root, card_name, profile, card, Some(backup_id), rep)?,
        ..Default::default()
    };
    let total = m.files.len();
    for (i, f) in m.files.iter().enumerate() {
        if rep.cancelled() {
            break;
        }
        rep.progress(i, total, &f.path);
        let from = src_dir.join(&f.path);
        let to = card.join(&f.path);
        if same_file(&from, &to) {
            report.unchanged += 1;
            continue;
        }
        // Write beside it, then swap, so a pulled card never holds half a save.
        let tmp = to.with_file_name(format!(
            "{}.tabularium-tmp",
            to.file_name().unwrap_or_default().to_string_lossy()
        ));
        copy_into(&from, &tmp)?;
        fs::rename(&tmp, &to)?;
        report.restored += 1;
    }
    rep.progress(total, total, "");
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_files_are_told_from_games() {
        for s in [
            "Pokemon Crystal.srm",
            "Final Fantasy VII (Disc 1).mcd",
            "Super Metroid.state",
            "Super Metroid.state3",
            "Super Metroid.state.auto",
            "Zelda.SAV",
        ] {
            assert!(looks_like_save(s), "{s}");
        }
        for s in [
            "Zelda.sfc",
            "Crash.cue",
            "Crash.bin",
            "gamelist.xml",
            ".srm",
            "state",
            "x.auto",
        ] {
            assert!(!looks_like_save(s), "{s}");
        }
    }

    #[test]
    fn every_card_firmware_has_save_folders() {
        for p in profiles::PROFILES {
            assert_eq!(save_dirs(p).is_empty(), !p.is_card(), "{}", p.id);
        }
    }

    #[test]
    fn stamps_are_file_name_safe() {
        assert_eq!(stamp(0.0), "1970-01-01 00-00-00");
        assert_eq!(stamp(1_765_891_925.0), "2025-12-16 13-32-05");
    }
}
