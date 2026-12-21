//! End-to-end tests on a generated "messy" collection. No network access.

use md5::{Digest, Md5};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tabularium_core::collection::{self, Collection, ExportOptions};
use tabularium_core::filters::FilterSpec;
use tabularium_core::http::{Fetcher, HttpError};
use tabularium_core::import::{import, ImportOptions};
use tabularium_core::library::Library;
use tabularium_core::naming::DEFAULT_JUNK;
use tabularium_core::progress::Silent;
use tabularium_core::scrape::{scrape_library, ScrapeOptions};
use tabularium_core::scrapers::screenscraper::{pick_media, Credentials, ScreenScraper};
use tabularium_core::scrapers::{ScrapeError, Scraper};
use tabularium_core::{bios, profiles, systems, Result};

fn rand(n: usize, seed: &str) -> Vec<u8> {
    let mut out = vec![];
    let mut i = 0;
    while out.len() < n {
        out.extend_from_slice(&Md5::digest(format!("{seed}{i}").as_bytes()));
        i += 1;
    }
    out.truncate(n);
    out
}

fn write(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

fn genesis(seed: &str) -> Vec<u8> {
    let mut d = rand(0x20000, seed);
    d[0x100..0x110].copy_from_slice(b"SEGA GENESIS    ");
    d
}

fn psx_bin(seed: &str) -> Vec<u8> {
    let mut d = rand(20 * 2352, seed);
    let off = 16 * 2352 + 24;
    d[off..off + 6].copy_from_slice(b"\x01CD001");
    d[off + 8..off + 8 + 11].copy_from_slice(b"PLAYSTATION");
    d
}

fn zip_one(path: &Path, inner: &str, data: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
    z.start_file(inner, zip::write::SimpleFileOptions::default())
        .unwrap();
    z.write_all(data).unwrap();
    z.finish().unwrap();
}

fn messy(root: &Path) -> PathBuf {
    let src = root.join("downloads");
    let tetris = rand(32768, "tetris");
    write(&src.join("random/Tetris (World) (Rev 1).gb"), &tetris);
    write(
        &src.join("random/Tetris (Japan).gb"),
        &rand(32768, "tetris-jp"),
    );
    write(
        &src.join("random/Tetris (World) (Beta).gb"),
        &rand(32768, "tetris-beta"),
    );
    write(
        &src.join("random/Tetris DX (World) (Hack).gbc"),
        &rand(32768, "tdx"),
    );
    zip_one(
        &src.join("zips/Tetris (World) (Rev 1).zip"),
        "Tetris (World) (Rev 1).gb",
        &tetris,
    );
    zip_one(
        &src.join("zips/mario.zip"),
        "Super Mario Advance (USA).gba",
        &rand(65536, "sma"),
    );
    write(
        &src.join("gb/Super Mario Land 2 - 6 Golden Coins (USA, Europe).gb"),
        &rand(4096, "s"),
    );
    write(
        &src.join("gb/Super Mario Land 2 - 6 Golden Coins (USA, Europe) (Rev 2).gb"),
        &rand(4096, "s2"),
    );
    write(
        &src.join("misc/Sonic The Hedgehog (USA, Europe).bin"),
        &genesis("sonic"),
    );
    write(
        &src.join("Atari 2600/Pitfall! (USA).bin"),
        &rand(4096, "pitfall"),
    );
    for d in 1..=2 {
        let stem = format!("Final Fantasy VII (USA) (Disc {d})");
        write(
            &src.join(format!("discs/{stem}.bin")),
            &psx_bin(&format!("ff7-{d}")),
        );
        write(
            &src.join(format!("discs/{stem}.cue")),
            format!("FILE \"{stem}.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n")
                .as_bytes(),
        );
    }
    write(&src.join("random/readme.txt"), b"hello");
    write(&src.join("random/mystery.bin"), &rand(100000, "mystery"));
    src
}

fn setup() -> (tempfile::TempDir, Library, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::create(&tmp.path().join("library")).unwrap();
    let src = messy(tmp.path());
    (tmp, lib, src)
}

fn junk_1g1r() -> FilterSpec {
    FilterSpec {
        exclude_flags: DEFAULT_JUNK
            .iter()
            .map(|s| s.to_string())
            .chain(["hack".to_string()])
            .collect(),
        one_game_one_rom: true,
        ..Default::default()
    }
}

#[test]
fn detection_and_import() -> Result<()> {
    let (_t, lib, src) = setup();
    let rep = import(
        &lib,
        std::slice::from_ref(&src),
        &ImportOptions::default(),
        &Silent,
    )?;
    let sys = |stem: &str| {
        lib.active()
            .unwrap()
            .into_iter()
            .find(|r| r.stem == stem)
            .map(|r| r.system)
    };
    assert_eq!(sys("mario").as_deref(), Some("gba")); // zip contents
    assert_eq!(
        sys("Sonic The Hedgehog (USA, Europe)").as_deref(),
        Some("genesis")
    ); // header
    assert_eq!(sys("Pitfall! (USA)").as_deref(), Some("atari2600")); // folder name
    assert_eq!(
        sys("Final Fantasy VII (USA) (Disc 1)").as_deref(),
        Some("psx")
    ); // disc header
    assert_eq!(rep.duplicates.len(), 1); // zipped Tetris == loose Tetris
    assert_eq!(rep.unknown.len(), 1);
    assert_eq!(rep.ignored, 1);
    let ff7 = lib
        .active()?
        .into_iter()
        .find(|r| r.stem.ends_with("(Disc 1)"))
        .unwrap();
    assert_eq!(ff7.files.len(), 2);
    assert!(lib
        .root
        .join("roms/psx/Final Fantasy VII (USA) (Disc 1).bin")
        .exists());
    // re-import adds nothing
    let again = import(&lib, &[src], &ImportOptions::default(), &Silent)?;
    assert_eq!(again.added_total(), 0);
    Ok(())
}

#[test]
fn clean_1g1r_trash_restore() -> Result<()> {
    let (_t, lib, src) = setup();
    import(&lib, &[src], &ImportOptions::default(), &Silent)?;
    let (kept, rejected) = tabularium_core::filters::apply(lib.active()?, &junk_1g1r());
    let stems: Vec<&str> = kept.iter().map(|r| r.stem.as_str()).collect();
    assert!(stems.contains(&"Tetris (World) (Rev 1)"));
    assert!(!stems.contains(&"Tetris (Japan)"));
    assert!(!stems.contains(&"Tetris (World) (Beta)"));
    assert!(!stems.contains(&"Tetris DX (World) (Hack)"));
    assert!(stems.contains(&"Super Mario Land 2 - 6 Golden Coins (USA, Europe) (Rev 2)"));
    assert!(!stems.contains(&"Super Mario Land 2 - 6 Golden Coins (USA, Europe)"));
    assert!(
        stems.contains(&"Final Fantasy VII (USA) (Disc 1)")
            && stems.contains(&"Final Fantasy VII (USA) (Disc 2)")
    );
    for r in &rejected {
        lib.trash(&r.rom, &r.reason)?;
    }
    assert!(lib.root.join("trash/gb/Tetris (Japan).gb").exists());
    let jp = lib
        .roms(&[], "trashed")?
        .into_iter()
        .find(|r| r.stem == "Tetris (Japan)")
        .unwrap();
    lib.restore(&jp)?;
    assert!(lib.root.join("roms/gb/Tetris (Japan).gb").exists());
    // Japan-first priority picks the Japanese release
    let f = FilterSpec {
        one_game_one_rom: true,
        region_priority: vec!["Japan".into(), "USA".into()],
        ..Default::default()
    };
    let (kept, _) = tabularium_core::filters::apply(lib.roms(&["gb".into()], "active")?, &f);
    assert!(kept.iter().any(|r| r.stem == "Tetris (Japan)"));
    Ok(())
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(w, h, image::Rgb([128, 64, 32]));
    let mut out = std::io::Cursor::new(vec![]);
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

struct FakeScraper;

impl Scraper for FakeScraper {
    fn name(&self) -> &'static str {
        "fake"
    }
    fn kinds(&self) -> &'static [&'static str] {
        &["boxart"]
    }
    fn fetch(
        &mut self,
        rom: &tabularium_core::library::Rom,
        _: &systems::System,
        _: &str,
    ) -> std::result::Result<Option<Vec<u8>>, ScrapeError> {
        Ok((!rom.stem.contains("Pitfall")).then(|| png(600, 400)))
    }
}

