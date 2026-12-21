//! ScreenScraper.fr: matched by file hash, needs an account.
//!
//! ScreenScraper identifies games by CRC/size/filename, so it finds art for
//! badly named ROMs and arcade sets that libretro's name matching misses, and
//! offers "mix" images and wheels/logos. Its API needs developer credentials
//! (requested from ScreenScraper for this program) plus your user account,
//! which sets the daily quota.

use super::{ScrapeError, Scraper};
use crate::http::{Fetcher, HttpError};
use crate::library::Rom;
use crate::systems::System;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const API: &str = "https://api.screenscraper.fr/api2/jeuInfos.php";
const REGION_ORDER: &[&str] = &["us", "wor", "eu", "uk", "ss", "jp", "cus"];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Credentials {
    pub dev_id: String,
    pub dev_password: String,
    pub user: String,
    pub password: String,
}

impl Credentials {
    /// Fill blanks from SCREENSCRAPER_* environment variables.
    pub fn with_env_fallback(mut self) -> Self {
        let env = |k: &str| std::env::var(k).unwrap_or_default();
        if self.dev_id.is_empty() {
            self.dev_id = env("SCREENSCRAPER_DEVID")
        }
        if self.dev_password.is_empty() {
            self.dev_password = env("SCREENSCRAPER_DEVPASSWORD")
        }
        if self.user.is_empty() {
            self.user = env("SCREENSCRAPER_USER")
        }
        if self.password.is_empty() {
            self.password = env("SCREENSCRAPER_PASSWORD")
        }
        self
    }

    /// Developer credentials built into this copy of Tabularium, if any.
    ///
    /// Release downloads get them from the `SCREENSCRAPER_DEVID` and
    /// `SCREENSCRAPER_DEVPASSWORD` secrets at build time; they are never in
    /// the source code. Builds without them ask for credentials in Settings.
    pub fn builtin_dev() -> Option<(&'static str, &'static str)> {
        match (
            option_env!("SCREENSCRAPER_DEVID"),
            option_env!("SCREENSCRAPER_DEVPASSWORD"),
        ) {
            (Some(id), Some(pw)) if !id.is_empty() && !pw.is_empty() => Some((id, pw)),
            _ => None,
        }
    }

    pub fn has_dev(&self) -> bool {
        (!self.dev_id.is_empty() && !self.dev_password.is_empty()) || Self::builtin_dev().is_some()
    }

    /// These credentials with the built-in developer ones filled in where the
    /// user hasn't given their own.
    fn effective(mut self) -> Self {
        if self.dev_id.is_empty() || self.dev_password.is_empty() {
            if let Some((id, pw)) = Self::builtin_dev() {
                self.dev_id = id.to_string();
                self.dev_password = pw.to_string();
            }
        }
        self
    }
}

pub fn media_types(kind: &str) -> &'static [&'static str] {
    match kind {
        "boxart" => &["box-2D"],
        "snap" => &["ss"],
        "title" => &["sstitle"],
        "mix" => &["mixrbv2", "mixrbv1"],
        "wheel" => &["wheel", "wheel-hd"],
        _ => &[],
    }
}

/// Images to use, best first, when a game has no box cover.
pub const STAND_INS: &[&str] = &["flyer", "mixrbv2", "mixrbv1", "sstitle", "ss"];

pub fn pick_media(medias: &[serde_json::Value], kind: &str) -> Option<String> {
    pick_media_of(medias, media_types(kind)).map(|(_, u)| u)
}

