use crate::app::RomApp;
use crate::jobs::{Job, JobOutput};
use crate::widgets::{self, card, filter_editor, page_title, section, systems_picker};
use egui::{RichText, Ui};
use std::collections::BTreeMap;
use tabularium_core::filters::{self, FilterSpec, Rejected};
use tabularium_core::library::{Library, Rom};
use tabularium_core::rename::{Conflict, Resolution};
use tabularium_core::{human_size, systems};

/// Where a compatibility list comes from.
pub enum ListSource {
    Link(String),
    File(std::path::PathBuf),
}

#[derive(Default)]
pub struct CleanPage {
    pub rename: Option<tabularium_core::rename::FixReport>,
    /// ROMs whose new name was taken, from the last rename.
    pub conflicts: Vec<tabularium_core::rename::Conflict>,
    /// The "add a compatibility list" form.
    pub list_name: String,
    pub list_link: String,
    pub list_device: Option<String>,
    pub spec: FilterSpec,
    pub systems: Vec<String>,
    pub results: Option<Vec<Rejected>>,
    pub confirm_empty_trash: bool,
    /// Names to fix found by the last check (None: not checked yet).
    pub names_to_fix: Option<usize>,
    /// Games whose files are missing, from the last check.
    pub missing_files: Option<usize>,
    /// What the last Repair found, while it has games still missing.
    pub lost: Option<tabularium_core::library::LostFiles>,
    /// "Remove them from the library" pressed once, waiting for the OK.
    pub confirm_forget: bool,
    /// What "Fix all" did, shown above the review lists.
    pub fixed: Option<Vec<String>>,
    /// Which row's details are open below the checklist.
    pub open_lists: bool,
    pub open_rules: bool,
    /// The RetroAchievements "other versions" list is showing.
    pub open_ra: bool,
    /// The "compress disc games" list is showing.
    pub open_chd: bool,
    /// Systems left out of the CHD conversion.
    pub chd_skip: std::collections::BTreeSet<String>,
    /// BIOS summary, cached per library reload: (required missing, optional missing).
    bios: Option<(u64, Vec<String>, usize)>,
}

impl CleanPage {
    /// Clear every list worked out for the previous library (games to
    /// trash, rename, merge or forget), keeping the rules and choices.
    pub fn forget_library(&mut self) {
        *self = CleanPage {
            spec: std::mem::take(&mut self.spec),
            systems: std::mem::take(&mut self.systems),
            chd_skip: std::mem::take(&mut self.chd_skip),
            list_name: std::mem::take(&mut self.list_name),
            list_link: std::mem::take(&mut self.list_link),
            list_device: self.list_device.take(),
            ..Default::default()
        };
    }
}

/// What "Fix all" did and what's left for the person to decide.
pub struct FixAllReport {
    pub done: Vec<String>,
    pub conflicts: Vec<Conflict>,
    pub removable: Vec<Rejected>,
    pub errors: Vec<String>,
}

/// A checklist row: status (✔ / needs attention / neutral), title, detail,
/// and its buttons.
type Row = (Option<bool>, &'static str, String, Vec<(&'static str, Act)>);

/// A checklist button pressed.
enum Act {
    CheckNames,
    FindIds,
    Art,
    ArtSettings,
    ArtCoverage,
    Genres,
    OpenBios,
    Ratings,
    Lists,
    FindRemovable,
    Rules,
    EmptyTrash,
    Repair,
    Discs,
    RaCheck,
    RaKey,
    RaOthers,
    Chd,
}