/// A source with no box covers at all, only flyers.
struct FlyersOnly;

impl Scraper for FlyersOnly {
    fn name(&self) -> &'static str {
        "flyers"
    }
    fn kinds(&self) -> &'static [&'static str] {
        &["boxart"]
    }
    fn fetch(
        &mut self,
        _: &tabularium_core::library::Rom,
        _: &systems::System,
        _: &str,
    ) -> std::result::Result<Option<Vec<u8>>, ScrapeError> {
        Ok(None)
    }
    fn stand_in_cover(
        &mut self,
        _: &tabularium_core::library::Rom,
        _: &systems::System,
    ) -> std::result::Result<Option<(Vec<u8>, &'static str)>, ScrapeError> {
        Ok(Some((png(300, 400), "flyer")))
    }
}

#[test]
fn games_without_a_cover_get_a_stand_in_when_asked() -> Result<()> {
    let (_t, lib, src) = setup();
    import(&lib, &[src], &ImportOptions::default(), &Silent)?;
    let mut scrapers: Vec<Box<dyn Scraper>> = vec![Box::new(FlyersOnly)];
    let kinds = ["boxart".to_string()];
    let off = scrape_library(
        &lib,
        &mut scrapers,
        &kinds,
        &[],
        &ScrapeOptions::default(),
        &Silent,
    )?;
    assert_eq!((off.found, off.stand_ins), (0, 0));
    assert!(lib.roms_with_media("boxart")?.is_empty());
    let with_stand_ins = ScrapeOptions {
        stand_ins: true,
        ..Default::default()
    };
    let on = scrape_library(&lib, &mut scrapers, &kinds, &[], &with_stand_ins, &Silent)?;
    assert!(on.stand_ins > 0);
    assert_eq!(on.found, on.stand_ins);
    assert_eq!(lib.roms_with_media("boxart")?.len(), on.stand_ins);
    assert_eq!(lib.roms_with_stand_in("boxart")?.len(), on.stand_ins);

    // Looking again: still no covers, so the stand-ins stay put.
    let retry = ScrapeOptions {
        stand_ins: true,
        retry_stand_ins: true,
        ..Default::default()
    };
    let again = scrape_library(&lib, &mut scrapers, &kinds, &[], &retry, &Silent)?;
    assert_eq!((again.upgraded, again.still_stand_ins), (0, on.stand_ins));
    assert_eq!(lib.roms_with_stand_in("boxart")?.len(), on.stand_ins);

    // Now a source has real covers (all but Pitfall): those replace the
    // stand-ins, and Pitfall keeps its flyer.
    let mut scrapers: Vec<Box<dyn Scraper>> = vec![Box::new(FakeScraper), Box::new(FlyersOnly)];
    let up = scrape_library(&lib, &mut scrapers, &kinds, &[], &retry, &Silent)?;
    assert_eq!(up.upgraded + up.still_stand_ins, on.stand_ins);
    assert!(up.upgraded > 0);
    assert_eq!(up.still_stand_ins, 1);
    assert_eq!(lib.roms_with_stand_in("boxart")?.len(), 1);
    assert_eq!(lib.roms_with_media("boxart")?.len(), on.stand_ins);
    Ok(())
}

