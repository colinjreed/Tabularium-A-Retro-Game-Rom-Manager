//! Application state and the main window layout.

use crate::jobs::{Job, JobOutput};
use crate::pages;
use crate::settings::Settings;
use crate::themes::{self, Icon};
use crate::widgets;
use egui::{Color32, RichText, Ui};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use tabularium_core::human_size;
use tabularium_core::library::{Library, Rom, SystemStats};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Library,
    Import,
    Clean,
    Collections,
    Bios,
    Settings,
}

impl Page {
    const ALL: [Page; 6] = [
        Page::Library,
        Page::Import,
        Page::Clean,
        Page::Collections,
        Page::Bios,
        Page::Settings,
    ];

    /// (pixel icon, emoji, name)
    pub(crate) fn label(self) -> (Icon, &'static str, &'static str) {
        match self {
            Page::Library => (Icon::Library, "📚", "Library"),
            Page::Import => (Icon::Import, "📥", "Import"),
            Page::Clean => (Icon::Clean, "✂", "Tidy up"),
            Page::Collections => (Icon::Sd, "💾", "SD cards"),
            Page::Bios => (Icon::Bios, "🔑", "BIOS"),
            Page::Settings => (Icon::Settings, "⚙", "Settings"),
        }
    }
}

/// The same margin the pages built from panels get (Library, Tidy up, SD
/// cards), so every page's heading sits in the same place.
fn page_margin<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new().inner_margin(8).show(ui, add).inner
}

/// The sidebar's width, and its width when collapsed to icons.
const NAV_WIDE: f32 = 180.0;
const NAV_NARROW: f32 = 60.0;

/// Shown when a button that moves games is pressed while a job runs.
pub(crate) const WAIT_FOR_JOB: &str = "Wait for the current task to finish (or stop it) first.";

/// Cached library contents for fast UI.
#[derive(Default)]
pub struct LibData {
    pub roms: Vec<Rom>,
    pub trashed: Vec<Rom>,
    pub stats: BTreeMap<String, SystemStats>,
    pub with_art: HashSet<i64>,
    pub tags: Vec<(String, u64)>,
    /// Older disc games whose checksum still comes from the sheet file.
    pub discs_to_recheck: usize,
    /// ScummVM game folders without a game ID.
    pub scummvm_missing: usize,
    pub genres: Vec<(String, u64)>,
    /// SD card (collection) names, for "Add to card".
    pub cards: Vec<String>,
    /// Compatibility ratings, by game then chip.
    pub ratings: HashMap<i64, HashMap<String, tabularium_core::compat::Rated>>,
    /// Community compatibility lists added to the library.
    pub compat_lists: Vec<tabularium_core::compat::List>,
    /// RetroAchievements results from the last check, by game.
    pub ra: HashMap<i64, tabularium_core::retroachievements::Entry>,
    /// Bumped on every reload so cached views refresh.
    pub version: u64,
}

pub use crate::pages::library::LibraryView;

pub struct RomApp {
    /// The app's normal dark and light styles (the Standard theme).
    pub base_styles: (egui::Style, egui::Style),
    pub theme_tex: crate::themes::Textures,
    autoscroll: crate::autoscroll::Autoscroll,
    /// The theme's start-up screen, while it's showing.
    pub boot: Option<themes::Boot>,
    pub settings: Settings,
    pub lib: Option<Library>,
    pub data: LibData,
    pub page: Page,
    pub job: Option<Job>,
    pub notice: Option<(String, bool)>,
    /// The last genre lookup's per-system results, shown until closed.
    pub genre_report: Option<tabularium_core::metadata::GenreReport>,
    /// What the last task noted about single files (title, lines), offered
    /// as "Details" beside its result.
    pub job_log: Option<(String, Vec<String>)>,
    /// The Details window is open.
    pub show_job_log: bool,
    pub view: LibraryView,
    pub import: pages::import::ImportPage,
    pub clean: pages::clean::CleanPage,
    pub artwork: pages::artwork::ArtworkPage,
    pub bios: pages::bios::BiosPage,
    pub cards: pages::collections::CollectionsPage,
    new_library_name: String,
}

