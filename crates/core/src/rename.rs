//! Give ROMs proper names: official No-Intro names found by checksum, or at
//! least without "003 - " style numbering.

use crate::dats::{self, Dats};
use crate::detect::{self, RomSet};
use crate::hashing::content_crc;
use crate::library::{Library, Rom};
use crate::progress::Reporter;
use crate::{systems, Result};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

fn eligible(system: &str) -> bool {
    systems::get(system).is_some_and(|s| !s.disc_based)
        && !systems::is_arcade(system)
        && !systems::folder_games(system)
}

/// During import: set `rename` (and fix `system`) on detected sets.
pub fn plan_import(
    sets: &mut [RomSet],
    mut dats: Option<&mut Dats>,
    strip_numbers: bool,
    rep: &dyn Reporter,
) {
    let mut by_dir: HashMap<PathBuf, Vec<String>> = HashMap::new();
    for rs in sets.iter() {
        if let Some(dir) = rs.main.parent() {
            let stem = rs
                .main
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            by_dir.entry(dir.to_path_buf()).or_default().push(stem);
        }
    }
    let numbered_dirs: Vec<&PathBuf> = by_dir
        .iter()
        .filter(|(_, v)| dats::mostly_numbered(v.iter().map(|s| s.as_str())))
        .map(|(k, _)| k)
        .collect();
    let total = sets.len();
    for (i, rs) in sets.iter_mut().enumerate() {
        if rep.cancelled() {
            return;
        }
        if i % 50 == 0 {
            rep.progress(i, total, "Looking up official names…");
        }
        let Some(sys) = rs.system else { continue };
        if systems::is_arcade(sys.id) && rs.companions.is_empty() {
            // "1943kai (2).zip" comes in as "1943kai.zip".
            let stem = rs.main.file_stem().unwrap_or_default().to_string_lossy();
            if let Some(base) = crate::naming::strip_copy_number(&stem) {
                rs.rename = Some(base);
            }
            continue;
        }
        if !eligible(sys.id) || !rs.companions.is_empty() || !rs.main.is_file() {
            continue;
        }
        if let Some(d) = dats.as_deref_mut() {
            if !d.is_loaded(sys.id) {
                rep.progress(
                    i,
                    total,
                    &format!("Getting the official name list for {}…", sys.display_name()),
                );
            }
            let crc = match &rs.crc {
                Some((c, _)) => Some(c.clone()),
                None => content_crc(&rs.main).ok().map(|c| c.0),
            };
            if let Some(crc) = crc {
                let crcs = dats::candidate_crcs(&rs.main, &crc);
                let hint = detect::folder_hint(&rs.main, None).map(|h| h.id);
                if let Some((sys_id, name)) = d.identify(&crcs, sys.id, hint) {
                    rs.system = systems::get(&sys_id);
                    rs.rename = Some(name);
                    continue;
                }
            }
        }
        if strip_numbers
            && rs
                .main
                .parent()
                .is_some_and(|p| numbered_dirs.iter().any(|d| d.as_path() == p))
        {
            let stem = rs
                .main
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            rs.rename = dats::strip_numbering(&stem);
        }
    }
}

#[derive(Debug, Clone)]
pub struct NameChange {
    pub rom: Rom,
    pub new_system: String,
    pub new_stem: String,
    /// "official name" or "numbering removed".
    pub why: &'static str,
}

/// A ROM that couldn't take its new name because another file already has it.
#[derive(Debug, Clone)]
pub struct Conflict {
    pub change: NameChange,
    /// The library ROM that already has the name; None if the file isn't one
    /// of the library's.
    pub holder: Option<Rom>,
    /// Both files have the same contents: the same game twice.
    pub same_content: bool,
    /// The ROM that has the name matches the official list by checksum: it
    /// is a good copy of some game, whatever it's called.
    pub holder_official: bool,
}

impl Conflict {
    /// Whether this ROM matched the official list by checksum.
    fn renamed_official(&self) -> bool {
        self.change.why == "official name"
    }

    /// Whether Merge may keep one copy and trash the other. Only when the
    /// two files are the same, or when exactly one of them matches the
    /// official list (the other is then an unlisted copy of that game).
    /// Two different files that are both listed, or both unlisted, may be
    /// two different good games (a USA and a Japan release with swapped
    /// names, say), so Merge leaves them alone.
    pub fn can_merge(&self) -> bool {
        self.holder.is_some()
            && (self.same_content || self.renamed_official() != self.holder_official)
    }

    /// Which copy a merge keeps: the one already named, unless this ROM
    /// matched the official list by checksum and the other file doesn't.
    pub fn keeps_holder(&self) -> bool {
        self.same_content || !self.renamed_official() || self.holder_official
    }
}