fn collection(lib: &Library, src: PathBuf, profile: &str) -> Result<Collection> {
    import(lib, &[src], &ImportOptions::default(), &Silent)?;
    let mut scrapers: Vec<Box<dyn Scraper>> = vec![Box::new(FakeScraper)];
    scrape_library(
        lib,
        &mut scrapers,
        &["boxart".into()],
        &[],
        &ScrapeOptions::default(),
        &Silent,
    )?;
    let col = Collection {
        name: "test".into(),
        profile: profile.into(),
        filters: junk_1g1r(),
        ..Default::default()
    };
    col.save(lib)?;
    Collection::load(lib, "test")
}

fn force() -> ExportOptions {
    ExportOptions {
        ignore_free_space: true,
        ..Default::default()
    }
}

#[test]
fn export_onion() -> Result<()> {
    let (t, lib, src) = setup();
    let col = collection(&lib, src, "onion")?;
    let card = t.path().join("card");
    let rep = collection::export(&lib, &col, &card, &force(), &Silent)?;
    assert!(card.join("Roms/GB/Tetris (World) (Rev 1).gb").exists());
    assert!(!card.join("Roms/GB/Tetris (Japan).gb").exists());
    assert!(card
        .join("Roms/MD/Sonic The Hedgehog (USA, Europe).bin")
        .exists());
    let img = image::open(card.join("Roms/GB/Imgs/Tetris (World) (Rev 1).png")).unwrap();
    assert_eq!((img.width(), img.height()), (250, 167)); // Onion art width
    let m3u = fs::read_to_string(card.join("Roms/PS/Final Fantasy VII (USA).m3u"))?;
    assert_eq!(
        m3u.lines().collect::<Vec<_>>(),
        [
            ".Final Fantasy VII (USA)/Final Fantasy VII (USA) (Disc 1).cue",
            ".Final Fantasy VII (USA)/Final Fantasy VII (USA) (Disc 2).cue"
        ]
    );
    assert!(card
        .join("Roms/PS/.Final Fantasy VII (USA)/Final Fantasy VII (USA) (Disc 2).bin")
        .exists());
    assert!(card
        .join("Roms/PS/Imgs/Final Fantasy VII (USA).png")
        .exists());
    assert_eq!(rep.art_missing, 1);
    assert!(rep
        .bios
        .missing_required
        .iter()
        .any(|m| m.starts_with("Sony PlayStation")));
    let again = collection::export(&lib, &col, &card, &force(), &Silent)?;
    assert_eq!(again.copied, 0);
    assert!(again.unchanged > 0);
    Ok(())
}

