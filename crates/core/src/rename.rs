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
}

impl Conflict {
    /// Which copy a merge keeps: the one already named, unless this ROM
    /// matched the official list by checksum and the other file doesn't.
    pub fn keeps_holder(&self) -> bool {
        self.same_content || self.change.why != "official name"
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
    if apply {
        // No transaction around this: each rename moves a file on disk at
        // once, so it's recorded at once too. Inside one long transaction an
        // error or quitting part way undid every record while the files kept
        // their new names, and those games showed up as missing.
        let n = report.changes.len();
        for (i, c) in report.changes.iter().enumerate() {
            rep.progress(i, n, &c.new_stem);
            match lib.relocate_rom(&c.rom, &c.new_system, &c.new_stem) {
                Ok(true) => report.applied += 1,
                Ok(false) => {
                    let holder = lib
                        .find_by_path(&lib.target_path(&c.rom, &c.new_system, &c.new_stem))
                        .ok()
                        .flatten()
                        .filter(|h| h.id != c.rom.id);
                    let same_content = holder
                        .as_ref()
                        .is_some_and(|h| h.crc.is_some() && h.crc == c.rom.crc);
                    report.conflicts.push(Conflict {
                        change: c.clone(),
                        holder,
                        same_content,
                    });
                }
                Err(e) => report.errors.push(format!("{}: {e}", c.rom.stem)),
            }
        }
    }
    rep.progress(1, 1, "Done");
    Ok(report)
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
