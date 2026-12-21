//! Official names by checksum, numbering removal and Game Gear `.sms` files.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use tabularium_core::dats::{parse_dat, Dats};
use tabularium_core::http::{Fetcher, HttpError};
use tabularium_core::import::{import, ImportOptions};
use tabularium_core::library::Library;
use tabularium_core::progress::Silent;
use tabularium_core::rename::fix_library;

fn write(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

fn crc(data: &[u8]) -> String {
    format!("{:08X}", crc32fast::hash(data))
}

fn dat(entries: &[(&str, &[u8], &str)]) -> String {
    entries
        .iter()
        .map(|(name, data, ext)| {
            format!(
                "game (\n\tname \"{name}\"\n\trom ( name \"{name}.{ext}\" size {} crc {} md5 X )\n)\n",
                data.len(),
                crc(data)
            )
        })
        .collect()
}

const SONIC: &[u8] = b"sonic genesis rom data";
const STREETS: &[u8] = b"streets of rage rom";
const COLUMNS_GG: &[u8] = b"columns game gear";
const SHINOBI_GG_SMS: &[u8] = b"shinobi gg in sms format";
const GUNSTAR_USA: &[u8] = b"gunstar heroes usa release";
const GUNSTAR_JP: &[u8] = b"gunstar heroes japan release";

fn fake_net() -> Fetcher {
    let genesis = dat(&[
        ("Sonic The Hedgehog (USA, Europe)", SONIC, "md"),
        ("Streets of Rage (World)", STREETS, "md"),
        ("Gunstar Heroes (USA)", GUNSTAR_USA, "md"),
        ("Gunstar Heroes (Japan)", GUNSTAR_JP, "md"),
    ]);
    let gg = dat(&[
        ("Columns (USA, Europe)", COLUMNS_GG, "gg"),
        ("Shinobi (USA, Europe) (SMS Mode)", SHINOBI_GG_SMS, "sms"),
    ]);
    Arc::new(move |url: &str| -> Result<Option<Vec<u8>>, HttpError> {
        if url.contains("Mega%20Drive") {
            Ok(Some(genesis.clone().into_bytes()))
        } else if url.contains("Game%20Gear") {
            Ok(Some(gg.clone().into_bytes()))
        } else {
            Ok(None)
        }
    })
}

#[test]
fn import_renames_and_fixes_systems() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    // A numbered Genesis set: two known dumps, two unknown ones.
    write(&src.join("Genesis/001 Sonic.md"), SONIC);
    write(&src.join("Genesis/002 - Streets.md"), STREETS);
    write(
        &src.join("Genesis/003 - Gunstar Heroes (USA).md"),
        b"gunstar, not in list",
    );
    write(
        &src.join("Genesis/004_Golden Axe (World).md"),
        b"golden axe, not in list",
    );
    // Game Gear: a .gg, and an .sms-format GG game inside a Game Gear folder.
    write(&src.join("Game Gear/columns.gg"), COLUMNS_GG);
    write(
        &src.join("Game Gear/Some Homebrew.sms"),
        b"gg homebrew in sms format",
    );
    // An .sms file elsewhere whose checksum is in the Game Gear list.
    write(&src.join("misc/shinobi.sms"), SHINOBI_GG_SMS);
    // A real Master System game stays Master System.
    write(&src.join("misc/Alex Kidd (USA).sms"), b"alex kidd sms");

    let lib = Library::create(&tmp.path().join("lib")).unwrap();
    let opts = ImportOptions {
        fetch: Some(fake_net()),
        official_names: true,
        strip_numbers: true,
        ..Default::default()
    };
    import(&lib, &[src], &opts, &Silent).unwrap();
    let roms = lib.active().unwrap();
    let find = |stem: &str| {
        roms.iter()
            .find(|r| r.stem == stem)
            .map(|r| r.system.as_str())
    };
    assert_eq!(find("Sonic The Hedgehog (USA, Europe)"), Some("genesis"));
    assert_eq!(find("Streets of Rage (World)"), Some("genesis"));
    assert_eq!(find("Gunstar Heroes (USA)"), Some("genesis"));
    assert_eq!(find("Golden Axe (World)"), Some("genesis"));
    assert_eq!(find("Columns (USA, Europe)"), Some("gamegear"));
    assert_eq!(find("Some Homebrew"), Some("gamegear"));
    assert_eq!(find("Shinobi (USA, Europe) (SMS Mode)"), Some("gamegear"));
    assert_eq!(find("Alex Kidd (USA)"), Some("mastersystem"));
    assert!(lib
        .root
        .join("roms/genesis/Sonic The Hedgehog (USA, Europe).md")
        .exists());
    assert!(lib
        .root
        .join("roms/gamegear/Shinobi (USA, Europe) (SMS Mode).sms")
        .exists());
}

