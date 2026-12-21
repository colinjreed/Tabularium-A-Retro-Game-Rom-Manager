//! Artwork scrapers.

pub mod libretro;
pub mod screenscraper;

use crate::library::Rom;
use crate::systems::System;

pub const ART_KINDS: &[&str] = &["boxart", "snap", "title", "mix", "wheel"];

pub fn art_kind_label(kind: &str) -> &'static str {
    match kind {
        "boxart" => "Box art",
        "snap" => "Screenshot",
        "title" => "Title screen",
        "mix" => "Mix image",
        "wheel" => "Logo / wheel",
        _ => "Image",
    }
}

/// Whether downloaded data is really a picture (PNG, JPEG, GIF or WebP),
/// not an error page sent in its place.
pub fn is_image(data: &[u8]) -> bool {
    data.starts_with(b"\x89PNG\r\n\x1a\n")
        || data.starts_with(&[0xFF, 0xD8, 0xFF])
        || data.starts_with(b"GIF87a")
        || data.starts_with(b"GIF89a")
        || (data.len() >= 12 && data.starts_with(b"RIFF") && &data[8..12] == b"WEBP")
}

#[derive(Debug)]
pub enum ScrapeError {
    /// Stop scraping altogether (bad credentials, quota exhausted).
    Fatal(String),
    /// Problem with this one ROM; carry on.
    Skip(String),
}

pub trait Scraper: Send {
    fn name(&self) -> &'static str;
    fn kinds(&self) -> &'static [&'static str];
    fn fetch(
        &mut self,
        rom: &Rom,
        system: &System,
        kind: &str,
    ) -> Result<Option<Vec<u8>>, ScrapeError>;

    /// The game's genre, if this source already looked the game up while
    /// fetching its art (no extra request).
    fn genre(&self, _rom: &Rom) -> Option<String> {
        None
    }

    /// A stand-in for a missing box cover (a flyer, title screen or
    /// screenshot), with what it is. Asked only after no source had a cover.
    fn stand_in_cover(
        &mut self,
        _rom: &Rom,
        _system: &System,
    ) -> Result<Option<(Vec<u8>, &'static str)>, ScrapeError> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pictures_are_told_from_error_pages() {
        assert!(super::is_image(b"\x89PNG\r\n\x1a\nrest"));
        assert!(super::is_image(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0]));
        assert!(super::is_image(b"RIFF\0\0\0\0WEBPVP8 "));
        assert!(!super::is_image(b"Erreur : Le jeu n'existe pas"));
        assert!(!super::is_image(b"<html>quota</html>"));
        assert!(!super::is_image(b""));
    }
}
