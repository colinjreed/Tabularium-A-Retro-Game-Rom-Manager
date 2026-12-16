//! Save backups: finding saves on each firmware's card, backing up only
//! what changed, keeping the newest few, and putting one back.

use std::fs;
use std::path::Path;
use tabularium_core::progress::Silent;
use tabularium_core::saves::{self, KEEP};
use tabularium_core::{profiles, Result};

fn write(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

fn onion() -> &'static profiles::Profile {
    profiles::get("onion").unwrap()
}

/// An Onion card with a battery save, a state and some games.
fn onion_card(card: &Path) {
    write(&card.join("Roms/GB/Tetris.gb"), b"game");
    write(
        &card.join("Saves/CurrentProfile/saves/Gambatte/Pokemon Crystal.srm"),
        b"crystal v1",
    );
    write(
        &card.join("Saves/CurrentProfile/states/Gambatte/Pokemon Crystal.state.auto"),
        b"state",
    );
    write(
        &card.join("Saves/CurrentProfile/saves/Gambatte/._Pokemon Crystal.srm"),
        b"mac junk",
    );
}

#[test]
fn backs_up_only_when_something_changed() -> Result<()> {
    let t = tempfile::tempdir()?;
    let (lib, card) = (t.path().join("lib"), t.path().join("card"));
    onion_card(&card);

    let first = saves::backup(&lib, "Mini", onion(), &card, &Silent)?;
    assert_eq!(first.found, 2, "games and Mac junk left out");
    let id = first.created.clone().expect("a backup");
    let dir = saves::card_dir(&lib, "Mini").join(&id);
    assert_eq!(
        fs::read(dir.join("Saves/CurrentProfile/saves/Gambatte/Pokemon Crystal.srm"))?,
        b"crystal v1"
    );
    assert!(!dir.join("Roms").exists());

    // Nothing new: no second backup.
    let again = saves::backup(&lib, "Mini", onion(), &card, &Silent)?;
    assert!(again.unchanged && again.created.is_none());
    assert_eq!(saves::list(&lib, "Mini").len(), 1);

    // A changed save makes a new one; the old one keeps the old bytes.
    write(
        &card.join("Saves/CurrentProfile/saves/Gambatte/Pokemon Crystal.srm"),
        b"crystal v2",
    );
    let second = saves::backup(&lib, "Mini", onion(), &card, &Silent)?;
    assert!(second.created.is_some() && !second.unchanged);
    let list = saves::list(&lib, "Mini");
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].id, id, "newest first");
    assert_eq!(list[0].files, 2);
    assert_eq!(
        fs::read(dir.join("Saves/CurrentProfile/saves/Gambatte/Pokemon Crystal.srm"))?,
        b"crystal v1"
    );
    Ok(())
}

#[test]
fn restore_puts_saves_back_and_keeps_what_was_there() -> Result<()> {
    let t = tempfile::tempdir()?;
    let (lib, card) = (t.path().join("lib"), t.path().join("card"));
    onion_card(&card);
    let good = saves::backup(&lib, "Mini", onion(), &card, &Silent)?
        .created
        .unwrap();

    // The save gets overwritten by mistake, and a new game is saved.
    let srm = card.join("Saves/CurrentProfile/saves/Gambatte/Pokemon Crystal.srm");
    write(&srm, b"oops");
    let other = card.join("Saves/CurrentProfile/saves/mGBA/Metroid.srm");
    write(&other, b"metroid");

    let r = saves::restore(&lib, "Mini", &good, onion(), &card, &Silent)?;
    assert_eq!((r.restored, r.unchanged), (1, 1));
    assert_eq!(fs::read(&srm)?, b"crystal v1");
    assert_eq!(
        fs::read(&other)?,
        b"metroid",
        "saves not in the backup stay"
    );
    assert!(!srm
        .with_file_name("Pokemon Crystal.srm.tabularium-tmp")
        .exists());
    // What was on the card first was backed up, so the restore can be undone.
    let safety = r.safety.created.expect("safety backup");
    let undo = saves::card_dir(&lib, "Mini").join(safety);
    assert_eq!(
        fs::read(undo.join("Saves/CurrentProfile/saves/Gambatte/Pokemon Crystal.srm"))?,
        b"oops"
    );
    Ok(())
}

