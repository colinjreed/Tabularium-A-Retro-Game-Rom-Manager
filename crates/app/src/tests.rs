//! UI tests: drive the real app with egui_kittest, find widgets by their
//! accessible names, click them, and (with `--features snapshots`) compare
//! screenshots against the saved images in `tests/snapshots`.

use crate::app::RomApp;
use crate::themes::ThemeId;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use tabularium_core::import::{import, ImportOptions};
use tabularium_core::library::Library;
use tabularium_core::progress::Silent;

/// The theme is global, so tests that build the app take turns.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// A library with a few made-up games in it.
fn sample_library(dir: &Path) -> std::path::PathBuf {
    let src = dir.join("src");
    for (folder, name) in [
        ("gb", "Puzzle Quest (USA).gb"),
        ("gb", "Space Race (Europe).gb"),
        ("snes", "Dragon Path (Japan).sfc"),
        ("megadrive", "Blue Hedgehog (World).md"),
    ] {
        std::fs::create_dir_all(src.join(folder)).unwrap();
        std::fs::write(src.join(folder).join(name), name.as_bytes()).unwrap();
    }
    let root = dir.join("lib");
    let lib = Library::create(&root).unwrap();
    let opts = ImportOptions {
        fetch: Some(Arc::new(|_: &str| Ok(None))),
        ..Default::default()
    };
    import(&lib, &[src], &opts, &Silent).unwrap();
    root
}

fn app_harness(library: Option<std::path::PathBuf>, theme: ThemeId) -> Harness<'static, RomApp> {
    Harness::builder()
        .with_size(egui::vec2(1280.0, 820.0))
        .build_eframe(move |cc| {
            let mut app = RomApp::new(cc, None);
            app.boot = None;
            app.settings.animations = false;
            app.settings.theme = theme;
            crate::themes::apply(&cc.egui_ctx, theme, &app.base_styles);
            if let Some(p) = library.clone() {
                app.open_library(p);
            }
            app
        })
}

#[test]
fn welcome_screen_without_a_library() {
    let _g = one_at_a_time();
    let mut h = app_harness(None, ThemeId::Standard);
    h.run();
    h.get_by_label("Welcome to Tabularium");
    h.get_by_label("Start a new library");
    h.get_by_label("Open an existing library");
}

#[test]
fn every_page_opens() {
    let _g = one_at_a_time();
    let tmp = tempfile::tempdir().unwrap();
    let mut h = app_harness(Some(sample_library(tmp.path())), ThemeId::Standard);
    h.run();
    // The library lists the games.
    assert!(h.query_by_label_contains("Puzzle Quest").is_some());
    assert!(h.query_by_label_contains("Blue Hedgehog").is_some());
    for page in [
        "Import", "Tidy up", "SD cards", "BIOS", "Settings", "Library",
    ] {
        // The sidebar comes first; a page may have its own button of the same name.
        h.get_all_by_role_and_label(Role::Button, page)
            .next()
            .unwrap()
            .click();
        h.run();
        assert_eq!(h.state().page.label().2, page);
    }
}

#[test]
fn sidebar_collapses_to_icons() {
    let _g = one_at_a_time();
    let tmp = tempfile::tempdir().unwrap();
    let mut h = app_harness(Some(sample_library(tmp.path())), ThemeId::Standard);
    h.run();
    h.get_by_label("Collapse the sidebar").click();
    h.run();
    assert!(h.state().settings.nav_collapsed);
    // The pages keep their names (for screen readers) and still work.
    h.get_all_by_role_and_label(Role::Button, "Tidy up")
        .next()
        .unwrap()
        .click();
    h.run();
    assert_eq!(h.state().page.label().2, "Tidy up");
    h.get_by_label("Expand the sidebar").click();
    h.run();
    assert!(!h.state().settings.nav_collapsed);
}

#[test]
fn library_search_filters_games() {
    let _g = one_at_a_time();
    let tmp = tempfile::tempdir().unwrap();
    let mut h = app_harness(Some(sample_library(tmp.path())), ThemeId::Standard);
    h.run();
    h.state_mut().view.search = "hedgehog".into();
    h.run();
    assert!(h.query_by_label_contains("Blue Hedgehog").is_some());
    assert!(h.query_by_label_contains("Puzzle Quest").is_none());
}