#[test]
fn export_emulationstation_gamelist_and_sync() -> Result<()> {
    let (t, lib, src) = setup();
    let mut col = collection(&lib, src, "emulationstation")?;
    let card = t.path().join("card");
    collection::export(&lib, &col, &card, &force(), &Silent)?;
    let games = profiles::gamelist_games(&card.join("roms/gb/gamelist.xml"));
    let tetris = games
        .iter()
        .find(|g| g.0 == "./Tetris (World) (Rev 1).gb")
        .unwrap();
    assert_eq!(tetris.1.as_deref(), Some("Tetris"));
    assert_eq!(
        tetris.2.as_deref(),
        Some("./images/Tetris (World) (Rev 1).png")
    );
    write(&card.join("roms/gb/my-homebrew.gb"), b"x");
    col.systems = vec!["gba".into()];
    let rep = collection::export(
        &lib,
        &col,
        &card,
        &ExportOptions {
            sync: true,
            ..force()
        },
        &Silent,
    )?;
    assert!(rep.removed > 0);
    assert!(!card.join("roms/gb/Tetris (World) (Rev 1).gb").exists());
    assert!(card.join("roms/gb/my-homebrew.gb").exists());
    assert!(card.join("roms/gba/mario.zip").exists());
    assert!(profiles::gamelist_games(&card.join("roms/gb/gamelist.xml")).is_empty());
    Ok(())
}

#[test]
fn nextui_muos_paths_and_budget() -> Result<()> {
    let (t, lib, src) = setup();
    let mut col = collection(&lib, src, "nextui")?;
    collection::export(&lib, &col, &t.path().join("n"), &force(), &Silent)?;
    assert!(t
        .path()
        .join("n/Roms/Game Boy (GB)/.media/Tetris (World) (Rev 1).png")
        .exists());
    col.profile = "muos".into();
    collection::export(&lib, &col, &t.path().join("m"), &force(), &Silent)?;
    assert!(t
        .path()
        .join("m/ROMS/gb/Tetris (World) (Rev 1).gb")
        .exists());
    assert!(t
        .path()
        .join("m/MUOS/info/catalogue/Nintendo Game Boy/box/Tetris (World) (Rev 1).png")
        .exists());
    col.max_size = Some(150 * 1024);
    let sel = collection::resolve(&lib, &col)?;
    assert!(sel.size() <= 150 * 1024);
    let discs = sel.roms.iter().filter(|r| r.system == "psx").count();
    assert!(discs == 0 || discs == 2);
    assert!(!sel.over_budget.is_empty());
    Ok(())
}

/// Remembers the byte progress an export reports.
#[derive(Default)]
struct BytesSeen(Mutex<Vec<(u64, u64)>>);

impl tabularium_core::progress::Reporter for BytesSeen {
    fn progress(&self, _: usize, _: usize, _: &str) {}
    fn log(&self, _: String) {}
    fn bytes(&self, done: u64, total: u64) {
        self.0.lock().unwrap().push((done, total));
    }
}

#[test]
fn card_copies_report_bytes_for_time_remaining() -> Result<()> {
    let (t, lib, src) = setup();
    let col = collection(&lib, src, "onion")?;
    let sel = collection::resolve(&lib, &col)?;
    for _ in 0..2 {
        // The second copy finds everything already there; it still counts.
        let seen = BytesSeen::default();
        collection::export(&lib, &col, &t.path().join("card"), &force(), &seen)?;
        let seen = seen.0.into_inner().unwrap();
        assert_eq!(seen.first(), Some(&(0, sel.size())));
        assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0), "never goes back");
        let &(done, total) = seen.last().unwrap();
        assert_eq!(total, sel.size());
        assert!(done > total / 2 && done <= total, "{done} of {total}");
    }
    Ok(())
}

#[test]
fn copying_to_a_card_backs_up_its_saves_first() -> Result<()> {
    let (t, lib, src) = setup();
    let col = collection(&lib, src, "onion")?;
    let card = t.path().join("card");
    let first = collection::export(&lib, &col, &card, &force(), &Silent)?;
    assert!(
        first.saves.is_none(),
        "no card folder yet, so nothing to back up"
    );

    write(
        &card.join("Saves/CurrentProfile/saves/Gambatte/Tetris (World) (Rev 1).srm"),
        b"high score",
    );
    let rep = collection::export(&lib, &col, &card, &force(), &Silent)?;
    let saves = rep.saves.expect("backed up");
    assert!(
        rep.warnings.iter().all(|w| !w.contains("saves")),
        "{:?}",
        rep.warnings
    );
    assert_eq!(saves.found, 1);
    let backups = tabularium_core::saves::list(&lib.root, &col.name);
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].id, saves.created.unwrap());

    // Turned off, or only previewing: no backup.
    let mut opts = force();
    opts.backup_saves = false;
    assert!(collection::export(&lib, &col, &card, &opts, &Silent)?
        .saves
        .is_none());
    opts.backup_saves = true;
    opts.dry_run = true;
    assert!(collection::export(&lib, &col, &card, &opts, &Silent)?
        .saves
        .is_none());
    Ok(())
}

