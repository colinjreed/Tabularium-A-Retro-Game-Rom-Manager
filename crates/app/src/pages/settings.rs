use crate::app::RomApp;
use crate::widgets::{card, page_title, section};
use egui::{RichText, Ui};
use tabularium_core::library::Library;

const REPO: &str = "https://github.com/colinjreed/Tabularium-A-Retro-Game-Rom-Manager";

impl RomApp {
    pub fn settings_page(&mut self, ui: &mut Ui) {
        page_title(ui, "Settings", "");
        let id = egui::Id::unique("settings-tab");
        let mut tab: u8 = ui.data_mut(|d| d.get_persisted(id)).unwrap_or(0);
        ui.horizontal(|ui| {
            for (i, label) in ["Appearance", "Handhelds", "Artwork", "Library", "About"]
                .iter()
                .enumerate()
            {
                let r = ui.add_sized(
                    [120.0, 30.0],
                    egui::Button::selectable(
                        tab == i as u8,
                        RichText::new(*label).size(crate::themes::fs(15.0)),
                    ),
                );
                if r.clicked() {
                    tab = i as u8;
                }
            }
        });
        ui.data_mut(|d| d.insert_persisted(id, tab));
        ui.separator();
        ui.add_space(4.0);
        match tab {
            0 => self.appearance_settings(ui),
            1 => self.handheld_settings(ui),
            2 => {
                self.artwork_settings(ui);
                ui.add_space(10.0);
                self.matching_settings(ui);
                ui.add_space(10.0);
                card(ui, |ui| {
                    egui::CollapsingHeader::new(RichText::new("ScreenScraper account").strong())
                        .default_open(!self.settings.screenscraper.user.is_empty())
                        .show(ui, |ui| self.screenscraper_settings(ui));
                });
            }
            3 => {
                self.library_settings(ui);
                ui.add_space(10.0);
                self.retroachievements_settings(ui);
                ui.add_space(10.0);
                self.name_settings(ui);
            }
            _ => self.about(ui),
        }
    }

