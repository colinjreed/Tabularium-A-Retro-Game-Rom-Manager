//! The Library page: browse, filter, select, tag and mark games played.

use crate::app::{Page, RomApp, WAIT_FOR_JOB};
use crate::widgets::{self, page_title};
use egui::{RichText, Ui};
use std::collections::BTreeSet;
use tabularium_core::collection::Collection;
use tabularium_core::compat::{self, Rating, Verdict};
use tabularium_core::library::{Rom, FINISHED, NOT_PLAYED, PLAYED};
use tabularium_core::retroachievements as ra;
use tabularium_core::{human_size, systems};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PlayedFilter {
    #[default]
    Any,
    Unplayed,
    Played,
    Finished,
}

impl PlayedFilter {
    fn label(self) -> &'static str {
        match self {
            PlayedFilter::Any => "Played or not",
            PlayedFilter::Unplayed => "Not played",
            PlayedFilter::Played => "Played",
            PlayedFilter::Finished => "Finished",
        }
    }

    fn accepts(self, state: u8) -> bool {
        match self {
            PlayedFilter::Any => true,
            PlayedFilter::Unplayed => state == NOT_PLAYED,
            PlayedFilter::Played => state == PLAYED,
            PlayedFilter::Finished => state == FINISHED,
        }
    }
}

/// Which games to show for the "Runs on" device.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum RunsFilter {
    /// Playable, or a whole system the device runs.
    #[default]
    Runs,
    Slowdown,
    Untested,
    WontRun,
}

impl RunsFilter {
    const ALL: [RunsFilter; 4] = [
        RunsFilter::Runs,
        RunsFilter::Slowdown,
        RunsFilter::Untested,
        RunsFilter::WontRun,
    ];

    fn label(self) -> &'static str {
        match self {
            RunsFilter::Runs => "Runs well",
            RunsFilter::Slowdown => "Some slowdown",
            RunsFilter::Untested => "Not rated yet",
            RunsFilter::WontRun => "Won't run",
        }
    }

    fn accepts(self, v: Verdict) -> bool {
        match self {
            RunsFilter::Runs => matches!(v, Verdict::Runs | Verdict::Rated(Rating::Playable)),
            RunsFilter::Slowdown => v == Verdict::Rated(Rating::Slowdown),
            RunsFilter::Untested => v == Verdict::Untested,
            RunsFilter::WontRun => {
                matches!(
                    v,
                    Verdict::Unsupported | Verdict::Rated(Rating::NotCompatible)
                )
            }
        }
    }
}

/// Which games to show by RetroAchievements.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum RaFilter {
    #[default]
    Any,
    Yes,
    OtherVersion,
    No,
    NotChecked,
}

impl RaFilter {
    const ALL: [RaFilter; 5] = [
        RaFilter::Any,
        RaFilter::Yes,
        RaFilter::OtherVersion,
        RaFilter::No,
        RaFilter::NotChecked,
    ];

    fn label(self) -> &'static str {
        match self {
            RaFilter::Any => "Achievements or not",
            RaFilter::Yes => "Has achievements",
            RaFilter::OtherVersion => "Another version has",
            RaFilter::No => "No achievements",
            RaFilter::NotChecked => "Not checked",
        }
    }

    fn accepts(self, e: Option<&ra::Entry>) -> bool {
        let s = e.map(|e| e.status);
        match self {
            RaFilter::Any => true,
            RaFilter::Yes => s == Some(ra::Status::Yes),
            RaFilter::OtherVersion => s == Some(ra::Status::OtherVersion),
            RaFilter::No => s == Some(ra::Status::No),
            RaFilter::NotChecked => s.is_none() || s == Some(ra::Status::CantCheck),
        }
    }
}

type FilterKey = (
    Option<String>,
    String,
    bool,
    Option<String>,
    Option<String>,
    PlayedFilter,
    u64,
    Option<(String, RunsFilter)>,
    RaFilter,
);

#[derive(Default)]
pub struct LibraryView {
    pub system: Option<String>,
    pub search: String,
    pub show_trash: bool,
    pub selected: BTreeSet<i64>,
    pub genre: Option<String>,
    pub tag: Option<String>,
    pub played: PlayedFilter,
    /// Show games by how they run on this device.
    pub runs_on: Option<String>,
    pub runs_filter: RunsFilter,
    /// The device that "Rate how it runs on" rates for.
    pub rate_device: Option<String>,
    pub achievements: RaFilter,
    anchor: Option<usize>,
    /// The row the keyboard is on (moves with the arrow keys).
    cursor: Option<usize>,
    filtered: Vec<usize>,
    key: Option<FilterKey>,
    /// Row to scroll to, and where to put it (None: just bring it into view).
    scroll_to: Option<(usize, Option<egui::Align>)>,
    new_tag: String,
    genre_text: Option<(i64, String)>,
}

impl LibraryView {
    pub fn invalidate(&mut self) {
        self.key = None;
    }
}

fn date_string(t: f64) -> String {
    tabularium_core::utc_date(t)
}

