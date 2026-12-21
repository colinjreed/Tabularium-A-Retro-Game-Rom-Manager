//! Reusable UI pieces: system picker, filter editor, headings.

use egui::{Color32, RichText, Ui};
use std::collections::BTreeMap;
use tabularium_core::filters::{FilterSpec, COMMON_REGIONS};
use tabularium_core::library::SystemStats;
use tabularium_core::naming::{flag_description, ALL_FLAGS, DEFAULT_JUNK};
use tabularium_core::systems;

pub fn page_title(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.add_space(4.0);
    heading(ui, title, 22.0);
    if !subtitle.is_empty() {
        ui.label(RichText::new(subtitle).weak());
    }
    ui.add_space(8.0);
}

/// A heading in the theme's display font, with the theme's glow if it has one.
pub fn heading(ui: &mut Ui, text: &str, size: f32) {
    let rt = crate::themes::head(text, size).strong();
    match crate::themes::glow() {
        None => {
            ui.label(rt);
        }
        Some((a, b)) => {
            let galley = egui::WidgetText::from(rt).into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                egui::TextStyle::Heading,
            );
            let (rect, _) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
            let color = ui.visuals().text_color();
            let painter = ui.painter();
            painter.galley_with_override_text_color(
                rect.min + egui::vec2(2.0, 0.0),
                galley.clone(),
                a,
            );
            painter.galley_with_override_text_color(
                rect.min - egui::vec2(2.0, 0.0),
                galley.clone(),
                b,
            );
            painter.galley(rect.min, galley, color);
        }
    }
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(10.0);
    ui.label(crate::themes::head(title, 15.0).strong());
    ui.add_space(2.0);
}

pub fn ok_color(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(110, 200, 120)
    } else {
        Color32::from_rgb(20, 130, 40)
    }
}

pub fn warn_color(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(240, 180, 80)
    } else {
        Color32::from_rgb(170, 100, 0)
    }
}

pub fn err_color(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(240, 110, 100)
    } else {
        Color32::from_rgb(190, 30, 30)
    }
}

/// A count with its word in the right form: "1 game", "3 games". The words
/// can carry a verb too: `count(n, "game has", "games have")`.
pub fn count(n: impl std::fmt::Display, one: &str, many: &str) -> String {
    let n = n.to_string();
    let word = if n == "1" { one } else { many };
    format!("{n} {word}")
}

/// The word that agrees with a count: `agree(n, "is", "are")`.
pub fn agree<'a>(n: impl std::fmt::Display, one: &'a str, many: &'a str) -> &'a str {
    if n.to_string() == "1" {
        one
    } else {
        many
    }
}

/// The one button on a screen that does its main job, filled with the
/// theme's selection colour so it stands out from the plain grey ones.
pub fn primary_button(ui: &mut Ui, enabled: bool, text: &str) -> egui::Response {
    let sel = ui.visuals().selection;
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).color(sel.stroke.color).strong()).fill(sel.bg_fill),
    )
}