impl RomApp {
    pub fn clean_page(&mut self, ui: &mut Ui) {
        let c = &self.clean;
        let has_review = c.fixed.is_some()
            || !c.conflicts.is_empty()
            || c.rename.as_ref().is_some_and(|r| !r.changes.is_empty())
            || c.results.as_ref().is_some_and(|r| !r.is_empty())
            || self.artwork.result.is_some()
            || self.artwork.show_coverage
            || c.open_ra
            || c.open_chd
            || c.lost.as_ref().is_some_and(|l| !l.missing.is_empty());
        if has_review {
            egui::Panel::right("clean-results")
                .resizable(true)
                .default_size(420.0)
                .max_size(widgets::side_panel_max(ui))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("clean-res")
                        .show(ui, |ui| self.clean_results(ui));
                });
        }
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                page_title(
                    ui,
                    "Tidy up",
                    "Check the library, fix what's off and clear out what you don't need. \
                     Nothing is deleted until you empty the trash.",
                );
                ui.horizontal(|ui| {
                    let idle = !self.busy();
                    if crate::widgets::primary_button(ui, idle, "Check library")
                        .on_hover_text("Look for names to fix and missing files. Nothing is changed.")
                        .clicked()
                    {
                        self.start_check(ui.ctx());
                    }
                    if ui
                        .add_enabled(idle, egui::Button::new("Fix all"))
                        .on_hover_text(
                            "Give games their official names, find ScummVM IDs, genres and artwork, \
                             update compatibility ratings and check RetroAchievements. Then shows what changed, and anything \
                             that needs your OK (nothing goes to the trash without it).",
                        )
                        .clicked()
                    {
                        self.start_fix_all(ui.ctx());
                    }
                });
                ui.add_space(8.0);
                card(ui, |ui| self.checklist(ui));
                if self.clean.open_lists {
                    ui.add_space(10.0);
                    card(ui, |ui| self.compat_card(ui));
                }
                if self.clean.open_rules {
                    ui.add_space(10.0);
                    card(ui, |ui| {
                        section(ui, "What to clear out");
                        ui.label(RichText::new("Byte-identical duplicates are always included.").weak());
                        if systems_picker(ui, "clean-systems", &mut self.clean.systems, &self.data.stats) {
                            self.clean.results = None;
                        }
                        if filter_editor(ui, "clean", &mut self.clean.spec, &self.data.genres, &self.data.tags) {
                            self.clean.results = None;
                        }
                        ui.add_space(8.0);
                        if ui.button(RichText::new("Find what could go").strong()).clicked() {
                            self.find_removable();
                        }
                    });
                }
            });
        });
    }

    fn find_removable(&mut self) {
        let (_, rejected) = filters::apply(
            self.data
                .roms
                .iter()
                .filter(|r| self.clean.systems.is_empty() || self.clean.systems.contains(&r.system))
                .cloned()
                .collect(),
            &self.clean.spec,
        );
        self.clean.results = Some(rejected);
    }

    /// Required BIOS missing (system names) and how many optional ones are.
    fn bios_summary(&mut self) -> (Vec<String>, usize) {
        let v = self.data.version;
        if self.clean.bios.as_ref().is_none_or(|b| b.0 != v) {
            let mine: Vec<String> = self
                .data
                .stats
                .iter()
                .filter(|(_, s)| s.count > 0)
                .map(|(k, _)| k.clone())
                .collect();
            let statuses = match self.library_root() {
                Some(root) => tabularium_core::bios::check(&root.join("bios"), Some(&mine), None),
                None => vec![],
            };
            let mut req = vec![];
            let mut opt = 0;
            for s in statuses.iter().filter(|s| !s.satisfied()) {
                if s.req.required {
                    req.push(systems::name_of(s.req.system).to_string());
                } else {
                    opt += 1;
                }
            }
            req.dedup();
            self.clean.bios = Some((v, req, opt));
        }
        let b = self.clean.bios.as_ref().unwrap();
        (b.1.clone(), b.2)
    }

    /// One line per thing to look after, each with its status and button.
    fn checklist(&mut self, ui: &mut Ui) {
        let total = self.data.roms.len();
        let mut rows: Vec<Row> = vec![];
        // Names and IDs.
        let ids = self.data.scummvm_missing;
        let names = match self.clean.names_to_fix {
            None => "Names not checked yet".to_string(),
            Some(0) => "Names all look right".to_string(),
            Some(n) => format!("{} to fix", crate::widgets::count(n, "name", "names")),
        };
        let mut detail = names;
        if ids > 0 {
            detail += &format!(
                " · {} without an ID",
                crate::widgets::count(ids, "ScummVM game", "ScummVM games")
            );
        }
        let mut b = vec![];
        if self.clean.names_to_fix.is_none() {
            b.push(("Check", Act::CheckNames));
        }
        if ids > 0 {
            b.push(("Find IDs", Act::FindIds));
        }
        let ok = self.clean.names_to_fix.map(|n| n == 0 && ids == 0);
        rows.push((ok, "Names & IDs", detail, b));
        // Artwork.
        let art = self.data.with_art.len();
        rows.push((
            Some(art >= total),
            "Artwork",
            format!("{art} of {total} games have box art"),
            if art >= total {
                vec![("Sources…", Act::ArtSettings)]
            } else {
                vec![
                    ("Download", Act::Art),
                    ("By system", Act::ArtCoverage),
                    ("Sources…", Act::ArtSettings),
                ]
            },
        ));
        // Genres.
        let known = self.data.roms.iter().filter(|r| r.genre.is_some()).count();
        rows.push((
            Some(known >= total),
            "Genres",
            format!("{known} of {total} games have a genre"),
            if known >= total {
                vec![]
            } else {
                vec![("Look up", Act::Genres)]
            },
        ));
        // BIOS.
        let (req, opt) = self.bios_summary();
        let detail = if !req.is_empty() {
            format!("Missing: {} BIOS", req.join(", "))
        } else if opt > 0 {
            format!("Required files in place · {opt} optional missing")
        } else {
            "Everything your systems need is in place".to_string()
        };
        rows.push((
            Some(req.is_empty()),
            "BIOS",
            detail,
            vec![("Open BIOS", Act::OpenBios)],
        ));
        // Compatibility.
        let lists = self.data.compat_lists.len();
        let mut b = vec![];
        if lists > 0 {
            b.push(("Update", Act::Ratings));
        }
        b.push((
            if self.clean.open_lists {
                "Hide lists"
            } else {
                "Lists…"
            },
            Act::Lists,
        ));
        rows.push((
            None,
            "Device compatibility",
            format!(
                "{} rated · {}",
                crate::widgets::count(self.data.ratings.len(), "game", "games"),
                crate::widgets::count(lists, "list", "lists")
            ),
            b,
        ));
        // RetroAchievements.
        let key = !self.settings.ra_key().is_empty();
        let checkable = self
            .data
            .roms
            .iter()
            .filter(|r| tabularium_core::retroachievements::checkable(&r.system))
            .count();
        let (mut yes, mut other, mut checked) = (0, 0, 0);
        for r in &self.data.roms {
            if let Some(e) = self.data.ra.get(&r.id) {
                checked += 1;
                match e.status {
                    tabularium_core::retroachievements::Status::Yes => yes += 1,
                    tabularium_core::retroachievements::Status::OtherVersion => other += 1,
                    _ => {}
                }
            }
        }
        let unchecked = checkable.saturating_sub(
            self.data
                .roms
                .iter()
                .filter(|r| {
                    tabularium_core::retroachievements::checkable(&r.system)
                        && self.data.ra.contains_key(&r.id)
                })
                .count(),
        );
        let (detail, b) = if !key {
            (
                "Add your RetroAchievements API key to see which games earn achievements"
                    .to_string(),
                vec![("Add key…", Act::RaKey)],
            )
        } else if checked == 0 {
            (
                format!(
                    "{} can be checked",
                    crate::widgets::count(checkable, "game", "games")
                ),
                vec![("Check", Act::RaCheck)],
            )
        } else {
            let mut d = format!(
                "{} achievements",
                crate::widgets::count(yes, "game has", "games have")
            );
            if other > 0 {
                d += &format!(" · {other} could with another version");
            }
            if unchecked > 0 {
                d += &format!(" · {unchecked} not checked yet");
            }
            let mut b = vec![("Check", Act::RaCheck)];
            if other > 0 {
                b.push((
                    if self.clean.open_ra {
                        "Hide versions"
                    } else {
                        "Other versions"
                    },
                    Act::RaOthers,
                ));
            }
            (d, b)
        };
        rows.push((
            (key && checked > 0).then_some(unchecked == 0),
            "RetroAchievements",
            detail,
            b,
        ));
        // Disc images that could be CHDs.
        let discs: Vec<&Rom> = self
            .data
            .roms
            .iter()
            .filter(|r| tabularium_core::chd::supported(&r.system))
            .collect();
        if !discs.is_empty() {
            let (n, bytes) = discs
                .iter()
                .filter(|r| tabularium_core::chd::kind_for(r).is_some())
                .fold((0, 0u64), |(n, b), r| (n + 1, b + r.total_size));
            rows.push(if n == 0 {
                (
                    Some(true),
                    "Disc images",
                    "Every disc game is a compressed CHD".to_string(),
                    vec![],
                )
            } else {
                (
                    None,
                    "Disc images",
                    format!(
                        "{} {} and could be compressed",
                        crate::widgets::count(n, "disc game takes", "disc games take"),
                        human_size(bytes)
                    ),
                    vec![(
                        if self.clean.open_chd {
                            "Hide"
                        } else {
                            "Compress…"
                        },
                        Act::Chd,
                    )],
                )
            });
        }
        // Duplicates and unwanted versions.
        let detail = match &self.clean.results {
            Some(r) if r.is_empty() => "Nothing to clear out with these rules".to_string(),
            Some(r) => format!(
                "{} could go · {}",
                r.len(),
                human_size(r.iter().map(|x| x.rom.total_size).sum())
            ),
            None => rules_summary(&self.clean.spec),
        };
        rows.push((
            self.clean.results.as_ref().map(|r| r.is_empty()),
            "Duplicates & unwanted",
            detail,
            vec![
                ("Find", Act::FindRemovable),
                (
                    if self.clean.open_rules {
                        "Hide rules"
                    } else {
                        "Rules…"
                    },
                    Act::Rules,
                ),
            ],
        ));
        // Trash.
        let n = self.data.trashed.len();
        let bytes: u64 = self.data.trashed.iter().map(|r| r.total_size).sum();
        rows.push((
            Some(n == 0),
            "Trash",
            if n == 0 {
                "Empty".to_string()
            } else {
                format!(
                    "{} · {}",
                    crate::widgets::count(n, "game", "games"),
                    human_size(bytes)
                )
            },
            if n == 0 {
                vec![]
            } else {
                vec![("Empty…", Act::EmptyTrash)]
            },
        ));
        // Repairs, only when needed.
        if let Some(m) = self.clean.missing_files.filter(|m| *m > 0) {
            rows.push((
                Some(false),
                "Missing files",
                format!(
                    "{} files missing",
                    crate::widgets::count(m, "game has", "games have")
                ),
                vec![("Repair", Act::Repair)],
            ));
        }
        let discs = self.data.discs_to_recheck;
        if discs > 0 {
            rows.push((
                Some(false),
                "Disc games",
                format!("{discs} added by an older version need rechecking"),
                vec![("Recheck", Act::Discs)],
            ));
        }

        let mut act = None;
        let idle = !self.busy();
        let n_rows = rows.len();
        for (k, (ok, title, detail, buttons)) in rows.into_iter().enumerate() {
            let width = ui.available_width();
            ui.horizontal(|ui| {
                // Status: a tick, a dot that wants attention, or a hollow ring.
                let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                let c = r.center();
                match ok {
                    Some(true) => {
                        let col = egui::Color32::from_rgb(0x4c, 0xaf, 0x50);
                        let st = egui::Stroke::new(2.0, col);
                        ui.painter().line_segment(
                            [c + egui::vec2(-5.0, 0.0), c + egui::vec2(-1.5, 4.0)],
                            st,
                        );
                        ui.painter().line_segment(
                            [c + egui::vec2(-1.5, 4.0), c + egui::vec2(5.5, -4.5)],
                            st,
                        );
                    }
                    Some(false) => {
                        ui.painter().circle_filled(c, 5.0, widgets::warn_color(ui));
                    }
                    None => {
                        ui.painter().circle_stroke(
                            c,
                            5.0,
                            egui::Stroke::new(1.5, ui.visuals().weak_text_color()),
                        );
                    }
                }
                ui.allocate_ui_with_layout(
                    egui::vec2((width * 0.6).max(220.0), 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.label(RichText::new(title).strong());
                        ui.add(egui::Label::new(RichText::new(detail).weak()).wrap());
                    },
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (label, a) in buttons.into_iter().rev() {
                        if ui.add_enabled(idle, egui::Button::new(label)).clicked() {
                            act = Some(a);
                        }
                    }
                });
            });
            if k + 1 < n_rows {
                ui.separator();
            }
        }
        let ctx = ui.ctx().clone();
        match act {
            Some(Act::CheckNames) => self.start_check(&ctx),
            Some(Act::FindIds) => self.start_scummvm_ids(&ctx),
            Some(Act::Art) => self.start_scrape(&ctx),
            Some(Act::ArtCoverage) => self.artwork.show_coverage = !self.artwork.show_coverage,
            Some(Act::ArtSettings) => {
                self.page = crate::app::Page::Settings;
                ctx.data_mut(|d| d.insert_persisted(egui::Id::unique("settings-tab"), 2u8));
            }
            Some(Act::Genres) => self.start_genres(&ctx),
            Some(Act::OpenBios) => self.page = crate::app::Page::Bios,
            Some(Act::Ratings) => self.start_compat(&ctx, None),
            Some(Act::Lists) => self.clean.open_lists = !self.clean.open_lists,
            Some(Act::FindRemovable) => self.find_removable(),
            Some(Act::Rules) => self.clean.open_rules = !self.clean.open_rules,
            Some(Act::EmptyTrash) => self.clean.confirm_empty_trash = true,
            Some(Act::Repair) => self.start_find_lost(&ctx),
            Some(Act::RaCheck) => self.start_ra_check(&ctx),
            Some(Act::RaKey) => {
                self.page = crate::app::Page::Settings;
                ctx.data_mut(|d| d.insert_persisted(egui::Id::unique("settings-tab"), 3u8));
            }
            Some(Act::RaOthers) => self.clean.open_ra = !self.clean.open_ra,
            Some(Act::Chd) => self.clean.open_chd = !self.clean.open_chd,
            Some(Act::Discs) => {
                self.clean.results = None;
                self.start_disc_recheck(&ctx);
            }
            None => {}
        }
    }

    /// Fingerprint the library and look the games up on RetroAchievements.
    pub(crate) fn start_ra_check(&mut self, ctx: &egui::Context) {
        let Some(root) = self.library_root() else {
            return;
        };
        let key = self.settings.ra_key();
        self.job = Some(Job::spawn("Checking RetroAchievements", ctx, move |rep| {
            let fetch = tabularium_core::http::default_fetcher();
            match Library::open(&root).and_then(|lib| {
                tabularium_core::retroachievements::check_library(&lib, &fetch, &key, &[], rep)
            }) {
                Ok(r) => JobOutput::Achievements(r),
                Err(e) => JobOutput::Error(e.to_string()),
            }
        }));
    }

    /// Games that would earn achievements in another version.
    fn ra_other_versions(&mut self, ui: &mut Ui) {
        use tabularium_core::retroachievements::Status;
        let others: Vec<(Rom, tabularium_core::retroachievements::Entry)> = self
            .data
            .roms
            .iter()
            .filter_map(|r| {
                let e = self.data.ra.get(&r.id)?;
                (e.status == Status::OtherVersion).then(|| (r.clone(), e.clone()))
            })
            .collect();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} another version",
                    crate::widgets::count(others.len(), "game needs", "games need")
                ))
                .strong()
                .size(crate::themes::fs(15.0)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Close").clicked() {
                    self.clean.open_ra = false;
                }
            });
        });
        ui.label(
            RichText::new(
                "RetroAchievements has achievements for these games, but not for the version you have (a different region, revision or dump). The game's page lists the versions that work.",
            )
            .weak(),
        );
        ui.separator();
        for (r, e) in others.iter().take(3000) {
            ui.add(egui::Label::new(r.display_name()).truncate())
                .on_hover_text(format!(
                    "{}\n{}",
                    r.file_name(),
                    systems::name_of(&r.system)
                ));
            ui.horizontal(|ui| {
                let what = format!(
                    "{} · {} achievements",
                    e.ra_title.as_deref().unwrap_or("?"),
                    e.achievements
                );
                match e.url() {
                    Some(u) => {
                        ui.hyperlink_to(RichText::new(what).small(), u);
                    }
                    None => {
                        ui.label(RichText::new(what).weak().small());
                    }
                }
            });
            ui.add_space(4.0);
        }
        ui.add_space(8.0);
    }

    /// The disc games that could become CHDs, by system, and Compress.
    fn chd_list(&mut self, ui: &mut Ui) {
        let mut by_system: std::collections::BTreeMap<String, (usize, u64)> = Default::default();
        for r in &self.data.roms {
            if tabularium_core::chd::kind_for(r).is_some() {
                let e = by_system.entry(r.system.clone()).or_default();
                e.0 += 1;
                e.1 += r.total_size;
            }
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Compress disc games")
                    .strong()
                    .size(crate::themes::fs(15.0)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Close").clicked() {
                    self.clean.open_chd = false;
                }
            });
        });
        ui.label(
            RichText::new(
                "Each disc's .cue/.bin, .gdi or .iso files become one .chd file, \
                 often a third to half smaller. Nothing is lost: emulators play it just the \
                 same, and the original files go to the Trash until you empty it.",
            )
            .weak(),
        );
        ui.separator();
        if by_system.is_empty() {
            ui.label(RichText::new("Every disc game is already a CHD.").weak());
            return;
        }
        let (mut n, mut bytes) = (0, 0u64);
        for (sys, (count, size)) in &by_system {
            let mut on = !self.clean.chd_skip.contains(sys);
            let label = format!(
                "{} · {} · {}",
                systems::name_of(sys),
                crate::widgets::count(count, "game", "games"),
                human_size(*size)
            );
            if ui.checkbox(&mut on, label).changed() {
                if on {
                    self.clean.chd_skip.remove(sys);
                } else {
                    self.clean.chd_skip.insert(sys.clone());
                }
            }
            if on {
                n += count;
                bytes += size;
            }
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Check that your devices' emulators play CHDs first: RetroArch, \
                 DuckStation, Flycast, PCSX2 and most handheld firmware do.",
            )
            .weak(),
        );
        ui.add_space(6.0);
        let go = ui.add_enabled(
            n > 0 && !self.busy(),
            egui::Button::new(format!(
                "Compress {} · {}",
                crate::widgets::count(n, "game", "games"),
                human_size(bytes)
            )),
        );
        if go.clicked() {
            let ctx = ui.ctx().clone();
            self.start_chd(&ctx);
        }
        ui.add_space(8.0);
    }

    /// Make the chosen disc games into CHDs.
    fn start_chd(&mut self, ctx: &egui::Context) {
        let Some(root) = self.library_root() else {
            return;
        };
        let roms: Vec<Rom> = self
            .data
            .roms
            .iter()
            .filter(|r| {
                tabularium_core::chd::kind_for(r).is_some()
                    && !self.clean.chd_skip.contains(&r.system)
            })
            .cloned()
            .collect();
        self.job = Some(Job::spawn(
            "Compressing disc games",
            ctx,
            move |rep| match Library::open(&root)
                .and_then(|lib| tabularium_core::chd::convert_all(&lib, &roms, rep))
            {
                Ok(r) => JobOutput::Chd(r),
                Err(e) => JobOutput::Error(e.to_string()),
            },
        ));
    }

    /// Check library: names to fix (no changes made) and missing files.
    fn start_check(&mut self, ctx: &egui::Context) {
        let Some(root) = self.library_root() else {
            return;
        };
        self.clean.fixed = None;
        self.job = Some(Job::spawn("Checking the library", ctx, move |rep| {
            let run = || -> tabularium_core::Result<JobOutput> {
                let lib = Library::open(&root)?;
                let mut dats = tabularium_core::dats::Dats::new(
                    tabularium_core::metadata::cache_dir(&lib),
                    tabularium_core::http::default_fetcher(),
                );
                let rename =
                    tabularium_core::rename::fix_library(&lib, Some(&mut dats), true, false, rep)?;
                rep.progress(0, 1, "Checking files…");
                let missing = lib
                    .active()?
                    .iter()
                    .filter(|r| !lib.abspath(&r.path).exists())
                    .count();
                Ok(JobOutput::Checked {
                    report: rename,
                    missing,
                })
            };
            run().unwrap_or_else(|e| JobOutput::Error(e.to_string()))
        }));
    }

    /// Fix all: the safe fixes, then what's left to review.
    fn start_fix_all(&mut self, ctx: &egui::Context) {
        let Some(root) = self.library_root() else {
            return;
        };
        let art = self.art_job();
        let spec = self.clean.spec.clone();
        let only = self.clean.systems.clone();
        let lists = !self.data.compat_lists.is_empty();
        let ra_key = self.settings.ra_key();
        self.artwork.result = None;
        self.job = Some(Job::spawn("Fixing the library", ctx, move |rep| {
            let lib = match Library::open(&root) {
                Ok(l) => l,
                Err(e) => return JobOutput::Error(e.to_string()),
            };
            let fetch = tabularium_core::http::default_fetcher();
            let mut r = FixAllReport {
                done: vec![],
                conflicts: vec![],
                removable: vec![],
                errors: vec![],
            };
            let mut dats = tabularium_core::dats::Dats::new(
                tabularium_core::metadata::cache_dir(&lib),
                fetch.clone(),
            );
            match tabularium_core::rename::fix_library(&lib, Some(&mut dats), true, true, rep) {
                Ok(f) => {
                    if f.applied > 0 {
                        r.done.push(format!(
                            "Renamed {} to their official names",
                            crate::widgets::count(f.applied, "game", "games")
                        ));
                    }
                    r.conflicts = f.conflicts;
                    r.errors.extend(f.errors);
                }
                Err(e) => r.errors.push(format!("Names: {e}")),
            }
            match tabularium_core::metadata::fill_arcade_names(&lib, &fetch, rep) {
                Ok(n) if n > 0 => r.done.push(format!(
                    "Gave {} their full name",
                    crate::widgets::count(n, "arcade game", "arcade games")
                )),
                Ok(_) => {}
                Err(e) => r.errors.push(format!("Arcade names: {e}")),
            }
            match tabularium_core::metadata::identify_scummvm(&lib, Some(&fetch), rep) {
                Ok((found, _)) if found > 0 => r.done.push(format!(
                    "Found {}",
                    crate::widgets::count(found, "ScummVM ID", "ScummVM IDs")
                )),
                Ok(_) => {}
                Err(e) => r.errors.push(format!("ScummVM IDs: {e}")),
            }
            match tabularium_core::metadata::enrich_genres(&lib, &fetch, rep) {
                Ok(n) if n > 0 => r.done.push(format!(
                    "Found genres for {}",
                    crate::widgets::count(n, "game", "games")
                )),
                Ok(_) => {}
                Err(e) => r.errors.push(format!("Genres: {e}")),
            }
            if art.ready() {
                match crate::pages::artwork::run_art(&lib, &root, &art, rep) {
                    Ok(a) if a.found > 0 => r.done.push(format!(
                        "Downloaded {}",
                        crate::widgets::count(a.found, "image", "images")
                    )),
                    Ok(_) => {}
                    Err(e) => r.errors.push(format!("Artwork: {e}")),
                }
            }
            if lists {
                match tabularium_core::compat::refresh_lists(&lib, &fetch, rep) {
                    Ok(a) => r.done.push(format!(
                        "Updated compatibility ratings ({} rated)",
                        crate::widgets::count(a.games, "game", "games")
                    )),
                    Err(e) => r.errors.push(format!("Compatibility: {e}")),
                }
            }
            if !ra_key.is_empty() {
                match tabularium_core::retroachievements::check_library(
                    &lib,
                    &fetch,
                    &ra_key,
                    &[],
                    rep,
                ) {
                    Ok(a) => r.done.push(format!(
                        "Checked RetroAchievements ({} achievements)",
                        crate::widgets::count(a.yes, "game has", "games have")
                    )),
                    Err(e) => r.errors.push(format!("RetroAchievements: {e}")),
                }
            }
            if let Ok(roms) = lib.active() {
                let pool = roms
                    .into_iter()
                    .filter(|x| only.is_empty() || only.contains(&x.system))
                    .collect();
                r.removable = filters::apply(pool, &spec).1;
            }
            JobOutput::FixAll(Box::new(r))
        }));
    }

    /// What Fix all did.
    fn fix_summary(&mut self, ui: &mut Ui) {
        let Some(lines) = self.clean.fixed.clone() else {
            return;
        };
        card(ui, |ui| {
            ui.label(
                RichText::new("Fixed")
                    .strong()
                    .size(crate::themes::fs(15.0)),
            );
            if lines.is_empty() {
                ui.label(RichText::new("Nothing needed fixing.").weak());
            }
            for l in &lines {
                ui.label(format!("✔ {l}"));
            }
            if ui.small_button("Close").clicked() {
                self.clean.fixed = None;
            }
        });
        ui.add_space(8.0);
    }

    fn clean_results(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        if self
            .clean
            .lost
            .as_ref()
            .is_some_and(|l| !l.missing.is_empty())
        {
            self.still_missing(ui);
            return;
        }
        self.fix_summary(ui);
        if self.clean.open_ra {
            self.ra_other_versions(ui);
            return;
        }
        if self.clean.open_chd {
            self.chd_list(ui);
            return;
        }
        self.art_result(ui);
        self.art_coverage(ui);
        if !self.clean.conflicts.is_empty() {
            self.taken_names(ui);
            return;
        }
        if let Some(rep) = &self.clean.rename {
            if rep.changes.is_empty() {
                ui.label(
                    RichText::new(format!(
                        "All {} cartridge ROMs already have good names.",
                        rep.checked
                    ))
                    .strong(),
                );
                if ui.button("Close").clicked() {
                    self.clean.rename = None;
                }
                return;
            }
            let moved = rep
                .changes
                .iter()
                .filter(|c| c.new_system != c.rom.system)
                .count();
            ui.label(
                RichText::new(format!(
                    "{} to fix",
                    crate::widgets::count(rep.changes.len(), "name", "names")
                ))
                .strong()
                .size(crate::themes::fs(15.0)),
            );
            if moved > 0 {
                ui.label(format!("{moved} of them move to a different system"));
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.busy(),
                        egui::Button::new(RichText::new("Rename them").strong()),
                    )
                    .clicked()
                {
                    self.start_rename(ui.ctx(), true);
                }
                if ui.button("Cancel").clicked() {
                    self.clean.rename = None;
                }
            });
            ui.separator();
            if let Some(rep) = &self.clean.rename {
                // Rows that shorten long names (full name on hover): a grid
                // never wraps, so one long name made the panel cover the page.
                for c in rep.changes.iter().take(3000) {
                    ui.add(egui::Label::new(RichText::new(&c.rom.stem).weak()).truncate())
                        .on_hover_text(&c.rom.stem);
                    let arrow = if c.new_system != c.rom.system {
                        format!("> {}  (to {})", c.new_stem, systems::name_of(&c.new_system))
                    } else {
                        format!("> {}", c.new_stem)
                    };
                    ui.add(egui::Label::new(&arrow).truncate())
                        .on_hover_text(&arrow);
                    ui.add_space(4.0);
                }
            }
            return;
        }
        let Some(results) = &self.clean.results else {
            ui.label(RichText::new("Choose what to remove, then press Find.").weak());
            return;
        };
        if results.is_empty() {
            ui.label(
                RichText::new("Nothing to remove — your library already matches these rules.")
                    .strong(),
            );
            return;
        }
        let bytes: u64 = results.iter().map(|r| r.rom.total_size).sum();
        ui.label(
            RichText::new(format!(
                "{} to remove · {}",
                crate::widgets::count(results.len(), "ROM", "ROMs"),
                human_size(bytes)
            ))
            .strong()
            .size(crate::themes::fs(15.0)),
        );
        // Count by kind of reason ("exact duplicate of Tetris" counts as
        // "exact duplicate"), largest first.
        let mut by_reason: BTreeMap<String, usize> = BTreeMap::new();
        for r in results {
            *by_reason.entry(reason_kind(&r.reason)).or_default() += 1;
        }
        let mut kinds: Vec<(String, usize)> = by_reason.into_iter().collect();
        kinds.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        egui::Grid::new("clean-kinds")
            .num_columns(2)
            .spacing([12.0, 2.0])
            .show(ui, |ui| {
                for (k, n) in kinds.iter().take(12) {
                    ui.label(k);
                    ui.label(n.to_string());
                    ui.end_row();
                }
            });
        if kinds.len() > 12 {
            let rest: usize = kinds[12..].iter().map(|(_, n)| n).sum();
            ui.label(RichText::new(format!("{rest} for other reasons")).weak());
        }
        ui.add_space(6.0);
        if ui
            .add_enabled(
                !self.busy(),
                egui::Button::new(
                    RichText::new(format!("Move {} to trash", results.len())).strong(),
                ),
            )
            .clicked()
        {
            self.start_trash(ui.ctx());
            return;
        }
        ui.separator();
        let results = self.clean.results.as_ref().unwrap();
        // Name, then why, each cut to the panel's width (full text on hover).
        for r in results.iter().take(3000) {
            ui.add(egui::Label::new(&r.rom.stem).truncate())
                .on_hover_text(format!(
                    "{}\n{}",
                    r.rom.stem,
                    systems::name_of(&r.rom.system)
                ));
            ui.add(egui::Label::new(RichText::new(&r.reason).weak().small()).truncate())
                .on_hover_text(&r.reason);
            ui.add_space(4.0);
        }
        if results.len() > 3000 {
            ui.label(format!("…and {} more", results.len() - 3000));
        }
    }

    /// Games Repair couldn't find files for: what that means, and a way to
    /// take them out of the library.
    fn still_missing(&mut self, ui: &mut Ui) {
        let Some(lost) = &self.clean.lost else {
            return;
        };
        let n = lost.missing.len();
        ui.label(
            RichText::new(format!(
                "{} no files",
                crate::widgets::count(n, "game has", "games have")
            ))
            .strong()
            .size(crate::themes::fs(16.0)),
        );
        if lost.restored + lost.found > 0 {
            ui.label(format!(
                "Repair found and put back {}.",
                crate::widgets::count(lost.restored + lost.found, "other game", "other games")
            ));
        }
        ui.label(
            RichText::new(
                "The library still lists these, but their files aren't anywhere in the library \
                 folder. If you have copies elsewhere, remove them here and import the copies \
                 again. Removing only tidies the list: no files are touched.",
            )
            .weak(),
        );
        ui.add_space(4.0);
        let idle = !self.busy();
        let mut forget = false;
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            if self.clean.confirm_forget {
                if ui
                    .add_enabled(
                        idle,
                        egui::Button::new(
                            RichText::new(format!("Yes, remove {n} from the library"))
                                .color(egui::Color32::WHITE),
                        )
                        .fill(widgets::err_color(ui)),
                    )
                    .clicked()
                {
                    forget = true;
                }
                if ui.button("Cancel").clicked() {
                    self.clean.confirm_forget = false;
                }
            } else {
                if ui
                    .add_enabled(idle, egui::Button::new("Remove them from the library…"))
                    .clicked()
                {
                    self.clean.confirm_forget = true;
                }
                if ui.button("Close").clicked() {
                    close = true;
                }
            }
        });
        ui.separator();
        for name in lost.missing.iter().take(3000) {
            ui.add(egui::Label::new(name).truncate())
                .on_hover_text(name);
        }
        if n > 3000 {
            ui.label(RichText::new(format!("…and {} more", n - 3000)).weak());
        }
        let ids = if forget {
            lost.missing_ids.clone()
        } else {
            vec![]
        };
        if close {
            self.clean.lost = None;
        }
        if forget {
            self.clean.confirm_forget = false;
            let res = self.lib.as_ref().map(|lib| lib.forget(&ids));
            match res {
                Some(Ok(k)) => {
                    self.clean.lost = None;
                    self.clean.missing_files = Some(0);
                    self.reload();
                    self.notify(format!(
                        "Removed {} without files from the library.",
                        crate::widgets::count(k, "game", "games")
                    ));
                }
                Some(Err(e)) => self.notify_err(e.to_string()),
                None => {}
            }
        }
    }

    fn start_find_lost(&mut self, ctx: &egui::Context) {
        let Some(root) = self.library_root() else {
            return;
        };
        self.job = Some(Job::spawn(
            "Checking files",
            ctx,
            move |rep| match Library::open(&root).and_then(|lib| lib.find_lost_files(rep)) {
                Ok(r) => JobOutput::LostFiles(r),
                Err(e) => JobOutput::Error(e.to_string()),
            },
        ));
    }

    fn start_scummvm_ids(&mut self, ctx: &egui::Context) {
        let Some(root) = self.library_root() else {
            return;
        };
        self.job = Some(Job::spawn("Finding ScummVM game IDs", ctx, move |rep| {
            let fetch = tabularium_core::http::default_fetcher();
            match Library::open(&root).and_then(|lib| {
                tabularium_core::metadata::identify_scummvm(&lib, Some(&fetch), rep)
            }) {
                Ok((found, missing)) => JobOutput::ScummvmIds(found, missing),
                Err(e) => JobOutput::Error(e.to_string()),
            }
        }));
    }

    fn start_disc_recheck(&mut self, ctx: &egui::Context) {
        let Some(root) = self.library_root() else {
            return;
        };
        self.job = Some(Job::spawn(
            "Rechecking disc games",
            ctx,
            move |rep| match Library::open(&root).and_then(|lib| lib.recheck_disc_games(rep)) {
                Ok(n) => JobOutput::DiscsRechecked(n),
                Err(e) => JobOutput::Error(e.to_string()),
            },
        ));
    }

    /// Community compatibility lists: add, refresh, remove.
    fn compat_card(&mut self, ui: &mut Ui) {
        section(ui, "Device compatibility");
        ui.label(
            "Community lists of which games run on which handhelds. Your own ratings in the \
             Library always win.",
        );
        let rated = self.data.ratings.len();
        let lists = self.data.compat_lists.clone();
        ui.label(
            RichText::new(format!(
                "{} rated · {}",
                crate::widgets::count(rated, "game", "games"),
                crate::widgets::count(lists.len(), "list", "lists")
            ))
            .weak(),
        );
        let linked = lists.iter().any(|l| l.url.is_some());
        if ui
            .add_enabled(
                !self.busy() && !lists.is_empty(),
                egui::Button::new(RichText::new("Find compatibility ratings").strong()),
            )
            .on_hover_text(if linked {
                "Download the lists added from links again, and rate your games from every list"
            } else {
                "Rate your games from every list"
            })
            .on_disabled_hover_text("Add a list first")
            .clicked()
        {
            self.start_compat(ui.ctx(), None);
        }
        let mine = self.settings.my_devices.clone();
        if !lists.is_empty() {
            ui.add_space(4.0);
            let mut remove = None;
            for l in &lists {
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Remove").clicked() {
                        remove = Some(l.name.clone());
                    }
                    ui.label(RichText::new(&l.name).strong());
                    ui.label(format!(
                        "· {}",
                        crate::widgets::count(l.rows, "rating", "ratings")
                    ));
                    let for_what = match &l.chip {
                        Some(c) => widgets::chip_label(c, &mine),
                        None => "the devices it names".into(),
                    };
                    let from = if l.url.is_some() { "a link" } else { "a file" };
                    ui.label(RichText::new(format!("· for {for_what}, from {from}")).weak());
                });
            }
            if let Some(name) = remove {
                if let Some(lib) = &self.lib {
                    if let Err(e) = tabularium_core::compat::remove_list(lib, &name) {
                        self.notify_err(e.to_string());
                    }
                }
                self.reload();
            }
        }
        egui::CollapsingHeader::new("Add a list")
            .default_open(lists.is_empty())
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Name");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.clean.list_name)
                            .hint_text("e.g. N64 on RG35XX")
                            .desired_width(220.0),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("For");
                    widgets::device_picker(
                        ui,
                        "list-device",
                        &mut self.clean.list_device,
                        &mine,
                        "The devices named in the list",
                    );
                });
                ui.label(
                    RichText::new(
                        "Choose the device if the list is about one device and has no device or \
                         chip column.",
                    )
                    .weak()
                    .small(),
                );
                ui.horizontal(|ui| {
                    ui.label("Link");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.clean.list_link)
                            .hint_text("a .csv link, or a Google Sheet shared with anyone")
                            .desired_width(300.0),
                    );
                });
                ui.horizontal(|ui| {
                    let named = !self.clean.list_name.trim().is_empty();
                    let has_link = !self.clean.list_link.trim().is_empty();
                    if ui
                        .add_enabled(
                            named && has_link && !self.busy(),
                            egui::Button::new("Add from link"),
                        )
                        .clicked()
                    {
                        let src = ListSource::Link(self.clean.list_link.trim().to_string());
                        self.start_compat(ui.ctx(), Some(src));
                    }
                    if ui
                        .add_enabled(named && !self.busy(), egui::Button::new("Add from a file…"))
                        .clicked()
                    {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Spreadsheet (CSV)", &["csv", "tsv", "txt"])
                            .pick_file()
                        {
                            self.start_compat(ui.ctx(), Some(ListSource::File(p)));
                        }
                    }
                });
                egui::CollapsingHeader::new("What a list looks like")
                    .id_salt("list-format")
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                "A spreadsheet saved as CSV, with a heading row. It needs a column \
                                 for the game (Title, Game or Name) and one for how it runs \
                                 (Rating, Status, Compatibility or Performance). It can also have \
                                 System, CRC, and Device or Chip columns. Ratings can be words \
                                 (Playable, Some slowdown, Not compatible, Perfect, Yes, No…), \
                                 numbers from 1 to 5, stars, or ✅ ⚠️ ❌.",
                            )
                            .weak(),
                        );
                        ui.label(
                            RichText::new(
                                "Game,System,Device,Rating\nSuper Mario 64,N64,RG35XX Plus,Playable",
                            )
                            .monospace()
                            .small(),
                        );
                    });
            });
    }

    fn start_compat(&mut self, ctx: &egui::Context, add: Option<ListSource>) {
        let Some(root) = self.library_root() else {
            return;
        };
        let name = self.clean.list_name.trim().to_string();
        let chip = self
            .clean
            .list_device
            .as_deref()
            .and_then(tabularium_core::compat::device)
            .map(|d| d.chip.to_string());
        let title = if add.is_some() {
            "Adding the list"
        } else {
            "Finding compatibility ratings"
        };
        self.job = Some(Job::spawn(title, ctx, move |rep| {
            use tabularium_core::compat;
            let run =
                || -> tabularium_core::Result<(Option<(String, usize)>, compat::ApplyReport)> {
                    let lib = Library::open(&root)?;
                    let fetch = tabularium_core::http::default_fetcher();
                    let added = match &add {
                        Some(src) => {
                            rep.progress(0, 1, "Reading the list…");
                            let (text, url) = match src {
                                ListSource::Link(u) => {
                                    (compat::fetch_list(&fetch, u)?, Some(u.as_str()))
                                }
                                ListSource::File(p) => (
                                    String::from_utf8_lossy(&std::fs::read(p)?).to_string(),
                                    None,
                                ),
                            };
                            let n = compat::add_list(&lib, &name, url, chip.as_deref(), &text)?;
                            Some((name.clone(), n))
                        }
                        None => None,
                    };
                    let report = if added.is_some() {
                        compat::apply_lists(&lib)?
                    } else {
                        compat::refresh_lists(&lib, &fetch, rep)?
                    };
                    Ok((added, report))
                };
            match run() {
                Ok((added, report)) => JobOutput::Compat { added, report },
                Err(e) => JobOutput::Error(e.to_string()),
            }
        }));
    }

    /// ROMs that couldn't take their new name, with what to do about them.
    fn taken_names(&mut self, ui: &mut Ui) {
        let list = &self.clean.conflicts;
        let same = list.iter().filter(|c| c.same_content).count();
        ui.label(
            RichText::new(format!(
                "{} already taken",
                crate::widgets::count(list.len(), "name", "names")
            ))
            .strong()
            .size(crate::themes::fs(15.0)),
        );
        ui.label(
            "These ROMs couldn't take their new name because another ROM in the library \
             already has it. Usually it's the same game twice.",
        );
        if same > 0 {
            ui.label(format!("{same} of them are identical files."));
        }
        ui.label(
            RichText::new(
                "Merge keeps one copy and gives it the other's tags, play history and artwork. \
                 It keeps the copy that's already named, unless only the other one matches the \
                 official list. Two different files that both match the list, or that both \
                 don't, may be different games, so Merge leaves those alone. Trash moves the \
                 ROM that couldn't be renamed to the Trash. Either way nothing is deleted \
                 until you empty the Trash.",
            )
            .weak(),
        );
        let mut action: Option<(Vec<Conflict>, Resolution)> = None;
        let idle = !self.busy();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    idle && list.iter().any(|c| c.can_merge()),
                    egui::Button::new(RichText::new("Merge all").strong()),
                )
                .on_disabled_hover_text("None of these can be merged safely")
                .clicked()
            {
                let mergeable = list.iter().filter(|c| c.can_merge()).cloned().collect();
                action = Some((mergeable, Resolution::Merge));
            }
            if ui
                .add_enabled(idle, egui::Button::new("Move all to Trash"))
                .clicked()
            {
                action = Some((list.clone(), Resolution::Trash));
            }
            if ui.button("Close").clicked() {
                action = Some((vec![], Resolution::Trash));
            }
        });
        ui.separator();
        // Plain rows, not a grid: a grid never wraps, so long names made this
        // panel cover the whole window. Long names are shortened (hover for
        // the full name) and the explanation wraps.
        for c in list.iter().take(3000) {
            let old = &c.change.rom.stem;
            ui.add(egui::Label::new(RichText::new(old).weak()).truncate())
                .on_hover_text(old);
            let new = format!("> {}", c.change.new_stem);
            ui.add(egui::Label::new(&new).truncate())
                .on_hover_text(&new);
            let what = match &c.holder {
                None => "A file that isn't in the library has this name.",
                Some(_) if c.same_content => "Identical to the ROM that has the name.",
                Some(_) if !c.can_merge() => {
                    "A different file has the name, and it may be a different game, so Merge \
                     leaves both alone."
                }
                Some(_) if c.keeps_holder() => {
                    "A different file has the name, and only that one matches the official \
                     list; merge keeps it."
                }
                Some(_) => {
                    "A different, unlisted file has the name; merge keeps this one, which \
                     matches the official list."
                }
            };
            ui.add(egui::Label::new(RichText::new(what).small()).wrap());
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(idle && c.can_merge(), egui::Button::new("Merge"))
                    .clicked()
                {
                    action = Some((vec![c.clone()], Resolution::Merge));
                }
                if ui.add_enabled(idle, egui::Button::new("Trash")).clicked() {
                    action = Some((vec![c.clone()], Resolution::Trash));
                }
            });
            ui.separator();
        }
        if let Some((list, how)) = action {
            if list.is_empty() {
                self.clean.conflicts.clear();
            } else {
                self.start_resolve(ui.ctx(), list, how);
            }
        }
    }

    fn start_resolve(&mut self, ctx: &egui::Context, list: Vec<Conflict>, how: Resolution) {
        let Some(root) = self.library_root() else {
            return;
        };
        let title = match how {
            Resolution::Merge => "Merging duplicates",
            Resolution::Trash => "Moving to the Trash",
        };
        self.job = Some(Job::spawn(title, ctx, move |rep| {
            match Library::open(&root)
                .and_then(|lib| tabularium_core::rename::resolve_conflicts(&lib, &list, how, rep))
            {
                Ok(r) => JobOutput::Resolved(r),
                Err(e) => JobOutput::Error(e.to_string()),
            }
        }));
    }

    fn start_rename(&mut self, ctx: &egui::Context, apply: bool) {
        let Some(root) = self.library_root() else {
            return;
        };
        let title = if apply {
            "Renaming"
        } else {
            "Looking up official names"
        };
        self.job = Some(Job::spawn(title, ctx, move |rep| {
            let lib = match Library::open(&root) {
                Ok(l) => l,
                Err(e) => return JobOutput::Error(e.to_string()),
            };
            let mut dats = tabularium_core::dats::Dats::new(
                tabularium_core::metadata::cache_dir(&lib),
                tabularium_core::http::default_fetcher(),
            );
            let res = tabularium_core::rename::fix_library(&lib, Some(&mut dats), true, apply, rep);
            if apply {
                // Arcade games just freed of a copy number can now be named.
                let fetch = tabularium_core::http::default_fetcher();
                let _ = tabularium_core::metadata::fill_arcade_names(&lib, &fetch, rep);
            }
            match res {
                Ok(report) => JobOutput::Rename {
                    report,
                    applied: apply,
                },
                Err(e) => JobOutput::Error(e.to_string()),
            }
        }));
    }

    fn start_trash(&mut self, ctx: &egui::Context) {
        let Some(root) = self.library_root() else {
            return;
        };
        let Some(results) = self.clean.results.clone() else {
            return;
        };
        self.job = Some(Job::spawn("Moving to trash", ctx, move |rep| {
            let lib = match Library::open(&root) {
                Ok(l) => l,
                Err(e) => return JobOutput::Error(e.to_string()),
            };
            let total = results.len();
            let (mut n, mut changed, mut failed) = (0, 0, 0);
            for (i, r) in results.iter().enumerate() {
                if rep.cancelled() {
                    break;
                }
                rep.progress(i, total, &r.rom.stem);
                // The list was made earlier: a game renamed, moved or
                // trashed since then is left alone, so nothing acts on an
                // old path that may now belong to another game.
                let current = match lib.get(r.rom.id) {
                    Ok(c)
                        if c.status == "active"
                            && c.path == r.rom.path
                            && c.files == r.rom.files =>
                    {
                        c
                    }
                    _ => {
                        changed += 1;
                        rep.log(format!(
                            "{}: changed since the list was made, left alone",
                            r.rom.stem
                        ));
                        continue;
                    }
                };
                match lib.trash(&current, &r.reason) {
                    Ok(()) => n += 1,
                    Err(e) => {
                        failed += 1;
                        rep.log(format!("{}: {e}", r.rom.stem));
                    }
                }
            }
            JobOutput::Trashed {
                moved: n,
                changed,
                failed,
            }
        }));
    }

    /// Empty the Trash in the background.
    pub(crate) fn start_empty_trash(&mut self, ctx: &egui::Context) {
        let Some(root) = self.library_root() else {
            return;
        };
        self.job = Some(Job::spawn(
            "Emptying the Trash",
            ctx,
            move |rep| match Library::open(&root).and_then(|lib| lib.empty_trash_with(rep)) {
                Ok(r) => JobOutput::EmptiedTrash(r),
                Err(e) => JobOutput::Error(e.to_string()),
            },
        ));
    }
}

/// The kind of reason a ROM is removed, without the game it names:
/// "exact duplicate of Tetris" → "exact duplicate", "1G1R: kept X" → "1G1R".
fn reason_kind(reason: &str) -> String {
    let r = reason.split(':').next().unwrap_or(reason);
    r.split(" of ").next().unwrap_or(r).trim().to_string()
}

/// The removal rules in a few words.
fn rules_summary(spec: &FilterSpec) -> String {
    let mut parts = vec![];
    if !spec.exclude_flags.is_empty() {
        parts.push("junk left out");
    }
    if spec.one_game_one_rom {
        parts.push("one version of each game");
    }
    if parts.is_empty() {
        "Exact duplicates only (open Rules… for more)".to_string()
    } else {
        let mut s = parts.join(" · ");
        s[..1].make_ascii_uppercase();
        s
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reasons_group_by_kind() {
        use super::reason_kind;
        assert_eq!(
            reason_kind("exact duplicate of 0003 Mortal Kombat 3"),
            "exact duplicate"
        );
        assert_eq!(reason_kind("1G1R: kept Sonic (USA)"), "1G1R");
        assert_eq!(reason_kind("Betas"), "Betas");
    }
}