#[derive(Debug, Clone, Default)]
pub struct FixReport {
    pub changes: Vec<NameChange>,
    pub applied: usize,
    pub conflicts: Vec<Conflict>,
    pub errors: Vec<String>,
    pub checked: usize,
}

/// Console games that are really arcade sets: a zip of many chip dumps whose
/// name is on the MAME / FBNeo list.
fn misfiled_arcade(
    lib: &Library,
    roms: &[Rom],
    fetch: &crate::http::Fetcher,
    rep: &dyn Reporter,
) -> Vec<NameChange> {
    let candidates: Vec<&Rom> = roms
        .iter()
        .filter(|r| r.path.to_lowercase().ends_with(".zip"))
        .filter(|r| detect::zip_is_arcade_set(&lib.abspath(&r.path)))
        .collect();
    if candidates.is_empty() {
        return vec![];
    }
    rep.progress(0, 0, "Checking the arcade game list…");
    let Some(names) = crate::metadata::arcade_names(&crate::metadata::cache_dir(lib), fetch) else {
        return vec![];
    };
    candidates
        .into_iter()
        .filter_map(|r| {
            let set = crate::naming::strip_copy_number(&r.stem).unwrap_or_else(|| r.stem.clone());
            if !names.contains_key(&set.to_lowercase()) {
                return None;
            }
            let arcade = detect::folder_hint(Path::new(r.source_path().unwrap_or("")), None)
                .filter(|s| systems::is_arcade(s.id))
                .map(|s| s.id)
                .unwrap_or("arcade");
            Some(NameChange {
                rom: r.clone(),
                new_system: arcade.to_string(),
                new_stem: set,
                why: "arcade set, not a console game",
            })
        })
        .collect()
}

/// Work out (and optionally apply) better names for ROMs already in the library.
pub fn fix_library(
    lib: &Library,
    dats: Option<&mut Dats>,
    strip_numbers: bool,
    apply: bool,
    rep: &dyn Reporter,
) -> Result<FixReport> {
    let roms: Vec<Rom> = lib
        .active()?
        .into_iter()
        .filter(|r| eligible(&r.system) && r.files.len() == 1)
        .collect();
    let mut report = FixReport {
        checked: roms.len(),
        ..Default::default()
    };
    let mut unmatched: BTreeMap<String, Vec<&Rom>> = BTreeMap::new();
    let mut dats = dats;
    // Arcade sets filed as a console's games (a chip dump with that console's
    // extension fooled the importer): back to arcade, under their set name.
    let misfiled = match dats.as_deref() {
        Some(d) => misfiled_arcade(lib, &roms, d.fetcher(), rep),
        None => vec![],
    };
    let moved: std::collections::HashSet<i64> = misfiled.iter().map(|c| c.rom.id).collect();
    report.changes.extend(misfiled);
    for (i, r) in roms.iter().enumerate() {
        if rep.cancelled() {
            break;
        }
        if moved.contains(&r.id) {
            continue;
        }
        if i % 25 == 0 {
            rep.progress(i, roms.len(), &r.stem);
        }
        let path = lib.abspath(&r.path);
        let found = match (dats.as_deref_mut(), &r.crc) {
            (Some(d), Some(crc)) => {
                let crcs = dats::candidate_crcs(&path, crc);
                let hint = detect::folder_hint(Path::new(r.source_path().unwrap_or("")), None)
                    .map(|h| h.id);
                d.identify(&crcs, &r.system, hint)
            }
            _ => None,
        };
        match found {
            Some((sys, name)) => {
                let name = crate::naming::safe_filename(&name);
                if name != r.stem || sys != r.system {
                    report.changes.push(NameChange {
                        rom: r.clone(),
                        new_system: sys,
                        new_stem: name,
                        why: "official name",
                    });
                }
            }
            None => unmatched.entry(r.system.clone()).or_default().push(r),
        }
    }
    // Arcade games keep their set names (emulators look them up by it), but a
    // copy number stuck on ("1943kai (2)") is taken off.
    for r in lib
        .active()?
        .into_iter()
        .filter(|r| systems::is_arcade(&r.system) && r.files.len() == 1 && !rep.cancelled())
    {
        if let Some(base) = crate::naming::strip_copy_number(&r.stem) {
            report.changes.push(NameChange {
                new_system: r.system.clone(),
                new_stem: base,
                rom: r,
                why: "copy number removed",
            });
        }
    }
    if strip_numbers {
        // Judge each game by the folder it was imported from (its siblings
        // there, matched or not); games with no recorded source by system.
        let group = |r: &Rom| -> String {
            r.source_path()
                .and_then(|s| Path::new(s).parent())
                .map(|p| format!("{}\u{0}{}", r.system, p.display()))
                .unwrap_or_else(|| r.system.clone())
        };
        let mut groups: BTreeMap<String, Vec<&Rom>> = BTreeMap::new();
        for r in &roms {
            groups.entry(group(r)).or_default().push(r);
        }
        for list in unmatched.values() {
            for r in list {
                let siblings = &groups[&group(r)];
                let numbered = dats::obviously_numbered(&r.stem)
                    || dats::mostly_numbered(siblings.iter().map(|s| s.stem.as_str()));
                if numbered {
                    if let Some(s) = dats::strip_numbering(&r.stem) {
                        report.changes.push(NameChange {
                            rom: (*r).clone(),
                            new_system: r.system.clone(),
                            new_stem: s,
                            why: "numbering removed",
                        });
                    }
                }
            }
        }
    }
    if apply && !rep.cancelled() {
        apply_changes(lib, dats, &mut report, rep)?;
    }
    rep.progress(1, 1, "Done");
    Ok(report)
}

