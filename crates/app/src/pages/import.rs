use crate::app::RomApp;
use crate::jobs::{Job, JobOutput};
use crate::widgets::{self, card, page_title, section};
use egui::{RichText, Ui};
use std::path::PathBuf;
use tabularium_core::import::{import, ImportOptions, ImportReport};
use tabularium_core::library::Library;
use tabularium_core::systems;

pub struct ImportPage {
    pub sources: Vec<PathBuf>,
    pub move_files: bool,
    pub forced: Option<&'static str>,
    pub keep_unknown: bool,
    pub official_names: bool,
    pub strip_numbers: bool,
    pub result: Option<(ImportReport, bool)>,
}

impl Default for ImportPage {
    fn default() -> Self {
        ImportPage {
            sources: vec![],
            move_files: false,
            forced: None,
            keep_unknown: false,
            official_names: true,
            strip_numbers: true,
            result: None,
        }
    }
}

impl RomApp {
    pub fn import_page(&mut self, ui: &mut Ui) {
        page_title(
            ui,
            "Import",
            "Each file's system is worked out and it's filed into the library.",
        );
        if let Some(svc) = self
            .lib
            .as_ref()
            .and_then(|l| tabularium_core::detect::cloud_folder(&l.root))
        {
            card(ui, |ui| {
                ui.colored_label(
                    widgets::warn_color(ui),
                    RichText::new(format!("Your library is in {svc}")).strong(),
                )
                .on_hover_text(
                    "Syncing services can damage the library's database while Tabularium has it \
                     open, and every ROM you import gets uploaded. Quit Tabularium, move the \
                     library folder somewhere ordinary (for example your home folder), then use \
                     Settings > Library to open it from there.",
                );
            });
            ui.add_space(10.0);
        }

        // The drop area: the main way in.
        let hovering = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
        let accent = ui.visuals().selection.bg_fill;
        let stroke = if hovering {
            egui::Stroke::new(2.0, accent)
        } else {
            ui.visuals().widgets.noninteractive.bg_stroke
        };
        egui::Frame::group(ui.style())
            .stroke(stroke)
            .fill(if hovering {
                accent.gamma_multiply(0.12)
            } else {
                crate::themes::card_fill().unwrap_or_default()
            })
            .corner_radius(8.0)
            .inner_margin(egui::Margin::symmetric(20, 40))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(if hovering {
                            "Let go to add them"
                        } else {
                            "Drop folders or files here"
                        })
                        .size(crate::themes::fs(18.0))
                        .strong(),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        // Centre the two buttons.
                        let w = 250.0;
                        ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                        if crate::widgets::primary_button(ui, true, "Choose folders…").clicked() {
                            if let Some(ps) = rfd::FileDialog::new().pick_folders() {
                                self.import.sources.extend(ps);
                            }
                        }
                        if ui.button("Choose files…").clicked() {
                            if let Some(ps) = rfd::FileDialog::new().pick_files() {
                                self.import.sources.extend(ps);
                            }
                        }
                    });
                });
            });
        egui::CollapsingHeader::new(RichText::new("Type a path instead").weak())
            .id_salt("import-type-path")
            .show(ui, |ui| {
                if let Some(p) =
                    widgets::folder_field(ui, "import-src", None, "Folder to import", "Add")
                {
                    self.import.sources.push(p);
                }
            });

        if !self.import.sources.is_empty() {
            ui.add_space(8.0);
            card(ui, |ui| {
                section(ui, "To import");
                let mut remove = None;
                for (i, p) in self.import.sources.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.small_button("×").on_hover_text("Remove").clicked() {
                            remove = Some(i);
                        }
                        ui.label(p.display().to_string());
                    });
                }
                if let Some(i) = remove {
                    self.import.sources.remove(i);
                }
                if let Some(svc) = self
                    .import
                    .sources
                    .iter()
                    .find_map(|p| tabularium_core::detect::cloud_folder(p))
                {
                    ui.colored_label(
                        widgets::warn_color(ui),
                        format!("This is in {svc}: files stored only online download one by one, which is slow."),
                    )
                    .on_hover_text("Right-click the folder in Finder and choose Download Now (or Keep Downloaded) first.");
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.import.move_files, false, "Copy into the library")
                        .on_hover_text("The originals stay where they are.");
                    ui.radio_value(&mut self.import.move_files, true, "Move into the library")
                        .on_hover_text("Saves space: the source folder is emptied; games the library already has go to its Trash.");
                });
                egui::CollapsingHeader::new("Options")
                    .id_salt("import-options")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("System:");
                            let combo = egui::ComboBox::from_id_salt("forced-system")
                                .selected_text(self.import.forced.and_then(systems::get).map(|s| s.display_name()).unwrap_or("Detect automatically"))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.import.forced, None, "Detect automatically");
                                    for s in systems::SYSTEMS {
                                        ui.selectable_value(&mut self.import.forced, Some(s.id), s.display_name());
                                    }
                                });
                            crate::widgets::name_for_screen_readers(&combo.response, "System");
                            combo.response
                                .on_hover_text("Force every file to one system, for folders of .bin/.iso files that can't be detected.");
                        });
                        ui.checkbox(&mut self.import.official_names, "Rename to official names")
                            .on_hover_text("Looked up by each file's checksum in the No-Intro lists; also catches games filed under the wrong system.");
                        ui.checkbox(&mut self.import.strip_numbers, "Remove numbering like '003 - '")
                            .on_hover_text("Numbers starting with zero ('003 - ', '01 ') always; others only when most files in a folder are numbered, so titles like '1942' are kept.");
                        ui.checkbox(&mut self.import.keep_unknown, "Keep files I can't identify (in 'unsorted')");
                    });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let can = !self.busy();
                    if ui
                        .add_enabled(can, egui::Button::new(RichText::new("Import").strong()))
                        .clicked()
                    {
                        self.start_import(ui.ctx(), false);
                    }
                    if ui
                        .add_enabled(can, egui::Button::new("Preview"))
                        .on_hover_text("See what would happen, without copying")
                        .clicked()
                    {
                        self.start_import(ui.ctx(), true);
                    }
                });
            });
        }

        if let Some((rep, dry)) = &self.import.result {
            ui.add_space(10.0);
            card(ui, |ui| import_results(ui, rep, *dry));
        }

        // Drag and drop.
        let dropped: Vec<PathBuf> = ui.ctx().input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        if !dropped.is_empty() {
            self.import.sources.extend(dropped);
        }
    }

    fn start_import(&mut self, ctx: &egui::Context, dry_run: bool) {
        let Some(root) = self.library_root() else {
            return;
        };
        let opts = ImportOptions {
            fetch: Some(tabularium_core::http::default_fetcher()),
            move_files: self.import.move_files,
            dry_run,
            forced_system: self.import.forced.and_then(systems::get),
            keep_unknown: self.import.keep_unknown,
            official_names: self.import.official_names,
            strip_numbers: self.import.strip_numbers,
        };
        let sources = self.import.sources.clone();
        self.import.result = None;
        let title = if dry_run {
            "Previewing import"
        } else {
            "Importing"
        };
        self.job = Some(Job::spawn(title, ctx, move |rep| {
            match Library::open(&root).and_then(|lib| import(&lib, &sources, &opts, rep)) {
                Ok(report) => JobOutput::Import { report, dry_run },
                Err(e) => JobOutput::Error(e.to_string()),
            }
        }));
    }
}

