use crate::app::RomApp;
use crate::jobs::{Job, JobOutput};
use crate::widgets::{self, card, filter_editor, page_title, section, systems_picker};
use egui::{RichText, Ui};
use std::collections::BTreeMap;
use std::path::PathBuf;
use tabularium_core::collection::{self, Collection, ExportOptions, ExportReport, Selection};
use tabularium_core::compat::{self, CardRule};
use tabularium_core::library::Library;
use tabularium_core::naming::DEFAULT_JUNK;
use tabularium_core::scrapers::{art_kind_label, ART_KINDS};
use tabularium_core::{human_size, profiles, systems};

/// Typical card sizes (marketing GB) and the space we plan to use on them.
const CARD_SIZES: &[u64] = &[8, 16, 32, 64, 128, 256, 512, 1000];

fn usable(card_gb: u64) -> u64 {
    // Marketing GB are 10^9 bytes; leave ~6% for firmware, saves and the filesystem.
    (card_gb as f64 * 1e9 * 0.94) as u64
}

#[derive(Default)]
pub struct CollectionsPage {
    names: Option<Vec<String>>,
    pub current: Option<Collection>,
    saved_name: Option<String>,
    pub preview: Option<Selection>,
    recompute_at: Option<f64>,
    custom_size: String,
    pub export_opts: ExportOptions,
    pub export_result: Option<(ExportReport, PathBuf, bool)>,
    pub dest: Option<PathBuf>,
    confirm_delete: bool,
    /// Save backups of the current card: (card name, newest first).
    pub backups: Option<(String, Vec<tabularium_core::saves::Backup>)>,
    /// The backup waiting for "Put back on the card?".
    confirm_restore: Option<tabularium_core::saves::Backup>,
    error: Option<String>,
    tab: CardTab,
}

/// The SD card editor's tabs.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum CardTab {
    #[default]
    Device,
    Games,
    Copy,
}

/// One group of controls on a tab.
fn group(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    add(ui);
    ui.add_space(8.0);
}

impl RomApp {
    /// Why the buttons that work on the card are switched off, shown when
    /// the pointer rests on one.
    fn why_copy_is_off(&self) -> &'static str {
        if self.busy() {
            "Wait for the current task to finish first"
        } else if self.cards.dest.is_none() {
            "Choose the card's folder above first"
        } else {
            "Fix the problem shown above first"
        }
    }
}

impl CollectionsPage {
    /// Keep the open editor in step when games are added from the Library.
    pub fn note_picked(&mut self, card: &str, ids: &[i64]) {
        if let Some(c) = self.current.as_mut().filter(|c| c.name == card) {
            for id in ids {
                if !c.picked.contains(id) {
                    c.picked.push(*id);
                }
            }
        }
        self.mark_dirty();
    }

    pub fn mark_dirty(&mut self) {
        self.recompute_at = Some(0.0);
    }

    fn touch(&mut self, now: f64) {
        self.recompute_at = Some(now + 0.4);
    }
}

impl RomApp {
    pub fn collections_page(&mut self, ui: &mut Ui) {
        let Some(root) = self.library_root() else {
            return;
        };
        if self.cards.names.is_none() {
            self.cards.names = Some(self.lib.as_ref().map(collection::list).unwrap_or_default());
        }
        let now = ui.input(|i| i.time);

        egui::Panel::left("card-list")
            .resizable(false)
            .exact_size(190.0)
            .show(ui, |ui| {
                ui.add_space(8.0);
                ui.label(RichText::new("Your SD cards").strong());
                ui.add_space(4.0);
                if ui.button("➕ New SD card").clicked() {
                    self.new_collection();
                }
                ui.separator();
                let names = self.cards.names.clone().unwrap_or_default();
                if names.is_empty() {
                    ui.label(RichText::new("None yet.").weak());
                }
                for n in names {
                    let sel = self.cards.saved_name.as_deref() == Some(n.as_str());
                    if ui.selectable_label(sel, &n).clicked() && !sel {
                        self.load_collection(&n);
                    }
                }
            });

        if self.cards.current.is_none() {
            egui::CentralPanel::default().show(ui, |ui| {
                page_title(
                    ui,
                    "SD cards",
                    "Make one entry per handheld: which firmware it runs, which systems and games go on it, \
                     and how big the card is. Then copy it to the card in one click.",
                );
                let have_cards = self.cards.names.as_ref().is_some_and(|n| !n.is_empty());
                card(ui, |ui| {
                    if have_cards {
                        ui.label("Pick a card on the left to change it or copy it, or set up another one.");
                    } else {
                        ui.label("Your library stays untouched; each card gets its own selection, folder layout and artwork.");
                    }
                    let label = if have_cards {
                        "➕ Set up another SD card"
                    } else {
                        "➕ Set up an SD card"
                    };
                    if crate::widgets::primary_button(ui, true, label).clicked() {
                        self.new_collection();
                    }
                });
            });
            return;
        }

        // Debounced: save and recompute the preview shortly after edits.
        if let Some(t) = self.cards.recompute_at {
            if now >= t {
                self.cards.recompute_at = None;
                self.save_and_preview();
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(t - now));
            }
        }