/// Run the app until its background job is done.
fn finish_job(h: &mut Harness<'static, RomApp>) {
    // Generous, for slow CI machines.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while std::time::Instant::now() < until {
        h.run_steps(2);
        if !h.state().busy() {
            h.run_steps(2);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("the job didn't finish");
}

#[test]
fn saves_are_backed_up_and_put_back() {
    let _g = one_at_a_time();
    let tmp = tempfile::tempdir().unwrap();
    let root = sample_library(tmp.path());
    let lib = Library::open(&root).unwrap();
    let col = tabularium_core::collection::Collection {
        name: "Mini".into(),
        profile: "onion".into(),
        ..Default::default()
    };
    col.save(&lib).unwrap();
    let card = tmp.path().join("card");
    let srm = card.join("Saves/CurrentProfile/saves/Gambatte/Puzzle Quest (USA).srm");
    std::fs::create_dir_all(srm.parent().unwrap()).unwrap();
    std::fs::write(&srm, b"level 9").unwrap();

    let mut h = app_harness(Some(root.clone()), ThemeId::Standard);
    h.run();
    h.get_all_by_role_and_label(Role::Button, "SD cards")
        .next()
        .unwrap()
        .click();
    h.run();
    h.get_by_label_contains("Mini").click();
    h.run();
    h.get_all_by_role_and_label(Role::Button, "Copy")
        .next()
        .unwrap()
        .click();
    h.state_mut().cards.dest = Some(card.clone());
    h.run();
    h.get_by_label("Back up saves now").click();
    finish_job(&mut h);
    assert_eq!(tabularium_core::saves::list(&root, "Mini").len(), 1);

    std::fs::write(&srm, b"oops").unwrap();
    h.get_by_label_contains("Save backups (1)").click();
    h.run();
    h.get_by_label("Restore…").click();
    h.run();
    h.get_by_label("Put these saves back on the card?");
    h.get_by_label("Restore").click();
    finish_job(&mut h);
    assert_eq!(std::fs::read(&srm).unwrap(), b"level 9");
    // The overwritten save was kept too.
    assert_eq!(tabularium_core::saves::list(&root, "Mini").len(), 2);
}

#[test]
fn retroachievements_are_checked_and_shown() {
    let _g = one_at_a_time();
    let tmp = tempfile::tempdir().unwrap();
    let root = sample_library(tmp.path());
    // Fresh game lists in the cache, so the check needs no network.
    let lib = Library::open(&root).unwrap();
    let cache = tabularium_core::metadata::cache_dir(&lib).join("retroachievements");
    std::fs::create_dir_all(&cache).unwrap();
    let puzzle = {
        use md5::Digest;
        md5::Md5::digest(b"Puzzle Quest (USA).gb")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    std::fs::write(
        cache.join("4.json"),
        format!(
            r#"[{{"Title":"Puzzle Quest","ID":7,"NumAchievements":12,"Points":90,"Hashes":["{puzzle}"]}},
               {{"Title":"Space Race","ID":8,"NumAchievements":3,"Points":20,"Hashes":["0000"]}}]"#
        ),
    )
    .unwrap();
    for c in [1, 3] {
        std::fs::write(cache.join(format!("{c}.json")), "[]").unwrap();
    }
    drop(lib);

    let mut h = app_harness(Some(root.clone()), ThemeId::Standard);
    h.run();
    h.get_all_by_role_and_label(Role::Button, "Settings")
        .next()
        .unwrap()
        .click();
    h.ctx
        .data_mut(|d| d.insert_persisted(egui::Id::unique("settings-tab"), 3u8));
    h.run();
    h.get_by_label("Web API key").click();
    h.run();
    h.get_by_label("Web API key").type_text("test-key");
    h.run();
    assert_eq!(h.state().settings.retroachievements_key, "test-key");
    h.get_by_label("Check library").click();
    finish_job(&mut h);

    h.get_all_by_role_and_label(Role::Button, "Tidy up")
        .next()
        .unwrap()
        .click();
    h.run();
    h.get_by_label_contains("1 game has achievements");
    // The other version is listed on the right, with a link to the game.
    h.get_by_label("1 game needs another version");
    h.get_by_label_contains("Space Race · 3 achievements");

    h.get_all_by_role_and_label(Role::Button, "Library")
        .next()
        .unwrap()
        .click();
    h.run();
    h.state_mut().view.achievements = crate::pages::library::RaFilter::Yes;
    h.run();
    assert!(h.query_by_label_contains("Puzzle Quest").is_some());
    assert!(h.query_by_label_contains("Space Race").is_none());
    h.get_by_label_contains("Puzzle Quest").click();
    h.run();
    h.get_by_label_contains("12 achievements, 90 points");
}

#[test]
fn disc_games_are_compressed_to_chd() {
    let _g = one_at_a_time();
    let tmp = tempfile::tempdir().unwrap();
    let root = sample_library(tmp.path());
    // A PlayStation disc: a .cue and its .bin.
    let src = tmp.path().join("discs").join("psx");
    std::fs::create_dir_all(&src).unwrap();
    let bin: Vec<u8> = (0..2352u32 * 300).map(|i| (i % 251) as u8).collect();
    std::fs::write(src.join("Moon Base (USA).bin"), &bin).unwrap();
    std::fs::write(
        src.join("Moon Base (USA).cue"),
        "FILE \"Moon Base (USA).bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n",
    )
    .unwrap();
    let lib = Library::open(&root).unwrap();
    let opts = ImportOptions {
        fetch: Some(Arc::new(|_: &str| Ok(None))),
        ..Default::default()
    };
    import(&lib, &[tmp.path().join("discs")], &opts, &Silent).unwrap();
    drop(lib);

    let mut h = app_harness(Some(root.clone()), ThemeId::Standard);
    h.run();
    h.get_all_by_role_and_label(Role::Button, "Tidy up")
        .next()
        .unwrap()
        .click();
    h.run();
    h.get_by_label_contains("1 disc game takes");
    h.get_by_label("Compress…").click();
    h.run();
    h.get_by_label_contains("PlayStation · 1 game ·");
    h.get_by_label_contains("Compress 1 game ·").click();
    finish_job(&mut h);
    h.get_by_label("Every disc game is a compressed CHD");
    let game = h
        .state()
        .data
        .roms
        .iter()
        .find(|r| r.system == "psx")
        .unwrap()
        .clone();
    assert!(game.path.ends_with("Moon Base (USA).chd"), "{}", game.path);
    assert!(root.join(&game.path).is_file());
    // The originals are in the Trash.
    assert_eq!(h.state().data.trashed.len(), 1);
}

/// A task's notes about single games are a click away from its result.
#[test]
fn task_details_can_be_read() {
    let _g = one_at_a_time();
    let tmp = tempfile::tempdir().unwrap();
    let mut h = app_harness(Some(sample_library(tmp.path())), ThemeId::Standard);
    h.state_mut().notify_err(
        "Moved 38 games to the trash. You can restore them from Library > Trash. \
         2 games couldn't be moved: see Details.",
    );
    h.state_mut().job_log = Some((
        "Moving games to the trash".into(),
        vec![
            "Space Race (Europe): the file is open in another program".into(),
            "Puzzle Quest (USA): permission denied".into(),
        ],
    ));
    h.run();
    h.get_by_label("Details").click();
    h.run();
    h.get_by_label("Moving games to the trash");
    assert!(h
        .query_by_label_contains("the file is open in another program")
        .is_some());
    if let Ok(dir) = std::env::var("TABULARIUM_SHOT_DIR") {
        #[cfg(feature = "snapshots")]
        h.render()
            .unwrap()
            .save(std::path::Path::new(&dir).join("details.png"))
            .unwrap();
        let _ = dir;
    }
    h.get_by_label("Close").click();
    h.run();
    assert!(!h.state().show_job_log);
}

/// Screenshots of each theme's library page, compared with the saved ones.
/// Run `UPDATE_SNAPSHOTS=1 cargo test -p tabularium --features snapshots`
/// to accept a change on purpose.
#[cfg(feature = "snapshots")]
#[test]
fn theme_snapshots() {
    let _g = one_at_a_time();
    // A fixed folder: the library's path shows in the sidebar.
    let dir = std::env::temp_dir().join("tabularium-snapshots");
    let _ = std::fs::remove_dir_all(&dir);
    let lib = sample_library(&dir);
    let mut results = egui_kittest::SnapshotResults::new();
    for theme in ThemeId::ALL {
        let mut h = app_harness(Some(lib.clone()), theme);
        h.run();
        results.add(h.try_snapshot(format!("library_{theme:?}").to_lowercase()));
    }
    let mut h = app_harness(None, ThemeId::Standard);
    h.run();
    results.add(h.try_snapshot("welcome"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Remakes the README screenshots in `docs/screenshots` from a library of
/// your own (it's copied first, so it isn't changed):
///
/// ```sh
/// TABULARIUM_DEMO_LIBRARY="/path/to/ROM Library" \
///     cargo test -p tabularium --features snapshots -- --ignored readme_screenshots
/// ```
#[cfg(feature = "snapshots")]
#[test]
#[ignore = "needs a demo library; run by hand to update the README pictures"]
fn readme_screenshots() {
    use image::imageops::{overlay, resize, FilterType};
    let _g = one_at_a_time();
    let src = std::env::var_os("TABULARIUM_DEMO_LIBRARY")
        .expect("set TABULARIUM_DEMO_LIBRARY to a library folder");
    // Copied to a fixed path, since the path shows in the sidebar.
    let lib = std::env::temp_dir().join("ROM Library");
    let _ = std::fs::remove_dir_all(&lib);
    copy_dir(Path::new(&src), &lib);
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/screenshots");
    let save = |img: &image::RgbaImage, name: &str| {
        image::DynamicImage::ImageRgba8(img.clone())
            .to_rgb8()
            .save(out.join(format!("{name}.png")))
            .unwrap();
    };
    let shot = |theme: ThemeId, setup: &dyn Fn(&mut Harness<'static, RomApp>)| {
        let mut h = app_harness(Some(lib.clone()), theme);
        h.run();
        setup(&mut h);
        h.run();
        // No mouse pointer or hover highlight in the picture.
        h.event(egui::Event::PointerGone);
        h.run();
        h.render().unwrap()
    };
    let select = |h: &mut Harness<'static, RomApp>, stem: &str| {
        let app = h.state_mut();
        let id = app
            .data
            .roms
            .iter()
            .find(|r| r.stem.starts_with(stem))
            .unwrap()
            .id;
        app.view.selected.insert(id);
    };
    let open_page = |h: &mut Harness<'static, RomApp>, page: &str| {
        h.get_all_by_role_and_label(Role::Button, page)
            .next()
            .unwrap()
            .click();
        h.run();
    };

    save(
        &shot(ThemeId::Standard, &|h| select(h, "Sonic The Hedgehog (")),
        "library",
    );
    save(
        &shot(ThemeId::Standard, &|h| {
            open_page(h, "SD cards");
            h.get_by_label_contains("My handheld").click();
        }),
        "sd-card",
    );
    save(
        &shot(ThemeId::Standard, &|h| open_page(h, "Tidy up")),
        "tidy-up",
    );

    // Four themes in a 2×2 grid.
    let themes = [
        (ThemeId::Nes, "Super Metroid"),
        (ThemeId::GameBoy, "Pokemon - Red"),
        (ThemeId::AtomicPurple, "Golden Sun"),
        (ThemeId::Cyberpunk, "Chrono Trigger"),
    ];
    let mut grid = image::RgbaImage::from_pixel(1280 + 12, 820 + 12, image::Rgba([0, 0, 0, 0]));
    for (i, (theme, game)) in themes.into_iter().enumerate() {
        let img = shot(theme, &|h| select(h, game));
        let small = resize(&img, 640, 410, FilterType::Lanczos3);
        let (x, y) = ((i % 2) as i64 * 652, (i / 2) as i64 * 422);
        overlay(&mut grid, &small, x, y);
    }
    grid.save(out.join("themes.png")).unwrap();
    let _ = std::fs::remove_dir_all(&lib);
}

#[cfg(feature = "snapshots")]
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}
