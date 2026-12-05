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