#[test]
fn fix_existing_library() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    write(&src.join("stuff/001 Sonic.md"), SONIC);
    write(&src.join("stuff/002 Something Else.md"), b"unknown 1");
    write(&src.join("stuff/003 Another Game.md"), b"unknown 2");
    write(&src.join("stuff/shinobi.sms"), SHINOBI_GG_SMS);
    let lib = Library::create(&tmp.path().join("lib")).unwrap();
    // Imported without renaming (like a library from an earlier version).
    import(&lib, &[src], &ImportOptions::default(), &Silent).unwrap();
    assert!(lib.root.join("roms/mastersystem/shinobi.sms").exists());
    // Give one ROM some artwork to check it gets renamed too.
    let sonic = lib
        .active()
        .unwrap()
        .into_iter()
        .find(|r| r.stem == "001 Sonic")
        .unwrap();
    let art = lib.media_dir("genesis", "boxart").join("001 Sonic.png");
    write(&art, b"png");
    lib.set_media(sonic.id, "boxart", Some(&art), Some("test"))
        .unwrap();

    let mut dats = Dats::new(tmp.path().join("cache"), fake_net());
    let preview = fix_library(&lib, Some(&mut dats), true, false, &Silent).unwrap();
    assert_eq!(
        preview.changes.len(),
        4,
        "{:?}",
        preview
            .changes
            .iter()
            .map(|c| &c.new_stem)
            .collect::<Vec<_>>()
    );
    assert!(lib.root.join("roms/genesis/001 Sonic.md").exists()); // preview changes nothing

    let rep = fix_library(&lib, Some(&mut dats), true, true, &Silent).unwrap();
    assert_eq!(rep.applied, 4);
    assert!(lib
        .root
        .join("roms/genesis/Sonic The Hedgehog (USA, Europe).md")
        .exists());
    assert!(lib.root.join("roms/genesis/Something Else.md").exists());
    assert!(lib
        .root
        .join("roms/gamegear/Shinobi (USA, Europe) (SMS Mode).sms")
        .exists());
    let roms = lib.active().unwrap();
    let sonic = roms.iter().find(|r| r.stem.starts_with("Sonic")).unwrap();
    assert_eq!(sonic.regions, vec!["USA", "Europe"]);
    let media = lib.media(sonic.id).unwrap();
    assert!(media["boxart"].ends_with("Sonic The Hedgehog (USA, Europe).png"));
    // Running again finds nothing more to do.
    assert!(fix_library(&lib, Some(&mut dats), true, false, &Silent)
        .unwrap()
        .changes
        .is_empty());
}

/// Live check of the real No-Intro lists (run with `cargo test -- --ignored`).
#[test]
#[ignore]
fn live_no_intro() {
    let fetch = tabularium_core::http::default_fetcher();
    for sys in ["genesis", "gamegear", "nes", "snes", "gba"] {
        let url = tabularium_core::dats::dat_url(sys).unwrap();
        let body = fetch(&url).unwrap().unwrap();
        let map = parse_dat(&String::from_utf8_lossy(&body));
        let sample = map
            .values()
            .find(|v| v.starts_with("Sonic") || v.starts_with("Super Mario"))
            .cloned();
        println!("{sys}: {} entries, e.g. {sample:?}", map.len());
        assert!(map.len() > 500);
    }
}

/// Builds a numbered demo library at $DEMO_DIR (run with `cargo test -- --ignored`).
#[test]
#[ignore]
fn demo_numbered_library() {
    let Ok(dir) = std::env::var("DEMO_DIR") else {
        return;
    };
    let dir = Path::new(&dir);
    let src = dir.join("src");
    for (i, t) in [
        "Sonic The Hedgehog (USA, Europe)",
        "Streets of Rage 2 (USA)",
        "Gunstar Heroes (USA)",
        "Altered Beast (USA, Europe)",
        "Ecco the Dolphin (USA, Europe)",
        "Golden Axe (World)",
    ]
    .iter()
    .enumerate()
    {
        write(
            &src.join(format!("Genesis/{:03} {t}.md", 120 - i * 17)),
            t.as_bytes(),
        );
    }
    let lib = Library::create(&dir.join("lib")).unwrap();
    import(&lib, &[src], &ImportOptions::default(), &Silent).unwrap();
}

