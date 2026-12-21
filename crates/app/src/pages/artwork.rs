use crate::app::RomApp;
use crate::jobs::{Job, JobOutput};
use crate::widgets::{card, section};
use egui::{RichText, Ui};
use tabularium_core::http::default_fetcher;
use tabularium_core::library::Library;
use tabularium_core::scrape::{scrape_library, ScrapeReport};
use tabularium_core::scrapers::libretro::LibretroScraper;
use tabularium_core::scrapers::screenscraper::ScreenScraper;
use tabularium_core::scrapers::{art_kind_label, Scraper, ART_KINDS};

pub struct ArtworkPage {
    pub libretro: bool,
    pub screenscraper: bool,
    pub screenscraper_first: bool,
    pub kinds: Vec<String>,
    /// No cover anywhere: use a flyer, title screen or screenshot instead.
    pub stand_ins: bool,
    /// Look again for real box art for games using a stand-in.
    pub retry_stand_ins: bool,
    pub result: Option<ScrapeReport>,
    /// Tidy up's "Box art by system" panel is open.
    pub show_coverage: bool,
    /// Box art per system, worked out when the panel opens and again when
    /// the library changes: (library size, games with art) it was made for.
    coverage: Option<((usize, usize), Coverage)>,
}

/// Box art per system, most missing first.
#[derive(Default)]
struct Coverage {
    systems: Vec<SystemCoverage>,
    bios: usize,
}

struct SystemCoverage {
    system: String,
    games: usize,
    with_art: usize,
    /// Titles of the games without box art, sorted.
    missing: Vec<String>,
}

impl Default for ArtworkPage {
    fn default() -> Self {
        ArtworkPage {
            libretro: true,
            screenscraper: false,
            screenscraper_first: true,
            kinds: vec!["boxart".into()],
            stand_ins: true,
            retry_stand_ins: false,
            result: None,
            show_coverage: false,
            coverage: None,
        }
    }
}

impl ArtworkPage {
    /// Clear what was found for the previous library, keeping the choices.
    pub fn forget_library(&mut self) {
        self.result = None;
        self.coverage = None;
    }
}