/// A card-like frame for grouping controls.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let mut frame = egui::Frame::group(ui.style());
    if let Some(fill) = crate::themes::card_fill() {
        frame = frame.fill(fill);
    }
    frame
        .inner_margin(egui::Margin::same(12))
        .corner_radius(6.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Checkbox grid of systems. An empty selection means "all systems".
/// Returns true if the selection changed.
pub fn systems_picker(
    ui: &mut Ui,
    _id: &str,
    selected: &mut Vec<String>,
    stats: &BTreeMap<String, SystemStats>,
) -> bool {
    let mut changed = false;
    let present: Vec<&systems::System> = systems::SYSTEMS
        .iter()
        .filter(|s| stats.get(s.id).is_some_and(|st| st.count > 0))
        .collect();
    if present.is_empty() {
        ui.label(RichText::new("No ROMs in the library yet.").weak());
        return false;
    }
    let all = selected.is_empty();
    ui.horizontal(|ui| {
        if ui.radio(all, "All systems").clicked() && !all {
            selected.clear();
            changed = true;
        }
        if ui.radio(!all, "Only these:").clicked() && all {
            *selected = present.iter().map(|s| s.id.to_string()).collect();
            changed = true;
        }
    });
    if !all {
        // Grouped by maker (then arcade, computers, engines), A to Z inside
        // each group, so a long list is easy to scan.
        for &group in systems::GROUPS {
            let mut list: Vec<&systems::System> = present
                .iter()
                .copied()
                .filter(|s| s.group() == group)
                .collect();
            if list.is_empty() {
                continue;
            }
            list.sort_by_key(|s| s.display_name().to_lowercase());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(group).strong());
                let ticked = list
                    .iter()
                    .filter(|s| selected.iter().any(|x| x == s.id))
                    .count();
                ui.label(
                    RichText::new(format!("{ticked} of {}", list.len()))
                        .weak()
                        .small(),
                );
                if ticked < list.len() && ui.small_button("All").clicked() {
                    for s in &list {
                        if !selected.iter().any(|x| x == s.id) {
                            selected.push(s.id.to_string());
                        }
                    }
                    changed = true;
                }
                if ticked > 0 && ui.small_button("None").clicked() {
                    selected.retain(|x| !list.iter().any(|s| s.id == x));
                    changed = true;
                }
            });
            ui.indent(group, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    for s in &list {
                        let mut on = selected.iter().any(|x| x == s.id);
                        let n = stats.get(s.id).map(|st| st.count).unwrap_or(0);
                        if ui
                            .checkbox(&mut on, format!("{}  ({n})", s.display_name()))
                            .changed()
                        {
                            if on {
                                selected.push(s.id.to_string());
                            } else {
                                selected.retain(|x| x != s.id);
                            }
                            changed = true;
                        }
                    }
                });
            });
        }
        if selected.is_empty() {
            ui.colored_label(
                warn_color(ui),
                "No systems ticked: switch back to All systems or pick some.",
            );
        }
    }
    changed
}

fn edit_list(ui: &mut Ui, list: &mut Vec<String>, sep: &str, hint: &str, multiline: bool) -> bool {
    let mut text = list.join(sep);
    let resp = if multiline {
        ui.add(
            egui::TextEdit::multiline(&mut text)
                .desired_rows(2)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        )
    } else {
        ui.add(
            egui::TextEdit::singleline(&mut text)
                .hint_text(hint)
                .desired_width(260.0),
        )
    };
    if resp.changed() {
        *list = text.split(sep.trim()).map(String::from).collect();
        if text.is_empty() {
            list.clear();
        }
        return true;
    }
    false
}

