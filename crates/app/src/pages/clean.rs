use crate::app::RomApp;
use crate::jobs::{Job, JobOutput};
use crate::widgets::{self, card, filter_editor, page_title, section, systems_picker};
use egui::{RichText, Ui};
use std::collections::BTreeMap;
use tabularium_core::filters::{self, FilterSpec, Rejected};
use tabularium_core::library::Library;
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
}

impl RomApp {
    pub fn clean_page(&mut self, ui: &mut Ui) {
        egui::Panel::right("clean-results")
            .resizable(true)
            .default_size(420.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("clean-res")
                    .show(ui, |ui| self.clean_results(ui));
            });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                page_title(
                    ui,
                    "Clean up",
                    "Find duplicates and versions you don't want. Nothing is deleted: removed ROMs go to the \
                     trash, where you can restore them.",
                );
                let missing = self.data.scummvm_missing;
                if missing > 0 {
                    card(ui, |ui| {
                        section(ui, "ScummVM game IDs");
                        ui.label(format!(
                            "{missing} ScummVM game(s) have no game ID, so handheld firmware won't know \
                             how to start them. If ScummVM is installed on this computer, Tabularium asks \
                             it to recognise each game from its files, the same way ScummVM's 'Add Game' \
                             does; otherwise it matches by name."
                        ));
                        if ui
                            .add_enabled(!self.busy(), egui::Button::new(RichText::new("Find ScummVM IDs").strong()))
                            .clicked()
                        {
                            self.start_scummvm_ids(ui.ctx());
                        }
                    });
                    ui.add_space(10.0);
                }
                let n = self.data.discs_to_recheck;
                if n > 0 {
                    card(ui, |ui| {
                        section(ui, "Disc games");
                        ui.label(format!(
                            "{n} disc game(s) were added by an older version, which compared disc games by \
                             their .cue/.gdi/.ccd file rather than the disc itself, so copies with different \
                             file names weren't spotted as duplicates. Recheck them once to fix this. It \
                             reads every track, so it can take a while for large collections."
                        ));
                        if ui
                            .add_enabled(!self.busy(), egui::Button::new(RichText::new("Recheck disc games").strong()))
                            .clicked()
                        {
                            self.clean.results = None;
                            self.start_disc_recheck(ui.ctx());
                        }
                    });
                    ui.add_space(10.0);
                }
                card(ui, |ui| {
                    section(ui, "File names");
                    ui.label(
                        "Rename ROMs to their official names, looked up by checksum in the No-Intro \
                         lists, and remove numbering like '003 - '. Also moves games filed under the \
                         wrong system (e.g. Game Gear games saved as .sms). Disc-based and arcade \
                         systems aren't renamed.",
                    );
                    if ui
                        .add_enabled(!self.busy(), egui::Button::new(RichText::new("Find names to fix").strong()))
                        .clicked()
                    {
                        self.clean.results = None;
                        self.start_rename(ui.ctx(), false);
                    }
                });
                ui.add_space(10.0);
                card(ui, |ui| self.compat_card(ui));
                ui.add_space(10.0);
                card(ui, |ui| {
                    section(ui, "Trash");
                    let n = self.data.trashed.len();
                    let bytes: u64 = self.data.trashed.iter().map(|r| r.total_size).sum();
                    if n == 0 {
                        ui.label(RichText::new("The trash is empty.").weak());
                    } else {
                        ui.label(format!(
                            "{n} game(s) in the trash, using {}. Restore them from Library > Trash, \
                             or empty it to free the space for good.",
                            human_size(bytes)
                        ));
                        if ui
                            .add_enabled(!self.busy(), egui::Button::new("Empty trash…"))
                            .clicked()
                        {
                            self.clean.confirm_empty_trash = true;
                        }
                    }
                });
                ui.add_space(10.0);
                card(ui, |ui| {
                    section(ui, "Missing files");
                    ui.label(
                        "Checks every game's files are where the library expects them. Games \
                         whose files ended up in the Trash (a problem in versions up to 0.2.9 \
                         when merging duplicates) are put back.",
                    );
                    if ui
                        .add_enabled(!self.busy(), egui::Button::new("Find missing files"))
                        .clicked()
                    {
                        self.start_find_lost(ui.ctx());
                    }
                });
                ui.add_space(10.0);
                card(ui, |ui| {
                    section(ui, "Systems");
                    if systems_picker(ui, "clean-systems", &mut self.clean.systems, &self.data.stats) {
                        self.clean.results = None;
                    }
                    if filter_editor(ui, "clean", &mut self.clean.spec, &self.data.genres, &self.data.tags) {
                        self.clean.results = None;
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new("Byte-identical duplicates are always included.").weak());
                    if ui.button(RichText::new("Find ROMs to remove").strong()).clicked() {
                        let (_, rejected) = filters::apply(
                            self.data.roms.iter().filter(|r| self.clean.systems.is_empty() || self.clean.systems.contains(&r.system)).cloned().collect(),
                            &self.clean.spec,
                        );
                        self.clean.results = Some(rejected);
                    }
                });
            });
        });
    }

    fn clean_results(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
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
                RichText::new(format!("{} name(s) to fix", rep.changes.len()))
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
                egui::Grid::new("rename-list")
                    .striped(true)
                    .num_columns(1)
                    .show(ui, |ui| {
                        for c in rep.changes.iter().take(3000) {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&c.rom.stem).weak());
                                let arrow = if c.new_system != c.rom.system {
                                    format!(
                                        "> {}  (to {})",
                                        c.new_stem,
                                        systems::name_of(&c.new_system)
                                    )
                                } else {
                                    format!("> {}", c.new_stem)
                                };
                                ui.label(arrow);
                            });
                            ui.end_row();
                        }
                    });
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
                "{} ROM(s) to remove · {}",
                results.len(),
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
        egui::Grid::new("clean-list")
            .striped(true)
            .num_columns(2)
            .show(ui, |ui| {
                for r in results.iter().take(3000) {
                    ui.label(&r.rom.stem)
                        .on_hover_text(systems::name_of(&r.rom.system));
                    ui.label(RichText::new(&r.reason).weak());
                    ui.end_row();
                }
            });
        if results.len() > 3000 {
            ui.label(format!("…and {} more", results.len() - 3000));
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
            "Ratings say which games run on which handhelds (Playable, Some slowdown, Not \
             compatible), so SD cards only get games that work. They come from community lists \
             (spreadsheets of games and how they run), from your own ratings in the Library, \
             and from games you've played on a card.",
        );
        let rated = self.data.ratings.len();
        let lists = self.data.compat_lists.clone();
        ui.label(RichText::new(format!("{rated} game(s) rated · {} list(s)", lists.len())).weak());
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
                    ui.label(format!("· {} rating(s)", l.rows));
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
            RichText::new(format!("{} name(s) already taken", list.len()))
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
                 official list. Trash moves the ROM that couldn't be renamed to the Trash. \
                 Either way nothing is deleted until you empty the Trash.",
            )
            .weak(),
        );
        let mut action: Option<(Vec<Conflict>, Resolution)> = None;
        let idle = !self.busy();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(idle, egui::Button::new(RichText::new("Merge all").strong()))
                .clicked()
            {
                action = Some((list.clone(), Resolution::Merge));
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
        egui::Grid::new("taken-names")
            .striped(true)
            .num_columns(1)
            .show(ui, |ui| {
                for c in list.iter().take(3000) {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&c.change.rom.stem).weak());
                        ui.label(format!("> {}", c.change.new_stem));
                        let what = match &c.holder {
                            None => "A file that isn't in the library has this name.".to_string(),
                            Some(_) if c.same_content => {
                                "Identical to the ROM that has the name.".to_string()
                            }
                            Some(_) if c.keeps_holder() => {
                                "A different file has the name; merge keeps that one.".to_string()
                            }
                            Some(_) => "A different, unlisted file has the name; merge keeps \
                                        this one, which matches the official list."
                                .to_string(),
                        };
                        ui.label(RichText::new(what).small());
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(idle && c.holder.is_some(), egui::Button::new("Merge"))
                                .clicked()
                            {
                                action = Some((vec![c.clone()], Resolution::Merge));
                            }
                            if ui.add_enabled(idle, egui::Button::new("Trash")).clicked() {
                                action = Some((vec![c.clone()], Resolution::Trash));
                            }
                        });
                    });
                    ui.end_row();
                }
            });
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
            match tabularium_core::rename::fix_library(&lib, Some(&mut dats), true, apply, rep) {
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
            let mut n = 0;
            for (i, r) in results.iter().enumerate() {
                if rep.cancelled() {
                    break;
                }
                rep.progress(i, total, &r.rom.stem);
                match lib.trash(&r.rom, &r.reason) {
                    Ok(()) => n += 1,
                    Err(e) => rep.log(format!("{}: {e}", r.rom.stem)),
                }
            }
            JobOutput::Trashed(n)
        }));
    }
}

/// The kind of reason a ROM is removed, without the game it names:
/// "exact duplicate of Tetris" → "exact duplicate", "1G1R: kept X" → "1G1R".
fn reason_kind(reason: &str) -> String {
    let r = reason.split(':').next().unwrap_or(reason);
    r.split(" of ").next().unwrap_or(r).trim().to_string()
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