fn random_index(len: usize) -> usize {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(7);
    let mut x = nanos ^ 0x9E37_79B9_7F4A_7C15;
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    (x % len.max(1) as u64) as usize
}

impl RomApp {
    pub fn library_page(&mut self, ui: &mut Ui) {
        let total: u64 = self.data.stats.values().map(|s| s.count).sum();
        if total == 0 && self.data.trashed.is_empty() {
            page_title(ui, "Library", "Your library is empty.");
            widgets::card(ui, |ui| {
                ui.label(
                    "Start by importing the folders where your ROMs are now. They'll be copied in \
                     and sorted by system; your originals are left alone.",
                );
                if widgets::primary_button(ui, true, "Go to Import").clicked() {
                    self.page = Page::Import;
                }
            });
            return;
        }

        egui::Panel::left("systems-list")
            .resizable(true)
            .default_size(210.0)
            .show(ui, |ui| {
                ui.add_space(6.0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let all_sel = self.view.system.is_none() && !self.view.show_trash;
                    if ui
                        .selectable_label(all_sel, format!("All systems  ({total})"))
                        .clicked()
                    {
                        self.view.system = None;
                        self.view.show_trash = false;
                    }
                    ui.separator();
                    for (sid, st) in &self.data.stats {
                        if st.count == 0 {
                            continue;
                        }
                        let sel = self.view.system.as_deref() == Some(sid.as_str())
                            && !self.view.show_trash;
                        let label = format!("{}  ({})", systems::name_of(sid), st.count);
                        if ui
                            .selectable_label(sel, label)
                            .on_hover_text(human_size(st.bytes))
                            .clicked()
                        {
                            self.view.system = Some(sid.clone());
                            self.view.show_trash = false;
                        }
                    }
                    ui.separator();
                    let n = self.data.trashed.len();
                    if ui
                        .selectable_label(self.view.show_trash, format!("🗑 Trash  ({n})"))
                        .clicked()
                    {
                        self.view.show_trash = true;
                        self.view.system = None;
                        self.view.selected.clear();
                    }
                });
            });