/// Editor for a FilterSpec. Returns true when anything changed.
pub fn filter_editor(
    ui: &mut Ui,
    id: &str,
    spec: &mut FilterSpec,
    genres: &[(String, u64)],
    tags: &[(String, u64)],
) -> bool {
    let mut changed = false;

    // Unwanted releases: a preset, with the individual kinds only under Custom.
    section(ui, "Unwanted releases");
    let junk: Vec<String> = DEFAULT_JUNK.iter().map(|s| s.to_string()).collect();
    let is_junk = {
        let mut a = spec.exclude_flags.clone();
        let mut b = junk.clone();
        a.sort();
        b.sort();
        a == b
    };
    let custom_id = ui.make_persistent_id((id, "custom-flags"));
    let mut custom: bool = ui.data_mut(|d| d.get_temp(custom_id)).unwrap_or(false)
        || (!spec.exclude_flags.is_empty() && !is_junk);
    ui.horizontal_wrapped(|ui| {
        if ui
            .radio(!custom && spec.exclude_flags.is_empty(), "Keep everything")
            .clicked()
        {
            spec.exclude_flags.clear();
            custom = false;
            changed = true;
        }
        if ui
            .radio(!custom && is_junk, "Leave out junk (recommended)")
            .on_hover_text(
                "Betas, prototypes, demos, samples, BIOS files, bad dumps, pirate copies…",
            )
            .clicked()
        {
            spec.exclude_flags = junk.clone();
            custom = false;
            changed = true;
        }
        if ui.radio(custom, "Custom…").clicked() {
            custom = true;
        }
    });
    ui.data_mut(|d| d.insert_temp(custom_id, custom));
    if custom {
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 22,
                right: 0,
                top: 4,
                bottom: 4,
            })
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    for f in ALL_FLAGS {
                        let mut on = spec.exclude_flags.iter().any(|x| x == f);
                        if ui.checkbox(&mut on, flag_description(f)).changed() {
                            if on {
                                spec.exclude_flags.push(f.to_string());
                            } else {
                                spec.exclude_flags.retain(|x| x != f);
                            }
                            changed = true;
                        }
                    }
                });
            });
    }

    // One version of each game, with the region order on one line.
    section(ui, "One version of each game");
    changed |= ui
        .checkbox(&mut spec.one_game_one_rom, "Keep only the best version of each game (1G1R)")
        .on_hover_text("Picks by region preference, then verified dumps, then the latest revision. Multi-disc games stay together.")
        .changed();
    if spec.one_game_one_rom {
        let edit_id = ui.make_persistent_id((id, "edit-regions"));
        let mut editing: bool = ui.data_mut(|d| d.get_temp(edit_id)).unwrap_or(false);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Preferred regions:").weak());
            ui.label(spec.region_priority.join(" › "));
            if ui
                .small_button(if editing { "Done" } else { "Edit" })
                .clicked()
            {
                editing = !editing;
            }
        });
        ui.data_mut(|d| d.insert_temp(edit_id, editing));
        if editing {
            let mut swap: Option<(usize, usize)> = None;
            let mut remove: Option<usize> = None;
            let n = spec.region_priority.len();
            egui::Grid::new(format!("{id}-prio"))
                .num_columns(4)
                .spacing([6.0, 2.0])
                .show(ui, |ui| {
                    for (i, r) in spec.region_priority.iter().enumerate() {
                        ui.label(format!("{}. {r}", i + 1));
                        if ui
                            .add_enabled(i > 0, egui::Button::new("⬆").small())
                            .on_hover_text("Prefer more")
                            .clicked()
                        {
                            swap = Some((i, i - 1));
                        }
                        if ui
                            .add_enabled(i + 1 < n, egui::Button::new("⬇").small())
                            .on_hover_text("Prefer less")
                            .clicked()
                        {
                            swap = Some((i, i + 1));
                        }
                        if ui.small_button("×").on_hover_text("Remove").clicked() {
                            remove = Some(i);
                        }
                        ui.end_row();
                    }
                });
            if let Some((a, b)) = swap {
                spec.region_priority.swap(a, b);
                changed = true;
            }
            if let Some(i) = remove {
                spec.region_priority.remove(i);
                changed = true;
            }
            let missing: Vec<&&str> = COMMON_REGIONS
                .iter()
                .filter(|r| !spec.region_priority.iter().any(|x| x == **r))
                .collect();
            if !missing.is_empty() {
                let combo = egui::ComboBox::from_id_salt(format!("{id}-addregion"))
                    .selected_text("Add a region…")
                    .show_ui(ui, |ui| {
                        for r in missing {
                            if ui.selectable_label(false, r.to_string()).clicked() {
                                spec.region_priority.push(r.to_string());
                                changed = true;
                            }
                        }
                    });
                crate::widgets::name_for_screen_readers(&combo.response, "Add a region");
            }
        }
    }

    // Everything else, folded away until wanted.
    let active = [
        spec.only_unplayed,
        !spec.genres.is_empty(),
        !spec.tags.is_empty(),
        !spec.exclude_tags.is_empty(),
        !spec.regions.is_empty(),
        !spec.languages.is_empty(),
        !spec.exclude_titles.is_empty(),
        !spec.include_titles.is_empty(),
    ]
    .iter()
    .filter(|b| **b)
    .count();
    ui.add_space(6.0);
    let title = if active > 0 {
        format!("More filters ({active} on)")
    } else {
        "More filters".to_string()
    };
    egui::CollapsingHeader::new(RichText::new(title).strong())
        .id_salt((id, "more-filters"))
        .default_open(false)
        .show(ui, |ui| {
            changed |= more_filters(ui, id, spec, genres, tags);
        });
    changed
}