impl RomApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open_path: Option<PathBuf>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let mut style = (*cc.egui_ctx.global_style()).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.interaction.selectable_labels = false;
        cc.egui_ctx.set_global_style(style);
        crate::themes::install_fonts(&cc.egui_ctx);
        let tweak = |mut st: egui::Style| {
            st.spacing.item_spacing = egui::vec2(8.0, 6.0);
            st.spacing.button_padding = egui::vec2(10.0, 4.0);
            st.interaction.selectable_labels = false;
            // Switched-off buttons fade further than egui's default, so they
            // don't look like working ones.
            st.visuals.disabled_alpha = 0.35;
            // egui's small text is 9 points, too small for the notes that use it.
            st.text_styles
                .insert(egui::TextStyle::Small, egui::FontId::proportional(11.0));
            st
        };
        let mut base_styles = (
            tweak((*cc.egui_ctx.style_of(egui::Theme::Dark)).clone()),
            tweak((*cc.egui_ctx.style_of(egui::Theme::Light)).clone()),
        );
        // egui's own faint grey is about 2.7:1 against the background, too
        // faint for the hints and status lines that use it; these are 4.5:1
        // or better.
        base_styles.0.visuals.weak_text_color = Some(Color32::from_gray(150));
        base_styles.1.visuals.weak_text_color = Some(Color32::from_gray(100));

        let mut settings = Settings::load(cc.storage);
        tabularium_core::systems::set_name_region(settings.system_names);
        settings.screenscraper = settings.screenscraper.clone().with_env_fallback();
        crate::themes::apply(&cc.egui_ctx, settings.theme, &base_styles);
        let mut app = RomApp {
            base_styles,
            theme_tex: Default::default(),
            autoscroll: Default::default(),
            boot: None,
            settings,
            lib: None,
            data: LibData::default(),
            page: Page::Library,
            job: None,
            notice: None,
            genre_report: None,
            job_log: None,
            show_job_log: false,
            view: LibraryView::default(),
            import: Default::default(),
            clean: Default::default(),
            artwork: Default::default(),
            bios: Default::default(),
            cards: Default::default(),
            new_library_name: "ROM Library".into(),
        };
        app.apply_choices();
        if let Some(p) = open_path
            .filter(|p| Library::is_library(p))
            .or_else(|| app.settings.library.clone())
        {
            if Library::is_library(&p) {
                app.open_library(p);
            }
        }
        if app.settings.boot_screen {
            let roms = app.data.stats.values().map(|s| s.count).sum();
            app.boot = themes::Boot::new(app.settings.theme, roms, app.data.stats.len());
        }
        app
    }

    /// Put the pages' saved choices back (at start-up).
    fn apply_choices(&mut self) {
        let s = &self.settings;
        let a = &mut self.artwork;
        a.libretro = s.artwork.libretro;
        a.screenscraper = s.artwork.screenscraper;
        a.screenscraper_first = s.artwork.screenscraper_first;
        a.kinds = s.artwork.kinds.clone();
        a.stand_ins = s.artwork.stand_ins;
        a.retry_stand_ins = s.artwork.retry_stand_ins;
        let i = &mut self.import;
        i.move_files = s.import.move_files;
        i.keep_unknown = s.import.keep_unknown;
        i.official_names = s.import.official_names;
        i.strip_numbers = s.import.strip_numbers;
        let c = &mut self.cards.export_opts;
        c.sync = s.copy.sync;
        c.art = s.copy.art;
        c.bios = s.copy.bios;
        c.read_history = s.copy.read_history;
        c.backup_saves = s.copy.backup_saves;
        self.clean.spec = s.tidy.spec.clone();
        self.clean.systems = s.tidy.systems.clone();
        self.clean.chd_skip = s.tidy.chd_skip.clone();
    }

    /// Note the pages' choices in the settings, to be saved.
    pub fn keep_choices(&mut self) {
        let a = &self.artwork;
        self.settings.artwork = crate::settings::ArtworkChoices {
            libretro: a.libretro,
            screenscraper: a.screenscraper,
            screenscraper_first: a.screenscraper_first,
            kinds: a.kinds.clone(),
            stand_ins: a.stand_ins,
            retry_stand_ins: a.retry_stand_ins,
        };
        let i = &self.import;
        self.settings.import = crate::settings::ImportChoices {
            move_files: i.move_files,
            keep_unknown: i.keep_unknown,
            official_names: i.official_names,
            strip_numbers: i.strip_numbers,
        };
        let c = &self.cards.export_opts;
        self.settings.copy = crate::settings::CopyChoices {
            sync: c.sync,
            art: c.art,
            bios: c.bios,
            read_history: c.read_history,
            backup_saves: c.backup_saves,
        };
        self.settings.tidy = crate::settings::TidyChoices {
            spec: self.clean.spec.clone(),
            systems: self.clean.systems.clone(),
            chd_skip: self.clean.chd_skip.clone(),
        };
    }

    pub fn open_library(&mut self, path: PathBuf) {
        if self.refuse_switch_while_busy() {
            return;
        }
        match Library::open(&path) {
            Ok(lib) => {
                self.settings.remember_library(lib.root.clone());
                self.lib = Some(lib);
                self.forget_library_state();
                self.reload();
            }
            Err(e) => self.notify_err(e.to_string()),
        }
    }

    /// Close the open library, if no job is using it.
    pub fn close_library(&mut self) {
        if self.refuse_switch_while_busy() {
            return;
        }
        self.lib = None;
        self.settings.library = None;
        self.data = Default::default();
        self.forget_library_state();
    }

    /// A running job keeps working on the library it started with, and its
    /// result is applied to whatever is open when it ends, so switching
    /// waits until it's done.
    fn refuse_switch_while_busy(&mut self) -> bool {
        if self.busy() {
            self.notify_err(
                "Wait for the current task to finish (or stop it) before switching libraries.",
            );
        }
        self.busy()
    }

    /// Drop everything worked out for the previous library. Lists of games
    /// to trash, rename or forget hold that library's game IDs and paths,
    /// and acting on them in another library would hit unrelated games.
    /// Choices like rules, image types and skipped systems are kept.
    fn forget_library_state(&mut self) {
        self.view = LibraryView::default();
        self.cards = Default::default();
        self.bios = Default::default();
        self.genre_report = None;
        self.import.result = None;
        self.clean.forget_library();
        self.artwork.forget_library();
    }

    pub fn create_library(&mut self, path: PathBuf) {
        if self.refuse_switch_while_busy() {
            return;
        }
        match Library::create(&path) {
            Ok(_) => self.open_library(path),
            Err(e) => self.notify_err(e.to_string()),
        }
    }

    /// Re-read the library index after something changed.
    pub fn reload(&mut self) {
        let Some(lib) = &self.lib else { return };
        let res = (|| -> tabularium_core::Result<LibData> {
            Ok(LibData {
                roms: lib.active()?,
                trashed: lib.roms(&[], "trashed")?,
                stats: lib.stats()?,
                with_art: lib.roms_with_media("boxart")?,
                tags: lib.all_tags()?,
                discs_to_recheck: lib.disc_games_to_recheck()?.len(),
                scummvm_missing: tabularium_core::metadata::scummvm_missing_ids(lib)?.len(),
                genres: lib.all_genres()?,
                cards: tabularium_core::collection::list(lib),
                ratings: tabularium_core::compat::all_ratings(lib)?,
                compat_lists: tabularium_core::compat::lists(lib)?,
                ra: tabularium_core::retroachievements::entries(lib)?,
                version: 0,
            })
        })();
        match res {
            Ok(mut d) => {
                d.version = self.data.version + 1;
                self.data = d;
            }
            Err(e) => self.notify_err(e.to_string()),
        }
        self.view.invalidate();
        self.cards.mark_dirty();
        self.bios.lib_status = None;
    }

    pub fn notify(&mut self, msg: impl Into<String>) {
        self.notice = Some((msg.into(), false));
    }

    pub fn notify_err(&mut self, msg: impl Into<String>) {
        self.notice = Some((msg.into(), true));
    }
    /// Whether a background job is running. Buttons that move games are
    /// off meanwhile.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn library_root(&self) -> Option<PathBuf> {
        self.lib.as_ref().map(|l| l.root.clone())
    }

    fn poll_job(&mut self) {
        let Some(job) = &self.job else { return };
        if !job.is_finished() {
            return;
        }
        let out = job.take_output();
        let log = job.take_log();
        self.job_log = (!log.is_empty()).then(|| (job.title.clone(), log));
        self.show_job_log = false;
        self.job = None;
        match out {
            Some(JobOutput::Import { report, dry_run }) => {
                if !dry_run {
                    self.reload();
                }
                self.import.result = Some((report, dry_run));
            }
            Some(JobOutput::Scrape(r)) => {
                self.reload();
                self.artwork.result = Some(r);
            }
            Some(JobOutput::EmptiedTrash(r)) => {
                self.reload();
                if r.kept == 0 {
                    self.notify(format!(
                        "Deleted {} for good.",
                        crate::widgets::count(r.deleted, "ROM", "ROMs")
                    ));
                } else {
                    self.notify_err(format!(
                        "Deleted {}; {} couldn't be deleted and {} still in the Trash \
                         (is a file open somewhere?). First: {}",
                        crate::widgets::count(r.deleted, "ROM", "ROMs"),
                        r.kept,
                        crate::widgets::agree(r.kept, "is", "are"),
                        r.failed.first().map(String::as_str).unwrap_or("")
                    ));
                }
            }
            Some(JobOutput::Trashed {
                moved,
                changed,
                failed,
            }) => {
                self.reload();
                self.clean.results = None;
                let mut msg = format!(
                    "Moved {} to the trash. You can restore {} from Library > Trash.",
                    crate::widgets::count(moved, "game", "games"),
                    crate::widgets::agree(moved, "it", "them")
                );
                if changed > 0 {
                    msg += &format!(
                        " {changed} were left alone because they changed since the list was made; \
                         press Find what could go again to check them."
                    );
                }
                if failed > 0 {
                    msg += &format!(
                        " {} couldn't be moved: see Details.",
                        crate::widgets::count(failed, "game", "games")
                    );
                    self.notify_err(msg);
                } else {
                    self.notify(msg);
                }
            }
            Some(JobOutput::Export {
                report,
                dest,
                dry_run,
            }) => {
                if report.history.as_ref().is_some_and(|h| h.updated > 0) {
                    self.reload();
                }
                if report.saves.as_ref().is_some_and(|s| s.created.is_some()) {
                    self.cards.backups = None;
                }
                self.cards.export_result = Some((*report, dest, dry_run));
            }
            Some(JobOutput::SavesBackedUp(r)) => {
                self.cards.backups = None;
                self.notify(r.summary());
            }
            Some(JobOutput::SavesRestored(r)) => {
                self.cards.backups = None;
                self.notify(format!(
                    "Put {} back on the card ({} already the same). \
                     What was on the card before is kept in its backups.",
                    crate::widgets::count(r.restored, "save file", "save files"),
                    r.unchanged
                ));
            }
            Some(JobOutput::History(h)) => {
                self.reload();
                let mut msg = if h.found == 0 {
                    "No play history found on that card (EmulationStation-based firmware and Onion OS keep it).".to_string()
                } else {
                    format!(
                        "{} played on the card; {} newly marked as played.",
                        crate::widgets::count(h.found, "game", "games"),
                        h.updated
                    )
                };
                if let Some(n) = h.notes.first() {
                    msg += &format!(" {n}");
                }
                self.notify(msg);
            }
            Some(JobOutput::ScummvmIds(found, missing)) => {
                self.reload();
                let mut msg = format!(
                    "Found {}.",
                    crate::widgets::count(found, "ScummVM game ID", "ScummVM game IDs")
                );
                if missing > 0 {
                    msg += &format!(
                        " {missing} still unknown: select them in the Library to set the ID by hand."
                    );
                }
                self.notify(msg);
            }
            Some(JobOutput::DiscsRechecked(n)) => {
                self.reload();
                self.notify(format!(
                    "Rechecked {}. Use 'Find ROMs to remove' to see any copies.",
                    crate::widgets::count(n, "disc game", "disc games")
                ));
            }
            Some(JobOutput::Genres(r)) => {
                self.reload();
                self.notify(format!(
                    "Found genres for {}.",
                    crate::widgets::count(r.found, "game", "games")
                ));
                self.genre_report = Some(r);
            }
            Some(JobOutput::Rename { report, applied }) => {
                self.clean.names_to_fix = Some(if applied {
                    report.conflicts.len()
                } else {
                    report.changes.len()
                });
                if applied {
                    self.reload();
                    // The "could go" list holds the old names and paths.
                    self.clean.results = None;
                    let mut msg = format!(
                        "Renamed {}.",
                        crate::widgets::count(report.applied, "ROM", "ROMs")
                    );
                    if !report.conflicts.is_empty() {
                        msg += &format!(
                            " {} skipped because the name was taken: they're listed in Tidy up, \
                             to merge or move to the Trash.",
                            report.conflicts.len()
                        );
                    }
                    if !report.errors.is_empty() {
                        msg += &format!(
                            " {} couldn't be renamed: {}",
                            report.errors.len(),
                            report.errors[0]
                        );
                    }
                    self.notify(msg);
                    self.clean.rename = None;
                    self.clean.conflicts = report.conflicts;
                } else {
                    self.clean.rename = Some(report);
                }
            }
            Some(JobOutput::Compat { added, report }) => {
                self.reload();
                let mut msg = match &added {
                    Some((name, n)) => format!(
                        "Added '{name}' with {}. ",
                        crate::widgets::count(n, "rating", "ratings")
                    ),
                    None => String::new(),
                };
                msg += &format!(
                    "{} in your library {} rated from {}.",
                    crate::widgets::count(report.games, "game", "games"),
                    crate::widgets::agree(report.games, "is", "are"),
                    crate::widgets::count(report.lists, "list", "lists")
                );
                if added.is_some() {
                    self.clean.list_name.clear();
                    self.clean.list_link.clear();
                }
                if let Some(e) = report.errors.first() {
                    msg += &format!(
                        " {}: {e}",
                        crate::widgets::count(report.errors.len(), "problem", "problems")
                    );
                }
                self.notify(msg);
            }
            Some(JobOutput::Achievements(r)) => {
                self.reload();
                self.clean.open_ra = r.other_version > 0;
                let mut msg = format!("{}.", r.summary());
                if r.other_version > 0 {
                    msg += " The other versions are listed on the right.";
                }
                if let Some((sys, why)) = r.failed_systems.iter().next() {
                    msg += &format!(" {}: {why}", tabularium_core::systems::name_of(sys));
                } else if let Some(w) = r.warnings.first() {
                    msg += &format!(" {w}");
                }
                if r.failed_systems.is_empty() {
                    self.notify(msg);
                } else {
                    self.notify_err(msg);
                }
            }
            Some(JobOutput::Chd(r)) => {
                self.reload();
                // Converted games have new files, so the old list is stale.
                self.clean.results = None;
                if r.converted > 0 && r.failed.is_empty() {
                    self.clean.open_chd = false;
                }
                let msg = format!("{}.", r.summary());
                if r.failed.is_empty() {
                    self.notify(msg);
                } else {
                    self.notify_err(msg);
                }
            }
            Some(JobOutput::Checked { report, missing }) => {
                self.clean.names_to_fix = Some(report.changes.len());
                self.clean.missing_files = Some(missing);
                self.clean.rename = (!report.changes.is_empty()).then_some(report);
                let mut msg = "Checked the library.".to_string();
                if let Some(n) = self.clean.names_to_fix.filter(|n| *n > 0) {
                    msg += &format!(
                        " {} could be fixed: {} listed on the right.",
                        crate::widgets::count(n, "name", "names"),
                        crate::widgets::agree(n, "it's", "they're")
                    );
                }
                if missing > 0 {
                    msg += &format!(
                        " {} missing files: use Repair.",
                        crate::widgets::count(missing, "game has", "games have")
                    );
                }
                self.notify(msg);
            }
            Some(JobOutput::FixAll(r)) => {
                self.reload();
                let r = *r;
                self.clean.names_to_fix = Some(r.conflicts.len());
                self.clean.rename = None;
                self.clean.conflicts = r.conflicts;
                self.clean.results = Some(r.removable);
                self.clean.fixed = Some(r.done);
                if let Some(e) = r.errors.first() {
                    self.notify_err(format!(
                        "{} had problems: {e}",
                        crate::widgets::count(r.errors.len(), "step", "steps")
                    ));
                } else {
                    self.notify("Done. Anything that needs your OK is listed on the right.");
                }
            }
            Some(JobOutput::LostFiles(r)) => {
                self.clean.missing_files = Some(r.missing.len());
                self.reload();
                let mut parts = vec![];
                if r.restored > 0 {
                    parts.push(format!("put back {} from the Trash", r.restored));
                }
                if r.found > 0 {
                    parts.push(format!("found {} under new names", r.found));
                }
                let mut msg = if parts.is_empty() {
                    String::new()
                } else {
                    format!("Repair {}.", parts.join(" and "))
                };
                if r.missing.is_empty() {
                    if msg.is_empty() {
                        msg = "Every game's files are in place.".into();
                    }
                } else {
                    msg = format!(
                        "{msg} {} no files: {} listed on the right.",
                        crate::widgets::count(
                            r.missing.len(),
                            "game still has",
                            "games still have"
                        ),
                        crate::widgets::agree(r.missing.len(), "it's", "they're")
                    )
                    .trim()
                    .to_string();
                }
                self.notify(msg);
                self.clean.confirm_forget = false;
                self.clean.lost = Some(r).filter(|l| !l.missing.is_empty());
            }
            Some(JobOutput::Resolved(r)) => {
                self.reload();
                self.clean
                    .conflicts
                    .retain(|c| !r.done.contains(&c.change.rom.id));
                let mut parts = vec![];
                if r.merged > 0 {
                    parts.push(format!(
                        "Merged {}",
                        crate::widgets::count(r.merged, "duplicate", "duplicates")
                    ));
                }
                if r.trashed > 0 {
                    parts.push(format!("moved {} to the Trash", r.trashed));
                }
                let mut msg = if parts.is_empty() {
                    "Nothing changed.".to_string()
                } else {
                    format!(
                        "{}. Restore or empty them from Library > Trash.",
                        parts.join(", ")
                    )
                };
                if let Some(e) = r.errors.first() {
                    msg += &format!(" {} couldn't be done: {e}", r.errors.len());
                }
                self.notify(msg);
            }
            Some(JobOutput::BiosImport(r)) => {
                self.bios.import_result = Some(r);
                self.bios.lib_status = None;
            }
            Some(JobOutput::BiosCard {
                dir,
                profile,
                statuses,
            }) => self.bios.card = Some((dir, profile, statuses)),
            Some(JobOutput::Error(e)) => self.notify_err(e),
            None => {}
        }
    }

    // ------------------------------------------------------------------ shell

    fn nav(&mut self, ui: &mut Ui) {
        let narrow = self.settings.nav_collapsed;
        ui.add_space(14.0);
        if narrow {
            ui.vertical_centered(|ui| {
                if themes::nav_toggle(ui, true).clicked() {
                    self.settings.nav_collapsed = false;
                }
            });
        } else {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                let ink = themes::side_heading_ink();
                if themes::has_pixel_icons() {
                    let (r, _) =
                        ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
                    let col = ink.unwrap_or_else(|| ui.visuals().strong_text_color());
                    themes::paint_icon(ui.painter(), r, Icon::Logo, col);
                } else {
                    ui.label(RichText::new("🎮").size(22.0));
                }
                let mut title = themes::head("Tabularium", 19.0).strong();
                if let Some(ink) = ink {
                    title = title.color(ink);
                }
                ui.label(title);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if themes::nav_toggle(ui, false).clicked() {
                        self.settings.nav_collapsed = true;
                    }
                });
            });
        }
        ui.add_space(14.0);
        for p in Page::ALL {
            let (icon, emoji, name) = p.label();
            if themes::nav_item(ui, self.page == p, icon, emoji, name, narrow).clicked() {
                self.page = p;
            }
        }
        if narrow {
            return;
        }
        // Line art in the empty space above the library footer.
        let rest = ui.available_rect_before_wrap();
        let footer = if self.lib.is_some() { 56.0 } else { 8.0 };
        if rest.height() > footer + 80.0 {
            themes::paint_side_art(ui.painter(), rest.with_max_y(rest.bottom() - footer));
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(8.0);
            if let Some(lib) = &self.lib {
                let total: u64 = self.data.stats.values().map(|s| s.count).sum();
                let bytes: u64 = self.data.stats.values().map(|s| s.bytes).sum();
                ui.label(RichText::new(format!("{total} ROMs · {}", human_size(bytes))).weak());
                ui.add(
                    egui::Label::new(RichText::new(lib.root.display().to_string()).weak().small())
                        .truncate(),
                )
                .on_hover_text(lib.root.display().to_string());
            }
        });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        if let Some(job) = &self.job {
            let (done, total, current, bytes, eta) = {
                let s = job.state.lock().unwrap();
                let bytes = (s.bytes_total > 0).then_some((s.bytes_done, s.bytes_total));
                (
                    s.done,
                    s.total,
                    s.current.clone(),
                    bytes,
                    s.eta.remaining(std::time::Instant::now()),
                )
            };
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(&job.title).strong());
                let frac = match bytes {
                    Some((d, t)) => d as f32 / t as f32,
                    None if total > 0 => done as f32 / total as f32,
                    None => 0.0,
                };
                // The count goes beside the bar, not on it: some themes'
                // bar colours make text on the bar unreadable.
                ui.add(egui::ProgressBar::new(frac).desired_width(220.0));
                if total > 0 {
                    ui.label(format!("{done} / {total}"));
                }
                if let Some((d, t)) = bytes {
                    ui.label(format!(
                        "· {} of {}",
                        tabularium_core::human_size(d),
                        tabularium_core::human_size(t)
                    ));
                }
                if let Some(left) = eta {
                    ui.label(format!("· {}", crate::jobs::eta_text(left)));
                }
                ui.label(RichText::new(current).weak());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if job.cancel_requested() {
                        ui.label("Stopping…");
                    } else if ui.button("Cancel").clicked() {
                        job.request_cancel();
                    }
                });
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(150));
        } else if let Some((msg, is_err)) = self.notice.clone() {
            ui.horizontal(|ui| {
                let color = if is_err {
                    widgets::err_color(ui)
                } else {
                    widgets::ok_color(ui)
                };
                ui.colored_label(color, if is_err { "⚠" } else { "✔" });
                ui.label(msg);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("×").clicked() {
                        self.notice = None;
                    }
                    if let Some((_, lines)) = &self.job_log {
                        if ui
                            .small_button("Details")
                            .on_hover_text(format!(
                                "{} about single games",
                                widgets::count(lines.len(), "note", "notes")
                            ))
                            .clicked()
                        {
                            self.show_job_log = true;
                        }
                    }
                });
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(RichText::new(themes::ready_text()).weak());
                if self.settings.animations {
                    if let Some(lit) = themes::cursor_lit(ui.ctx()) {
                        let h = ui.text_style_height(&egui::TextStyle::Body);
                        let (r, _) = ui.allocate_exact_size(
                            egui::vec2(h * 0.55, h * 0.9),
                            egui::Sense::hover(),
                        );
                        if lit {
                            ui.painter()
                                .rect_filled(r, 0, ui.visuals().weak_text_color());
                        }
                    }
                }
            });
        }
        ui.add_space(4.0);
    }

    fn welcome(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(50.0);
            ui.label(RichText::new("🎮").size(56.0));
            ui.heading(crate::themes::head("Welcome to Tabularium", 26.0).strong());
            ui.add_space(6.0);
            ui.label(
                "Organise your ROMs into one library, clean out duplicates, fetch artwork, \
                      check BIOS files and build SD cards for your handhelds.",
            );
            ui.add_space(24.0);
        });
        ui.columns(2, |cols| {
            widgets::card(&mut cols[0], |ui| {
                ui.label(
                    RichText::new("Start a new library")
                        .strong()
                        .size(crate::themes::fs(16.0)),
                );
                ui.label(
                    "Pick a folder with plenty of space. ROMs you import are copied into it, \
                          sorted by system.",
                );
                ui.horizontal(|ui| {
                    let l = ui.label("Folder name:");
                    ui.text_edit_singleline(&mut self.new_library_name)
                        .labelled_by(l.id);
                });
                ui.label("Where to put it:");
                if let Some(parent) = widgets::folder_field_primary(
                    ui,
                    "new-lib",
                    None,
                    "Where should the library go?",
                    "Create",
                ) {
                    let name = self.new_library_name.trim();
                    let path = if name.is_empty() {
                        parent
                    } else {
                        parent.join(name)
                    };
                    self.create_library(path);
                }
            });
            widgets::card(&mut cols[1], |ui| {
                ui.label(
                    RichText::new("Open an existing library")
                        .strong()
                        .size(crate::themes::fs(16.0)),
                );
                ui.label(
                    "A folder containing library.db (libraries from the earlier command-line \
                          version work too).",
                );
                if let Some(p) =
                    widgets::folder_field_primary(ui, "open-lib", None, "Library folder", "Open")
                {
                    if Library::is_library(&p) {
                        self.open_library(p);
                    } else {
                        self.notify_err(format!(
                            "{} isn't a Tabularium library (no library.db).",
                            p.display()
                        ));
                    }
                }
                let recent: Vec<PathBuf> = self
                    .settings
                    .recent_libraries
                    .iter()
                    .filter(|p| Library::is_library(p))
                    .cloned()
                    .collect();
                if !recent.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Recent").weak());
                    for p in recent {
                        if ui.link(p.display().to_string()).clicked() {
                            self.open_library(p);
                        }
                    }
                }
            });
        });
    }

    /// Show / set the ScummVM game ID (written as `<Game>.scummvm` in the folder).
    pub(crate) fn scummvm_id_editor(&mut self, ui: &mut Ui, rom: &Rom) {
        let Some(lib) = &self.lib else { return };
        let dir = lib.abspath(&rom.path);
        if !dir.is_dir() {
            return;
        }
        let current = tabularium_core::folder_games::scummvm_id(&dir);
        let key = egui::Id::unique(("scummvm-id", rom.id));
        let mut text: String = ui
            .data_mut(|d| d.get_temp(key))
            .unwrap_or_else(|| current.clone().unwrap_or_default());
        ui.add_space(8.0);
        ui.label(RichText::new("ScummVM game ID").strong());
        if current.is_none() {
            ui.colored_label(
                widgets::warn_color(ui),
                "Not identified yet: firmware won't know how to launch this game.",
            );
        }
        let mut save = false;
        ui.horizontal(|ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .hint_text("e.g. monkey2")
                    .desired_width(140.0),
            );
            save = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            save |= ui
                .add_enabled(!text.trim().is_empty(), egui::Button::new("Save"))
                .clicked();
        });
        ui.label(
            RichText::new(
                "Find IDs at scummvm.org/compatibility (the short name, like 'monkey2').",
            )
            .weak()
            .small(),
        );
        if save && !text.trim().is_empty() {
            let id = text.trim().to_string();
            match tabularium_core::folder_games::write_scummvm_id(&dir, &rom.stem, &id) {
                Ok(()) => {
                    self.notice =
                        Some((format!("Saved ScummVM ID '{id}' for {}.", rom.stem), false))
                }
                Err(e) => self.notice = Some((e.to_string(), true)),
            }
        }
        ui.data_mut(|d| d.insert_temp(key, text));
    }

    pub(crate) fn trash_now(&mut self, rom: Rom, reason: &str) {
        if self.busy() {
            self.notify_err(WAIT_FOR_JOB);
            return;
        }
        if let Some(lib) = &self.lib {
            match lib.trash(&rom, reason) {
                Ok(()) => {
                    self.view.selected.clear();
                    self.reload();
                    self.notify(format!("Moved {} to the trash.", rom.stem));
                }
                Err(e) => self.notify_err(e.to_string()),
            }
        }
    }

    pub(crate) fn restore_roms(&mut self, roms: Vec<Rom>) {
        // A running job (emptying the Trash, say) works from its own list
        // of games; moving games under it could lose one.
        if self.busy() {
            self.notify_err(WAIT_FOR_JOB);
            return;
        }
        let Some(lib) = &self.lib else { return };
        let mut errors = vec![];
        let mut n = 0;
        for r in &roms {
            match lib.restore(r) {
                Ok(()) => n += 1,
                Err(e) => errors.push(e.to_string()),
            }
        }
        self.reload();
        if errors.is_empty() {
            self.notify(format!(
                "Restored {}.",
                crate::widgets::count(n, "ROM", "ROMs")
            ));
        } else {
            self.notify_err(format!(
                "Restored {n}; {} failed: {}",
                errors.len(),
                errors[0]
            ));
        }
    }

    fn genre_report_dialog(&mut self, ui: &mut Ui) {
        let Some(r) = &self.genre_report else {
            return;
        };
        let mut close = false;
        egui::Modal::new(egui::Id::unique("genre-report")).show(ui.ctx(), |ui| {
            ui.set_max_width(640.0);
            ui.heading(format!(
                "Genres found for {}",
                crate::widgets::count(r.found, "game", "games")
            ));
            ui.label(
                RichText::new(
                    "Per system: games matched, of those without a genre. Disc-based systems \
                     have no free genre list.",
                )
                .weak(),
            );
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    for l in &r.lines {
                        ui.label(l);
                    }
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(r.lines.join("\n"));
                }
                close = ui.button("Close").clicked();
            });
        });
        if close {
            self.genre_report = None;
        }
    }

    /// The last task's notes about single games: errors, skipped files.
    fn job_log_dialog(&mut self, ui: &mut Ui) {
        if !self.show_job_log {
            return;
        }
        let Some((title, lines)) = &self.job_log else {
            self.show_job_log = false;
            return;
        };
        let mut close = false;
        egui::Modal::new(egui::Id::unique("job-log")).show(ui.ctx(), |ui| {
            ui.set_max_width(640.0);
            ui.heading(title);
            ui.label(
                RichText::new(format!(
                    "{} from this task.",
                    widgets::count(lines.len(), "note", "notes")
                ))
                .weak(),
            );
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    for l in lines {
                        ui.label(l);
                    }
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(lines.join("\n"));
                }
                close = ui.button("Close").clicked();
            });
        });
        if close {
            self.show_job_log = false;
        }
    }

    fn empty_trash_dialog(&mut self, ui: &mut Ui) {
        if !self.clean.confirm_empty_trash {
            return;
        }
        let n = self.data.trashed.len();
        let bytes: u64 = self.data.trashed.iter().map(|r| r.total_size).sum();
        let modal = egui::Modal::new(egui::Id::unique("empty-trash")).show(ui.ctx(), |ui| {
            ui.heading("Empty the trash?");
            ui.label(format!(
                "This permanently deletes {} ({}). It can't be undone.",
                crate::widgets::count(n, "ROM", "ROMs"),
                human_size(bytes)
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.busy(),
                        egui::Button::new(
                            RichText::new("Delete permanently").color(Color32::WHITE),
                        ),
                    )
                    .on_hover_text("Delete the files from disk")
                    .clicked()
                {
                    // In the background, with progress: a big Trash used to
                    // freeze the window until it was done.
                    self.start_empty_trash(ui.ctx());
                    self.clean.confirm_empty_trash = false;
                }
                if ui.button("Cancel").clicked() {
                    self.clean.confirm_empty_trash = false;
                }
            });
        });
        if modal.should_close() {
            self.clean.confirm_empty_trash = false;
        }
        if !self.clean.confirm_empty_trash {
            self.reload();
        }
    }
}

