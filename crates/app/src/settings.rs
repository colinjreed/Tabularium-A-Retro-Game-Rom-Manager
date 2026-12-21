//! Settings persisted between runs (via eframe's storage).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tabularium_core::scrapers::screenscraper::Credentials;

pub const KEY: &str = "rom-manager-settings";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub library: Option<PathBuf>,
    pub recent_libraries: Vec<PathBuf>,
    pub screenscraper: Credentials,
    /// Save ScreenScraper passwords in the settings file.
    pub remember_passwords: bool,
    /// libretro fuzzy-match strictness, 0.5..1.0.
    pub match_cutoff: f64,
    pub last_card_folder: Option<PathBuf>,
    /// Show Super Famicom / Mega Drive style names instead of US ones.
    pub system_names: tabularium_core::systems::NameRegion,
    pub theme: crate::themes::ThemeId,
    /// Screen effects, usable with any theme.
    pub crt_effect: bool,
    pub lcd_effect: bool,
    /// Blinking cursors, CRT roll and HUD sweeps.
    pub animations: bool,
    /// The theme's start-up screen.
    pub boot_screen: bool,
    /// The handhelds this person has (device ids), listed first wherever a
    /// device is chosen.
    pub my_devices: Vec<String>,
    /// RetroAchievements web API key (kept like the passwords).
    pub retroachievements_key: String,
    /// The sidebar is collapsed to a strip of icons.
    pub nav_collapsed: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            library: None,
            recent_libraries: vec![],
            screenscraper: Credentials::default(),
            remember_passwords: false,
            match_cutoff: 0.92,
            last_card_folder: None,
            system_names: Default::default(),
            theme: Default::default(),
            crt_effect: false,
            lcd_effect: false,
            animations: true,
            boot_screen: true,
            my_devices: vec![],
            retroachievements_key: String::new(),
            nav_collapsed: false,
        }
    }
}

impl Settings {
    pub fn load(storage: Option<&dyn eframe::Storage>) -> Settings {
        storage
            .and_then(|s| eframe::get_value(s, KEY))
            .unwrap_or_default()
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        let mut copy = self.clone();
        if !copy.remember_passwords {
            copy.screenscraper.password.clear();
            copy.screenscraper.dev_password.clear();
            copy.retroachievements_key.clear();
        }
        eframe::set_value(storage, KEY, &copy);
    }

    /// The RetroAchievements API key: from Settings, else the
    /// RETROACHIEVEMENTS_API_KEY environment variable.
    pub fn ra_key(&self) -> String {
        let k = self.retroachievements_key.trim();
        if !k.is_empty() {
            return k.to_string();
        }
        std::env::var("RETROACHIEVEMENTS_API_KEY").unwrap_or_default()
    }

    pub fn remember_library(&mut self, path: PathBuf) {
        self.recent_libraries.retain(|p| p != &path);
        self.recent_libraries.insert(0, path.clone());
        self.recent_libraries.truncate(8);
        self.library = Some(path);
    }
}