#[test]
fn a_backup_only_goes_back_to_the_same_firmware() -> Result<()> {
    let t = tempfile::tempdir()?;
    let (lib, card) = (t.path().join("lib"), t.path().join("card"));
    onion_card(&card);
    let id = saves::backup(&lib, "Mini", onion(), &card, &Silent)?
        .created
        .unwrap();
    let muos = profiles::get("muos").unwrap();
    let err = saves::restore(&lib, "Mini", &id, muos, &card, &Silent).unwrap_err();
    assert!(err.to_string().contains("Onion OS"), "{err}");
    Ok(())
}

#[test]
fn keeps_the_newest_backups() -> Result<()> {
    let t = tempfile::tempdir()?;
    let (lib, card) = (t.path().join("lib"), t.path().join("card"));
    for i in 0..KEEP + 3 {
        write(
            &card.join("saves/gb/Tetris.srm"),
            format!("score {i}").as_bytes(),
        );
        saves::backup(
            &lib,
            "Knulli",
            profiles::get("batocera").unwrap(),
            &card,
            &Silent,
        )?;
    }
    let list = saves::list(&lib, "Knulli");
    assert_eq!(list.len(), KEEP);
    let newest = fs::read(list[0].path.join("saves/gb/Tetris.srm"))?;
    assert_eq!(newest, format!("score {}", KEEP + 2).as_bytes());
    Ok(())
}

#[test]
fn saves_beside_games_are_picked_out() {
    let t = tempfile::tempdir().unwrap();
    let card = t.path();
    write(&card.join("roms/snes/Super Metroid.sfc"), b"game");
    write(&card.join("roms/snes/Super Metroid.srm"), b"save");
    write(&card.join("roms/snes/Super Metroid.state2"), b"state");
    write(&card.join("roms/snes/gamelist.xml"), b"<gameList/>");
    write(&card.join("roms/psx/FF7.mcd"), b"card");
    let es = profiles::get("emulationstation").unwrap();
    let found: Vec<_> = saves::find_saves(card, es)
        .into_iter()
        .map(|f| f.path)
        .collect();
    assert_eq!(
        found,
        [
            "roms/psx/FF7.mcd",
            "roms/snes/Super Metroid.srm",
            "roms/snes/Super Metroid.state2"
        ]
    );
}

#[test]
fn each_firmware_looks_in_its_own_folder() {
    let t = tempfile::tempdir().unwrap();
    let card = t.path();
    for (id, path) in [
        ("muos", "MUOS/save/file/Gambatte/Zelda.srm"),
        ("batocera", "saves/gb/Zelda.srm"),
        ("nextui", "Saves/GB/Zelda.gb.sav"),
        ("esde", "RetroArch/saves/Zelda.srm"),
    ] {
        let card = card.join(id);
        write(&card.join(path), b"save");
        let p = profiles::get(id).unwrap();
        let found: Vec<_> = saves::find_saves(&card, p)
            .into_iter()
            .map(|f| f.path)
            .collect();
        assert_eq!(found, [path], "{id}");
    }
}

#[test]
fn restoring_the_oldest_backup_keeps_it() -> Result<()> {
    // With a full set of backups, the safety backup a restore makes used to
    // push the oldest one out, deleting the backup being put back.
    let t = tempfile::tempdir()?;
    let (lib, card) = (t.path().join("lib"), t.path().join("card"));
    let batocera = profiles::get("batocera").unwrap();
    for i in 0..KEEP {
        write(
            &card.join("saves/gb/Tetris.srm"),
            format!("score {i}").as_bytes(),
        );
        saves::backup(&lib, "Knulli", batocera, &card, &Silent)?;
    }
    let oldest = saves::list(&lib, "Knulli").pop().expect("backups");
    write(&card.join("saves/gb/Tetris.srm"), b"corrupted");

    let done = saves::restore(&lib, "Knulli", &oldest.id, batocera, &card, &Silent)?;
    assert_eq!(done.restored, 1);
    assert_eq!(fs::read(card.join("saves/gb/Tetris.srm"))?, b"score 0");
    assert!(oldest.path.is_dir(), "the restored backup is still there");
    Ok(())
}
