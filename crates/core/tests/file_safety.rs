//! Fixes from the Dec 16 code audit for things that could lose or damage
//! files: each test sets up the situation that went wrong.

use std::fs;
use std::path::Path;
use std::sync::Mutex;
use tabularium_core::bios::{self, ImportOutcome};
use tabularium_core::collection::{self, Collection, ExportOptions, MANIFEST_DIR};
use tabularium_core::import::{import, ImportOptions};
use tabularium_core::library::Library;
use tabularium_core::progress::{Reporter, Silent};

fn write(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

fn library_with(files: &[(&str, &[u8])]) -> (tempfile::TempDir, Library) {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    for (name, data) in files {
        write(&src.join(name), data);
    }
    let lib = Library::create(&tmp.path().join("lib")).unwrap();
    import(&lib, &[src], &ImportOptions::default(), &Silent).unwrap();
    (tmp, lib)
}

// Audit item 10: card sync only deletes inside the card.
#[test]
fn card_sync_never_deletes_outside_the_card() {
    let (tmp, lib) = library_with(&[("GB/Tetris.gb", b"tetris"), ("GB/Kirby.gb", b"kirby")]);
    let col = Collection {
        name: "test".into(),
        profile: "emulationstation".into(),
        ..Default::default()
    };
    col.save(&lib).unwrap();
    let card = tmp.path().join("card");
    let opts = ExportOptions {
        ignore_free_space: true,
        ..Default::default()
    };
    collection::export(&lib, &col, &card, &opts, &Silent).unwrap();

    // A damaged (or hand-edited) file list on the card names files elsewhere.
    let outside = tmp.path().join("precious.txt");
    write(&outside, b"keep me");
    let manifest = card.join(MANIFEST_DIR).join("test.json");
    let mut v: serde_json::Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    let files = v["files"].as_array_mut().unwrap();
    files.push("../precious.txt".into());
    files.push(outside.to_string_lossy().to_string().into());
    fs::write(&manifest, serde_json::to_vec(&v).unwrap()).unwrap();

    let rep = collection::export(
        &lib,
        &col,
        &card,
        &ExportOptions { sync: true, ..opts },
        &Silent,
    )
    .unwrap();
    assert_eq!(fs::read(&outside).unwrap(), b"keep me");
    assert_eq!(rep.removed, 0, "{:?}", rep.planned);
    assert!(
        rep.warnings.iter().any(|w| w.contains("precious.txt")),
        "{:?}",
        rep.warnings
    );
}

// Audit item 11: renaming a card setup by capitals only keeps it.
#[test]
fn renaming_a_card_setup_by_capitals_keeps_it() {
    let (_tmp, lib) = library_with(&[]);
    let mut col = Collection {
        name: "Miyoo".into(),
        profile: "onion".into(),
        ..Default::default()
    };
    col.save(&lib).unwrap();
    col.name = "miyoo".into();
    col.save_renamed(&lib, "Miyoo").unwrap();
    assert_eq!(collection::list(&lib), ["miyoo"]);
    assert_eq!(Collection::load(&lib, "miyoo").unwrap().profile, "onion");

    // An ordinary rename still removes the old file.
    col.name = "Handheld".into();
    col.save_renamed(&lib, "miyoo").unwrap();
    assert_eq!(collection::list(&lib), ["Handheld"]);

    // Capitals don't make a name free, but the setup's own name is fine.
    let names = vec!["Handheld".to_string(), "Other".to_string()];
    assert!(collection::name_taken(&names, "other", Some("Handheld")));
    assert!(collection::name_taken(&names, "OTHER", None));
    assert!(!collection::name_taken(
        &names,
        "handheld",
        Some("Handheld")
    ));
    assert!(!collection::name_taken(&names, "New one", Some("Handheld")));
}

// Audit item 12: a rename that only changes capitals never overwrites a
// different file (on Linux, "Zelda.nes" and "zelda.nes" are two files).
#[cfg(target_os = "linux")]
#[test]
fn renaming_by_capitals_never_overwrites_another_file() {
    let (_tmp, lib) = library_with(&[("NES/Zelda.nes", b"the library's zelda")]);
    let rom = lib.active().unwrap().remove(0);
    let stray = lib.root.join("roms/nes/zelda.nes");
    write(&stray, b"someone else's file");
    assert!(!lib.relocate_rom(&rom, "nes", "zelda").unwrap());
    assert_eq!(fs::read(&stray).unwrap(), b"someone else's file");
    assert_eq!(
        fs::read(lib.root.join("roms/nes/Zelda.nes")).unwrap(),
        b"the library's zelda"
    );

    // With the name free, a capitals-only rename works.
    fs::remove_file(&stray).unwrap();
    assert!(lib.relocate_rom(&rom, "nes", "ZELDA").unwrap());
    assert_eq!(
        fs::read(lib.root.join("roms/nes/ZELDA.nes")).unwrap(),
        b"the library's zelda"
    );
    assert_eq!(lib.get(rom.id).unwrap().stem, "ZELDA");
}

// Audit item 14: BIOS import keeps an existing name-only BIOS and reports
// files it couldn't copy.
#[test]
fn bios_import_keeps_name_only_files_and_reports_failures() {
    let tmp = tempfile::tempdir().unwrap();
    let lib_bios = tmp.path().join("bios");
    write(
        &lib_bios.join("neogeo.zip"),
        b"the one that matches my romset",
    );
    let dl = tmp.path().join("dl");
    write(&dl.join("neogeo.zip"), b"some other neo geo bios");
    let res = bios::import_files(std::slice::from_ref(&dl), &lib_bios, false);
    assert!(
        matches!(&res[..], [(_, ImportOutcome::KeptExisting(n))] if n == "neogeo.zip"),
        "{res:?}"
    );
    assert_eq!(
        fs::read(lib_bios.join("neogeo.zip")).unwrap(),
        b"the one that matches my romset"
    );

    // The library's bios "folder" is a file: nothing can be copied there.
    let blocked = tmp.path().join("not-a-folder");
    write(&blocked, b"x");
    let res = bios::import_files(&[dl], &blocked, false);
    assert!(
        matches!(&res[..], [(_, ImportOutcome::Failed(_))]),
        "{res:?}"
    );
}

/// Runs `f` once, the first time progress is reported.
struct OnFirstStep<F: Fn() + Sync> {
    f: F,
    done: Mutex<bool>,
}

impl<F: Fn() + Sync> Reporter for OnFirstStep<F> {
    fn progress(&self, _: usize, _: usize, _: &str) {
        let mut done = self.done.lock().unwrap();
        if !*done {
            *done = true;
            (self.f)();
        }
    }
    fn log(&self, _: String) {}
}

// Audit item 15: a game restored while the Trash is being emptied keeps its
// file and its record.
#[test]
fn restoring_while_emptying_the_trash_keeps_the_game() {
    let (_tmp, lib) = library_with(&[("GB/Tetris.gb", b"tetris"), ("GB/Kirby.gb", b"kirby")]);
    for r in lib.active().unwrap() {
        lib.trash(&r, "test").unwrap();
    }
    let trashed = lib.roms(&[], "trashed").unwrap();
    // The window restores the last game just after emptying starts.
    let window = Mutex::new(Library::open(&lib.root).unwrap());
    let last = trashed.last().unwrap().clone();
    let rep = OnFirstStep {
        f: || {
            let w = window.lock().unwrap();
            w.restore(&last).unwrap();
        },
        done: Mutex::new(false),
    };
    let out = lib.empty_trash_with(&rep).unwrap();
    assert_eq!(out.deleted, 1);
    let active = lib.active().unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].id, last.id);
    assert!(lib.root.join(&active[0].path).exists());
}