/// Played, genres, tags, regions, languages and titles.
fn more_filters(
    ui: &mut Ui,
    id: &str,
    spec: &mut FilterSpec,
    genres: &[(String, u64)],
    tags: &[(String, u64)],
) -> bool {
    let mut changed = false;
    changed |= ui
        .checkbox(&mut spec.only_unplayed, "Only games I haven't played")
        .changed();
    let toggle_list =
        |ui: &mut Ui, list: &mut Vec<String>, items: &[(String, u64)], prefix: &str| {
            let mut ch = false;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                for (name, n) in items {
                    let mut on = list.contains(name);
                    if ui
                        .checkbox(&mut on, format!("{prefix}{name} ({n})"))
                        .changed()
                    {
                        if on {
                            list.push(name.clone());
                        } else {
                            list.retain(|x| x != name);
                        }
                        ch = true;
                    }
                }
            });
            ch
        };
    if !genres.is_empty() {
        ui.label("Only these genres (none ticked = any):");
        changed |= toggle_list(ui, &mut spec.genres, genres, "");
    }
    if !tags.is_empty() {
        ui.label("Only games with one of these tags (none ticked = any):");
        changed |= toggle_list(ui, &mut spec.tags, tags, "#");
        ui.label("Leave out games with these tags:");
        let mut ex = spec.exclude_tags.clone();
        let c = ui
            .push_id(format!("{id}-ex"), |ui| toggle_list(ui, &mut ex, tags, "#"))
            .inner;
        if c {
            spec.exclude_tags = ex;
            changed = true;
        }
    }
    ui.label("Only these regions (none ticked = any):");
    ui.horizontal_wrapped(|ui| {
        for r in COMMON_REGIONS {
            let mut on = spec.regions.iter().any(|x| x == r);
            if ui.checkbox(&mut on, *r).changed() {
                if on {
                    spec.regions.push(r.to_string());
                } else {
                    spec.regions.retain(|x| x != r);
                }
                changed = true;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Only languages:");
        changed |= edit_list(
            ui,
            &mut spec.languages,
            ",",
            "e.g. en, fr  (blank = any)",
            false,
        );
    });
    ui.label("Leave out titles matching (one per line, * wildcards allowed):");
    changed |= edit_list(ui, &mut spec.exclude_titles, "\n", "e.g. *Pinball*", true);
    ui.label("Only include titles matching (blank = everything):");
    changed |= edit_list(ui, &mut spec.include_titles, "\n", "e.g. Pokemon*", true);
    changed
}

/// One control for choosing a folder: type or paste a path and press the
/// action button (or Enter), or Browse for it. Returns the chosen folder.
pub fn folder_field(
    ui: &mut Ui,
    id: &str,
    start: Option<&std::path::Path>,
    dialog_title: &str,
    action: &str,
) -> Option<std::path::PathBuf> {
    folder_field_styled(ui, id, start, dialog_title, action, false)
}

/// [`folder_field`] whose action button is the screen's main button.
pub fn folder_field_primary(
    ui: &mut Ui,
    id: &str,
    start: Option<&std::path::Path>,
    dialog_title: &str,
    action: &str,
) -> Option<std::path::PathBuf> {
    folder_field_styled(ui, id, start, dialog_title, action, true)
}

fn folder_field_styled(
    ui: &mut Ui,
    id: &str,
    start: Option<&std::path::Path>,
    dialog_title: &str,
    action: &str,
    primary: bool,
) -> Option<std::path::PathBuf> {
    let key = egui::Id::unique(("folder-field", id));
    let mut text: String = ui.data_mut(|d| d.get_temp(key).unwrap_or_default());
    let mut out = None;
    ui.horizontal(|ui| {
        let resp = ui.add(
            egui::TextEdit::singleline(&mut text)
                .hint_text("Folder path")
                .desired_width(300.0),
        );
        if ui.button("Browse…").clicked() {
            let mut dlg = rfd::FileDialog::new().set_title(dialog_title);
            if let Some(s) = start {
                dlg = dlg.set_directory(s);
            }
            out = dlg.pick_folder();
        }
        let typed = !text.trim().is_empty();
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let go = if primary {
            primary_button(ui, typed, action)
        } else {
            ui.add_enabled(typed, egui::Button::new(action))
        }
        .on_disabled_hover_text("Type a folder path or choose one with Browse… first");
        if (go.clicked() || enter) && typed {
            out = Some(std::path::PathBuf::from(text.trim()));
        }
    });
    if out.is_some() {
        text.clear();
    }
    ui.data_mut(|d| d.insert_temp(key, text));
    out
}

// ------------------------------------------------------------------ devices

use tabularium_core::compat::{self, Device, Rating};

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

/// Choose a handheld by name: the person's own first, then every known
/// device by brand, with a search box. Returns true if the choice changed.
pub fn device_picker(
    ui: &mut Ui,
    id: &str,
    value: &mut Option<String>,
    mine: &[String],
    none_label: &str,
) -> bool {
    let current = value.as_deref().and_then(compat::device);
    let text = current
        .map(|d| d.label())
        .unwrap_or_else(|| none_label.to_string());
    let search_id = ui.make_persistent_id((id, "device-search"));
    let mut changed = false;
    let combo = egui::ComboBox::from_id_salt(id)
        .selected_text(text)
        // Narrower where space is short, such as the game details panel.
        .width(ui.available_width().clamp(160.0, 280.0))
        .height(420.0)
        .show_ui(ui, |ui| {
            let mut q: String = ui.data_mut(|d| d.get_temp(search_id).unwrap_or_default());
            ui.add(
                egui::TextEdit::singleline(&mut q)
                    .hint_text("Search, e.g. rg35xx or flip")
                    .desired_width(250.0),
            );
            ui.data_mut(|d| d.insert_temp(search_id, q.clone()));
            let qn = norm(&q);
            let hit = |d: &Device| {
                qn.is_empty() || norm(&d.label()).contains(&qn) || norm(d.chip().name).contains(&qn)
            };
            let cur = value.clone();
            let mut pick: Option<Option<String>> = None;
            let option = |ui: &mut Ui, d: &'static Device| -> bool {
                let on = cur.as_deref() == Some(d.id);
                ui.selectable_label(on, d.label())
                    .on_hover_text(format!("{} · {}", d.chip().name, d.chip().summary))
                    .clicked()
                    && !on
            };
            if qn.is_empty() && ui.selectable_label(cur.is_none(), none_label).clicked() {
                pick = Some(None);
            }
            let own: Vec<&'static Device> = mine
                .iter()
                .filter_map(|m| compat::device(m))
                .filter(|d| hit(d))
                .collect();
            if !own.is_empty() {
                ui.label(RichText::new("Your handhelds").weak().small());
                for d in own {
                    if option(ui, d) {
                        pick = Some(Some(d.id.to_string()));
                    }
                }
                ui.separator();
            }
            // One heading per brand, even where the list keeps a brand's
            // models apart by chip; unbranded devices go last under "Other".
            let mut brands: Vec<&str> = Vec::new();
            for d in compat::DEVICES.iter().filter(|d| hit(d)) {
                if !brands.contains(&d.brand) {
                    brands.push(d.brand);
                }
            }
            if let Some(i) = brands.iter().position(|b| b.is_empty()) {
                let other = brands.remove(i);
                brands.push(other);
            }
            for b in brands {
                let heading = if b.is_empty() { "Other" } else { b };
                ui.label(RichText::new(heading).weak().small());
                for d in compat::DEVICES.iter().filter(|d| d.brand == b && hit(d)) {
                    if option(ui, d) {
                        pick = Some(Some(d.id.to_string()));
                    }
                }
            }
            if let Some(p) = pick {
                changed = p != *value;
                *value = p;
            }
        });
    crate::widgets::name_for_screen_readers(&combo.response, "Device");
    changed
}

