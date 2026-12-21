//! Collections: saved selections of the library exported to an SD card.
//!
//! A collection is a JSON file in LIBRARY/collections/ naming a firmware
//! profile, the systems to include, filters, an optional size budget and the
//! art type. Exporting never modifies the library.

use crate::filters::{self, FilterSpec};
use crate::library::{Library, Rom};
use crate::profiles::{self, GamelistEntry, Profile};
use crate::progress::Reporter;
use crate::{bios, compat, naming, systems, Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const MANIFEST_DIR: &str = ".tabularium";
/// Where earlier versions (as "ROM Manager") kept card manifests.
const OLD_MANIFEST_DIR: &str = ".rom-manager";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Collection {
    pub name: String,
    pub profile: String,
    pub systems: Vec<String>,
    pub filters: FilterSpec,
    pub max_size: Option<u64>,
    pub priority_titles: Vec<String>,
    pub art_kind: Option<String>,
    pub multidisc_m3u: bool,
    pub folder_overrides: BTreeMap<String, String>,
    /// Hand-picked games: always on the card, whatever the rules say.
    #[serde(alias = "include_ids")]
    pub picked: Vec<i64>,
    pub exclude_ids: Vec<i64>,
    /// Also add games chosen by the rules (systems + filters).
    pub use_rules: bool,
    /// Pick this many games at random from those the rules match.
    pub random_count: Option<usize>,
    /// Seed for the random pick, so the choice stays put until reshuffled.
    pub random_seed: u64,
    /// The device the card is for (see `compat::DEVICES`); it sets which
    /// games can run. The folder layout is `profile`, one of its firmwares.
    #[serde(default)]
    pub device: Option<String>,
    /// Which games to leave out for the device.
    #[serde(default)]
    pub card_rule: compat::CardRule,
    /// Only games that earn RetroAchievements (from the last check).
    #[serde(default)]
    pub only_achievements: bool,
}

impl Default for Collection {
    fn default() -> Self {
        Collection {
            name: String::new(),
            profile: "onion".into(),
            systems: vec![],
            filters: FilterSpec::default(),
            max_size: None,
            priority_titles: vec![],
            art_kind: None,
            multidisc_m3u: true,
            folder_overrides: BTreeMap::new(),
            picked: vec![],
            exclude_ids: vec![],
            use_rules: true,
            random_count: None,
            random_seed: 1,
            device: None,
            card_rule: compat::CardRule::default(),
            only_achievements: false,
        }
    }
}

pub fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " ._-".contains(c))
        && !name.starts_with('.')
}

/// `relp` under `card`, if it's a plain relative path (no "..", no drive or
/// leading slash) that stays inside the card.
pub(crate) fn inside_card(card: &Path, relp: &str) -> Option<PathBuf> {
    use std::path::Component;
    let p = Path::new(relp);
    if relp.is_empty()
        || relp.contains('\\')
        || !p
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    let target = card.join(p);
    target.starts_with(card).then_some(target)
}

/// Whether `name` is taken by another saved setup than `current` (the one
/// being edited). Capitals don't count: "miyoo" and "Miyoo" would be the
/// same file on Windows and Mac.
pub fn name_taken(names: &[String], name: &str, current: Option<&str>) -> bool {
    let lower = name.to_lowercase();
    names
        .iter()
        .any(|n| n.to_lowercase() == lower && Some(n.as_str()) != current)
}

fn path_for(lib: &Library, name: &str) -> Result<PathBuf> {
    if !valid_name(name) {
        return Err(Error::Other(
            "Collection names may contain letters, numbers, spaces, . _ -".into(),
        ));
    }
    Ok(lib.root.join("collections").join(format!("{name}.json")))
}

impl Collection {
    pub fn load(lib: &Library, name: &str) -> Result<Collection> {
        let p = path_for(lib, name)?;
        let data =
            fs::read(&p).map_err(|_| Error::Other(format!("No collection named '{name}'")))?;
        let mut c: Collection =
            serde_json::from_slice(&data).map_err(|e| Error::Other(e.to_string()))?;
        c.name = name.to_string();
        Ok(c)
    }