fn import_results(ui: &mut Ui, rep: &ImportReport, dry: bool) {
    let verb = if dry { "Would add" } else { "Added" };
    let head = format!(
        "{verb} {} · {} skipped · {} not identified",
        crate::widgets::count(rep.added_total(), "ROM", "ROMs"),
        crate::widgets::count(rep.duplicates.len(), "duplicate", "duplicates"),
        rep.unknown.len()
    );
    ui.label(RichText::new(head).strong().size(crate::themes::fs(15.0)));
    if rep.duplicates_trashed > 0 {
        ui.label(format!(
            "{} the library already had {} moved to its Trash (Library → Trash), \
             so the source folder could be emptied. Restore or empty them from there.",
            crate::widgets::count(rep.duplicates_trashed, "duplicate", "duplicates"),
            crate::widgets::agree(rep.duplicates_trashed, "was", "were")
        ));
    }
    if rep.from_cloud > 0 {
        ui.colored_label(
            widgets::warn_color(ui),
            format!(
                "{} stored only in iCloud and had to be downloaded first, which is slow. \
                 Before importing, right-click the folder in Finder and choose Download Now \
                 (or Keep Downloaded).",
                crate::widgets::count(rep.from_cloud, "file was", "files were")
            ),
        );
    }
    if rep.compat_rated > 0 {
        ui.label(format!(
            "{} device compatibility ratings from your lists.",
            crate::widgets::count(
                rep.compat_rated,
                "game in the library has",
                "games in the library have"
            )
        ));
    }
    if rep.cancelled {
        ui.colored_label(widgets::warn_color(ui), "Stopped before finishing.");
    }
    if dry {
        ui.label(RichText::new("Preview only: nothing was copied.").weak());
    }
    if !rep.added.is_empty() {
        egui::Grid::new("import-by-system")
            .num_columns(2)
            .show(ui, |ui| {
                for (s, n) in &rep.added {
                    ui.label(systems::name_of(s));
                    ui.label(n.to_string());
                    ui.end_row();
                }
            });
    }
    if !rep.unknown.is_empty() {
        egui::CollapsingHeader::new(format!("Couldn't identify {}", crate::widgets::count(rep.unknown.len(), "file", "files"))).show(ui, |ui| {
            ui.label(RichText::new(
                "Put these in a folder named after their system (e.g. 'PS1', 'megadrive') and import again, \
                 or pick the system in Options above.",
            ).weak());
            for rs in rep.unknown.iter().take(500) {
                ui.label(format!("{}  — {}", rs.main.display(), rs.reason));
            }
        });
    }
    if !rep.duplicates.is_empty() {
        egui::CollapsingHeader::new(format!(
            "{} skipped",
            crate::widgets::count(rep.duplicates.len(), "duplicate", "duplicates")
        ))
        .show(ui, |ui| {
            for (p, of) in rep.duplicates.iter().take(500) {
                ui.label(format!("{}  = {of}", p.display()));
            }
        });
    }
    for (title, list) in [("Name conflicts", &rep.conflicts), ("Errors", &rep.errors)] {
        if !list.is_empty() {
            egui::CollapsingHeader::new(format!("{title} ({})", list.len()))
                .default_open(true)
                .show(ui, |ui| {
                    for (p, why) in list {
                        ui.label(format!("{}: {why}", p.display()));
                    }
                });
        }
    }
}