#[test]
fn export_romm_library() -> Result<()> {
    let (t, lib, src) = setup();
    let col = collection(&lib, src, "romm")?;
    let nas = t.path().join("nas");
    let rep = collection::export(&lib, &col, &nas, &force(), &Silent)?;
    // RomM's platform folders, under roms/.
    assert!(nas.join("roms/gb/Tetris (World) (Rev 1).gb").exists());
    assert!(nas
        .join("roms/genesis/Sonic The Hedgehog (USA, Europe).bin")
        .exists());
    // One folder per multi-disc game, discs and playlist inside.
    let ff7 = nas.join("roms/psx/Final Fantasy VII (USA)");
    assert!(ff7.join("Final Fantasy VII (USA) (Disc 2).bin").exists());
    let m3u = fs::read_to_string(ff7.join("Final Fantasy VII (USA).m3u"))?;
    assert_eq!(
        m3u.lines().collect::<Vec<_>>(),
        [
            "Final Fantasy VII (USA) (Disc 1).cue",
            "Final Fantasy VII (USA) (Disc 2).cue"
        ]
    );
    assert!(!nas.join("roms/psx/.Final Fantasy VII (USA)").exists());
    // RomM fetches its own artwork and keeps no gamelist.xml.
    assert_eq!(rep.art, 0);
    assert!(!nas.join("roms/gb/images").exists());
    assert!(!nas.join("roms/gb/gamelist.xml").exists());
    assert!(rep
        .bios
        .missing_required
        .iter()
        .any(|m| m.starts_with("Sony PlayStation")));
    Ok(())
}

#[test]
fn romm_single_disc_games_get_a_folder() -> Result<()> {
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::create(&tmp.path().join("library")).unwrap();
    let src = tmp.path().join("dl");
    cue_set(
        &src,
        "Crash Bandicoot (USA).cue",
        "Crash Bandicoot (USA).bin",
        &psx_bin("crash"),
    );
    let col = collection(&lib, src, "romm")?;
    let nas = tmp.path().join("nas");
    collection::export(&lib, &col, &nas, &force(), &Silent)?;
    let dir = nas.join("roms/psx/Crash Bandicoot (USA)");
    assert!(dir.join("Crash Bandicoot (USA).cue").exists());
    assert!(dir.join("Crash Bandicoot (USA).bin").exists());
    Ok(())
}

#[test]
fn bios_import_check_install() {
    let tmp = tempfile::tempdir().unwrap();
    // We can't ship real BIOS data, so check the name-only entry (neogeo.zip)
    // and that renamed / corrupt files are handled.
    let dl = tmp.path().join("dl");
    write(&dl.join("neogeo.zip"), b"any neo geo bios");
    write(&dl.join("scph5501.bin"), b"not really a bios");
    write(&dl.join("random.txt"), b"ignored");
    let lib_bios = tmp.path().join("bios");
    let res = bios::import_files(&[dl], &lib_bios, false);
    assert!(res
        .iter()
        .any(|(_, o)| matches!(o, bios::ImportOutcome::Imported(n) if n == "neogeo.zip")));
    assert!(res
        .iter()
        .any(|(_, o)| matches!(o, bios::ImportOutcome::BadHash(_))));
    assert_eq!(res.len(), 2);
    let st = bios::check(&lib_bios, Some(&["arcade".into(), "psx".into()]), None);
    assert!(st
        .iter()
        .find(|s| s.req.system == "arcade")
        .unwrap()
        .satisfied());
    assert!(!st
        .iter()
        .find(|s| s.req.system == "psx")
        .unwrap()
        .satisfied());
    let onion = profiles::get("onion").unwrap();
    let card = tmp.path().join("card");
    let rep = bios::install(
        &lib_bios,
        &card,
        onion,
        &["arcade".into(), "psx".into()],
        false,
    );
    assert!(card.join("BIOS/neogeo.zip").exists());
    assert_eq!(rep.missing_required.len(), 1);
    assert_eq!(
        profiles::get("nextui")
            .unwrap()
            .bios_dir(systems::get("psx").unwrap()),
        "Bios/PS"
    );
    let romm = profiles::get("romm").unwrap();
    let nas = tmp.path().join("nas");
    bios::install(&lib_bios, &nas, romm, &["arcade".into()], false);
    assert!(nas.join("bios/fbneo/neogeo.zip").exists());
}