    pub fn save(&self, lib: &Library) -> Result<()> {
        let p = path_for(lib, &self.name)?;
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(p, serde_json::to_vec_pretty(self).unwrap())?;
        Ok(())
    }

    /// Save under a new name and remove the setup saved as `old`. Names
    /// that differ only in capitals ("Miyoo" and "miyoo") are the same file
    /// on Windows and Mac, so that file is renamed rather than saved over
    /// and then deleted.
    pub fn save_renamed(&self, lib: &Library, old: &str) -> Result<()> {
        let old_p = path_for(lib, old)?;
        let new_p = path_for(lib, &self.name)?;
        if old == self.name {
            return self.save(lib);
        }
        if old.to_lowercase() == self.name.to_lowercase() {
            if old_p.exists() {
                // Through a temporary name: a disk that ignores case may
                // not take a rename that only changes capitals.
                let tmp = old_p.with_extension("json.renaming");
                fs::rename(&old_p, &tmp)?;
                if let Err(e) = fs::rename(&tmp, &new_p) {
                    let _ = fs::rename(&tmp, &old_p);
                    return Err(e.into());
                }
            }
            return self.save(lib);
        }
        self.save(lib)?;
        if old_p.exists() {
            fs::remove_file(&old_p)?;
        }
        Ok(())
    }

    pub fn delete(lib: &Library, name: &str) -> Result<()> {
        fs::remove_file(path_for(lib, name)?)?;
        Ok(())
    }

    pub fn profile(&self) -> &'static Profile {
        profiles::get(&self.profile).unwrap_or(&profiles::PROFILES[0])
    }

    pub fn device(&self) -> Option<&'static compat::Device> {
        self.device.as_deref().and_then(compat::device)
    }

    /// Build the card for another device: its compatibility, and its folder
    /// layout if the current one isn't one of its firmwares.
    pub fn set_device(&mut self, id: Option<&str>) {
        self.device = id.map(str::to_string);
        if let Some(d) = self.device() {
            if !d.firmwares.contains(&self.profile.as_str()) {
                self.profile = d.firmwares[0].to_string();
            }
        }
    }
}

pub fn list(lib: &Library) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(lib.root.join("collections"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()? != "json" {
                return None;
            }
            Some(p.file_stem()?.to_string_lossy().to_string())
        })
        .collect();
    v.sort_by_key(|s| s.to_lowercase());
    v
}

// ------------------------------------------------------------------ resolving

#[derive(Debug, Clone, Default)]
pub struct Selection {
    pub roms: Vec<Rom>,
    pub rejected: Vec<filters::Rejected>,
    pub over_budget: Vec<Rom>,
    /// What the device makes of the games on the card.
    pub compat: CompatSummary,
}

/// Compatibility of a card's games with its device.
#[derive(Debug, Clone, Default)]
pub struct CompatSummary {
    /// Left off because they won't run (or aren't known to).
    pub left_out: usize,
    /// On the card but not rated for the device yet, by system.
    pub untested: BTreeMap<String, usize>,
    /// On the card and rated Some slowdown.
    pub slowdown: usize,
    /// Picked by hand although they won't run on the device.
    pub picked_broken: Vec<Rom>,
}

impl Selection {
    pub fn size(&self) -> u64 {
        self.roms.iter().map(|r| r.total_size).sum()
    }
}

/// Group discs of one release so a size budget never splits a game.
fn units(roms: Vec<Rom>) -> Vec<Vec<Rom>> {
    let mut groups: BTreeMap<(String, String), Vec<Rom>> = BTreeMap::new();
    for r in roms {
        groups
            .entry((r.system.clone(), filters::variant_key(&r)))
            .or_default()
            .push(r);
    }
    groups
        .into_values()
        .map(|mut g| {
            g.sort_by_key(|r| r.disc.unwrap_or(0));
            g
        })
        .collect()
}