impl eframe::App for RomApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.poll_job();
        crate::themes::paint_background(ui.ctx(), &mut self.theme_tex);
        let style = ui.style().clone();
        egui::Panel::bottom("status")
            .frame(crate::themes::panel_frame(crate::themes::Area::Bar, &style))
            .show(ui, |ui| {
                crate::themes::paint_panel(ui, crate::themes::Area::Bar, &mut self.theme_tex);
                self.status_bar(ui)
            });
        egui::Panel::left("nav")
            .frame(crate::themes::panel_frame(
                crate::themes::Area::Side,
                &style,
            ))
            .resizable(false)
            .exact_size(if self.settings.nav_collapsed {
                NAV_NARROW
            } else {
                NAV_WIDE
            })
            .show(ui, |ui| {
                crate::themes::paint_panel(ui, crate::themes::Area::Side, &mut self.theme_tex);
                self.nav(ui)
            });
        egui::CentralPanel::default()
            .frame(crate::themes::panel_frame(
                crate::themes::Area::Main,
                &style,
            ))
            .show(ui, |ui| {
                crate::themes::paint_panel(ui, crate::themes::Area::Main, &mut self.theme_tex);
                if self.lib.is_none() && self.page != Page::Settings {
                    egui::ScrollArea::vertical().show(ui, |ui| self.welcome(ui));
                    return;
                }
                match self.page {
                    Page::Library => self.library_page(ui),
                    Page::Import => {
                        egui::ScrollArea::vertical()
                            .show(ui, |ui| page_margin(ui, |ui| self.import_page(ui)))
                            .inner
                    }
                    Page::Clean => self.clean_page(ui),
                    Page::Bios => {
                        egui::ScrollArea::vertical()
                            .show(ui, |ui| page_margin(ui, |ui| self.bios_page(ui)))
                            .inner
                    }
                    Page::Collections => self.collections_page(ui),
                    Page::Settings => {
                        egui::ScrollArea::vertical()
                            .show(ui, |ui| page_margin(ui, |ui| self.settings_page(ui)))
                            .inner
                    }
                }
            });
        self.empty_trash_dialog(ui);
        self.genre_report_dialog(ui);
        self.job_log_dialog(ui);
        if self.settings.animations {
            themes::paint_motion(ui.ctx(), self.settings.crt_effect);
        }
        if let Some(boot) = &mut self.boot {
            match boot.show(ui.ctx()) {
                themes::BootStep::Running => {}
                themes::BootStep::Finished => self.boot = None,
            }
        }
        self.autoscroll.paint(ui.ctx());
        crate::themes::paint_overlay(
            ui.ctx(),
            &mut self.theme_tex,
            self.settings.crt_effect,
            self.settings.lcd_effect,
        );
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.autoscroll.process(ctx, raw_input);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.keep_choices();
        self.settings.save(storage);
    }
}