#[test]
fn screenscraper_queries_once_per_rom() {
    let calls = Arc::new(Mutex::new(vec![]));
    let c2 = calls.clone();
    let fetch: Fetcher = Arc::new(
        move |url: &str| -> std::result::Result<Option<Vec<u8>>, HttpError> {
            c2.lock().unwrap().push(url.to_string());
            if url.contains("jeuInfos") {
                Ok(Some(
                    br#"{"response":{"jeu":{"medias":[
                {"type":"box-2D","region":"jp","url":"https://m/jbox"},
                {"type":"box-2D","region":"us","url":"https://m/box"},
                {"type":"ss","region":"wor","url":"https://m/ss"},
                {"type":"sstitle","region":"wor","url":"https://m/error-page"}]}}}"#
                        .to_vec(),
                ))
            } else if url.contains("error-page") {
                Ok(Some(b"Erreur : fichier introuvable".to_vec()))
            } else {
                Ok(Some(
                    [b"\x89PNG\r\n\x1a\n".as_slice(), url.as_bytes()].concat(),
                ))
            }
        },
    );
    let creds = Credentials {
        dev_id: "d".into(),
        dev_password: "p".into(),
        ..Default::default()
    };
    let mut ss = ScreenScraper::new(creds, fetch)
        .unwrap()
        .with_interval(std::time::Duration::ZERO);
    let rom = tabularium_core::library::Rom {
        id: 1,
        system: "gb".into(),
        path: "roms/gb/Tetris (World).gb".into(),
        files: vec![],
        stem: "Tetris (World)".into(),
        title: "Tetris".into(),
        key: "tetris".into(),
        regions: vec![],
        languages: vec![],
        revision: vec![0],
        disc: None,
        flags: Default::default(),
        verified: false,
        crc: Some("46df91ad".into()),
        content_size: Some(32768),
        total_size: 32768,
        status: "active".into(),
        status_reason: None,
        alt_name: None,
        source: None,
        ..Default::default()
    };
    let gb = systems::get("gb").unwrap();
    let png = |url: &str| [b"\x89PNG\r\n\x1a\n".as_slice(), url.as_bytes()].concat();
    assert_eq!(
        ss.fetch(&rom, gb, "boxart").unwrap().unwrap(),
        png("https://m/box")
    );
    assert_eq!(
        ss.fetch(&rom, gb, "snap").unwrap().unwrap(),
        png("https://m/ss")
    );
    assert!(ss.fetch(&rom, gb, "wheel").unwrap().is_none());
    // An error page in place of a picture isn't taken as the art.
    assert!(matches!(
        ss.fetch(&rom, gb, "title"),
        Err(ScrapeError::Skip(_))
    ));
    let calls = calls.lock().unwrap();
    let api: Vec<&String> = calls.iter().filter(|c| c.contains("jeuInfos")).collect();
    assert_eq!(api.len(), 1);
    assert!(
        api[0].contains("crc=46DF91AD")
            && api[0].contains("systemeid=9")
            && api[0].contains("romtaille=32768")
    );
    assert!(ScreenScraper::new(Credentials::default(), Arc::new(|_: &str| Ok(None))).is_err());
    assert_eq!(pick_media(&[], "boxart"), None);
}

/// A game whose lookup fails is asked about once per run, not again for
/// each kind of image.
#[test]
fn screenscraper_remembers_failed_lookups() {
    let calls = Arc::new(Mutex::new(0));
    let c2 = calls.clone();
    let fetch: Fetcher = Arc::new(
        move |_: &str| -> std::result::Result<Option<Vec<u8>>, HttpError> {
            *c2.lock().unwrap() += 1;
            Err(HttpError::Status(500))
        },
    );
    let creds = Credentials {
        dev_id: "d".into(),
        dev_password: "p".into(),
        ..Default::default()
    };
    let mut ss = ScreenScraper::new(creds, fetch)
        .unwrap()
        .with_interval(std::time::Duration::ZERO);
    let rom = tabularium_core::library::Rom {
        id: 7,
        system: "gb".into(),
        stem: "Tetris (World)".into(),
        crc: Some("46df91ad".into()),
        total_size: 32768,
        ..Default::default()
    };
    let gb = systems::get("gb").unwrap();
    for kind in ["boxart", "snap", "title", "mix", "wheel"] {
        assert!(ss.fetch(&rom, gb, kind).is_err());
    }
    assert!(ss.stand_in_cover(&rom, gb).is_err());
    assert_eq!(*calls.lock().unwrap(), 1);
}

#[test]
fn recognises_cloud_synced_folders() {
    use std::path::Path;
    use tabularium_core::detect::cloud_folder;
    let icloud = "/Users/me/Library/Mobile Documents/com~apple~CloudDocs/ROMs";
    assert_eq!(cloud_folder(Path::new(icloud)), Some("iCloud Drive"));
    let dropbox = "/Users/me/Library/CloudStorage/Dropbox/ROMs";
    assert_eq!(cloud_folder(Path::new(dropbox)), Some("Dropbox"));
    let onedrive = "C:\\Users\\me\\OneDrive\\ROMs";
    assert_eq!(cloud_folder(Path::new(onedrive)), Some("OneDrive"));
    assert_eq!(cloud_folder(Path::new("/Users/me/ROMs")), None);
    assert_eq!(cloud_folder(Path::new("/Users/me/Documents/ROMs")), None);
}