/// Temporary name for a game moved aside so another can take its name.
fn aside_stem(rom: &Rom) -> String {
    format!("{} (renaming {})", rom.stem, rom.id)
}

/// Rename the games in `report.changes`.
///
/// No transaction around this: each rename moves a file on disk at once, so
/// it's recorded at once too. Inside one long transaction an error or
/// quitting part way undid every record while the files kept their new
/// names, and those games showed up as missing.
///
/// A name held by another game that is itself being renamed in this run is
/// waited for, and names that swap round (a USA file named as the Japan one
/// and the reverse) go through a temporary name, so neither game is
/// reported as a clash.
fn apply_changes(
    lib: &Library,
    mut dats: Option<&mut Dats>,
    report: &mut FixReport,
    rep: &dyn Reporter,
) -> Result<()> {
    let n = report.changes.len();
    // Changes still to do, by ROM id, with the ROM as it is now.
    let mut pending: Vec<(NameChange, Rom)> = report
        .changes
        .iter()
        .map(|c| (c.clone(), c.rom.clone()))
        .collect();
    // Games moved to a temporary name, with the name they had.
    let mut aside: Vec<(i64, String, String)> = vec![];
    let mut done = 0;
    while !pending.is_empty() {
        let mut progress = false;
        let mut waiting: Vec<(NameChange, Rom)> = vec![];
        let ids: std::collections::HashSet<i64> = pending.iter().map(|(_, r)| r.id).collect();
        for (c, rom) in std::mem::take(&mut pending) {
            if rep.cancelled() {
                waiting.push((c, rom));
                continue;
            }
            rep.progress(done, n, &c.new_stem);
            match lib.relocate_rom(&rom, &c.new_system, &c.new_stem) {
                Ok(true) => {
                    report.applied += 1;
                    done += 1;
                    progress = true;
                    aside.retain(|(id, ..)| *id != rom.id);
                }
                Ok(false) => {
                    let holder = lib
                        .find_by_path(&lib.target_path(&rom, &c.new_system, &c.new_stem))
                        .ok()
                        .flatten()
                        .filter(|h| h.id != rom.id);
                    // The game with the name is moving too: try again after.
                    if holder
                        .as_ref()
                        .is_some_and(|h| h.status == "active" && ids.contains(&h.id))
                    {
                        waiting.push((c, rom));
                        continue;
                    }
                    let same_content = holder
                        .as_ref()
                        .is_some_and(|h| h.crc.is_some() && h.crc == c.rom.crc);
                    let holder_official = match (&holder, dats.as_deref_mut()) {
                        (Some(h), Some(d)) => is_official(lib, d, h),
                        _ => false,
                    };
                    report.conflicts.push(Conflict {
                        change: NameChange { rom, ..c },
                        holder,
                        same_content,
                        holder_official,
                    });
                    done += 1;
                    progress = true;
                }
                Err(e) => {
                    report.errors.push(format!("{}: {e}", c.rom.stem));
                    done += 1;
                    progress = true;
                }
            }
        }
        if rep.cancelled() {
            break;
        }
        if !progress && !waiting.is_empty() {
            // Every one left waits on another: names going round in a
            // circle. Move one aside to break it.
            let (c, rom) = waiting.remove(0);
            let tmp = aside_stem(&rom);
            match lib.relocate_rom(&rom, &rom.system, &tmp) {
                Ok(true) => {
                    aside.push((rom.id, rom.system.clone(), rom.stem.clone()));
                    let moved = lib.get(rom.id)?;
                    waiting.push((c, moved));
                }
                _ => {
                    report.errors.push(format!(
                        "{}: couldn't swap names with another game",
                        c.rom.stem
                    ));
                    done += 1;
                }
            }
        }
        pending = waiting;
    }
    // Games moved aside that didn't get their new name (stopped part way,
    // or the name turned out to be taken) get their own name back.
    for (id, system, stem) in aside {
        if let Ok(rom) = lib.get(id) {
            let back = matches!(lib.relocate_rom(&rom, &system, &stem), Ok(true));
            if let Ok(now) = lib.get(id) {
                for c in report
                    .conflicts
                    .iter_mut()
                    .filter(|c| c.change.rom.id == id)
                {
                    c.change.rom = now.clone();
                }
            }
            if !back {
                report.errors.push(format!(
                    "{stem}: left as \"{}\" after stopping; rename it back by hand",
                    rom.stem
                ));
            }
        }
    }
    Ok(())
}