/// Small deterministic shuffle (splitmix64), so a seed always gives the same pick.
fn shuffle<T>(items: &mut [T], seed: u64) {
    let mut state = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut next = || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    for i in (1..items.len()).rev() {
        let j = (next() % (i as u64 + 1)) as usize;
        items.swap(i, j);
    }
}

pub fn resolve(lib: &Library, col: &Collection) -> Result<Selection> {
    // Hand-picked games come first and ignore the rules.
    let mut picked: Vec<Rom> = vec![];
    for id in &col.picked {
        if let Ok(r) = lib.get(*id) {
            if r.status == "active" && !picked.iter().any(|p: &Rom| p.id == r.id) {
                picked.push(r);
            }
        }
    }
    let picked_ids: HashSet<i64> = picked.iter().map(|r| r.id).collect();
    let (mut kept, mut rejected) = if col.use_rules {
        let pool: Vec<Rom> = lib
            .roms(&col.systems, "active")?
            .into_iter()
            .filter(|r| !picked_ids.contains(&r.id))
            .collect();
        filters::apply(pool, &col.filters)
    } else {
        (vec![], vec![])
    };
    if col.only_achievements {
        let ra = crate::retroachievements::entries(lib)?;
        let (keep, drop): (Vec<Rom>, Vec<Rom>) = kept.into_iter().partition(|r| {
            ra.get(&r.id)
                .is_some_and(|e| e.status == crate::retroachievements::Status::Yes)
        });
        rejected.extend(drop.into_iter().map(|rom| {
            let reason = match ra.get(&rom.id).map(|e| e.status) {
                None => "not checked for RetroAchievements yet",
                Some(crate::retroachievements::Status::OtherVersion) => {
                    "no achievements for this version"
                }
                _ => "no RetroAchievements",
            };
            filters::Rejected {
                rom,
                reason: reason.into(),
            }
        }));
        kept = keep;
    }
    // Leave out what the device can't run (hand-picked games stay, flagged).
    let mut compat_sum = CompatSummary::default();
    let device = col.device();
    let ratings = match device {
        Some(d) => compat::ratings_for(lib, d.chip)?,
        None => Default::default(),
    };
    if let Some(d) = device {
        let rule = col.card_rule;
        let (keep, drop): (Vec<Rom>, Vec<Rom>) = kept.into_iter().partition(|r| {
            rule.reject(compat::verdict(d.chip, r, ratings.get(&r.id)))
                .is_none()
        });
        compat_sum.left_out = drop.len();
        rejected.extend(drop.into_iter().map(|rom| {
            let why = rule
                .reject(compat::verdict(d.chip, &rom, ratings.get(&rom.id)))
                .unwrap_or_default();
            filters::Rejected {
                rom,
                reason: format!("won't run on {}: {why}", d.label()),
            }
        }));
        kept = keep;
        for r in &picked {
            if compat::CardRule::LeaveOutBroken
                .reject(compat::verdict(d.chip, r, ratings.get(&r.id)))
                .is_some()
            {
                compat_sum.picked_broken.push(r.clone());
            }
        }
    }
    if let (true, Some(n)) = (col.use_rules, col.random_count) {
        let mut groups = units(kept);
        shuffle(&mut groups, col.random_seed);
        let not_chosen: Vec<Rom> = groups.iter().skip(n).flatten().cloned().collect();
        rejected.extend(not_chosen.into_iter().map(|rom| filters::Rejected {
            rom,
            reason: "not in this random pick".into(),
        }));
        kept = groups.into_iter().take(n).flatten().collect();
    }
    let mut all = picked;
    all.extend(kept);
    let mut kept = all;
    if !col.exclude_ids.is_empty() {
        let (ex, keep): (Vec<Rom>, Vec<Rom>) = kept
            .into_iter()
            .partition(|r| col.exclude_ids.contains(&r.id));
        rejected.extend(ex.into_iter().map(|rom| filters::Rejected {
            rom,
            reason: "excluded by hand".into(),
        }));
        kept = keep;
    }
    let mut over = vec![];
    if let Some(budget) = col.max_size {
        let all = units(kept);
        let is_prio = |u: &Vec<Rom>| {
            u.iter().any(|r| picked_ids.contains(&r.id))
                || (!col.priority_titles.is_empty()
                    && u.iter()
                        .any(|r| filters::matches_any(r, &col.priority_titles)))
        };
        let (prio, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|u| is_prio(u));
        // Round-robin across systems so one big system can't starve the others.
        let mut by_sys: BTreeMap<String, std::collections::VecDeque<Vec<Rom>>> = BTreeMap::new();
        for u in rest {
            by_sys.entry(u[0].system.clone()).or_default().push_back(u);
        }
        let mut order = prio;
        while by_sys.values().any(|q| !q.is_empty()) {
            for q in by_sys.values_mut() {
                if let Some(u) = q.pop_front() {
                    order.push(u);
                }
            }
        }
        let mut used = 0u64;
        kept = vec![];
        for u in order {
            let size: u64 = u.iter().map(|r| r.total_size).sum();
            if used + size <= budget {
                used += size;
                kept.extend(u);
            } else {
                over.extend(u);
            }
        }
    }
    kept.sort_by(|a, b| (&a.system, &a.title, a.disc).cmp(&(&b.system, &b.title, b.disc)));
    if let Some(d) = device {
        for r in &kept {
            match compat::verdict(d.chip, r, ratings.get(&r.id)) {
                compat::Verdict::Untested => {
                    *compat_sum.untested.entry(r.system.clone()).or_default() += 1
                }
                compat::Verdict::Rated(compat::Rating::Slowdown) => compat_sum.slowdown += 1,
                _ => {}
            }
        }
    }
    Ok(Selection {
        roms: kept,
        rejected,
        over_budget: over,
        compat: compat_sum,
    })
}

