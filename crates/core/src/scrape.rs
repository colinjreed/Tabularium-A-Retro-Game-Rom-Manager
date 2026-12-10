//! Download artwork for library ROMs into the library's media cache.

use crate::library::Library;
use crate::progress::Reporter;
use crate::scrapers::{ScrapeError, Scraper};
use crate::{systems, Result};

#[derive(Debug, Clone, Default)]
pub struct ScrapeReport {
    pub found: usize,
    /// Games given a genre by a source that looked them up (ScreenScraper).
    pub genres: usize,
    pub missing: usize,
    pub skipped: usize,
    pub missing_list: Vec<String>,
    /// Games with no box cover anywhere that got a flyer, title screen or
    /// screenshot in its place.
    pub stand_ins: usize,
    /// Stand-ins replaced by a real box cover this time.
    pub upgraded: usize,
    /// Stand-ins looked at again that still have no real cover anywhere.
    pub still_stand_ins: usize,
    pub stopped: Option<String>,
    /// Sources that stopped partway (e.g. quota used up) while the others
    /// carried on: (source, why).
    pub dropped: Vec<(String, String)>,
    pub cancelled: bool,
}

fn ext_for(data: &[u8]) -> &'static str {
    if data.starts_with(b"\xff\xd8\xff") {
        ".jpg"
    } else if data.len() > 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        ".webp"
    } else {
        ".png"
    }
}

/// How an artwork run behaves.
#[derive(Debug, Clone, Copy, Default)]
pub struct ScrapeOptions {
    /// Fetch again even for games that already have art.
    pub refresh: bool,
    /// No box cover anywhere: use a flyer, title screen or screenshot.
    pub stand_ins: bool,
    /// Look again for a real box cover for games using a stand-in.
    pub retry_stand_ins: bool,
}

/// BIOS files aren't games and have no artwork.
pub fn is_bios(rom: &crate::library::Rom) -> bool {
    rom.flags.contains("bios")
        || crate::naming::parse(rom.display_name())
            .flags
            .contains("bios")
}

pub fn scrape_library(
    lib: &Library,
    scrapers: &mut [Box<dyn Scraper>],
    kinds: &[String],
    systems_filter: &[String],
    opts: &ScrapeOptions,
    rep: &dyn Reporter,
) -> Result<ScrapeReport> {
    let (refresh, stand_ins) = (opts.refresh, opts.stand_ins);
    let mut out = ScrapeReport::default();
    let roms = lib.roms(systems_filter, "active")?;
    let total = roms.len();
    // Games that already have each kind of art. Everything else is tried,
    // including games not found last time: lists and names improve.
    let mut have = std::collections::HashMap::new();
    for kind in kinds {
        have.insert(kind.as_str(), lib.roms_with_media_on_disk(kind)?);
    }
    // Games whose box art is a stand-in, to look at again for a real cover.
    let retry = if opts.retry_stand_ins && !refresh {
        lib.roms_with_stand_in("boxart")?
    } else {
        Default::default()
    };
    // Sources that have stopped answering (quota used up, bad login).
    let mut dropped = vec![false; scrapers.len()];
    for (i, rom) in roms.iter().enumerate() {
        if rep.cancelled() {
            out.cancelled = true;
            break;
        }
        rep.progress(i, total, &rom.stem);
        let Some(system) = systems::get(&rom.system) else {
            continue;
        };
        if is_bios(rom) {
            continue;
        }
        for kind in kinds {
            let retrying = kind == "boxart" && retry.contains(&rom.id);
            if !refresh && !retrying && have[kind.as_str()].contains(&rom.id) {
                out.skipped += 1;
                continue;
            }
            let mut got: Option<(Vec<u8>, &'static str)> = None;
            let mut transient = false;
            for (n, sc) in scrapers.iter_mut().enumerate() {
                if dropped[n] || !sc.kinds().contains(&kind.as_str()) {
                    continue;
                }
                match sc.fetch(rom, system, kind) {
                    Ok(Some(d)) => {
                        got = Some((d, sc.name()));
                        break;
                    }
                    Ok(None) => {}
                    Err(ScrapeError::Fatal(msg)) => {
                        // Carry on with the other sources; stop only when
                        // none is left.
                        dropped[n] = true;
                        transient = true;
                        if dropped.iter().all(|d| *d) {
                            rep.log(format!("Stopping: {msg}"));
                            out.stopped = Some(msg);
                            return Ok(out);
                        }
                        out.dropped.push((sc.name().to_string(), msg.clone()));
                        rep.log(format!("{}: {msg} Carrying on without it.", sc.name()));
                    }
                    Err(ScrapeError::Skip(msg)) => {
                        transient = true;
                        rep.log(format!("{} error on {}: {msg}", sc.name(), rom.stem));
                    }
                }
            }
            if retrying {
                // Keep the stand-in unless a real cover turned up.
                match got {
                    Some((data, source)) => {
                        let old = lib.media(rom.id)?.remove(kind);
                        let dest = lib.media_dir(&rom.system, kind).join(format!(
                            "{}{}",
                            rom.stem,
                            ext_for(&data)
                        ));
                        std::fs::create_dir_all(dest.parent().unwrap())?;
                        std::fs::write(&dest, &data)?;
                        lib.set_media(rom.id, kind, Some(&dest), Some(source))?;
                        if let Some(old) = old.filter(|o| *o != dest) {
                            let _ = std::fs::remove_file(old);
                        }
                        out.upgraded += 1;
                        out.found += 1;
                    }
                    None => out.still_stand_ins += 1,
                }
                continue;
            }
            // No cover anywhere: settle for the next best picture.
            let mut source_label = None;
            if got.is_none() && stand_ins && kind == "boxart" {
                for (n, sc) in scrapers.iter_mut().enumerate() {
                    if dropped[n] {
                        continue;
                    }
                    match sc.stand_in_cover(rom, system) {
                        Ok(Some((d, what))) => {
                            source_label = Some(format!("{} ({what})", sc.name()));
                            got = Some((d, sc.name()));
                            out.stand_ins += 1;
                            break;
                        }
                        Ok(None) => {}
                        Err(ScrapeError::Fatal(_)) => dropped[n] = true,
                        Err(ScrapeError::Skip(msg)) => {
                            transient = true;
                            rep.log(format!("{} error on {}: {msg}", sc.name(), rom.stem));
                        }
                    }
                }
            }
            match got {
                Some((data, source)) => {
                    let dest = lib.media_dir(&rom.system, kind).join(format!(
                        "{}{}",
                        rom.stem,
                        ext_for(&data)
                    ));
                    std::fs::create_dir_all(dest.parent().unwrap())?;
                    std::fs::write(&dest, &data)?;
                    let source = source_label.as_deref().unwrap_or(source);
                    lib.set_media(rom.id, kind, Some(&dest), Some(source))?;
                    out.found += 1;
                }
                None => {
                    // Network trouble: don't mark as tried, so a later run retries it.
                    if !transient {
                        lib.set_media(rom.id, kind, None, None)?;
                    }
                    out.missing += 1;
                    out.missing_list
                        .push(format!("{} / {} [{kind}]", rom.system, rom.stem));
                }
            }
        }
        // A source that looked the game up may know its genre too.
        if rom.genre.is_none() {
            if let Some(g) = scrapers
                .iter()
                .enumerate()
                .filter(|(n, _)| !dropped[*n])
                .find_map(|(_, sc)| sc.genre(rom))
            {
                lib.set_genre(rom.id, Some(&g))?;
                out.genres += 1;
            }
        }
    }
    rep.progress(total, total, "Done");
    Ok(out)
}