#[test]
fn taken_names_can_be_merged_or_trashed() {
    use tabularium_core::rename::{resolve_conflicts, Resolution};
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    // An unlisted dump already has Sonic's official name; the listed one
    // arrives numbered.
    write(
        &src.join("a/Sonic The Hedgehog (USA, Europe).md"),
        b"an older, unlisted sonic dump",
    );
    write(&src.join("b/001 Sonic.md"), SONIC);
    // Numbered copies of games already in the library under the plain name.
    write(&src.join("c/0001 - Gunstar.md"), b"gunstar one");
    write(&src.join("d/Gunstar.md"), b"gunstar two");
    write(&src.join("e/0002 - Columns.md"), b"columns one");
    write(&src.join("f/Columns.md"), b"columns two");
    let lib = Library::create(&tmp.path().join("lib")).unwrap();
    import(&lib, &[src], &ImportOptions::default(), &Silent).unwrap();
    let numbered = lib
        .active()
        .unwrap()
        .into_iter()
        .find(|r| r.stem == "0001 - Gunstar")
        .unwrap();
    lib.add_tag(&[numbered.id], "favourites").unwrap();
    lib.set_played(&[numbered.id], 1).unwrap();

    let mut dats = Dats::new(tmp.path().join("cache"), fake_net());
    let rep = fix_library(&lib, Some(&mut dats), true, true, &Silent).unwrap();
    assert_eq!(rep.applied, 0);
    assert_eq!(rep.conflicts.len(), 3, "{:?}", rep.conflicts);
    let by = |stem: &str| {
        rep.conflicts
            .iter()
            .find(|c| c.change.rom.stem == stem)
            .unwrap()
            .clone()
    };
    let sonic = by("001 Sonic");
    assert_eq!(
        sonic.holder.as_ref().unwrap().stem,
        "Sonic The Hedgehog (USA, Europe)"
    );
    assert!(!sonic.same_content);
    // The listed dump wins the name over the unlisted one.
    assert!(sonic.can_merge());
    assert!(!sonic.keeps_holder());
    // Two different files, neither on the list: they may be two different
    // games, so Merge won't trash either.
    let gunstar = by("0001 - Gunstar");
    assert!(!gunstar.can_merge());

    let merged = resolve_conflicts(
        &lib,
        &[sonic.clone(), gunstar.clone()],
        Resolution::Merge,
        &Silent,
    )
    .unwrap();
    assert_eq!((merged.merged, merged.errors.len()), (1, 1), "{merged:?}");
    assert_eq!(lib.get(gunstar.change.rom.id).unwrap().status, "active");
    assert_eq!(lib.roms(&[], "trashed").unwrap().len(), 1);
    // Trash is still there for when you know it's a spare copy.
    let trashed = resolve_conflicts(
        &lib,
        &[gunstar.clone(), by("0002 - Columns")],
        Resolution::Trash,
        &Silent,
    )
    .unwrap();
    assert_eq!(trashed.trashed, 2);

    let active = lib.active().unwrap();
    let mut stems: Vec<&str> = active.iter().map(|r| r.stem.as_str()).collect();
    stems.sort();
    assert_eq!(
        stems,
        ["Columns", "Gunstar", "Sonic The Hedgehog (USA, Europe)"]
    );
    let sonic_now = active.iter().find(|r| r.stem.starts_with("Sonic")).unwrap();
    assert_eq!(
        sonic_now.id, sonic.change.rom.id,
        "the listed dump was kept"
    );
    assert_eq!(
        fs::read(
            lib.root
                .join("roms/genesis/Sonic The Hedgehog (USA, Europe).md")
        )
        .unwrap(),
        SONIC
    );
    // Nothing deleted: the copies that went are in the Trash.
    assert_eq!(lib.roms(&[], "trashed").unwrap().len(), 3);
}