fn cue_set(dir: &Path, sheet: &str, track: &str, data: &[u8]) {
    write(&dir.join(track), data);
    write(
        &dir.join(sheet),
        format!("FILE \"{track}\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n")
            .as_bytes(),
    );
}

#[test]
fn disc_games_are_compared_by_their_tracks_not_file_names() -> Result<()> {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src/PS1");
    let disc = rand(300_000, "same disc");
    cue_set(&src, "Game A.cue", "Game A.bin", &disc);
    cue_set(&src, "Copy of A.cue", "track01 renamed.bin", &disc);
    cue_set(
        &src,
        "Game B.cue",
        "Game B.bin",
        &rand(300_000, "other disc"),
    );
    let lib = Library::create(&tmp.path().join("lib"))?;
    let rep = import(
        &lib,
        &[tmp.path().join("src")],
        &ImportOptions::default(),
        &Silent,
    )?;
    assert_eq!(rep.added.get("psx"), Some(&2), "{rep:?}");
    assert_eq!(rep.duplicates.len(), 1, "{rep:?}");
    assert!(lib.disc_games_to_recheck()?.is_empty());
    Ok(())
}

#[test]
fn older_disc_games_are_rechecked_by_their_tracks() -> Result<()> {
    let tmp = tempfile::tempdir().unwrap();
    let disc = rand(300_000, "same disc");
    let lib_dir = tmp.path().join("lib");
    let lib = Library::create(&lib_dir)?;
    cue_set(
        &tmp.path().join("one/PS1"),
        "Game A.cue",
        "Game A.bin",
        &disc,
    );
    import(
        &lib,
        &[tmp.path().join("one")],
        &ImportOptions::default(),
        &Silent,
    )?;
    // Make that game look like it was added by an older version, which
    // checksummed the .cue sheet.
    let db = rusqlite::Connection::open(lib_dir.join("library.db")).unwrap();
    db.execute(
        "UPDATE roms SET crc = 'deadbeef', content_size = 70, crc_v = 0",
        [],
    )
    .unwrap();
    cue_set(
        &tmp.path().join("two/PS1"),
        "A copy.cue",
        "a copy.bin",
        &disc,
    );
    let rep = import(
        &lib,
        &[tmp.path().join("two")],
        &ImportOptions::default(),
        &Silent,
    )?;
    assert_eq!(rep.duplicates.len(), 0, "old checksum hides the copy");
    let roms = lib.active()?;
    assert!(tabularium_core::filters::exact_duplicates(&roms).is_empty());

    assert_eq!(lib.disc_games_to_recheck()?.len(), 1);
    assert_eq!(lib.recheck_disc_games(&Silent)?, 1);
    assert!(lib.disc_games_to_recheck()?.is_empty());
    let dupes = tabularium_core::filters::exact_duplicates(&lib.active()?);
    assert_eq!(dupes.len(), 1, "the copy is found once rechecked");
    Ok(())
}

#[test]
fn folders_of_dos_games_are_searched_not_imported_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let dos = tmp.path().join("src/DOS");
    // A group of games: no files of its own, several game folders inside.
    write(&dos.join("Sierra/Kings Quest/KQ1.EXE"), &rand(2000, "kq1"));
    write(&dos.join("Sierra/Space Quest/SQ1.EXE"), &rand(2000, "sq1"));
    // A game installed in a single subfolder stays one game.
    write(&dos.join("Doom/DOOM/DOOM.EXE"), &rand(2000, "doom"));
    // An ordinary game folder.
    write(&dos.join("Commander Keen/KEEN1.EXE"), &rand(2000, "keen"));
    let found = tabularium_core::detect::scan(&[tmp.path().join("src")], None, &|| false);
    let mut names: Vec<String> = found
        .sets
        .iter()
        .filter(|s| s.system.map(|s| s.id) == Some("dos"))
        .map(|s| s.main.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["Commander Keen", "Doom", "Kings Quest", "Space Quest"]
    );
}

#[test]
fn moving_duplicates_puts_them_in_the_trash_not_left_behind() -> Result<()> {
    let tmp = tempfile::tempdir().unwrap();
    let make = |name: &str| {
        let dir = tmp.path().join(name).join("NES");
        for i in 0..5 {
            write(
                &dir.join(format!("Game {i}.nes")),
                &rand(4096, &format!("nes{i}")),
            );
        }
        tmp.path().join(name)
    };
    let lib = Library::create(&tmp.path().join("lib"))?;
    let moving = ImportOptions {
        move_files: true,
        ..Default::default()
    };
    let first = make("first");
    let rep = import(&lib, std::slice::from_ref(&first), &moving, &Silent)?;
    assert_eq!(rep.added_total(), 5);
    let second = make("second");
    let rep = import(&lib, std::slice::from_ref(&second), &moving, &Silent)?;
    assert_eq!(
        (
            rep.added_total(),
            rep.duplicates.len(),
            rep.duplicates_trashed
        ),
        (0, 5, 5)
    );
    let left = walkdir::WalkDir::new(&second)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .count();
    assert_eq!(left, 0, "the source folder is emptied");
    assert_eq!(lib.active()?.len(), 5);
    assert_eq!(lib.roms(&[], "trashed")?.len(), 5);
    // Copying leaves the source alone.
    let third = make("third");
    let rep = import(
        &lib,
        std::slice::from_ref(&third),
        &ImportOptions::default(),
        &Silent,
    )?;
    assert_eq!((rep.duplicates.len(), rep.duplicates_trashed), (5, 0));
    assert!(third.join("NES/Game 0.nes").exists());
    Ok(())
}