    /// Where the library is.
    fn library_settings(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            section(ui, "Library");
            match &self.lib {
                Some(l) => {
                    ui.label(l.root.display().to_string());
                }
                None => {
                    ui.label(RichText::new("No library open.").weak());
                }
            }
            ui.horizontal(|ui| {
                if ui.button("Open another library…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        if Library::is_library(&p) {
                            self.open_library(p);
                        } else {
                            self.notify_err(format!("{} isn't a Tabularium library.", p.display()));
                        }
                    }
                }
                if self.lib.is_some() && ui.button("Close library").clicked() {
                    self.lib = None;
                    self.settings.library = None;
                    self.data = Default::default();
                }
                if let Some(root) = self.library_root() {
                    if ui.button("Open library folder").clicked() {
                        let _ = open::that(root);
                    }
                }
            });
        });
    }

    /// RetroAchievements API key.
    fn retroachievements_settings(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            section(ui, "RetroAchievements");
            ui.horizontal_wrapped(|ui| {
                ui.label("See which of your games earn achievements on");
                ui.hyperlink_to("RetroAchievements.org", "https://retroachievements.org");
                ui.label(
                    "and which would with another version. It needs your free account's web API \
                     key, found under",
                );
                ui.hyperlink_to(
                    "Settings > Authentication",
                    tabularium_core::retroachievements::KEY_URL,
                );
                ui.label("on the site.");
            });
            ui.horizontal(|ui| {
                let l = ui.label("Web API key");
                ui.add(
                    egui::TextEdit::singleline(&mut self.settings.retroachievements_key)
                        .password(true)
                        .desired_width(260.0),
                )
                .labelled_by(l.id);
                let ready = !self.settings.ra_key().is_empty() && self.lib.is_some();
                if ui
                    .add_enabled(ready && !self.busy(), egui::Button::new("Check library"))
                    .clicked()
                {
                    self.start_ra_check(ui.ctx());
                }
            });
            ui.checkbox(
                &mut self.settings.remember_passwords,
                "Remember passwords and keys on this computer",
            );
            ui.label(
                RichText::new(
                    "Game lists are downloaded once a week per system; your files never leave \
                     this computer. The RETROACHIEVEMENTS_API_KEY environment variable also works.",
                )
                .weak()
                .small(),
            );
        });
    }

    /// ScreenScraper login.
    fn screenscraper_settings(&mut self, ui: &mut Ui) {
        let builtin =
            tabularium_core::scrapers::screenscraper::Credentials::builtin_dev().is_some();
        ui.horizontal_wrapped(|ui| {
            ui.label("Artwork from");
            ui.hyperlink_to("ScreenScraper.fr", "https://www.screenscraper.fr");
            ui.label(if builtin {
                "needs a free account there; your own daily quota applies."
            } else {
                "needs your account plus developer credentials, which can be requested on the \
                     ScreenScraper forum."
            });
        });
        let c = &mut self.settings.screenscraper;
        egui::Grid::new("ss")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                let l = ui.label("Username");
                ui.text_edit_singleline(&mut c.user).labelled_by(l.id);
                ui.end_row();
                let l = ui.label("Password");
                ui.add(egui::TextEdit::singleline(&mut c.password).password(true))
                    .labelled_by(l.id);
                ui.end_row();
                if !builtin {
                    let l = ui.label("Developer ID");
                    ui.text_edit_singleline(&mut c.dev_id).labelled_by(l.id);
                    ui.end_row();
                    let l = ui.label("Developer password");
                    ui.add(egui::TextEdit::singleline(&mut c.dev_password).password(true))
                        .labelled_by(l.id);
                    ui.end_row();
                }
            });
        ui.checkbox(
            &mut self.settings.remember_passwords,
            "Remember passwords on this computer",
        );
        ui.label(RichText::new(
                "Passwords are stored unencrypted in this app's settings file when remembered. Otherwise \
                 they're kept until you quit. The SCREENSCRAPER_USER / _PASSWORD / _DEVID / _DEVPASSWORD \
                 environment variables also work.",
            ).weak().small());
    }

    /// The person's own handhelds.
    fn handheld_settings(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            section(ui, "My handhelds");
            ui.label(
                RichText::new(
                    "The devices you build SD cards for. They're listed first whenever you choose \
                     a device, and their names show next to compatibility ratings.",
                )
                .weak(),
            );
            let mut remove = None;
            for (i, id) in self.settings.my_devices.iter().enumerate() {
                if let Some(d) = tabularium_core::compat::device(id) {
                    ui.horizontal(|ui| {
                        if ui.small_button("×").on_hover_text("Remove").clicked() {
                            remove = Some(i);
                        }
                        ui.label(RichText::new(d.label()).strong());
                        ui.label(RichText::new(d.chip().name).weak());
                    });
                }
            }
            if let Some(i) = remove {
                self.settings.my_devices.remove(i);
            }
            let mut add = None;
            ui.horizontal(|ui| {
                ui.label("Add:");
                crate::widgets::device_picker(
                    ui,
                    "add-my-device",
                    &mut add,
                    &[],
                    "Choose a device…",
                );
            });
            if let Some(id) = add {
                if !self.settings.my_devices.contains(&id) {
                    self.settings.my_devices.push(id);
                }
            }
        });
    }

    /// US / European / Japanese system names.
    fn name_settings(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            section(ui, "System names");
            use tabularium_core::systems::{set_name_region, NameRegion};
            for (r, label) in [
                (
                    NameRegion::Us,
                    "North America: Super Nintendo, Genesis, TurboGrafx-16",
                ),
                (
                    NameRegion::Europe,
                    "Europe: Super Nintendo, Mega Drive, PC Engine",
                ),
                (
                    NameRegion::Japan,
                    "Japan: Super Famicom, Mega Drive, PC Engine, Mark III",
                ),
            ] {
                if ui
                    .radio_value(&mut self.settings.system_names, r, label)
                    .changed()
                {
                    set_name_region(r);
                    self.view.invalidate();
                }
            }
            ui.label(RichText::new("Only changes the names shown here; folder names on SD cards follow each firmware.").weak());
        });
    }

    /// How strictly libretro art is matched by name.
    fn matching_settings(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            section(ui, "libretro artwork matching");
            ui.add(
                egui::Slider::new(&mut self.settings.match_cutoff, 0.70..=1.0).text("strictness"),
            );
            ui.label(RichText::new(
                "Lower finds art for more oddly named ROMs, but risks picking the wrong game's art. 0.92 is a safe default.",
            ).weak());
        });
    }

    /// Version, licence and credits.
    fn about(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            section(
                ui,
                &format!("About Tabularium {}", env!("CARGO_PKG_VERSION")),
            );
            ui.horizontal_wrapped(|ui| {
                ui.label("Free software under the");
                ui.hyperlink_to(
                    "GNU General Public License v3",
                    "https://www.gnu.org/licenses/gpl-3.0.html",
                );
                ui.label("or later. Source code:");
                ui.hyperlink_to("GitHub", REPO);
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Thanks to").strong());
            for (name, url, what) in [
                (
                    "ScreenScraper.fr",
                    "https://www.screenscraper.fr",
                    "artwork and game data",
                ),
                (
                    "libretro",
                    "https://github.com/libretro",
                    "thumbnails, game databases and genres",
                ),
                ("No-Intro", "https://no-intro.org", "official game names"),
                (
                    "RetroAchievements",
                    "https://retroachievements.org",
                    "achievement lists, and rcheevos for how games are recognised (MIT)",
                ),
                (
                    "Google Fonts",
                    "https://fonts.google.com",
                    "the theme fonts (SIL Open Font License)",
                ),
            ] {
                ui.horizontal_wrapped(|ui| {
                    ui.hyperlink_to(name, url);
                    ui.label(RichText::new(format!("for {what}")).weak());
                });
            }
            ui.label(
                RichText::new(
                    "The licenses of the open-source libraries Tabularium is built with are in the \
                     'licenses' folder that comes with the download.",
                )
                .weak()
                .small(),
            );
        });
    }
}