        egui::Panel::right("card-preview")
            .resizable(true)
            .default_size(380.0)
            .max_size(widgets::side_panel_max(ui))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("card-preview-scroll")
                    .show(ui, |ui| self.card_preview(ui, &root));
            });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let changed = self.card_editor(ui);
                if changed {
                    self.cards.touch(now);
                }
                if self.cards.tab == CardTab::Copy {
                    let to_card = self
                        .cards
                        .current
                        .as_ref()
                        .is_none_or(|c| c.profile().is_card());
                    card(ui, |ui| {
                        section(
                            ui,
                            if to_card {
                                "Copy to the SD card"
                            } else {
                                "Copy to the RomM library"
                            },
                        );
                        self.card_copy(ui, &root);
                    });
                    ui.add_space(8.0);
                    if let Some(col) = self.cards.current.clone().filter(|c| c.profile().is_card())
                    {
                        card(ui, |ui| {
                            section(ui, "Saves");
                            self.card_saves(ui, &root, &col);
                        });
                        ui.add_space(8.0);
                    }
                    if self.card_extras(ui) {
                        self.cards.touch(now);
                    }
                }
            });
        });
        self.delete_dialog(ui);
    }

    fn new_collection(&mut self) {
        let names = self.cards.names.clone().unwrap_or_default();
        let mut n = 1;
        let mut name = "My handheld".to_string();
        while names.contains(&name) {
            n += 1;
            name = format!("My handheld {n}");
        }
        let mut col = Collection {
            name: name.clone(),
            ..Default::default()
        };
        col.filters.exclude_flags = DEFAULT_JUNK.iter().map(|s| s.to_string()).collect();
        col.filters.one_game_one_rom = true;
        self.cards.current = Some(col);
        self.cards.saved_name = None;
        self.cards.export_result = None;
        self.cards.mark_dirty();
    }

    fn load_collection(&mut self, name: &str) {
        let Some(lib) = &self.lib else { return };
        match Collection::load(lib, name) {
            Ok(c) => {
                self.cards.current = Some(c);
                self.cards.saved_name = Some(name.to_string());
                self.cards.export_result = None;
                self.cards.preview = None;
                self.cards.mark_dirty();
            }
            Err(e) => self.notify_err(e.to_string()),
        }
    }

    fn save_and_preview(&mut self) {
        let (Some(lib), Some(col)) = (&self.lib, &self.cards.current) else {
            return;
        };
        self.cards.error = None;
        if !collection::valid_name(&col.name) {
            self.cards.error =
                Some("Give this card a name (letters, numbers, spaces, . _ -).".into());
        } else {
            let saved = self.cards.saved_name.as_deref();
            let taken = self
                .cards
                .names
                .as_ref()
                .is_some_and(|n| collection::name_taken(n, &col.name, saved));
            if taken {
                self.cards.error = Some(format!("There's already a card called '{}'.", col.name));
            } else {
                let res = match saved {
                    Some(old) => col.save_renamed(lib, old),
                    None => col.save(lib),
                };
                if let Err(e) = res {
                    self.cards.error = Some(e.to_string());
                } else {
                    self.cards.saved_name = Some(col.name.clone());
                    self.cards.names = Some(collection::list(lib));
                }
            }
        }
        match collection::resolve(lib, col) {
            Ok(sel) => self.cards.preview = Some(sel),
            Err(e) => self.cards.error = Some(e.to_string()),
        }
    }

    fn card_editor(&mut self, ui: &mut Ui) -> bool {
        let stats = self.data.stats.clone();
        let mine = self.settings.my_devices.clone();
        let tab = self.cards.tab;
        let mut new_tab = tab;
        let n_games = self.cards.preview.as_ref().map(|p| p.roms.len());
        let show = |t: CardTab| t == tab;
        let col = self.cards.current.as_mut().unwrap();
        let mut changed = false;
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let l = ui.label(RichText::new("Name").strong());
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut col.name)
                        .desired_width(240.0)
                        .font(egui::TextStyle::Heading),
                )
                .labelled_by(l.id)
                .changed();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Delete…").clicked() {
                    self.cards.confirm_delete = true;
                }
            });
        });
        if let Some(e) = &self.cards.error {
            ui.colored_label(widgets::err_color(ui), e);
        }
        ui.add_space(6.0);
        {
            ui.horizontal(|ui| {
                let games = match n_games {
                    Some(n) => format!("Games  ({n})"),
                    None => "Games".into(),
                };
                for (t, label) in [
                    (CardTab::Device, "Device".to_string()),
                    (CardTab::Games, games),
                    (CardTab::Copy, "Copy".to_string()),
                ] {
                    let r = ui.add_sized(
                        [140.0, 30.0],
                        egui::Button::selectable(
                            new_tab == t,
                            RichText::new(label).size(crate::themes::fs(15.0)),
                        ),
                    );
                    if r.clicked() {
                        new_tab = t;
                    }
                }
            });
            ui.separator();
            ui.add_space(4.0);
        }

        if show(CardTab::Device) {
            group(ui, |ui| {
                card(ui, |ui| {
                    section(ui, "Device");
                    ui.label(
                        RichText::new(
                            "Games it can't run are left out. Switching later keeps the games and \
                         changes the folders to suit.",
                        )
                        .weak(),
                    );
                    let mut dev = col.device.clone();
                    if widgets::device_picker(
                        ui,
                        "card-device",
                        &mut dev,
                        &mine,
                        "Any device (don't check)",
                    ) {
                        col.set_device(dev.as_deref());
                        changed = true;
                    }
                    if let Some(d) = col.device() {
                        ui.label(
                            RichText::new(format!("{} · {}", d.chip().name, d.chip().summary))
                                .weak(),
                        );
                        ui.horizontal(|ui| {
                            ui.label("Games to include:");
                            let combo = egui::ComboBox::from_id_salt("card-rule")
                                .selected_text(col.card_rule.label())
                                .show_ui(ui, |ui| {
                                    for r in CardRule::ALL {
                                        changed |= ui
                                            .selectable_value(&mut col.card_rule, r, r.label())
                                            .changed();
                                    }
                                });
                            crate::widgets::name_for_screen_readers(
                                &combo.response,
                                "Games to include",
                            );
                        });
                    }
                    section(ui, "Firmware (folder layout)");
                    let layouts: Vec<&profiles::Profile> = match col.device() {
                        Some(d) => d
                            .firmwares
                            .iter()
                            .filter_map(|f| profiles::get(f))
                            .collect(),
                        None => profiles::PROFILES.iter().collect(),
                    };
                    for p in layouts {
                        let resp = ui.radio(col.profile == p.id, RichText::new(p.label).strong());
                        ui.label(RichText::new(format!("      {}", p.devices)).weak());
                        if resp.clicked() && col.profile != p.id {
                            col.profile = p.id.to_string();
                            changed = true;
                        }
                    }
                });
            });
        }
        if show(CardTab::Device) && col.profile().is_card() {
            group(ui, |ui| {
                card(ui, |ui| {
                    section(ui, "Card size");
                    let mut limited = col.max_size.is_some();
                    if ui
                        .checkbox(&mut limited, "Fit everything on a card of this size")
                        .changed()
                    {
                        col.max_size = limited.then(|| usable(64));
                        changed = true;
                    }
                    if let Some(max) = col.max_size {
                        ui.horizontal_wrapped(|ui| {
                            for gb in CARD_SIZES {
                                let label = if *gb >= 1000 {
                                    "1 TB".to_string()
                                } else {
                                    format!("{gb} GB")
                                };
                                if ui.selectable_label(max == usable(*gb), label).clicked() {
                                    col.max_size = Some(usable(*gb));
                                    changed = true;
                                }
                            }
                            ui.label("or");
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.cards.custom_size)
                                    .hint_text("e.g. 100G")
                                    .desired_width(70.0),
                            );
                            if resp.lost_focus() {
                                if let Some(b) =
                                    tabularium_core::parse_size(&self.cards.custom_size)
                                {
                                    col.max_size = Some(b);
                                    changed = true;
                                }
                            }
                        });
                        ui.label(RichText::new(format!(
                        "Uses up to {}. If not everything fits, games are spread evenly across systems.",
                        human_size(max)
                    )).weak());
                        ui.label("Fit these first (one per line, * wildcards):");
                        let mut text = col.priority_titles.join("\n");
                        if ui
                            .add(
                                egui::TextEdit::multiline(&mut text)
                                    .desired_rows(2)
                                    .hint_text("e.g. *Zelda*")
                                    .desired_width(f32::INFINITY),
                            )
                            .changed()
                        {
                            col.priority_titles = text.split('\n').map(String::from).collect();
                            if text.is_empty() {
                                col.priority_titles.clear();
                            }
                            changed = true;
                        }
                    }
                });
            });
        }
        if show(CardTab::Games) {
            group(ui, |ui| {
                card(ui, |ui| {
                    section(ui, "Hand-picked games");
                    ui.label(
                        RichText::new("Always on this card. Add them here or from the Library.")
                            .weak(),
                    );
                    let roms = &self.data.roms;
                    let mut remove = None;
                    for (i, id) in col.picked.iter().enumerate() {
                        let Some(r) = roms.iter().find(|r| r.id == *id) else {
                            continue;
                        };
                        ui.horizontal(|ui| {
                            if ui
                                .small_button("×")
                                .on_hover_text("Take off this card")
                                .clicked()
                            {
                                remove = Some(i);
                            }
                            ui.label(r.display_name());
                            ui.label(RichText::new(systems::name_of(&r.system)).weak());
                        });
                    }
                    if let Some(i) = remove {
                        col.picked.remove(i);
                        changed = true;
                    }
                    let key = egui::Id::unique("pick-search");
                    let mut q: String = ui.data_mut(|d| d.get_temp(key)).unwrap_or_default();
                    ui.add(
                        egui::TextEdit::singleline(&mut q)
                            .hint_text("🔍 find a game to add…")
                            .desired_width(280.0),
                    );
                    let ql = q.trim().to_lowercase();
                    if ql.len() >= 2 {
                        let hits: Vec<&tabularium_core::library::Rom> = roms
                            .iter()
                            .filter(|r| !col.picked.contains(&r.id))
                            .filter(|r| {
                                r.stem.to_lowercase().contains(&ql)
                                    || r.alt_name
                                        .as_ref()
                                        .is_some_and(|a| a.to_lowercase().contains(&ql))
                            })
                            .take(12)
                            .collect();
                        if hits.is_empty() {
                            ui.label(RichText::new("No matches").weak());
                        }
                        for r in hits {
                            ui.horizontal(|ui| {
                                if ui.small_button("+").clicked() {
                                    col.picked.push(r.id);
                                    changed = true;
                                }
                                ui.label(r.display_name());
                                ui.label(RichText::new(systems::name_of(&r.system)).weak());
                            });
                        }
                    }
                    ui.data_mut(|d| d.insert_temp(key, q));
                });
            });
        }
        if show(CardTab::Games) {
            group(ui, |ui| {
                card(ui, |ui| {
                    changed |= ui
                        .checkbox(
                            &mut col.use_rules,
                            RichText::new("Also add games by rules")
                                .strong()
                                .size(crate::themes::fs(15.0)),
                        )
                        .on_hover_text(
                            "Untick for a card that holds only your hand-picked games (a mixtape).",
                        )
                        .changed();
                    if !col.use_rules {
                        return;
                    }
                    section(ui, "Systems");
                    changed |= systems_picker(ui, "card-systems", &mut col.systems, &stats);
                    if let Some(d) = col.device() {
                        // Which of the chosen systems the device can't run, or runs in part.
                        let chosen: Vec<&str> = stats
                            .iter()
                            .filter(|(id, st)| {
                                st.count > 0 && (col.systems.is_empty() || col.systems.contains(id))
                            })
                            .map(|(id, _)| id.as_str())
                            .collect();
                        let names = |want: compat::Support| {
                            chosen
                                .iter()
                                .filter(|s| compat::support(d.chip, s) == want)
                                .map(|s| systems::name_of(s))
                                .collect::<Vec<_>>()
                                .join(", ")
                        };
                        let none = names(compat::Support::None);
                        if !none.is_empty() && col.card_rule != CardRule::Ignore {
                            ui.colored_label(
                                widgets::warn_color(ui),
                                format!("Left out, the {} can't run them: {none}", d.name),
                            );
                        }
                        let some = names(compat::Support::Partial);
                        if !some.is_empty() {
                            ui.label(
                            RichText::new(format!(
                                "Runs some games only: {some}. Ratings decide which (Library or Tidy up)."
                            ))
                            .weak(),
                        );
                        }
                    }
                    changed |= filter_editor(
                        ui,
                        "card",
                        &mut col.filters,
                        &self.data.genres,
                        &self.data.tags,
                    );
                    section(ui, "RetroAchievements");
                    changed |= ui
                        .checkbox(&mut col.only_achievements, "Only games with achievements")
                        .changed();
                    if col.only_achievements && self.data.ra.is_empty() {
                        ui.label(
                            RichText::new(
                                "Nothing's been checked yet: add your API key in Settings, then \
                                 check the library from Tidy up.",
                            )
                            .weak(),
                        );
                    }
                    section(ui, "Random pick");
                    let mut random = col.random_count.is_some();
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut random, "Pick").changed() {
                            col.random_count = random.then_some(20);
                            changed = true;
                        }
                        if let Some(n) = col.random_count.as_mut() {
                            changed |= ui.add(egui::DragValue::new(n).range(1..=10000)).changed();
                        }
                        ui.label("random games from those the rules match");
                        if col.random_count.is_some() && ui.button("🎲 Reshuffle").clicked() {
                            col.random_seed = col
                                .random_seed
                                .wrapping_mul(6364136223846793005)
                                .wrapping_add(1442695040888963407);
                            changed = true;
                        }
                    });
                    if col.random_count.is_some() {
                        ui.label(
                        RichText::new(
                            "Tip: with 'Only games I haven't played' ticked above, each copy can bring \
                             fresh games. Games you play drop off the next time 'Remove games I've taken \
                             out' runs; your saves stay on the card.",
                        )
                        .weak(),
                    );
                    }
                });
            });
        }
        ui.add_space(20.0);
        self.cards.tab = new_tab;
        changed
    }

    /// Artwork and extras, on the Copy tab under the copy controls.
    fn card_extras(&mut self, ui: &mut Ui) -> bool {
        let stats = self.data.stats.clone();
        let Some(col) = self.cards.current.as_mut() else {
            return false;
        };
        let mut changed = false;
        group(ui, |ui| {
            card(ui, |ui| {
                let profile = profiles::get(&col.profile).unwrap_or(&profiles::PROFILES[0]);
                section(
                    ui,
                    if profile.art {
                        "Artwork and extras"
                    } else {
                        "Extras"
                    },
                );
                if profile.art {
                    ui.horizontal(|ui| {
                        ui.label("Image to show:");
                        let current = col.art_kind.clone().unwrap_or_else(|| "boxart".into());
                        let combo = egui::ComboBox::from_id_salt("art-kind")
                            .selected_text(art_kind_label(&current))
                            .show_ui(ui, |ui| {
                                for k in ART_KINDS {
                                    if ui
                                        .selectable_label(current == *k, art_kind_label(k))
                                        .clicked()
                                    {
                                        col.art_kind = Some(k.to_string());
                                        changed = true;
                                    }
                                }
                            });
                        crate::widgets::name_for_screen_readers(&combo.response, "Image to show");
                    });
                }
                changed |= ui
                    .checkbox(
                        &mut col.multidisc_m3u,
                        if profile.folder_per_game() {
                            "Add an .m3u playlist to multi-disc games"
                        } else {
                            "Combine multi-disc games into one entry (.m3u)"
                        },
                    )
                    .changed();
                egui::CollapsingHeader::new(if profile.is_card() {
                    "Folder names on the card"
                } else {
                    "Folder names"
                }).show(ui, |ui| {
                    ui.label(RichText::new(
                        "Firmware updates sometimes rename folders. Type a name to override the default.",
                    ).weak());
                    egui::Grid::new("folders").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                        for s in systems::SYSTEMS.iter().filter(|s| stats.get(s.id).is_some_and(|st| st.count > 0)) {
                            ui.label(s.display_name());
                            let default = profile.system_folder(s, &BTreeMap::new());
                            let mut v = col.folder_overrides.get(s.id).cloned().unwrap_or_default();
                            if ui.add(egui::TextEdit::singleline(&mut v).hint_text(default).desired_width(220.0)).changed() {
                                if v.trim().is_empty() {
                                    col.folder_overrides.remove(s.id);
                                } else {
                                    col.folder_overrides.insert(s.id.to_string(), v);
                                }
                                changed = true;
                            }
                            ui.end_row();
                        }
                    });
                });
            });
        });
        changed
    }

    fn card_preview(&mut self, ui: &mut Ui, _root: &std::path::Path) {
        let Some(col) = self.cards.current.clone() else {
            return;
        };
        let profile = col.profile();
        ui.add_space(6.0);
        ui.label(
            RichText::new("What goes on the card")
                .strong()
                .size(crate::themes::fs(16.0)),
        );
        let Some(sel) = &self.cards.preview else {
            ui.spinner();
            return;
        };
        // One fold-out row per system: click it to see the games going on
        // the card, A to Z.
        let mut per: BTreeMap<&str, Vec<&tabularium_core::library::Rom>> = BTreeMap::new();
        for r in &sel.roms {
            per.entry(r.system.as_str()).or_default().push(r);
        }
        for (sid, mut games) in per {
            games.sort_by_cached_key(|r| r.display_name().to_lowercase());
            let bytes: u64 = games.iter().map(|r| r.total_size).sum();
            let folder = systems::get(sid)
                .map(|s| profile.rom_dir(s, &col.folder_overrides))
                .unwrap_or_default();
            let id = ui.make_persistent_id(("card-preview-sys", sid));
            // The whole row opens and closes the list, not just the arrow.
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                id,
                false,
            );
            let row = ui
                .horizontal(|ui| {
                    state.show_toggle_button(ui, egui::collapsing_header::paint_default_icon);
                    ui.label(systems::name_of(sid));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(human_size(bytes)).weak());
                        ui.label(format!("{}", games.len()));
                    });
                })
                .response;
            let row = ui
                .interact(row.rect, id.with("row"), egui::Sense::click())
                .on_hover_text(format!("{folder}/ · click to list the games"));
            if row.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if row.clicked() {
                state.toggle(ui);
            }
            state.show_body_indented(&row, ui, |ui| {
                let row_h = ui.text_style_height(&egui::TextStyle::Body) + 2.0;
                egui::ScrollArea::vertical()
                    .id_salt(("card-preview-games", sid))
                    .max_height(280.0)
                    .auto_shrink([false, true])
                    .show_rows(ui, row_h, games.len(), |ui, rows| {
                        for r in &games[rows] {
                            // Size on the right first, so a long name is cut
                            // short (full name on hover) rather than run into it.
                            ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), row_h),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(human_size(r.total_size)).weak().small(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.add(egui::Label::new(r.display_name()).truncate())
                                                .on_hover_text(r.display_name());
                                        },
                                    );
                                },
                            );
                        }
                    });
            });
        }
        ui.separator();
        ui.label(
            RichText::new(format!(
                "{} games · {}",
                sel.roms.len(),
                human_size(sel.size())
            ))
            .strong(),
        );
        if let Some(max) = col.max_size {
            let frac = (sel.size() as f32 / max as f32).min(1.0);
            ui.add(egui::ProgressBar::new(frac).text(format!(
                "{} of {}",
                human_size(sel.size()),
                human_size(max)
            )));
        }
        if !sel.over_budget.is_empty() {
            ui.colored_label(
                widgets::warn_color(ui),
                format!(
                    "{} and {} left out",
                    crate::widgets::count(
                        sel.over_budget.len(),
                        "game doesn't fit",
                        "games don't fit"
                    ),
                    crate::widgets::agree(sel.over_budget.len(), "was", "were")
                ),
            );
        }
        ui.label(
            RichText::new(format!(
                "{} filtered out by your rules",
                crate::widgets::count(sel.rejected.len(), "version", "versions")
            ))
            .weak(),
        );
        let mut leave_untested = false;
        if let Some(d) = col.device() {
            let c = &sel.compat;
            ui.add_space(6.0);
            ui.label(RichText::new(format!("On the {}", d.label())).strong());
            if c.left_out > 0 {
                ui.label(format!(
                    "{} left out: {} run on it",
                    crate::widgets::count(c.left_out, "game", "games"),
                    crate::widgets::agree(c.left_out, "it won't", "they won't")
                ));
            }
            if c.slowdown > 0 {
                ui.label(format!(
                    "{} with some slowdown",
                    crate::widgets::count(c.slowdown, "game runs", "games run")
                ));
            }
            let untested: usize = c.untested.values().sum();
            if untested > 0 {
                for (sys, n) in &c.untested {
                    ui.colored_label(
                        widgets::warn_color(ui),
                        format!(
                            "{n} {} {} not rated for the {} yet",
                            systems::name_of(sys),
                            crate::widgets::agree(n, "game", "games"),
                            d.chip().name
                        ),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("Leave them out")
                        .on_hover_text("Only put games known to run on the card")
                        .clicked()
                    {
                        leave_untested = true;
                    }
                    ui.label(RichText::new("or rate them in the Library").weak());
                });
            }
            if !c.picked_broken.is_empty() {
                ui.colored_label(
                    widgets::err_color(ui),
                    format!(
                        "{} won't run on it: {}",
                        crate::widgets::count(
                            c.picked_broken.len(),
                            "hand-picked game",
                            "hand-picked games"
                        ),
                        c.picked_broken
                            .iter()
                            .take(5)
                            .map(|r| r.display_name())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                );
            }
            if c.left_out == 0 && untested == 0 && c.picked_broken.is_empty() {
                ui.label(RichText::new("Everything here runs on it.").weak());
            }
        }
        if leave_untested {
            if let Some(c) = self.cards.current.as_mut() {
                c.card_rule = CardRule::OnlyKnown;
            }
            self.cards.mark_dirty();
        }
    }

    /// Where to copy the card, the options, and the result of the last copy.
    pub(crate) fn card_copy(&mut self, ui: &mut Ui, root: &std::path::Path) {
        let Some(col) = self.cards.current.clone() else {
            return;
        };
        let profile = col.profile();
        ui.label(RichText::new(format!("Layout: {}", profile.label)).weak());
        let dest_text = self
            .cards
            .dest
            .as_ref()
            .map(|d| d.display().to_string())
            .unwrap_or_else(|| {
                if profile.is_card() {
                    "No card chosen".into()
                } else {
                    "No library folder chosen".into()
                }
            });
        ui.add(egui::Label::new(RichText::new(&dest_text).weak()).truncate())
            .on_hover_text(&dest_text);
        let start = self
            .cards
            .dest
            .clone()
            .or(self.settings.last_card_folder.clone());
        if let Some(p) = widgets::folder_field(
            ui,
            "card-dest",
            start.as_deref(),
            if profile.is_card() {
                "SD card (its top folder)"
            } else {
                "RomM library folder (holds roms/ and bios/)"
            },
            "Use",
        ) {
            self.settings.last_card_folder = Some(p.clone());
            self.cards.dest = Some(p);
        }
        let o = &mut self.cards.export_opts;
        if profile.art {
            ui.checkbox(&mut o.art, "Copy artwork");
        }
        ui.checkbox(&mut o.bios, "Copy BIOS files these systems need");
        ui.checkbox(&mut o.sync, "Remove games I've taken out of this card since last time")
            .on_hover_text("Only removes files this app put on the card. Your saves and other files are never touched.");
        if profile.is_card() {
            ui.checkbox(&mut o.read_history, "Read play history from the card first")
                .on_hover_text("Marks games you've played on the handheld as played in the library (EmulationStation-based firmware and Onion OS).");
            if ui
                .add_enabled(
                    self.cards.dest.is_some() && !self.busy(),
                    egui::Button::new("Read play history now"),
                )
                .on_disabled_hover_text(self.why_copy_is_off())
                .clicked()
            {
                self.start_read_history(ui.ctx(), root);
            }
        }
        ui.horizontal(|ui| {
            let can = self.cards.dest.is_some() && !self.busy() && self.cards.error.is_none();
            if ui
                .add_enabled(can, egui::Button::new("Preview"))
                .on_hover_text("List what would be copied, without copying")
                .on_disabled_hover_text(self.why_copy_is_off())
                .clicked()
            {
                self.start_export(ui.ctx(), root, true);
            }
            let label = if profile.is_card() {
                "Copy to card"
            } else {
                "Copy"
            };
            if crate::widgets::primary_button(ui, can, label)
                .on_disabled_hover_text(self.why_copy_is_off())
                .clicked()
            {
                self.start_export(ui.ctx(), root, false);
            }
        });

        let mut rate_played: Option<(Vec<i64>, String)> = None;
        if let Some((rep, dest, dry)) = &self.cards.export_result {
            ui.add_space(8.0);
            card(ui, |ui| {
                let verb = if *dry { "Would copy" } else { "Copied" };
                ui.label(
                    RichText::new(format!(
                        "{verb} {}, {}",
                        crate::widgets::count(rep.copied, "file", "files"),
                        human_size(rep.bytes_copied)
                    ))
                    .strong(),
                );
                ui.label(format!(
                    "{} already up to date · {} · {} without art",
                    rep.unchanged,
                    crate::widgets::count(rep.art, "image", "images"),
                    rep.art_missing
                ));
                if rep.removed > 0 {
                    ui.label(format!(
                        "{} {}",
                        crate::widgets::count(rep.removed, "old file", "old files"),
                        if *dry { "would be removed" } else { "removed" }
                    ));
                }
                if rep.cancelled {
                    ui.colored_label(
                        widgets::warn_color(ui),
                        "Cancelled part-way. Run it again to finish.",
                    );
                }
                if let Some(sv) = &rep.saves {
                    ui.label(sv.summary());
                }
                if let Some(h) = &rep.history {
                    if h.found > 0 {
                        ui.label(format!(
                            "Play history: {} played on the card, {} newly marked in the library",
                            crate::widgets::count(h.found, "game", "games"),
                            h.updated
                        ));
                    }
                    for n in &h.notes {
                        ui.colored_label(widgets::warn_color(ui), n);
                    }
                }
                if !rep.suggest_playable.is_empty() {
                    if let Some(d) = col.device() {
                        ui.label(format!(
                            "You've played {} on this card that {} rated for the {} yet.",
                            crate::widgets::count(rep.suggest_playable.len(), "game", "games"),
                            crate::widgets::agree(rep.suggest_playable.len(), "isn't", "aren't"),
                            d.chip().name
                        ));
                        if ui
                            .button("Mark them Playable")
                            .on_hover_text(
                                rep.suggest_playable
                                    .iter()
                                    .take(20)
                                    .map(|r| r.display_name())
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                            )
                            .clicked()
                        {
                            rate_played = Some((
                                rep.suggest_playable
                                    .iter()
                                    .map(|r| r.id)
                                    .collect::<Vec<_>>(),
                                d.chip.to_string(),
                            ));
                        }
                    }
                }
                if !rep.bios.copied.is_empty() {
                    ui.label(format!("BIOS: {}", rep.bios.copied.join(", ")));
                }
                for m in &rep.bios.missing_required {
                    ui.colored_label(
                        widgets::err_color(ui),
                        format!("Missing required BIOS — {m}"),
                    );
                }
                for w in &rep.warnings {
                    ui.colored_label(widgets::warn_color(ui), w);
                }
                if !*dry {
                    ui.label(RichText::new(profile.notes).weak());
                    if ui.button("Open card folder").clicked() {
                        let _ = open::that(dest);
                    }
                }
                if *dry && !rep.planned.is_empty() {
                    egui::CollapsingHeader::new(format!("Files ({})", rep.planned.len())).show(
                        ui,
                        |ui| {
                            for p in rep.planned.iter().take(1000) {
                                ui.label(RichText::new(p).small());
                            }
                        },
                    );
                }
            });
        }
        if let Some((ids, chip)) = rate_played {
            self.rate(&ids, &chip, Some(tabularium_core::compat::Rating::Playable));
            if let Some((rep, _, _)) = self.cards.export_result.as_mut() {
                rep.suggest_playable.clear();
            }
        }
    }

    /// Back up the card's saves, and put an earlier backup back.
    fn card_saves(&mut self, ui: &mut Ui, root: &std::path::Path, col: &Collection) {
        use tabularium_core::saves;
        let profile = col.profile();
        ui.label(RichText::new(saves::where_saves_are(profile)).weak());
        ui.checkbox(
            &mut self.cards.export_opts.backup_saves,
            "Back up saves each time I copy to the card",
        )
        .on_hover_text(format!(
            "Copies your game saves into the library before copying games. \
             A new backup is made only when a save changed, and the last {} are kept.",
            saves::KEEP
        ));
        if self.cards.backups.as_ref().map(|(n, _)| n) != Some(&col.name) {
            self.cards.backups = Some((col.name.clone(), saves::list(root, &col.name)));
        }
        let backups = self
            .cards
            .backups
            .as_ref()
            .map(|(_, b)| b.clone())
            .unwrap_or_default();
        let can = self.cards.dest.is_some() && !self.busy();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can, egui::Button::new("Back up saves now"))
                .on_disabled_hover_text(self.why_copy_is_off())
                .clicked()
            {
                self.start_backup_saves(ui.ctx(), root);
            }
            let dir = saves::card_dir(root, &col.name);
            if dir.is_dir() && ui.button("Open backups folder").clicked() {
                let _ = open::that(&dir);
            }
        });
        if !backups.is_empty() {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            egui::CollapsingHeader::new(format!("Save backups ({})", backups.len()))
                .id_salt("save-backups")
                .show(ui, |ui| {
                    for b in &backups {
                        ui.horizontal(|ui| {
                            ui.label(format!(
                                "{} · {} · {}, {}",
                                tabularium_core::utc_date(b.created),
                                ago(now - b.created),
                                crate::widgets::count(b.files, "file", "files"),
                                human_size(b.bytes)
                            ));
                            if ui
                                .add_enabled(
                                    can && b.profile == profile.id,
                                    egui::Button::new("Restore…").small(),
                                )
                                .on_disabled_hover_text(if b.profile != profile.id {
                                    "This backup is from a card set up for another firmware."
                                } else {
                                    "Choose the SD card first."
                                })
                                .clicked()
                            {
                                self.cards.confirm_restore = Some(b.clone());
                            }
                        });
                    }
                });
        }
        self.restore_dialog(ui, root);
    }

    fn restore_dialog(&mut self, ui: &mut Ui, root: &std::path::Path) {
        let Some(b) = self.cards.confirm_restore.clone() else {
            return;
        };
        let dest = self
            .cards
            .dest
            .as_ref()
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        let mut go = false;
        let m = egui::Modal::new(egui::Id::unique("restore-saves")).show(ui.ctx(), |ui| {
            ui.set_max_width(420.0);
            ui.heading("Put these saves back on the card?");
            ui.label(format!(
                "The {} from {} {} back to {dest}, replacing {} there.",
                crate::widgets::count(b.files, "save file", "save files"),
                tabularium_core::utc_date(b.created),
                crate::widgets::agree(b.files, "goes", "go"),
                crate::widgets::agree(b.files, "the one", "the ones")
            ));
            ui.label(
                "The card's saves are backed up first, so you can undo this. \
                 Saves for other games stay as they are.",
            );
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Restore").strong()).clicked() {
                    go = true;
                }
                if ui.button("Cancel").clicked() {
                    self.cards.confirm_restore = None;
                }
            });
        });
        if go {
            self.cards.confirm_restore = None;
            self.start_restore_saves(ui.ctx(), root, b.id);
        } else if m.should_close() {
            self.cards.confirm_restore = None;
        }
    }

    fn start_backup_saves(&mut self, ctx: &egui::Context, root: &std::path::Path) {
        let (Some(col), Some(dest)) = (self.cards.current.clone(), self.cards.dest.clone()) else {
            return;
        };
        let root = root.to_path_buf();
        self.job =
            Some(Job::spawn(
                "Backing up saves",
                ctx,
                move |rep| match tabularium_core::saves::backup(
                    &root,
                    &col.name,
                    col.profile(),
                    &dest,
                    rep,
                ) {
                    Ok(r) => JobOutput::SavesBackedUp(r),
                    Err(e) => JobOutput::Error(e.to_string()),
                },
            ));
    }

    fn start_restore_saves(&mut self, ctx: &egui::Context, root: &std::path::Path, id: String) {
        let (Some(col), Some(dest)) = (self.cards.current.clone(), self.cards.dest.clone()) else {
            return;
        };
        let root = root.to_path_buf();
        self.job = Some(Job::spawn("Putting saves back", ctx, move |rep| {
            match tabularium_core::saves::restore(&root, &col.name, &id, col.profile(), &dest, rep)
            {
                Ok(r) => JobOutput::SavesRestored(r),
                Err(e) => JobOutput::Error(e.to_string()),
            }
        }));
    }

    fn start_read_history(&mut self, ctx: &egui::Context, root: &std::path::Path) {
        let (Some(col), Some(dest)) = (self.cards.current.clone(), self.cards.dest.clone()) else {
            return;
        };
        let root = root.to_path_buf();
        self.job = Some(Job::spawn("Reading play history", ctx, move |rep| {
            let res = Library::open(&root).and_then(|lib| {
                tabularium_core::playhistory::read_card(
                    &lib,
                    &dest,
                    col.profile(),
                    &col.folder_overrides,
                    rep,
                )
            });
            match res {
                Ok(h) => JobOutput::History(h),
                Err(e) => JobOutput::Error(e.to_string()),
            }
        }));
    }

    fn start_export(&mut self, ctx: &egui::Context, root: &std::path::Path, dry_run: bool) {
        let (Some(col), Some(dest)) = (self.cards.current.clone(), self.cards.dest.clone()) else {
            return;
        };
        let root = root.to_path_buf();
        let opts = ExportOptions {
            dry_run,
            ..self.cards.export_opts.clone()
        };
        self.cards.export_result = None;
        let title = if dry_run {
            "Checking what to copy"
        } else {
            "Copying to SD card"
        };
        self.job = Some(Job::spawn(title, ctx, move |rep| {
            match Library::open(&root)
                .and_then(|lib| collection::export(&lib, &col, &dest, &opts, rep))
            {
                Ok(report) => JobOutput::Export {
                    report: Box::new(report),
                    dest,
                    dry_run,
                },
                Err(e) => JobOutput::Error(e.to_string()),
            }
        }));
    }

    fn delete_dialog(&mut self, ui: &mut Ui) {
        if !self.cards.confirm_delete {
            return;
        }
        let name = self
            .cards
            .current
            .as_ref()
            .map(|c| c.name.clone())
            .unwrap_or_default();
        let m = egui::Modal::new(egui::Id::unique("del-card")).show(ui.ctx(), |ui| {
            ui.heading(format!("Delete '{name}'?"));
            ui.label("This removes the card's settings. Your library and anything already on the SD card stay as they are.");
            ui.horizontal(|ui| {
                if ui.button("Delete").clicked() {
                    if let (Some(lib), Some(saved)) = (&self.lib, &self.cards.saved_name) {
                        if let Err(e) = Collection::delete(lib, saved) {
                            self.notice =
                                Some((format!("Couldn't delete '{saved}': {e}"), true));
                        }
                    }
                    self.cards.current = None;
                    self.cards.saved_name = None;
                    self.cards.names = None;
                    self.cards.confirm_delete = false;
                }
                if ui.button("Cancel").clicked() {
                    self.cards.confirm_delete = false;
                }
            });
        });
        if m.should_close() {
            self.cards.confirm_delete = false;
        }
    }
}

/// "3 days ago"-style age of a backup.
fn ago(secs: f64) -> String {
    let m = (secs / 60.0).max(0.0) as u64;
    match m {
        0 => "just now".into(),
        1..=59 => format!("{m} min ago"),
        60..=1439 => format!("{} h ago", m / 60),
        1440..=2879 => "yesterday".into(),
        _ => format!("{} days ago", m / 1440),
    }
}