impl RomApp {
    /// Settings > Artwork: where artwork comes from and which images to get.
    pub fn artwork_settings(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            section(ui, "Sources");
            ui.checkbox(&mut self.artwork.libretro, "libretro thumbnails")
                .on_hover_text(
                    "Free, no account. Finds art by filename: best for No-Intro/Redump-named ROMs.",
                );
            ui.label(RichText::new("    Free, no account. Matches by file name, so works best with No-Intro / Redump names.").weak());
            let has_dev = self.settings.screenscraper.has_dev();
            ui.add_enabled_ui(has_dev, |ui| {
                ui.checkbox(&mut self.artwork.screenscraper, "ScreenScraper");
            });
            ui.label(RichText::new(
                "    Matches by file contents, so it finds badly named ROMs and arcade games, and has mix images \
                 and logos. Needs a free ScreenScraper account.",
            ).weak());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("    Artwork and game data from")
                        .weak()
                        .small(),
                );
                ui.hyperlink_to(
                    RichText::new("ScreenScraper.fr").small(),
                    "https://www.screenscraper.fr",
                );
                ui.label(
                    RichText::new("and the libretro thumbnail project.")
                        .weak()
                        .small(),
                );
            });
            if !has_dev {
                ui.label(
                    RichText::new("    Add your ScreenScraper account below to use it.")
                        .weak()
                        .small(),
                );
            }
            if self.artwork.libretro && self.artwork.screenscraper {
                ui.checkbox(
                    &mut self.artwork.screenscraper_first,
                    "Try ScreenScraper first, then libretro",
                );
            }

            section(ui, "Image types");
            ui.horizontal_wrapped(|ui| {
                for k in ART_KINDS {
                    let mut on = self.artwork.kinds.iter().any(|x| x == k);
                    let only_ss = matches!(*k, "mix" | "wheel");
                    let label = if only_ss {
                        format!("{} (ScreenScraper)", art_kind_label(k))
                    } else {
                        art_kind_label(k).to_string()
                    };
                    if ui.checkbox(&mut on, label).changed() {
                        if on {
                            self.artwork.kinds.push(k.to_string())
                        } else {
                            self.artwork.kinds.retain(|x| x != k)
                        }
                    }
                }
            });
            ui.add_enabled_ui(self.artwork.kinds.iter().any(|k| k == "boxart"), |ui| {
                ui.checkbox(
                    &mut self.artwork.stand_ins,
                    "No box art anywhere? Use a flyer, title screen or screenshot instead",
                )
                .on_hover_text(
                    "Arcade games and many computer games were never sold in a box, or \
                     nobody has scanned one. ScreenScraper often has a flyer or screenshot \
                     for them, and it comes with the same lookup, so it costs no extra quota.",
                );
                ui.checkbox(
                    &mut self.artwork.retry_stand_ins,
                    "Next download: look again for real box art for games using a stand-in",
                )
                .on_hover_text(
                    "Box art databases grow, so a cover may exist now. A real cover replaces \
                     the stand-in; if there still isn't one, the stand-in stays. Uses one \
                     ScreenScraper lookup per stand-in game.",
                );
            });
        });
    }

    /// Look up genres for games that don't have one (Tidy up).
    pub fn start_genres(&mut self, ctx: &egui::Context) {
        let Some(root) = self.library_root() else {
            return;
        };
        self.job = Some(Job::spawn(
            "Looking up genres",
            ctx,
            move |rep| match Library::open(&root).and_then(|lib| {
                tabularium_core::metadata::enrich_genres_report(&lib, &default_fetcher(), rep)
            }) {
                Ok(r) => JobOutput::Genres(r),
                Err(e) => JobOutput::Error(e.to_string()),
            },
        ));
    }

    /// The last artwork download's result (Tidy up's review panel).
    pub fn art_result(&mut self, ui: &mut Ui) {
        let Some(r) = &self.artwork.result else {
            return;
        };
        let mut close = false;
        card(ui, |ui| {
            ui.label(
                RichText::new(format!(
                    "Artwork: {} downloaded · {} not found",
                    crate::widgets::count(r.found, "image", "images"),
                    r.missing
                ))
                .strong(),
            );
            if r.stand_ins > 0 {
                ui.label(format!(
                    "{} with no box art anywhere got a flyer, title screen or \
                     screenshot instead",
                    crate::widgets::count(r.stand_ins, "game", "games")
                ));
            }
            if r.upgraded > 0 || r.still_stand_ins > 0 {
                ui.label(format!(
                    "Looked again: {} replaced by real box art, {} still without one",
                    crate::widgets::count(r.upgraded, "stand-in", "stand-ins"),
                    r.still_stand_ins
                ));
            }
            if r.genres > 0 {
                ui.label(format!(
                    "Genres from ScreenScraper: {}",
                    crate::widgets::count(r.genres, "game", "games")
                ));
            }
            if let Some(s) = &r.stopped {
                ui.colored_label(crate::widgets::err_color(ui), format!("Stopped: {s}"));
            }
            for (_, why) in &r.dropped {
                ui.colored_label(
                    crate::widgets::warn_color(ui),
                    format!("{why} The other sources carried on."),
                );
            }
            if r.cancelled {
                ui.colored_label(
                    crate::widgets::warn_color(ui),
                    "Cancelled. Run again to continue where you left off.",
                );
            }
            if !r.missing_list.is_empty() {
                // Where the misses are, most first.
                let mut by_sys: std::collections::BTreeMap<&str, usize> = Default::default();
                for m in &r.missing_list {
                    *by_sys
                        .entry(m.split(" / ").next().unwrap_or(""))
                        .or_default() += 1;
                }
                let mut by_sys: Vec<_> = by_sys.into_iter().collect();
                by_sys.sort_by_key(|e| std::cmp::Reverse(e.1));
                egui::CollapsingHeader::new(format!("Not found, by system ({})", by_sys.len()))
                    .show(ui, |ui| {
                        for (sys, n) in &by_sys {
                            ui.label(format!("{}: {n}", tabularium_core::systems::name_of(sys)));
                        }
                    });
                egui::CollapsingHeader::new(format!("Not found ({})", r.missing_list.len())).show(
                    ui,
                    |ui| {
                        ui.label(
                            RichText::new(
                                "libretro matches by name: try ScreenScraper for these (Settings > \
                                 Artwork), or lower the match strictness there.",
                            )
                            .weak(),
                        );
                        for m in r.missing_list.iter().take(2000) {
                            ui.label(m);
                        }
                    },
                );
            }
            close = ui.small_button("Close").clicked();
        });
        if close {
            self.artwork.result = None;
        }
        ui.add_space(8.0);
    }

    /// Tidy up's panel: how much box art each system has, and which games
    /// are still without.
    pub fn art_coverage(&mut self, ui: &mut Ui) {
        if !self.artwork.show_coverage {
            return;
        }
        let key = (self.data.roms.len(), self.data.with_art.len());
        if self.artwork.coverage.as_ref().map(|c| c.0) != Some(key) {
            let mut by: std::collections::BTreeMap<&str, SystemCoverage> = Default::default();
            let mut bios = 0;
            for r in &self.data.roms {
                if tabularium_core::scrape::is_bios(r) {
                    bios += 1;
                    continue;
                }
                let e = by
                    .entry(r.system.as_str())
                    .or_insert_with(|| SystemCoverage {
                        system: r.system.clone(),
                        games: 0,
                        with_art: 0,
                        missing: vec![],
                    });
                e.games += 1;
                if self.data.with_art.contains(&r.id) {
                    e.with_art += 1;
                } else {
                    e.missing.push(r.title.clone());
                }
            }
            let mut systems: Vec<SystemCoverage> = by.into_values().collect();
            for s in &mut systems {
                s.missing.sort_by_key(|t| t.to_lowercase());
            }
            systems.sort_by_key(|s| (std::cmp::Reverse(s.missing.len()), s.system.clone()));
            self.artwork.coverage = Some((key, Coverage { systems, bios }));
        }
        let Some((_, cov)) = &self.artwork.coverage else {
            return;
        };
        let mut close = false;
        card(ui, |ui| {
            section(ui, "Box art by system");
            let games: usize = cov.systems.iter().map(|s| s.games).sum();
            let with: usize = cov.systems.iter().map(|s| s.with_art).sum();
            ui.label(format!(
                "{with} of {games} games have box art ({}%)",
                percent(with, games)
            ));
            if cov.bios > 0 {
                ui.label(
                    RichText::new(format!(
                        "{} left out: they aren't games and have no art.",
                        crate::widgets::count(cov.bios, "BIOS file", "BIOS files")
                    ))
                    .weak(),
                );
            }
            ui.label(
                RichText::new("Most missing first. Open a system to see its games without art.")
                    .weak(),
            );
            ui.add_space(4.0);
            for s in &cov.systems {
                let name = tabularium_core::systems::name_of(&s.system);
                let head = format!(
                    "{name}: {} of {} ({}%)",
                    s.with_art,
                    s.games,
                    percent(s.with_art, s.games)
                );
                if s.missing.is_empty() {
                    ui.label(RichText::new(format!("✔ {head}")).weak());
                    continue;
                }
                egui::CollapsingHeader::new(format!("{head} · {} without", s.missing.len()))
                    .id_salt(("coverage", &s.system))
                    .show(ui, |ui| {
                        for t in s.missing.iter().take(1000) {
                            ui.label(t);
                        }
                        if s.missing.len() > 1000 {
                            ui.label(
                                RichText::new(format!("…and {} more", s.missing.len() - 1000))
                                    .weak(),
                            );
                        }
                    });
            }
            close = ui.small_button("Close").clicked();
        });
        if close {
            self.artwork.show_coverage = false;
        }
        ui.add_space(8.0);
    }

    /// The artwork settings, for running a download on another thread.
    pub(crate) fn art_job(&self) -> ArtJob {
        ArtJob {
            libretro: self.artwork.libretro,
            screenscraper: self.artwork.screenscraper,
            screenscraper_first: self.artwork.screenscraper_first,
            kinds: self.artwork.kinds.clone(),
            stand_ins: self.artwork.stand_ins,
            retry_stand_ins: self.artwork.retry_stand_ins,
            creds: self.settings.screenscraper.clone(),
            cutoff: self.settings.match_cutoff,
        }
    }

    /// Download the artwork games don't have yet (Tidy up).
    pub fn start_scrape(&mut self, ctx: &egui::Context) {
        let Some(root) = self.library_root() else {
            return;
        };
        let job = self.art_job();
        // A one-off: the next run looks again, later ones don't.
        self.artwork.retry_stand_ins = false;
        self.artwork.result = None;
        self.job = Some(Job::spawn(
            "Downloading artwork",
            ctx,
            move |rep| match Library::open(&root)
                .map_err(|e| e.to_string())
                .and_then(|lib| run_art(&lib, &root, &job, rep))
            {
                Ok(r) => JobOutput::Scrape(r),
                Err(e) => JobOutput::Error(e),
            },
        ));
    }
}