/// A chip's name, with the person's own device(s) that use it.
pub fn chip_label(chip: &str, mine: &[String]) -> String {
    let name = compat::chip(chip).map(|c| c.name).unwrap_or(chip);
    let own: Vec<&str> = mine
        .iter()
        .filter_map(|m| compat::device(m))
        .filter(|d| d.chip == chip)
        .map(|d| d.name)
        .collect();
    if own.is_empty() {
        name.to_string()
    } else {
        format!("{name} ({})", own.join(", "))
    }
}

pub fn rating_color(r: Rating) -> Color32 {
    match r {
        Rating::Playable => Color32::from_rgb(0x3f, 0xae, 0x5a),
        Rating::Slowdown => Color32::from_rgb(0xe0, 0xa0, 0x20),
        Rating::NotCompatible => Color32::from_rgb(0xd9, 0x44, 0x3a),
    }
}

/// A small coloured label for a rating.
pub fn rating_chip(ui: &mut Ui, r: Rating) -> egui::Response {
    let col = rating_color(r);
    egui::Frame::new()
        .fill(col.gamma_multiply(0.22))
        .stroke(egui::Stroke::new(1.0, col))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(r.label()).color(col).small())
        })
        .response
}

/// The widest a right-hand panel may get: wide content (long paths, long
/// rows) used to push it over the whole window, snapping back after a drag.
/// The page's main area always keeps at least this much room.
pub fn side_panel_max(ui: &Ui) -> f32 {
    (ui.available_width() - 360.0).max(260.0)
}