#[test]
fn trashing_never_overwrites_and_lost_files_come_back() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    write(&src.join("a/Columns.md"), b"columns one");
    let lib = Library::create(&tmp.path().join("lib")).unwrap();
    import(&lib, &[src], &ImportOptions::default(), &Silent).unwrap();
    let first = lib.active().unwrap().remove(0);
    lib.trash(&first, "test").unwrap();
    // A different game with the same file name arrives and is trashed too.
    let more = tmp.path().join("more");
    write(&more.join("b/Columns.md"), b"columns two");
    import(&lib, &[more], &ImportOptions::default(), &Silent).unwrap();
    let second = lib.active().unwrap().remove(0);
    lib.trash(&second, "test").unwrap();
    // Both files survive, under different paths.
    let trashed = lib.roms(&[], "trashed").unwrap();
    assert_eq!(trashed.len(), 2);
    let paths: Vec<&str> = trashed.iter().map(|r| r.path.as_str()).collect();
    assert!(paths.contains(&"trash/genesis/Columns.md"), "{paths:?}");
    assert!(paths.contains(&"trash/genesis/2/Columns.md"), "{paths:?}");
    assert_eq!(
        fs::read(lib.root.join("trash/genesis/Columns.md")).unwrap(),
        b"columns one"
    );
    assert_eq!(
        fs::read(lib.root.join("trash/genesis/2/Columns.md")).unwrap(),
        b"columns two"
    );
    // Restoring one from the numbered folder works.
    let back = trashed.iter().find(|r| r.path.contains("/2/")).unwrap();
    lib.restore(back).unwrap();
    assert_eq!(
        fs::read(lib.root.join("roms/genesis/Columns.md")).unwrap(),
        b"columns two"
    );

    // A file moved into the trash without the database knowing (as an earlier
    // version could do) is found and put back; one that's really gone isn't.
    fs::rename(
        lib.root.join("roms/genesis/Columns.md"),
        lib.root.join("trash/genesis/3/Columns.md"),
    )
    .or_else(|_| {
        fs::create_dir_all(lib.root.join("trash/genesis/3"))?;
        fs::rename(
            lib.root.join("roms/genesis/Columns.md"),
            lib.root.join("trash/genesis/3/Columns.md"),
        )
    })
    .unwrap();
    let rep = lib.find_lost_files(&Silent).unwrap();
    assert_eq!((rep.restored, rep.missing.len()), (1, 0));
    assert_eq!(
        fs::read(lib.root.join("roms/genesis/Columns.md")).unwrap(),
        b"columns two"
    );
    fs::remove_file(lib.root.join("roms/genesis/Columns.md")).unwrap();
    let rep = lib.find_lost_files(&Silent).unwrap();
    assert_eq!(
        (rep.restored, rep.missing),
        (0, vec!["Columns".to_string()])
    );
}