        let list = if self.view.show_trash {
            &self.data.trashed
        } else {
            &self.data.roms
        };
        let chosen: Vec<Rom> = list
            .iter()
            .filter(|r| self.view.selected.contains(&r.id))
            .cloned()
            .collect();
        if !chosen.is_empty() {
            egui::Panel::right("rom-detail")
                .resizable(true)
                .default_size(310.0)
                .max_size(widgets::side_panel_max(ui))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        if chosen.len() == 1 {
                            self.rom_detail(ui, &chosen[0]);
                        } else {
                            self.bulk_panel(ui, &chosen);
                        }
                    });
                });
        }
        egui::CentralPanel::default().show(ui, |ui| self.rom_table(ui));
    }

    fn filter_bar(&mut self, ui: &mut Ui) {
        // Two rows that wrap when the window (or the side panel) leaves too
        // little room, rather than cutting the last filters off.
        ui.horizontal_wrapped(|ui| {
            ui.label("🔍");
            ui.add(egui::TextEdit::singleline(&mut self.view.search).hint_text("Search titles…").desired_width(200.0));
            if !self.view.show_trash
                && ui
                    .button("🎲 Surprise me")
                    .on_hover_text("Pick a random game from the list below, preferring ones you haven't played")
                    .clicked()
            {
                self.surprise_me();
            }
            if !self.view.show_trash && !self.data.ra.is_empty() {
                let combo = egui::ComboBox::from_id_salt("ra-filter")
                    .selected_text(self.view.achievements.label())
                    .show_ui(ui, |ui| {
                        for f in RaFilter::ALL {
                            ui.selectable_value(&mut self.view.achievements, f, f.label());
                        }
                    });
                crate::widgets::name_for_screen_readers(&combo.response, "RetroAchievements");
            }
            if self.view.show_trash && !self.data.trashed.is_empty() {
                let idle = !self.busy();
                if ui
                    .add_enabled(idle, egui::Button::new("Restore all"))
                    .on_disabled_hover_text(WAIT_FOR_JOB)
                    .clicked()
                {
                    self.restore_roms(self.data.trashed.clone());
                }
                if ui
                    .add_enabled(idle, egui::Button::new("Empty trash…"))
                    .on_disabled_hover_text(WAIT_FOR_JOB)
                    .clicked()
                {
                    self.clean.confirm_empty_trash = true;
                }
            }
        });
        if self.view.show_trash {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let genres = self.data.genres.clone();
            let combo = egui::ComboBox::from_id_salt("genre-filter")
                .selected_text(
                    self.view
                        .genre
                        .clone()
                        .unwrap_or_else(|| "Any genre".into()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.view.genre, None, "Any genre");
                    for (g, n) in genres {
                        ui.selectable_value(
                            &mut self.view.genre,
                            Some(g.clone()),
                            format!("{g}  ({n})"),
                        );
                    }
                });
            crate::widgets::name_for_screen_readers(&combo.response, "Genre");
            let tags = self.data.tags.clone();
            let combo = egui::ComboBox::from_id_salt("tag-filter")
                .selected_text(
                    self.view
                        .tag
                        .clone()
                        .map(|t| format!("#{t}"))
                        .unwrap_or_else(|| "Any tag".into()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.view.tag, None, "Any tag");
                    for (t, n) in tags {
                        ui.selectable_value(
                            &mut self.view.tag,
                            Some(t.clone()),
                            format!("#{t}  ({n})"),
                        );
                    }
                });
            crate::widgets::name_for_screen_readers(&combo.response, "Tag");
            let combo = egui::ComboBox::from_id_salt("played-filter")
                .selected_text(self.view.played.label())
                .show_ui(ui, |ui| {
                    for f in [
                        PlayedFilter::Any,
                        PlayedFilter::Unplayed,
                        PlayedFilter::Played,
                        PlayedFilter::Finished,
                    ] {
                        ui.selectable_value(&mut self.view.played, f, f.label());
                    }
                });
            crate::widgets::name_for_screen_readers(&combo.response, "Played");
            let mine = self.settings.my_devices.clone();
            // About as wide as the other filters; the list it opens is wider.
            ui.scope(|ui| {
                ui.set_max_width(170.0);
                widgets::device_picker(ui, "runs-on", &mut self.view.runs_on, &mine, "Any device");
            });
            if self.view.runs_on.is_some() {
                let combo = egui::ComboBox::from_id_salt("runs-filter")
                    .selected_text(self.view.runs_filter.label())
                    .show_ui(ui, |ui| {
                        for f in RunsFilter::ALL {
                            ui.selectable_value(&mut self.view.runs_filter, f, f.label());
                        }
                    });
                crate::widgets::name_for_screen_readers(&combo.response, "How well it runs");
            }
        });
    }

    fn refilter(&mut self) {
        let v = &self.view;
        let key: FilterKey = (
            v.system.clone(),
            v.search.to_lowercase(),
            v.show_trash,
            v.genre.clone(),
            v.tag.clone(),
            v.played,
            self.data.version,
            v.runs_on.clone().map(|d| (d, v.runs_filter)),
            v.achievements,
        );
        if self.view.key.as_ref() == Some(&key) {
            return;
        }
        let list = if key.2 {
            &self.data.trashed
        } else {
            &self.data.roms
        };
        self.view.filtered = list
            .iter()
            .enumerate()
            .filter(|(_, r)| key.0.as_ref().is_none_or(|s| &r.system == s))
            .filter(|(_, r)| {
                key.1.is_empty()
                    || r.stem.to_lowercase().contains(&key.1)
                    || r.alt_name
                        .as_ref()
                        .is_some_and(|a| a.to_lowercase().contains(&key.1))
            })
            .filter(|(_, r)| key.3.as_ref().is_none_or(|g| r.genre.as_ref() == Some(g)))
            .filter(|(_, r)| key.4.as_ref().is_none_or(|t| r.tags.contains(t)))
            .filter(|(_, r)| key.5.accepts(r.played))
            .filter(|(_, r)| {
                let Some((dev, f)) = &key.7 else { return true };
                let Some(d) = compat::device(dev) else {
                    return true;
                };
                let rated = self.data.ratings.get(&r.id).and_then(|m| m.get(d.chip));
                f.accepts(compat::verdict(d.chip, r, rated))
            })
            .filter(|(_, r)| key.8.accepts(self.data.ra.get(&r.id)))
            .map(|(i, _)| i)
            .collect();
        self.view.key = Some(key);
        self.view.anchor = None;
        self.view.cursor = None;
    }

    fn surprise_me(&mut self) {
        self.refilter();
        let rows = &self.view.filtered;
        let unplayed: Vec<usize> = (0..rows.len())
            .filter(|&i| self.data.roms[rows[i]].played == NOT_PLAYED)
            .collect();
        let pool: Vec<usize> = if unplayed.is_empty() {
            (0..rows.len()).collect()
        } else {
            unplayed
        };
        if pool.is_empty() {
            self.notify("Nothing in the list to pick from.");
            return;
        }
        let row = pool[random_index(pool.len())];
        let rom = &self.data.roms[rows[row]];
        self.view.selected = BTreeSet::from([rom.id]);
        self.view.anchor = Some(row);
        self.view.cursor = Some(row);
        self.view.scroll_to = Some((row, Some(egui::Align::Center)));
        self.notify(format!("How about {}?", rom.display_name()));
    }

    fn rom_table(&mut self, ui: &mut Ui) {
        self.filter_bar(ui);
        self.refilter();
        let n_sel = self.view.selected.len();
        let hint = if n_sel > 1 {
            format!("{} ROMs · {n_sel} selected", self.view.filtered.len())
        } else {
            format!(
                "{} ROMs · arrow keys to move · Ctrl/⌘-click or Shift-click to select several",
                self.view.filtered.len()
            )
        };
        if self.view.filtered.is_empty() {
            self.empty_list(ui);
            return;
        }
        ui.label(RichText::new(hint).weak());
        let show_trash = self.view.show_trash;
        let rows = self.view.filtered.clone();
        let mut clicked: Option<usize> = None;
        let text_h = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
        let page = ((ui.available_height() - 22.0) / text_h).floor().max(1.0) as usize;
        self.keyboard_nav(ui, rows.len(), page);
        // When the window is narrow and the details panel is open, the list
        // scrolls sideways instead of drawing over the panel.
        egui::ScrollArea::horizontal()
            .id_salt("rom-table-wide")
            .auto_shrink(false)
            .show(ui, |ui| {
                let mut table = egui_extras::TableBuilder::new(ui)
                    .striped(true)
                    .sense(egui::Sense::click())
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .auto_shrink(false)
                    .column(egui_extras::Column::remainder().at_least(160.0).clip(true))
                    .column(
                        egui_extras::Column::initial(120.0)
                            .at_least(60.0)
                            .clip(true)
                            .resizable(true),
                    )
                    .column(
                        egui_extras::Column::initial(130.0)
                            .at_least(50.0)
                            .clip(true)
                            .resizable(true),
                    )
                    .column(
                        egui_extras::Column::initial(90.0)
                            .at_least(50.0)
                            .clip(true)
                            .resizable(true),
                    )
                    .column(egui_extras::Column::exact(28.0))
                    .column(egui_extras::Column::exact(28.0));
                if let Some((r, align)) = self.view.scroll_to.take() {
                    table = table.scroll_to_row(r, align);
                }
                table
                    .header(22.0, |mut h| {
                        h.col(|ui| {
                            ui.strong("Title");
                        });
                        h.col(|ui| {
                            ui.strong("System");
                        });
                        h.col(|ui| {
                            ui.strong(if show_trash { "Why removed" } else { "Genre" });
                        });
                        h.col(|ui| {
                            ui.strong("Region");
                        });
                        h.col(|ui| {
                            ui.strong("▶").on_hover_text("Played (▶) or finished (✔)");
                        });
                        h.col(|ui| {
                            ui.strong("Art");
                        });
                    })
                    .body(|body| {
                        body.rows(text_h, rows.len(), |mut row| {
                            let idx = row.index();
                            let list = if show_trash {
                                &self.data.trashed
                            } else {
                                &self.data.roms
                            };
                            let r = &list[rows[idx]];
                            row.set_selected(self.view.selected.contains(&r.id));
                            row.col(|ui| {
                                let mut label = r.display_name().to_string();
                                if !r.tags.is_empty() {
                                    label += &format!(
                                        "   #{}",
                                        r.tags.iter().cloned().collect::<Vec<_>>().join(" #")
                                    );
                                }
                                ui.label(label).on_hover_text(r.file_name());
                                if let Some(e) = self.data.ra.get(&r.id) {
                                    if e.status == ra::Status::Yes {
                                        ui.label("🏆").on_hover_text(format!(
                                            "{} achievements on RetroAchievements",
                                            e.achievements
                                        ));
                                    }
                                }
                            });
                            row.col(|ui| {
                                ui.label(
                                    systems::get(&r.system)
                                        .map(|s| s.display_name())
                                        .unwrap_or(&r.system),
                                );
                            });
                            row.col(|ui| {
                                if show_trash {
                                    ui.label(r.status_reason.clone().unwrap_or_default());
                                } else {
                                    ui.label(r.genre.clone().unwrap_or_default());
                                }
                            });
                            row.col(|ui| {
                                ui.label(r.regions.join(", "));
                            });
                            row.col(|ui| {
                                match r.played {
                                    PLAYED => ui.label("▶").on_hover_text("Played"),
                                    FINISHED => ui.label("✔").on_hover_text("Finished"),
                                    _ => ui.label(""),
                                };
                            });
                            row.col(|ui| {
                                if self.data.with_art.contains(&r.id) {
                                    ui.label("🖼");
                                }
                            });
                            if row.response().clicked() {
                                clicked = Some(idx);
                            }
                        });
                    });
            });
        if let Some(idx) = clicked {
            self.click_row(ui, idx);
        }
    }

    /// What the list shows when nothing is in it: why, and the way out.
    fn empty_list(&mut self, ui: &mut Ui) {
        let v = &self.view;
        let search = v.search.trim().to_string();
        let filtered = !search.is_empty()
            || v.genre.is_some()
            || v.tag.is_some()
            || v.played != PlayedFilter::Any
            || v.runs_on.is_some()
            || v.achievements != RaFilter::Any;
        let trash = v.show_trash;
        ui.add_space(48.0);
        ui.vertical_centered(|ui| {
            let line = if trash {
                "The trash is empty.".to_string()
            } else if !search.is_empty() {
                format!("No games match “{search}”.")
            } else if filtered {
                "No games match these filters.".to_string()
            } else {
                "No games here.".to_string()
            };
            ui.label(RichText::new(line).size(crate::themes::fs(16.0)));
            if !trash && filtered {
                ui.add_space(8.0);
                if widgets::primary_button(ui, true, "Clear search and filters").clicked() {
                    let v = &mut self.view;
                    v.search.clear();
                    v.genre = None;
                    v.tag = None;
                    v.played = PlayedFilter::Any;
                    v.runs_on = None;
                    v.achievements = RaFilter::Any;
                }
            }
        });
    }

    /// Arrow keys, Page Up/Down and Home/End move the selection; with Shift
    /// they extend it. Ignored while typing in a text box.
    fn keyboard_nav(&mut self, ui: &Ui, n: usize, page: usize) {
        if n == 0 || ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let far = n as isize;
        let page = page as isize;
        let (step, shift) = ui.input_mut(|i| {
            let mut step = None;
            for (mods, key, d) in [
                (egui::Modifiers::COMMAND, egui::Key::ArrowUp, -far),
                (egui::Modifiers::COMMAND, egui::Key::ArrowDown, far),
                (egui::Modifiers::NONE, egui::Key::ArrowUp, -1),
                (egui::Modifiers::NONE, egui::Key::ArrowDown, 1),
                (egui::Modifiers::NONE, egui::Key::PageUp, -page),
                (egui::Modifiers::NONE, egui::Key::PageDown, page),
                (egui::Modifiers::NONE, egui::Key::Home, -far),
                (egui::Modifiers::NONE, egui::Key::End, far),
            ] {
                if i.consume_key(mods, key) {
                    step = Some(d);
                }
            }
            (step, i.modifiers.shift)
        });
        let Some(d) = step else { return };
        let cur = self.view.cursor.or(self.view.anchor).filter(|&c| c < n);
        let new = match cur {
            None if d > 0 => 0,
            None => n - 1,
            Some(c) => (c as isize + d).clamp(0, n as isize - 1) as usize,
        };
        if shift {
            let a = self
                .view
                .anchor
                .filter(|&a| a < n)
                .unwrap_or(cur.unwrap_or(new));
            self.view.anchor = Some(a);
            self.view.selected = (a.min(new)..=a.max(new)).map(|i| self.row_id(i)).collect();
        } else {
            self.view.selected = BTreeSet::from([self.row_id(new)]);
            self.view.anchor = Some(new);
        }
        self.view.cursor = Some(new);
        self.view.scroll_to = Some((new, None));
    }

    fn row_id(&self, i: usize) -> i64 {
        let list = if self.view.show_trash {
            &self.data.trashed
        } else {
            &self.data.roms
        };
        list[self.view.filtered[i]].id
    }

    fn click_row(&mut self, ui: &Ui, idx: usize) {
        let m = ui.input(|i| i.modifiers);
        let list = if self.view.show_trash {
            &self.data.trashed
        } else {
            &self.data.roms
        };
        let id_at = |i: usize| list[self.view.filtered[i]].id;
        let id = id_at(idx);
        if m.shift {
            let a = self.view.anchor.unwrap_or(idx);
            let (lo, hi) = (a.min(idx), a.max(idx));
            if !m.command {
                self.view.selected.clear();
            }
            for i in lo..=hi {
                self.view.selected.insert(id_at(i));
            }
            self.view.cursor = Some(idx);
            return;
        }
        if m.command {
            if !self.view.selected.remove(&id) {
                self.view.selected.insert(id);
            }
        } else if self.view.selected.len() == 1 && self.view.selected.contains(&id) {
            self.view.selected.clear();
        } else {
            self.view.selected = BTreeSet::from([id]);
        }
        self.view.anchor = Some(idx);
        self.view.cursor = Some(idx);
    }

    // ------------------------------------------------------------------ actions

    fn ids(roms: &[Rom]) -> Vec<i64> {
        roms.iter().map(|r| r.id).collect()
    }

    /// Rate games for a chip by hand (None clears).
    pub fn rate(&mut self, ids: &[i64], chip: &str, rating: Option<Rating>) {
        if let Some(lib) = &self.lib {
            match compat::set_rating(lib, ids, chip, rating) {
                Ok(()) => {
                    let what = rating.map_or("Cleared the rating", |r| r.label());
                    let chip_name = compat::chip(chip).map(|c| c.name).unwrap_or(chip);
                    self.notify(format!(
                        "{what}: {} on {chip_name} devices.",
                        crate::widgets::count(ids.len(), "game", "games")
                    ));
                }
                Err(e) => self.notify_err(e.to_string()),
            }
        }
        self.reload();
    }

    /// Rating for the chosen device: Playable / Some slowdown / Not compatible.
    fn rate_editor(&mut self, ui: &mut Ui, ids: &[i64]) {
        let mine = self.settings.my_devices.clone();
        if self.view.rate_device.is_none() {
            self.view.rate_device = self.view.runs_on.clone().or_else(|| mine.first().cloned());
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Rate how it runs on");
            widgets::device_picker(
                ui,
                &format!("rate-device-{}", ids.len()),
                &mut self.view.rate_device,
                &mine,
                "Choose a device…",
            );
        });
        let Some(d) = self.view.rate_device.as_deref().and_then(compat::device) else {
            return;
        };
        let chip = d.chip;
        ui.label(
            RichText::new(format!(
                "Applies to every {} device.",
                compat::chip(chip).map(|c| c.name).unwrap_or(chip)
            ))
            .weak()
            .small(),
        );
        // Say so when the device can't run these systems at all.
        let mut cant: Vec<&str> = self
            .data
            .roms
            .iter()
            .filter(|r| ids.contains(&r.id))
            .filter(|r| compat::support(chip, &r.system) == compat::Support::None)
            .map(|r| systems::name_of(&r.system))
            .collect();
        cant.dedup();
        if !cant.is_empty() {
            ui.colored_label(
                widgets::warn_color(ui),
                format!("The {} can't run {} games at all.", d.name, cant.join(", ")),
            );
        }
        let mut pick: Option<Option<Rating>> = None;
        ui.horizontal_wrapped(|ui| {
            for r in Rating::ALL {
                let b = egui::Button::new(RichText::new(r.label()).color(widgets::rating_color(r)));
                if ui.add(b).clicked() {
                    pick = Some(Some(r));
                }
            }
            if ui
                .button("Clear")
                .on_hover_text("Remove your rating; the community lists' rating applies again")
                .clicked()
            {
                pick = Some(None);
            }
        });
        if let Some(r) = pick {
            self.rate(ids, chip, r);
            if r.is_none() {
                // Bring list ratings back for these games.
                let res = self.lib.as_ref().map(compat::apply_lists);
                self.reload();
                if let Some(Err(e)) = res {
                    self.notify_err(format!("Couldn't bring back the lists' ratings: {e}"));
                }
            }
        }
    }

    /// The ratings a game has, by chip.
    fn ratings_list(&mut self, ui: &mut Ui, rom: &Rom) {
        let mine = self.settings.my_devices.clone();
        let Some(map) = self.data.ratings.get(&rom.id).cloned() else {
            return;
        };
        let mut rows: Vec<_> = map.into_iter().collect();
        rows.sort_by_key(|(chip, _)| compat::CHIPS.iter().position(|c| c.id == chip));
        for (chip, rated) in rows {
            ui.horizontal_wrapped(|ui| {
                widgets::rating_chip(ui, rated.rating);
                ui.label(widgets::chip_label(&chip, &mine));
                let from = match rated.source.strip_prefix("list:") {
                    Some(l) => format!("from {l}"),
                    None => "your rating".into(),
                };
                ui.label(RichText::new(from).weak().small());
            });
        }
    }

    fn set_played(&mut self, ids: &[i64], state: u8) {
        if let Some(lib) = &self.lib {
            if let Err(e) = lib.set_played(ids, state) {
                self.notify_err(e.to_string());
            }
        }
        self.reload();
    }

    fn add_tag(&mut self, ids: &[i64], tag: &str) {
        let tag = tag.trim().trim_start_matches('#').trim().to_string();
        if tag.is_empty() {
            return;
        }
        if let Some(lib) = &self.lib {
            if let Err(e) = lib.add_tag(ids, &tag) {
                self.notify_err(e.to_string());
            }
        }
        self.view.new_tag.clear();
        self.reload();
    }

    fn remove_tag(&mut self, ids: &[i64], tag: &str) {
        if let Some(lib) = &self.lib {
            if let Err(e) = lib.remove_tag(ids, tag) {
                self.notify_err(e.to_string());
            }
        }
        self.reload();
    }

    /// Add games to an SD card's hand-picked list.
    pub fn add_to_card(&mut self, card: &str, ids: &[i64]) {
        let Some(lib) = &self.lib else { return };
        let res = Collection::load(lib, card).and_then(|mut c| {
            let before = c.picked.len();
            for id in ids {
                if !c.picked.contains(id) {
                    c.picked.push(*id);
                }
            }
            let added = c.picked.len() - before;
            c.save(lib).map(|_| added)
        });
        match res {
            Ok(added) => {
                self.cards.note_picked(card, ids);
                self.notify(format!(
                    "Added {} to '{card}'.",
                    crate::widgets::count(added, "game", "games")
                ));
            }
            Err(e) => self.notify_err(e.to_string()),
        }
    }

    fn add_to_card_menu(&mut self, ui: &mut Ui, ids: &[i64]) {
        let cards = self.data.cards.clone();
        let mut chosen = None;
        let combo = egui::ComboBox::from_id_salt(("add-to-card", ids.len()))
            .selected_text("Add to SD card…")
            .show_ui(ui, |ui| {
                if cards.is_empty() {
                    ui.label("No SD cards yet. Make one on the SD cards page.");
                }
                for c in &cards {
                    if ui.selectable_label(false, c).clicked() {
                        chosen = Some(c.clone());
                    }
                }
            });
        crate::widgets::name_for_screen_readers(&combo.response, "Add to SD card");
        if let Some(c) = chosen {
            self.add_to_card(&c, ids);
        }
    }

    fn tag_editor(&mut self, ui: &mut Ui, ids: &[i64], current: &BTreeSet<String>) {
        ui.horizontal_wrapped(|ui| {
            for t in current {
                egui::Frame::new()
                    .fill(ui.visuals().faint_bg_color)
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(format!("#{t}"));
                            if ui.small_button("×").on_hover_text("Remove tag").clicked() {
                                self.remove_tag(ids, t);
                            }
                        });
                    });
            }
        });
        ui.horizontal_wrapped(|ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.view.new_tag)
                    .hint_text("add a tag, e.g. co-op")
                    .desired_width(150.0),
            );
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Add").clicked() || enter {
                let t = self.view.new_tag.clone();
                self.add_tag(ids, &t);
            }
            let existing: Vec<String> = self
                .data
                .tags
                .iter()
                .map(|(t, _)| t.clone())
                .filter(|t| !current.contains(t))
                .collect();
            if !existing.is_empty() {
                let mut pick = None;
                let combo = egui::ComboBox::from_id_salt(("tag-pick", ids.len()))
                    .selected_text("Existing…")
                    .width(90.0)
                    .show_ui(ui, |ui| {
                        for t in existing {
                            if ui.selectable_label(false, format!("#{t}")).clicked() {
                                pick = Some(t);
                            }
                        }
                    });
                crate::widgets::name_for_screen_readers(&combo.response, "Pick a tag");
                if let Some(t) = pick {
                    self.add_tag(ids, &t);
                }
            }
        });
    }

    fn bulk_panel(&mut self, ui: &mut Ui, roms: &[Rom]) {
        let ids = Self::ids(roms);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{} games selected", roms.len()))
                    .strong()
                    .size(crate::themes::fs(17.0)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if ui
                    .small_button("×")
                    .on_hover_text("Clear selection")
                    .clicked()
                {
                    self.view.selected.clear();
                }
            });
        });
        let bytes: u64 = roms.iter().map(|r| r.total_size).sum();
        ui.label(RichText::new(human_size(bytes)).weak());
        if self.view.show_trash {
            if ui
                .add_enabled(!self.busy(), egui::Button::new("Restore these"))
                .on_disabled_hover_text(WAIT_FOR_JOB)
                .clicked()
            {
                self.restore_roms(roms.to_vec());
                self.view.selected.clear();
            }
            return;
        }
        widgets::section(ui, "SD card");
        self.add_to_card_menu(ui, &ids);
        widgets::section(ui, "Played");
        ui.horizontal(|ui| {
            if ui.button("▶ Played").clicked() {
                self.set_played(&ids, PLAYED);
            }
            if ui.button("✔ Finished").clicked() {
                self.set_played(&ids, FINISHED);
            }
            if ui.button("Not played").clicked() {
                self.set_played(&ids, NOT_PLAYED);
            }
        });
        widgets::section(ui, "Tags");
        // Show tags every selected game shares.
        let mut common: BTreeSet<String> = roms[0].tags.clone();
        for r in &roms[1..] {
            common = common.intersection(&r.tags).cloned().collect();
        }
        ui.label(RichText::new("Tags all of them have:").weak());
        self.tag_editor(ui, &ids, &common);
        widgets::section(ui, "Runs on");
        self.rate_editor(ui, &ids);
        ui.add_space(12.0);
        if ui
            .add_enabled(
                !self.busy(),
                egui::Button::new(format!("Move {} to trash", roms.len())),
            )
            .on_disabled_hover_text(WAIT_FOR_JOB)
            .clicked()
        {
            let mut moved = 0;
            let mut failed = vec![];
            if let Some(lib) = &self.lib {
                for r in roms {
                    match lib.trash(r, "removed by hand") {
                        Ok(()) => moved += 1,
                        Err(e) => failed.push(format!("{}: {e}", r.stem)),
                    }
                }
            }
            self.view.selected.clear();
            self.reload();
            if failed.is_empty() {
                self.notify(format!(
                    "Moved {} to the trash.",
                    crate::widgets::count(moved, "game", "games")
                ));
            } else {
                self.notify_err(format!(
                    "Moved {} to the trash; {} couldn't be moved. {}",
                    crate::widgets::count(moved, "game", "games"),
                    failed.len(),
                    failed[0]
                ));
            }
        }
    }

    fn rom_detail(&mut self, ui: &mut Ui, rom: &Rom) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(rom.display_name())
                        .strong()
                        .size(crate::themes::fs(17.0)),
                )
                .wrap(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if ui.small_button("×").clicked() {
                    self.view.selected.clear();
                }
            });
        });
        if let Some(lib) = &self.lib {
            if let Ok(media) = lib.media(rom.id) {
                for kind in ["boxart", "mix", "snap", "title"] {
                    if let Some(p) = media.get(kind) {
                        ui.add(
                            egui::Image::new(widgets::file_uri(p))
                                .max_width(ui.available_width().min(280.0))
                                .max_height(300.0)
                                .corner_radius(4.0),
                        );
                        break;
                    }
                }
            }
        }
        let active = rom.status == "active";
        if active {
            widgets::section(ui, "Played");
            ui.horizontal_wrapped(|ui| {
                for (state, label) in [
                    (NOT_PLAYED, "Not played"),
                    (PLAYED, "▶ Played"),
                    (FINISHED, "✔ Finished"),
                ] {
                    if ui.selectable_label(rom.played == state, label).clicked()
                        && rom.played != state
                    {
                        self.set_played(&[rom.id], state);
                    }
                }
            });
            let mut facts = vec![];
            if rom.play_count > 0 {
                facts.push(format!(
                    "played {}",
                    crate::widgets::count(rom.play_count, "time", "times")
                ));
            }
            if let Some(t) = rom.last_played.filter(|t| *t > 0.0) {
                facts.push(format!("last on {}", date_string(t)));
            }
            if !facts.is_empty() {
                ui.label(RichText::new(facts.join(", ")).weak());
            }
            widgets::section(ui, "Tags");
            self.tag_editor(ui, &[rom.id], &rom.tags);
            widgets::section(ui, "Runs on");
            self.ratings_list(ui, rom);
            self.rate_editor(ui, &[rom.id]);
            if let Some(e) = self.data.ra.get(&rom.id).cloned() {
                widgets::section(ui, "RetroAchievements");
                let line = match e.status {
                    ra::Status::Yes => {
                        format!("🏆 {} achievements, {} points", e.achievements, e.points)
                    }
                    ra::Status::OtherVersion => format!(
                        "Not this version: another version of {} has {} achievements",
                        e.ra_title.as_deref().unwrap_or("it"),
                        e.achievements
                    ),
                    ra::Status::No => "No achievements for this game yet".to_string(),
                    ra::Status::CantCheck => format!(
                        "Couldn't check: {}",
                        e.note.as_deref().unwrap_or("unknown reason")
                    ),
                };
                ui.add(egui::Label::new(line).wrap());
                if let Some(u) = e.url() {
                    ui.hyperlink_to("Open on RetroAchievements", u);
                }
            }
            widgets::section(ui, "SD card");
            self.add_to_card_menu(ui, &[rom.id]);
        }
        widgets::section(ui, "Details");
        egui::Grid::new("detail")
            .num_columns(2)
            .spacing([10.0, 4.0])
            .show(ui, |ui| {
                let mut kv = |k: &str, v: String| {
                    ui.label(RichText::new(k).weak());
                    // Long file names are cut short with "…" (the whole name
                    // shows on hover), so they can't push the panel wider.
                    ui.add(egui::Label::new(v).truncate());
                    ui.end_row();
                };
                kv("System", systems::name_of(&rom.system).to_string());
                kv("File", rom.file_name().to_string());
                if rom.files.len() > 1 {
                    kv(
                        "Also",
                        format!(
                            "{} more",
                            crate::widgets::count(rom.files.len() - 1, "file", "files")
                        ),
                    );
                }
                kv(
                    "Regions",
                    if rom.regions.is_empty() {
                        "—".into()
                    } else {
                        rom.regions.join(", ")
                    },
                );
                if !rom.languages.is_empty() {
                    kv("Languages", rom.languages.join(", "));
                }
                if rom.revision.iter().any(|v| *v > 0) {
                    kv(
                        "Revision",
                        rom.revision
                            .iter()
                            .map(|v| v.to_string())
                            .collect::<Vec<_>>()
                            .join("."),
                    );
                }
                if let Some(d) = rom.disc {
                    kv("Disc", d.to_string());
                }
                if !rom.flags.is_empty() {
                    kv(
                        "Flags",
                        rom.flags.iter().cloned().collect::<Vec<_>>().join(", "),
                    );
                }
                kv("Size", human_size(rom.total_size));
                if let Some(c) = &rom.crc {
                    kv("CRC32", c.to_uppercase());
                }
                if let Some(r) = &rom.status_reason {
                    kv("Removed", r.clone());
                }
            });
        if active {
            // Genre: filled in automatically when known, editable by hand.
            let text = match &self.view.genre_text {
                Some((id, t)) if *id == rom.id => t.clone(),
                _ => rom.genre.clone().unwrap_or_default(),
            };
            let mut t = text;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Genre").weak());
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut t)
                        .hint_text("unknown")
                        .desired_width(150.0),
                );
                if resp.changed() {
                    self.view.genre_text = Some((rom.id, t.clone()));
                }
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let dirty = t.trim() != rom.genre.clone().unwrap_or_default();
                if dirty && (ui.small_button("Save").clicked() || enter) {
                    let res = self.lib.as_ref().map(|lib| lib.set_genre(rom.id, Some(&t)));
                    self.view.genre_text = None;
                    self.reload();
                    if let Some(Err(e)) = res {
                        self.notify_err(format!("Couldn't save the genre: {e}"));
                    }
                }
            });
        }
        if rom.system == "scummvm" && active {
            self.scummvm_id_editor(ui, rom);
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if let Some(lib) = &self.lib {
                let path = lib.abspath(&rom.path);
                if ui.button("Show in folder").clicked() {
                    let _ = open::that(path.parent().unwrap_or(&path));
                }
            }
            let idle = !self.busy();
            if active {
                if ui
                    .add_enabled(idle, egui::Button::new("Move to trash"))
                    .on_disabled_hover_text(WAIT_FOR_JOB)
                    .clicked()
                {
                    self.trash_now(rom.clone(), "removed by hand");
                }
            } else if ui
                .add_enabled(idle, egui::Button::new("Restore"))
                .on_disabled_hover_text(WAIT_FOR_JOB)
                .clicked()
            {
                self.restore_roms(vec![rom.clone()]);
            }
        });
    }
}