/// Counts, at each step of an import, how many games another connection
/// can see saved in the library.
struct SavedSoFar {
    db: std::path::PathBuf,
    seen: Mutex<Vec<(usize, i64)>>,
}

impl tabularium_core::progress::Reporter for SavedSoFar {
    fn progress(&self, done: usize, _: usize, current: &str) {
        // Only the import steps themselves, named by the game's file.
        if !current.starts_with("Game ") {
            return;
        }
        let db = rusqlite::Connection::open(&self.db).unwrap();
        let n: i64 = db
            .query_row("SELECT COUNT(*) FROM roms", [], |r| r.get(0))
            .unwrap();
        self.seen.lock().unwrap().push((done, n));
    }
    fn log(&self, _: String) {}
}

#[test]
fn a_move_import_saves_each_game_as_it_goes() -> Result<()> {
    // Moving takes files out of the source at once. If records were only
    // saved every 200 games, a crash mid-import would leave moved files in
    // the library that nothing knows about.
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src/NES");
    for i in 0..5 {
        write(
            &src.join(format!("Game {i}.nes")),
            &rand(4096, &format!("move{i}")),
        );
    }
    let lib = Library::create(&tmp.path().join("lib"))?;
    let rep = SavedSoFar {
        db: lib.root.join("library.db"),
        seen: Mutex::new(vec![]),
    };
    let moving = ImportOptions {
        move_files: true,
        ..Default::default()
    };
    import(&lib, &[tmp.path().join("src")], &moving, &rep)?;
    let seen = rep.seen.into_inner().unwrap();
    assert_eq!(seen.len(), 5, "{seen:?}");
    for (done, saved) in &seen {
        assert_eq!(*saved, *done as i64, "before game {done}: {seen:?}");
    }
    Ok(())
}

#[test]
fn an_unreadable_gamelist_is_left_alone() {
    // One bad character in a gamelist.xml written by another scraper used
    // to make it read as empty, and the next export wrote over it.
    let tmp = tempfile::tempdir().unwrap();
    let gl = tmp.path().join("roms/gb/gamelist.xml");
    let original = b"<gameList><game><path>./Tetris.gb</path><playcount>12</playcount>\
                     <desc>Blocks & lines</desc></game></gameList>";
    write(&gl, original);
    let entry = profiles::GamelistEntry {
        path: "./Zelda.gb".into(),
        name: "Zelda".into(),
        image: None,
    };
    assert!(profiles::write_gamelist(&gl, &[entry]).is_err());
    assert!(profiles::remove_from_gamelist(&gl, &["./Tetris.gb".into()]).is_err());
    assert_eq!(fs::read(&gl).unwrap(), original);

    // A missing gamelist still starts a new one.
    let new = tmp.path().join("roms/nes/gamelist.xml");
    let entry = profiles::GamelistEntry {
        path: "./Metroid.nes".into(),
        name: "Metroid".into(),
        image: None,
    };
    profiles::write_gamelist(&new, &[entry]).unwrap();
    assert_eq!(profiles::gamelist_games(&new).len(), 1);
}

#[test]
fn one_game_one_rom_keeps_different_japanese_only_titles() {
    use tabularium_core::filters::pick_1g1r;
    use tabularium_core::library::Rom;
    use tabularium_core::naming;
    let rom = |id: i64, stem: &str| {
        let p = naming::parse(stem);
        Rom {
            id,
            system: "nes".into(),
            stem: stem.into(),
            title: p.title,
            key: p.key,
            regions: p.regions,
            revision: p.revision,
            status: "active".into(),
            ..Default::default()
        }
    };
    let roms = vec![
        rom(1, "ドラゴンクエスト (Japan)"),
        rom(2, "ファイナルファンタジー (Japan)"),
        rom(3, "ドラゴンクエスト (Japan) (Rev 1)"),
    ];
    assert!(roms.iter().all(|r| r.key.is_empty()));
    let (kept, dropped) = pick_1g1r(roms, &["Japan".to_string()]);
    // Two different games: both stay, and only the older Dragon Quest goes.
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert!(kept.iter().any(|r| r.id == 2));
    assert_eq!(dropped.len(), 1);
    assert!(dropped.contains_key(&1) || dropped.contains_key(&3));
}