#[test]
fn emptying_the_trash_deletes_only_trashed_games() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    for i in 0..450 {
        write(
            &src.join(format!("Game {i}.md")),
            format!("game {i}").as_bytes(),
        );
    }
    let lib = Library::create(&tmp.path().join("lib")).unwrap();
    import(&lib, &[src], &ImportOptions::default(), &Silent).unwrap();
    let all = lib.active().unwrap();
    assert_eq!(all.len(), 450);
    // Trash 420 (more than one batch); one lands in a numbered folder.
    for r in all.iter().take(420) {
        lib.trash(r, "test").unwrap();
    }
    let rep = lib.empty_trash_with(&Silent).unwrap();
    assert_eq!(rep.deleted, 420);
    assert_eq!(rep.kept, 0);
    assert!(lib.roms(&[], "trashed").unwrap().is_empty());
    assert_eq!(lib.active().unwrap().len(), 30);
    for r in lib.active().unwrap() {
        assert!(lib.root.join(&r.path).exists(), "{}", r.path);
    }
    // The trash folder is left empty, its system folders tidied away.
    let left: Vec<_> = fs::read_dir(lib.root.join("trash")).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn repair_finds_files_renamed_behind_the_librarys_back() {
    // What an interrupted rename left behind: the files have their new names
    // but the library still has the old ones.
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    write(&src.join("Sonic.md"), b"sonic the hedgehog");
    write(&src.join("Columns.md"), b"columns");
    write(&src.join("Gunstar.md"), b"gunstar heroes");
    let lib = Library::create(&tmp.path().join("lib")).unwrap();
    import(&lib, &[src], &ImportOptions::default(), &Silent).unwrap();
    let roms = lib.active().unwrap();
    let path_of = |stem: &str| {
        lib.root
            .join(&roms.iter().find(|r| r.stem == stem).unwrap().path)
    };
    let dir = path_of("Sonic").parent().unwrap().to_path_buf();
    fs::rename(
        path_of("Sonic"),
        dir.join("Sonic The Hedgehog (USA, Europe).md"),
    )
    .unwrap();
    fs::rename(path_of("Columns"), dir.join("Columns (World).md")).unwrap();
    // This one is really gone.
    fs::remove_file(path_of("Gunstar")).unwrap();
    // An unrelated file of the same size as Gunstar must not be taken for it.
    fs::write(dir.join("Not Gunstar.md"), b"gunstar villain").unwrap();

    let rep = lib.find_lost_files(&Silent).unwrap();
    assert_eq!(rep.found, 2);
    assert_eq!(rep.missing, vec!["Gunstar".to_string()]);
    let active = lib.active().unwrap();
    let sonic = active
        .iter()
        .find(|r| r.stem == "Sonic The Hedgehog (USA, Europe)")
        .expect("Sonic points at its renamed file");
    assert!(lib.root.join(&sonic.path).exists());
    assert!(active.iter().any(|r| r.stem == "Columns (World)"));

    // The one with no files can be taken out of the list; no file is touched.
    assert_eq!(lib.forget(&rep.missing_ids).unwrap(), 1);
    assert_eq!(lib.active().unwrap().len(), 2);
    assert!(dir.join("Not Gunstar.md").exists());
    assert!(lib.find_lost_files(&Silent).unwrap().missing.is_empty());
}

#[test]
fn swapped_names_are_swapped_back() {
    // A USA dump named as the Japan release and the reverse: each takes the
    // other's name, and neither is reported as a clash or trashed.
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    write(&src.join("Genesis/Gunstar Heroes (USA).md"), GUNSTAR_JP);
    write(&src.join("Genesis/Gunstar Heroes (Japan).md"), GUNSTAR_USA);
    let lib = Library::create(&tmp.path().join("lib")).unwrap();
    import(&lib, &[src], &ImportOptions::default(), &Silent).unwrap();
    assert_eq!(lib.active().unwrap().len(), 2);

    let mut dats = Dats::new(tmp.path().join("cache"), fake_net());
    let rep = fix_library(&lib, Some(&mut dats), false, true, &Silent).unwrap();
    assert_eq!(
        (rep.applied, rep.conflicts.len(), rep.errors.len()),
        (2, 0, 0),
        "{rep:?}"
    );
    let dir = lib.root.join("roms/genesis");
    assert_eq!(
        fs::read(dir.join("Gunstar Heroes (USA).md")).unwrap(),
        GUNSTAR_USA
    );
    assert_eq!(
        fs::read(dir.join("Gunstar Heroes (Japan).md")).unwrap(),
        GUNSTAR_JP
    );
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        2,
        "no temporary files left"
    );
    assert!(lib.roms(&[], "trashed").unwrap().is_empty());
}

#[test]
fn a_name_freed_by_another_rename_is_taken() {
    // "Gunstar Heroes (USA).md" holds the Japan game; the USA game is
    // numbered. The Japan game moves to its own name first, freeing the USA
    // name, which isn't reported as taken.
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    write(&src.join("Genesis/001 Gunstar.md"), GUNSTAR_USA);
    write(&src.join("Genesis/Gunstar Heroes (USA).md"), GUNSTAR_JP);
    let lib = Library::create(&tmp.path().join("lib")).unwrap();
    import(&lib, &[src], &ImportOptions::default(), &Silent).unwrap();
    let mut dats = Dats::new(tmp.path().join("cache"), fake_net());
    let rep = fix_library(&lib, Some(&mut dats), false, true, &Silent).unwrap();
    assert_eq!((rep.applied, rep.conflicts.len()), (2, 0), "{rep:?}");
    let dir = lib.root.join("roms/genesis");
    assert_eq!(
        fs::read(dir.join("Gunstar Heroes (USA).md")).unwrap(),
        GUNSTAR_USA
    );
    assert_eq!(
        fs::read(dir.join("Gunstar Heroes (Japan).md")).unwrap(),
        GUNSTAR_JP
    );
}