/// The first of `types` the game has (in the preferred region), with its type.
pub fn pick_media_of(
    medias: &[serde_json::Value],
    types: &[&'static str],
) -> Option<(&'static str, String)> {
    for t in types {
        let best = medias
            .iter()
            .filter(|m| m["type"].as_str() == Some(t) && m["url"].as_str().is_some())
            .min_by_key(|m| {
                let r = m["region"].as_str().unwrap_or("");
                REGION_ORDER
                    .iter()
                    .position(|x| *x == r)
                    .unwrap_or(REGION_ORDER.len())
            });
        if let Some(m) = best {
            return m["url"].as_str().map(|u| (*t, u.to_string()));
        }
    }
    None
}

fn enc(s: &str) -> String {
    utf8_percent_encode(s, NON_ALPHANUMERIC).to_string()
}

pub struct ScreenScraper {
    creds: Credentials,
    fetch: Fetcher,
    min_interval: Duration,
    last: Option<Instant>,
    games: HashMap<i64, Option<serde_json::Value>>,
    /// Games whose lookup failed this run, with why: not asked again for
    /// each kind of image, which would use up the daily allowance.
    failed: HashMap<i64, String>,
}

impl ScreenScraper {
    pub fn new(creds: Credentials, fetch: Fetcher) -> Result<Self, String> {
        let creds = creds.effective();
        if !creds.has_dev() {
            return Err(
                "ScreenScraper needs developer credentials (Dev ID and Dev password) in \
                        Settings, or SCREENSCRAPER_DEVID / SCREENSCRAPER_DEVPASSWORD."
                    .into(),
            );
        }
        Ok(ScreenScraper {
            creds,
            fetch,
            min_interval: Duration::from_millis(1100),
            last: None,
            games: HashMap::new(),
            failed: HashMap::new(),
        })
    }

    pub fn with_interval(mut self, d: Duration) -> Self {
        self.min_interval = d;
        self
    }

    pub fn query_url(&self, rom: &Rom, system: &System) -> String {
        let mut q = vec![
            ("devid", self.creds.dev_id.clone()),
            ("devpassword", self.creds.dev_password.clone()),
            ("softname", "tabularium".into()),
            ("output", "json".into()),
            ("ssid", self.creds.user.clone()),
            ("sspassword", self.creds.password.clone()),
            ("romtype", "rom".into()),
            ("romnom", rom.file_name().to_string()),
        ];
        if let Some(id) = system.screenscraper_id {
            q.push(("systemeid", id.to_string()));
        }
        if let Some(c) = &rom.crc {
            q.push(("crc", c.to_uppercase()));
        }
        if let Some(s) = rom.content_size {
            q.push(("romtaille", s.to_string()));
        }
        let qs: Vec<String> = q.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect();
        format!("{API}?{}", qs.join("&"))
    }

    fn game(
        &mut self,
        rom: &Rom,
        system: &System,
    ) -> Result<Option<serde_json::Value>, ScrapeError> {
        if let Some(g) = self.games.get(&rom.id) {
            return Ok(g.clone());
        }
        if let Some(why) = self.failed.get(&rom.id) {
            return Err(ScrapeError::Skip(why.clone()));
        }
        if let Some(last) = self.last {
            let wait = self.min_interval.saturating_sub(last.elapsed());
            std::thread::sleep(wait);
        }
        self.last = Some(Instant::now());
        let body = match (self.fetch)(&self.query_url(rom, system)) {
            Ok(b) => b,
            Err(HttpError::Status(c @ (401 | 403))) => {
                return Err(ScrapeError::Fatal(format!(
                    "ScreenScraper refused the credentials (HTTP {c})."
                )))
            }
            Err(HttpError::Status(c @ (423 | 426 | 429 | 430 | 431))) => {
                return Err(ScrapeError::Fatal(format!(
                    "ScreenScraper quota or availability problem (HTTP {c}); try again later."
                )))
            }
            Err(e) => {
                self.failed.insert(rom.id, e.to_string());
                return Err(ScrapeError::Skip(e.to_string()));
            }
        };
        // "Not found" is answered with plain text, which isn't JSON.
        let game = body
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .map(|v| v["response"]["jeu"].clone())
            .filter(|g| !g.is_null());
        self.games.insert(rom.id, game.clone());
        Ok(game)
    }
}

impl Scraper for ScreenScraper {
    fn name(&self) -> &'static str {
        "screenscraper"
    }

    fn kinds(&self) -> &'static [&'static str] {
        &["boxart", "snap", "title", "mix", "wheel"]
    }

    fn fetch(
        &mut self,
        rom: &Rom,
        system: &System,
        kind: &str,
    ) -> Result<Option<Vec<u8>>, ScrapeError> {
        let Some(game) = self.game(rom, system)? else {
            return Ok(None);
        };
        let medias = game["medias"].as_array().cloned().unwrap_or_default();
        let Some(url) = pick_media(&medias, kind) else {
            return Ok(None);
        };
        picture((self.fetch)(&url))
    }

    fn genre(&self, rom: &Rom) -> Option<String> {
        game_genre(self.games.get(&rom.id)?.as_ref()?)
    }

    fn stand_in_cover(
        &mut self,
        rom: &Rom,
        system: &System,
    ) -> Result<Option<(Vec<u8>, &'static str)>, ScrapeError> {
        // Usually already looked up for the cover, so this costs no quota.
        let Some(game) = self.game(rom, system)? else {
            return Ok(None);
        };
        let medias = game["medias"].as_array().cloned().unwrap_or_default();
        let Some((t, url)) = pick_media_of(&medias, STAND_INS) else {
            return Ok(None);
        };
        let what = match t {
            "flyer" => "flyer",
            "sstitle" => "title screen",
            "ss" => "screenshot",
            _ => "mix image",
        };
        Ok(picture((self.fetch)(&url))?.map(|d| (d, what)))
    }
}

/// A downloaded image, refused if what came back isn't a picture (an error
/// page, say), so it isn't saved as the game's art and is tried again later.
fn picture(got: Result<Option<Vec<u8>>, HttpError>) -> Result<Option<Vec<u8>>, ScrapeError> {
    match got.map_err(|e| ScrapeError::Skip(e.to_string()))? {
        Some(d) if !super::is_image(&d) => Err(ScrapeError::Skip(
            "ScreenScraper sent something that isn't a picture".into(),
        )),
        other => Ok(other),
    }
}

/// The main genre of a ScreenScraper game, in English if it has it.
pub fn game_genre(game: &serde_json::Value) -> Option<String> {
    let genres = game["genres"].as_array()?;
    let main = genres
        .iter()
        .find(|g| g["principale"].as_str() == Some("1"))
        .or_else(|| genres.first())?;
    let names = main["noms"].as_array()?;
    names
        .iter()
        .find(|n| n["langue"].as_str() == Some("en"))
        .or_else(|| names.first())
        .and_then(|n| n["text"].as_str())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stand_ins_prefer_a_flyer_to_a_screenshot() {
        let m = serde_json::json!([
            {"type": "ss", "region": "wor", "url": "https://x/ss.png"},
            {"type": "flyer", "region": "jp", "url": "https://x/flyer.png"},
        ]);
        let m = m.as_array().unwrap();
        assert_eq!(pick_media(m, "boxart"), None);
        assert_eq!(
            pick_media_of(m, STAND_INS),
            Some(("flyer", "https://x/flyer.png".to_string()))
        );
    }

    #[test]
    fn genre_from_game() {
        let g = serde_json::json!({"genres": [
            {"principale": "0", "noms": [{"langue": "en", "text": "Shooter"}]},
            {"principale": "1", "noms": [{"langue": "fr", "text": "Plates-formes"}, {"langue": "en", "text": "Platform"}]}
        ]});
        assert_eq!(game_genre(&g).as_deref(), Some("Platform"));
        assert_eq!(game_genre(&serde_json::json!({})), None);
    }
}