/// Artwork settings captured for a background job.
#[derive(Clone)]
pub(crate) struct ArtJob {
    libretro: bool,
    screenscraper: bool,
    screenscraper_first: bool,
    pub kinds: Vec<String>,
    stand_ins: bool,
    retry_stand_ins: bool,
    creds: tabularium_core::scrapers::screenscraper::Credentials,
    cutoff: f64,
}

impl ArtJob {
    pub fn ready(&self) -> bool {
        (self.libretro || self.screenscraper) && !self.kinds.is_empty()
    }
}

/// Download missing artwork for every system.
pub(crate) fn run_art(
    lib: &Library,
    root: &std::path::Path,
    job: &ArtJob,
    rep: &dyn tabularium_core::progress::Reporter,
) -> Result<ScrapeReport, String> {
    let mut scrapers: Vec<Box<dyn Scraper>> = vec![];
    if job.screenscraper {
        scrapers.push(Box::new(ScreenScraper::new(
            job.creds.clone(),
            default_fetcher(),
        )?));
    }
    if job.libretro {
        let lr = LibretroScraper::new(root.join("media").join(".cache"), default_fetcher())
            .with_cutoff(job.cutoff);
        if job.screenscraper && !job.screenscraper_first {
            scrapers.insert(0, Box::new(lr));
        } else {
            scrapers.push(Box::new(lr));
        }
    }
    // Arcade art is matched by full name, so make sure names are known.
    if let Err(e) = tabularium_core::metadata::enrich(lib, &default_fetcher(), rep) {
        rep.log(e.to_string());
    }
    scrape_library(
        lib,
        &mut scrapers,
        &job.kinds,
        &[],
        &tabularium_core::scrape::ScrapeOptions {
            refresh: false,
            stand_ins: job.stand_ins,
            retry_stand_ins: job.retry_stand_ins,
        },
        rep,
    )
    .map_err(|e| e.to_string())
}

/// Whole percent, rounded down so 99.6% never shows as 100%.
fn percent(part: usize, whole: usize) -> usize {
    (part * 100).checked_div(whole).unwrap_or(100)
}