// ------------------------------------------------------------------ export

#[derive(Debug, Clone)]
pub struct ExportOptions {
    pub dry_run: bool,
    pub sync: bool,
    pub art: bool,
    pub bios: bool,
    pub ignore_free_space: bool,
    /// Read play history from the card before copying.
    pub read_history: bool,
    /// Back up the card's saves into the library before copying.
    pub backup_saves: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions {
            dry_run: false,
            sync: false,
            art: true,
            bios: true,
            ignore_free_space: false,
            read_history: true,
            backup_saves: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ExportReport {
    pub roms: usize,
    pub copied: usize,
    pub unchanged: usize,
    pub art: usize,
    pub art_missing: usize,
    pub removed: usize,
    pub bytes_copied: u64,
    pub bios: bios::InstallReport,
    pub history: Option<crate::playhistory::PlayReport>,
    /// The card's saves, backed up before copying.
    pub saves: Option<crate::saves::BackupReport>,
    /// Games played on this card that aren't rated for its device yet,
    /// in systems it runs only in part: probably Playable.
    pub suggest_playable: Vec<Rom>,
    pub warnings: Vec<String>,
    pub planned: Vec<String>,
    pub cancelled: bool,
}

/// PNG bytes, resized to `width` if wider.
pub fn prepare_art(src: &Path, width: Option<u32>) -> std::io::Result<Vec<u8>> {
    let data = fs::read(src)?;
    let is_png = data.starts_with(b"\x89PNG");
    let Ok(img) = image::load_from_memory(&data) else {
        return Ok(data);
    };
    let needs_resize = width.is_some_and(|w| img.width() > w);
    if is_png && !needs_resize {
        return Ok(data);
    }
    let img = match width {
        Some(w) if needs_resize => {
            let h = ((img.height() as f64) * (w as f64) / (img.width() as f64))
                .round()
                .max(1.0) as u32;
            img.resize_exact(w, h, image::imageops::FilterType::Lanczos3)
        }
        _ => img,
    };
    let mut out = std::io::Cursor::new(vec![]);
    img.write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(out.into_inner())
}

const FAT_BAD: &[char] = &['<', '>', ':', '"', '|', '?', '*'];
const FAT32_MAX: u64 = 4 * 1024 * 1024 * 1024 - 1;

fn free_space(path: &Path) -> Option<u64> {
    fs4::available_space(path).ok()
}

/// Bytes taken on the card by the files an earlier copy of this collection
/// put there (from the card's own list of them).
fn already_on_card(dest: &Path, previous: &BTreeSet<String>) -> u64 {
    previous
        .iter()
        .filter_map(|rel| inside_card(dest, rel))
        .filter_map(|p| fs::metadata(p).ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

struct Writer<'a> {
    dest: &'a Path,
    dry_run: bool,
    written: BTreeSet<String>,
    report: ExportReport,
    rep: &'a dyn Reporter,
    /// Bytes of game files handled so far (copied or already there), and
    /// the whole selection's size, for time-remaining estimates.
    bytes_done: u64,
    bytes_total: u64,
}

/// Report copy progress about this often, so a 4 GB disc image doesn't sit
/// at one spot for minutes.
const PROGRESS_STEP: u64 = 8 << 20;

impl Writer<'_> {
    fn advance(&mut self, n: u64) {
        self.bytes_done = (self.bytes_done + n).min(self.bytes_total);
        self.rep.bytes(self.bytes_done, self.bytes_total);
    }

    fn copy(&mut self, src: &Path, rel: &str) -> std::io::Result<()> {
        self.written.insert(rel.to_string());
        let dst = self.dest.join(rel);
        let size = fs::metadata(src)?.len();
        if fs::metadata(&dst).map(|m| m.len() == size).unwrap_or(false) {
            self.report.unchanged += 1;
            self.advance(size);
            return Ok(());
        }
        self.report.planned.push(rel.to_string());
        self.report.copied += 1;
        self.report.bytes_copied += size;
        if self.dry_run {
            self.advance(size);
            return Ok(());
        }
        fs::create_dir_all(dst.parent().unwrap())?;
        let tmp = dst.with_file_name(format!(
            "{}.part",
            dst.file_name().unwrap().to_string_lossy()
        ));
        self.copy_reporting(src, &tmp)?;
        fs::rename(&tmp, &dst)
    }

    /// Copy a file, reporting progress as it goes.
    fn copy_reporting(&mut self, src: &Path, dst: &Path) -> std::io::Result<()> {
        use std::io::{Read, Write};
        let mut from = fs::File::open(src)?;
        let mut to = std::io::BufWriter::with_capacity(1 << 20, fs::File::create(dst)?);
        let mut buf = vec![0u8; 1 << 20];
        let mut pending = 0u64;
        let mut total = 0u64;
        loop {
            let n = from.read(&mut buf)?;
            if n == 0 {
                break;
            }
            to.write_all(&buf[..n])?;
            pending += n as u64;
            total += n as u64;
            if pending >= PROGRESS_STEP {
                self.advance(pending);
                pending = 0;
            }
        }
        let file = to.into_inner().map_err(|e| e.into_error())?;
        // Big files: wait until they're really on the card, or progress runs
        // ahead into the computer's write cache and then stalls at the end.
        // (Syncing every small file would slow copies of thousands of them.)
        if total >= 8 * PROGRESS_STEP {
            file.sync_all()?;
        }
        self.advance(pending);
        Ok(())
    }

    fn copy_dir(&mut self, src: &Path, rel: &str) -> std::io::Result<()> {
        for e in walkdir::WalkDir::new(src).into_iter().flatten() {
            if e.file_type().is_file() {
                let sub = e.path().strip_prefix(src).unwrap_or(e.path());
                let sub = sub.to_string_lossy().replace('\\', "/");
                self.copy(e.path(), &format!("{rel}/{sub}"))?;
            }
        }
        Ok(())
    }

    fn write(&mut self, rel: &str, data: &[u8]) -> std::io::Result<()> {
        self.written.insert(rel.to_string());
        let dst = self.dest.join(rel);
        if fs::read(&dst).map(|d| d == data).unwrap_or(false) {
            return Ok(());
        }
        self.report.planned.push(rel.to_string());
        if self.dry_run {
            return Ok(());
        }
        fs::create_dir_all(dst.parent().unwrap())?;
        fs::write(dst, data)
    }
}

/// Folder name for a DOS / ScummVM game on the card. ScummVM folders end in
/// `.scummvm` (Batocera, ES-DE, ROCKNIX, muOS); Batocera's DOS folders end in `.pc`.
fn folder_game_name(profile: &Profile, system: &str, stem: &str, dir: &Path) -> String {
    match (system, profile.id) {
        ("scummvm", _) => format!("{stem}.scummvm"),
        (_, "romm") => file_name(dir),
        ("dos", "batocera") => format!("{stem}.pc"),
        _ => file_name(dir),
    }
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string()
}

fn rel_from(dir: &str, target: &str) -> String {
    match target.strip_prefix(&format!("{dir}/")) {
        Some(r) => format!("./{r}"),
        None => target.to_string(),
    }
}

pub fn export(
    lib: &Library,
    col: &Collection,
    dest: &Path,
    opts: &ExportOptions,
    rep: &dyn Reporter,
) -> Result<ExportReport> {
    let profile = col.profile();
    let art_kind = col.art_kind.clone().unwrap_or_else(|| "boxart".into());
    // Keep a copy of the card's saves before anything else happens to it.
    let mut save_warning = None;
    let saves = if opts.backup_saves && !opts.dry_run && profile.is_card() && dest.is_dir() {
        match crate::saves::backup(&lib.root, &col.name, profile, dest, rep) {
            Ok(r) => Some(r),
            Err(e) => {
                save_warning = Some(format!("Couldn't back up the card's saves: {e}"));
                None
            }
        }
    } else {
        None
    };
    // Pick up what was played on the card before touching it.
    let history = if opts.read_history && dest.exists() {
        match crate::playhistory::read_card(lib, dest, profile, &col.folder_overrides, rep) {
            Ok(h) => Some(h),
            Err(e) => {
                rep.log(format!("Couldn't read play history: {e}"));
                None
            }
        }
    } else {
        None
    };
    let sel = resolve(lib, col)?;
    if !opts.dry_run {
        fs::create_dir_all(dest)?;
    }
    let manifest_path = dest.join(MANIFEST_DIR).join(format!("{}.json", col.name));
    let old_manifest = dest
        .join(OLD_MANIFEST_DIR)
        .join(format!("{}.json", col.name));
    let previous: BTreeSet<String> = fs::read(&manifest_path)
        .or_else(|_| fs::read(&old_manifest))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| serde_json::from_value(v["files"].clone()).ok())
        .unwrap_or_default();

    if !opts.dry_run && !opts.ignore_free_space {
        if let Some(free) = free_space(dest) {
            // What this card already holds from an earlier copy is either
            // kept as it is or overwritten in place, so it needs no new room.
            let need = sel.size().saturating_sub(already_on_card(dest, &previous));
            if need > free {
                return Err(Error::Other(format!(
                    "This collection needs {} but the destination has {} free. Set a size limit on the collection.",
                    crate::human_size(need),
                    crate::human_size(free)
                )));
            }
        }
    }
    let overrides = &col.folder_overrides;
    let mut w = Writer {
        dest,
        dry_run: opts.dry_run,
        written: BTreeSet::new(),
        report: ExportReport::default(),
        rep,
        bytes_done: 0,
        bytes_total: sel.size(),
    };
    w.rep.bytes(0, w.bytes_total);
    w.report.roms = sel.roms.len();
    if let (Some(d), Some(h)) = (col.device(), &history) {
        w.report.suggest_playable = compat::suggestions_from_play(lib, d.chip, &h.played)?;
    }
    w.report.history = history;
    w.report.saves = saves;
    w.report.warnings.extend(save_warning);
    let mut gamelists: BTreeMap<String, Vec<GamelistEntry>> = BTreeMap::new();
    let mut warnings: BTreeSet<String> = BTreeSet::new();
    let all_units = units(sel.roms.clone());
    let total = all_units.len();

    let place_art = |w: &mut Writer,
                     rom: &Rom,
                     sys: &systems::System,
                     entry_rel: &str|
     -> Result<Option<String>> {
        if !opts.art || !profile.art {
            return Ok(None);
        }
        let media = lib.media(rom.id)?;
        let src = media
            .get(&art_kind)
            .or_else(|| media.get("boxart"))
            .or_else(|| media.values().next());
        let Some(src) = src else {
            w.report.art_missing += 1;
            return Ok(None);
        };
        let rel = profile.art_path(sys, entry_rel, overrides, &art_kind);
        let data = prepare_art(src, profile.art_width)?;
        w.write(&rel, &data)?;
        w.report.art += 1;
        Ok(Some(rel))
    };

    for (i, unit) in all_units.iter().enumerate() {
        if rep.cancelled() {
            w.report.cancelled = true;
            break;
        }
        let first = &unit[0];
        rep.progress(i, total, &first.stem);
        let Some(sys) = systems::get(&first.system) else {
            continue;
        };
        let sys_dir = profile.rom_dir(sys, overrides);
        let multidisc = sys.disc_based && unit.len() > 1 && unit.iter().all(|r| r.disc.is_some());
        if multidisc && profile.folder_per_game() {
            // RomM: one folder per game, discs inside, with a playlist
            // RomM uses to launch them in order.
            let base = naming::strip_disc(&first.stem);
            let dir = format!("{sys_dir}/{base}");
            let mut lines = vec![];
            for r in unit {
                for f in lib.abspaths(r) {
                    w.copy(&f, &format!("{dir}/{}", file_name(&f)))?;
                }
                lines.push(r.file_name().to_string());
            }
            if col.multidisc_m3u {
                w.write(
                    &format!("{dir}/{base}.m3u"),
                    (lines.join("\n") + "\n").as_bytes(),
                )?;
            }
            continue;
        }
        if multidisc && col.multidisc_m3u {
            let base = naming::strip_disc(&first.stem);
            let hidden = format!("{sys_dir}/.{base}");
            let mut lines = vec![];
            for r in unit {
                for f in lib.abspaths(r) {
                    w.copy(&f, &format!("{hidden}/{}", file_name(&f)))?;
                }
                lines.push(format!(".{base}/{}", r.file_name()));
            }
            let m3u = format!("{sys_dir}/{base}.m3u");
            w.write(&m3u, (lines.join("\n") + "\n").as_bytes())?;
            let image = place_art(&mut w, first, sys, &m3u)?;
            gamelists
                .entry(sys_dir.clone())
                .or_default()
                .push(GamelistEntry {
                    path: format!("./{base}.m3u"),
                    name: naming::strip_disc(&first.title),
                    image: image.map(|i| rel_from(&sys_dir, &i)),
                });
            continue;
        }
        for r in unit {
            let mut main_name = r.file_name().to_string();
            let paths = lib.abspaths(r);
            // A game made of several loose files (a .cue and its tracks)
            // gets a folder of its own where the layout wants one.
            let game_dir = (profile.folder_per_game()
                && paths.iter().filter(|f| !f.is_dir()).count() > 1)
                .then(|| format!("{sys_dir}/{}", r.stem));
            for f in paths {
                if f.is_dir() {
                    main_name = folder_game_name(profile, sys.id, &r.stem, &f);
                    if sys.id == "scummvm" && crate::folder_games::scummvm_id(&f).is_none() {
                        warnings.insert(format!(
                            "ScummVM game '{}' has no game ID file, so it may not launch",
                            r.stem
                        ));
                    }
                    w.copy_dir(&f, &format!("{sys_dir}/{main_name}"))?;
                    continue;
                }
                let name = file_name(&f);
                if let Some(dir) = &game_dir {
                    w.copy(&f, &format!("{dir}/{name}"))?;
                    continue;
                }
                if profile.is_card() && name.contains(FAT_BAD) {
                    warnings.insert(format!("'{name}' has characters FAT/exFAT cards reject"));
                }
                if profile.is_card()
                    && fs::metadata(&f)
                        .map(|m| m.len() > FAT32_MAX)
                        .unwrap_or(false)
                {
                    warnings.insert(format!(
                        "'{name}' is over 4 GB: the card must be exFAT, not FAT32"
                    ));
                }
                w.copy(&f, &format!("{sys_dir}/{name}"))?;
            }
            let main_rel = format!("{sys_dir}/{main_name}");
            let image = place_art(&mut w, r, sys, &main_rel)?;
            gamelists
                .entry(sys_dir.clone())
                .or_default()
                .push(GamelistEntry {
                    path: format!("./{main_name}"),
                    name: r.title.clone(),
                    image: image.map(|i| rel_from(&sys_dir, &i)),
                });
        }
    }

    if opts.bios && !w.report.cancelled {
        let exported: Vec<String> = sel
            .roms
            .iter()
            .map(|r| r.system.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        w.report.bios = bios::install(
            &lib.root.join("bios"),
            dest,
            profile,
            &exported,
            opts.dry_run,
        );
    }

    if opts.sync && !w.report.cancelled && !previous.is_empty() {
        let stale: Vec<String> = previous.difference(&w.written).cloned().collect();
        let mut by_dir: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for relp in &stale {
            // The list comes from a file on the card, which could be damaged
            // or edited by hand: only plain paths inside the card are used.
            let Some(target) = inside_card(dest, relp) else {
                w.report.warnings.push(format!(
                    "Skipped {relp} in the card's file list: it's not on the card"
                ));
                continue;
            };
            if target.exists() {
                w.report.removed += 1;
                w.report.planned.push(format!("remove {relp}"));
                if !opts.dry_run {
                    let _ = fs::remove_file(&target);
                }
            }
            if let Some((dir, name)) = relp.rsplit_once('/') {
                by_dir
                    .entry(dir.to_string())
                    .or_default()
                    .push(format!("./{name}"));
            }
        }
        if profile.gamelist && !opts.dry_run {
            for (dir, paths) in by_dir {
                if let Err(e) =
                    profiles::remove_from_gamelist(&dest.join(&dir).join("gamelist.xml"), &paths)
                {
                    w.report.warnings.push(e.to_string());
                }
            }
        }
    }

    if profile.gamelist && !opts.dry_run {
        for (dir, entries) in &gamelists {
            // An unreadable gamelist is left alone (and reported) rather
            // than stopping the export before the card's file list is saved.
            if let Err(e) = profiles::write_gamelist(&dest.join(dir).join("gamelist.xml"), entries)
            {
                w.report.warnings.push(e.to_string());
            }
        }
    }

    if !opts.dry_run {
        let files: BTreeSet<String> = if opts.sync && !w.report.cancelled {
            w.written.clone()
        } else {
            w.written.union(&previous).cloned().collect()
        };
        fs::create_dir_all(manifest_path.parent().unwrap())?;
        let manifest =
            serde_json::json!({"collection": col.name, "profile": col.profile, "files": files});
        fs::write(
            &manifest_path,
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )?;
    }
    if !sel.over_budget.is_empty() {
        warnings.insert(format!(
            "{} left out to fit the size limit",
            crate::count(sel.over_budget.len(), "ROM", "ROMs")
        ));
    }
    w.report.warnings.extend(warnings);
    rep.progress(total, total, "Done");
    Ok(w.report)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Re-copying to a nearly full card: files already there from the last
    /// copy count as room already taken by this collection.
    #[test]
    fn files_from_the_last_copy_count_as_on_the_card() {
        let t = tempfile::tempdir().unwrap();
        let card = t.path().join("card");
        fs::create_dir_all(card.join("Roms/GB")).unwrap();
        fs::write(card.join("Roms/GB/a.gb"), vec![0u8; 1000]).unwrap();
        fs::write(card.join("Roms/GB/b.gb"), vec![0u8; 500]).unwrap();
        // Outside the card, and a file no longer there: neither counts.
        fs::write(t.path().join("elsewhere.gb"), vec![0u8; 9000]).unwrap();
        let previous: BTreeSet<String> = [
            "Roms/GB/a.gb",
            "Roms/GB/b.gb",
            "Roms/GB/gone.gb",
            "../elsewhere.gb",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(already_on_card(&card, &previous), 1500);
    }
}