/// Whether a library ROM's file matches the official list by checksum.
fn is_official(lib: &Library, d: &mut Dats, r: &Rom) -> bool {
    let Some(crc) = &r.crc else { return false };
    let crcs = dats::candidate_crcs(&lib.abspath(&r.path), crc);
    let hint = detect::folder_hint(Path::new(r.source_path().unwrap_or("")), None).map(|h| h.id);
    d.identify(&crcs, &r.system, hint).is_some()
}

/// What to do with ROMs whose new name was taken.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Resolution {
    /// Keep one copy, with the other's tags, play history and artwork; the
    /// other goes to the Trash.
    Merge,
    /// Move the ROM that couldn't be renamed to the Trash.
    Trash,
}

#[derive(Debug, Clone, Default)]
pub struct ResolveReport {
    pub merged: usize,
    pub trashed: usize,
    /// Ids of the renamed-ROM side of each conflict dealt with.
    pub done: Vec<i64>,
    pub errors: Vec<String>,
}

/// Merge or trash the ROMs that couldn't be renamed. Nothing is deleted:
/// the copies that go are in the library's Trash.
pub fn resolve_conflicts(
    lib: &Library,
    conflicts: &[Conflict],
    how: Resolution,
    rep: &dyn Reporter,
) -> Result<ResolveReport> {
    let mut out = ResolveReport::default();
    // Each merge moves files, so each is recorded as it happens (see
    // `fix_library`): no transaction around the whole run.
    let n = conflicts.len();
    for (i, c) in conflicts.iter().enumerate() {
        if rep.cancelled() {
            break;
        }
        rep.progress(i, n, &c.change.rom.stem);
        match resolve_one(lib, c, how) {
            Ok(merged) => {
                if merged {
                    out.merged += 1;
                } else {
                    out.trashed += 1;
                }
                out.done.push(c.change.rom.id);
            }
            Err(e) => out.errors.push(format!("{}: {e}", c.change.rom.stem)),
        }
    }
    rep.progress(1, 1, "Done");
    Ok(out)
}

/// Returns true if merged, false if trashed.
fn resolve_one(lib: &Library, c: &Conflict, how: Resolution) -> Result<bool> {
    let rom = lib.get(c.change.rom.id)?;
    if rom.status != "active" {
        return Err(crate::Error::Other("it's no longer in the library".into()));
    }
    let holder = match &c.holder {
        Some(h) => Some(lib.get(h.id)?).filter(|h| h.status == "active"),
        None => None,
    };
    if how == Resolution::Trash {
        let of = holder.as_ref().map_or(&c.change.new_stem, |h| &h.stem);
        lib.trash(&rom, &format!("duplicate of {of}"))?;
        return Ok(false);
    }
    let Some(holder) = holder else {
        return Err(crate::Error::Other(
            "the file with that name isn't one of the library's; move it away or use Trash".into(),
        ));
    };
    if !c.can_merge() {
        return Err(crate::Error::Other(format!(
            "it and {} are different files and may be different games, so neither was \
             trashed; use Trash if you're sure this one is a spare copy",
            holder.stem
        )));
    }
    if c.keeps_holder() {
        lib.merge_details(holder.id, &rom)?;
        lib.trash(&rom, &format!("merged into {}", holder.stem))?;
    } else {
        // This ROM is the checked copy: it takes the name, the other goes.
        lib.trash(&holder, &format!("replaced by {}", c.change.new_stem))?;
        let renamed = lib.relocate_rom(&rom, &c.change.new_system, &c.change.new_stem);
        if !matches!(renamed, Ok(true)) {
            // Don't leave it half done: bring the other copy back.
            if let Ok(back) = lib.get(holder.id) {
                let _ = lib.restore(&back);
            }
            return Err(renamed
                .err()
                .unwrap_or_else(|| crate::Error::Other("the name is still taken".into())));
        }
        lib.merge_details(rom.id, &holder)?;
    }
    Ok(true)
}
