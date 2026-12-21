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
    /// Choices on the pages, kept for next time.
    pub artwork: ArtworkChoices,
    pub import: ImportChoices,
    pub copy: CopyChoices,
    pub tidy: TidyChoices,
}

/// Artwork page: where to look and what to fetch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtworkChoices {
    pub libretro: bool,
    pub screenscraper: bool,
    pub screenscraper_first: bool,
    pub kinds: Vec<String>,
    pub stand_ins: bool,
    pub retry_stand_ins: bool,
}

impl Default for ArtworkChoices {
    fn default() -> Self {
        ArtworkChoices {
            libretro: true,
            screenscraper: false,
            screenscraper_first: true,
            kinds: vec!["boxart".into()],
            stand_ins: true,
            retry_stand_ins: false,
        }
    }
}

/// Import page ticks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImportChoices {
    pub move_files: bool,
    pub keep_unknown: bool,
    pub official_names: bool,
    pub strip_numbers: bool,
}

impl Default for ImportChoices {
    fn default() -> Self {
        ImportChoices {
            move_files: false,
            keep_unknown: false,
            official_names: true,
            strip_numbers: true,
        }
    }
}

/// Copying to a card. "Try it first" and "ignore free space" aren't kept:
/// they're for one copy at a time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CopyChoices {
    pub sync: bool,
    pub art: bool,
    pub bios: bool,
    pub read_history: bool,
    pub backup_saves: bool,
}

impl Default for CopyChoices {
    fn default() -> Self {
        let d = tabularium_core::collection::ExportOptions::default();
        CopyChoices {
            sync: d.sync,
            art: d.art,
            bios: d.bios,
            read_history: d.read_history,
            backup_saves: d.backup_saves,
        }
    }
}

/// Tidy up's rules.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TidyChoices {
    pub spec: tabularium_core::filters::FilterSpec,
    pub systems: Vec<String>,
    pub chd_skip: std::collections::BTreeSet<String>,
}

/// Settings that matter most, read on their own when something else in
/// the saved settings can't be (say, from a newer version), so that one
/// bad value doesn't lose the library and devices too.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Essentials {
    library: Option<PathBuf>,
    recent_libraries: Vec<PathBuf>,
    last_card_folder: Option<PathBuf>,
    my_devices: Vec<String>,
    remember_passwords: bool,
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
            artwork: Default::default(),
            import: Default::default(),
            copy: Default::default(),
            tidy: Default::default(),
        }
    }
}

impl Settings {
    pub fn load(storage: Option<&dyn eframe::Storage>) -> Settings {
        let Some(storage) = storage else {
            return Settings::default();
        };
        if let Some(s) = eframe::get_value(storage, KEY) {
            return s;
        }
        // Something couldn't be read: keep what can be.
        let e: Essentials = eframe::get_value(storage, KEY).unwrap_or_default();
        Settings {
            library: e.library,
            recent_libraries: e.recent_libraries,
            last_card_folder: e.last_card_folder,
            my_devices: e.my_devices,
            remember_passwords: e.remember_passwords,
            ..Settings::default()
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Store(HashMap<String, String>);

    impl eframe::Storage for Store {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.to_string(), value);
        }
        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }
        fn flush(&mut self) {}
    }

    fn saved() -> (Store, Settings) {
        let mut s = Settings::default();
        s.remember_library("/games/library".into());
        s.my_devices = vec!["rg35xx".into()];
        s.theme = crate::themes::ThemeId::GameBoy;
        s.artwork.screenscraper = true;
        let mut store = Store::default();
        s.save(&mut store);
        (store, s)
    }

    fn edit(store: &mut Store, from: &str, to: &str) {
        let text = store.0.get(KEY).unwrap().clone();
        assert!(text.contains(from), "{text}");
        store.0.insert(KEY.into(), text.replacen(from, to, 1));
    }

    #[test]
    fn choices_are_kept() {
        let (store, s) = saved();
        let back = Settings::load(Some(&store));
        assert!(back.artwork.screenscraper);
        assert_eq!(back.library, s.library);
    }

    /// A theme this version doesn't know falls back to the standard one,
    /// and the rest is kept.
    #[test]
    fn unknown_theme_falls_back() {
        let (mut store, s) = saved();
        edit(&mut store, "GameBoy", "SomeFutureTheme");
        let back = Settings::load(Some(&store));
        assert_eq!(back.theme, crate::themes::ThemeId::Standard);
        assert_eq!(back.library, s.library);
        assert!(back.artwork.screenscraper);
    }

    /// A value that can't be read at all still leaves the library, recent
    /// libraries and devices.
    #[test]
    fn one_bad_value_keeps_the_library() {
        let (mut store, s) = saved();
        edit(&mut store, "match_cutoff:0.92", "match_cutoff:\"high\"");
        let back = Settings::load(Some(&store));
        assert_eq!(back.library, s.library);
        assert_eq!(back.recent_libraries, s.recent_libraries);
        assert_eq!(back.my_devices, s.my_devices);
    }
}