/// A `file://` link to a local file that egui's image loader can open.
/// On Windows it must be `file:///C:/...` (or `file://server/share/...` for a
/// network path): `file://C:\...` was taken for a server named "C:", so
/// no artwork showed, only a broken-image sign.
pub fn file_uri(p: &std::path::Path) -> String {
    let s = p.to_string_lossy();
    if cfg!(windows) {
        let s = s.replace('\\', "/");
        // Long-path forms: //?/C:/... and //?/UNC/server/share/...
        let s = if let Some(rest) = s.strip_prefix("//?/UNC/") {
            format!("//{rest}")
        } else if let Some(rest) = s.strip_prefix("//?/") {
            rest.to_string()
        } else {
            s
        };
        match s.strip_prefix("//") {
            Some(unc) => format!("file://{unc}"),
            None => format!("file:///{s}"),
        }
    } else {
        format!("file://{s}")
    }
}

/// Give a widget a name for screen readers when it has no visible label,
/// like a drop-down that only shows its current choice.
pub fn name_for_screen_readers(resp: &egui::Response, name: &str) {
    resp.ctx
        .accesskit_node_builder(resp.id, |n| n.set_label(name));
}

#[cfg(test)]
mod uri_tests {
    use super::file_uri;
    use std::path::Path;

    #[test]
    #[cfg(windows)]
    fn windows_paths() {
        assert_eq!(
            file_uri(Path::new(
                r"C:\Games\ROM Library\media\gb\boxart\Tetris.png"
            )),
            "file:///C:/Games/ROM Library/media/gb/boxart/Tetris.png"
        );
        assert_eq!(
            file_uri(Path::new(r"\\nas\roms\media\a.png")),
            "file://nas/roms/media/a.png"
        );
        assert_eq!(
            file_uri(Path::new(r"\\?\D:\lib\a.png")),
            "file:///D:/lib/a.png"
        );
    }

    #[test]
    #[cfg(not(windows))]
    fn unix_paths() {
        assert_eq!(
            file_uri(Path::new("/home/me/ROM Library/a.png")),
            "file:///home/me/ROM Library/a.png"
        );
    }
}
