//! CHD conversion: discs become one CHD and the originals go to the Trash,
//! and the CHDs hold exactly what MAME's chdman would put in them (checked
//! against chdman itself when it's installed).

use std::fs;
use std::path::Path;
use tabularium_core::chd;
use tabularium_core::import::{import, ImportOptions};
use tabularium_core::library::Library;
use tabularium_core::progress::Silent;

fn write(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

/// Raw 2352-byte sectors of made-up data (squashes well, like real discs).
fn track(sectors: usize, seed: u8) -> Vec<u8> {
    (0..sectors * 2352)
        .map(|i| ((i / 97) as u8).wrapping_mul(seed) ^ (i % 7) as u8)
        .collect()
}

#[test]
fn a_disc_becomes_one_chd_and_the_original_goes_to_the_trash() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src/psx");
    write(
        &src.join("Ridge Racer (USA).cue"),
        b"FILE \"Ridge Racer (USA) (Track 1).bin\" BINARY\r\n  TRACK 01 MODE2/2352\r\n    INDEX 01 00:00:00\r\n\
          FILE \"Ridge Racer (USA) (Track 2).bin\" BINARY\r\n  TRACK 02 AUDIO\r\n    INDEX 00 00:00:00\r\n    INDEX 01 00:02:00\r\n",
    );
    write(&src.join("Ridge Racer (USA) (Track 1).bin"), &track(400, 3));
    write(&src.join("Ridge Racer (USA) (Track 2).bin"), &track(300, 5));
    let lib = Library::create(&t.path().join("lib")).unwrap();
    import(
        &lib,
        &[t.path().join("src")],
        &ImportOptions::default(),
        &Silent,
    )
    .unwrap();

    let before = chd::candidates(&lib).unwrap();
    assert_eq!(before.len(), 1, "{before:?}");
    let game = before[0].clone();
    assert_eq!(game.files.len(), 3);
    lib.add_tag(&[game.id], "favourite").unwrap();

    let rep = chd::convert_all(&lib, &before, &Silent).unwrap();
    assert_eq!(rep.converted, 1, "{rep:?}");
    assert!(rep.after < rep.before, "{rep:?}");

    // The same game, now one CHD, keeping its tag.
    let now = lib.get(game.id).unwrap();
    assert_eq!(now.path, "roms/psx/Ridge Racer (USA).chd");
    assert_eq!(now.files, vec![now.path.clone()]);
    assert!(now.tags.contains("favourite"));
    assert!(lib.abspath(&now.path).is_file());
    assert!(!lib.abspath(&game.path).exists());
    assert!(chd::candidates(&lib).unwrap().is_empty());
    // No half-made file left behind.
    assert!(!lib
        .root
        .join("roms/psx/Ridge Racer (USA).partial.chd")
        .exists());

    // The original cue and tracks wait in the Trash.
    let trashed = lib.roms(&[], "trashed").unwrap();
    assert_eq!(trashed.len(), 1);
    assert_eq!(
        trashed[0].status_reason.as_deref(),
        Some("converted to CHD")
    );
    assert_eq!(trashed[0].files.len(), 3);
    assert!(trashed[0].files.iter().all(|f| lib.abspath(f).is_file()));
}

#[test]
fn a_broken_disc_is_left_alone() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src/psx");
    write(
        &src.join("Broken (USA).cue"),
        b"FILE \"Broken (USA).bin\" BINARY\r\n  TRACK 01 MODE2/2352\r\n    INDEX 01 00:00:00\r\n",
    );
    write(&src.join("Broken (USA).bin"), &track(10, 1));
    let lib = Library::create(&t.path().join("lib")).unwrap();
    import(
        &lib,
        &[t.path().join("src")],
        &ImportOptions::default(),
        &Silent,
    )
    .unwrap();
    let game = chd::candidates(&lib).unwrap().remove(0);
    // The track goes missing: chdman fails and nothing changes.
    fs::remove_file(lib.root.join("roms/psx/Broken (USA).bin")).unwrap();
    let rep = chd::convert_all(&lib, std::slice::from_ref(&game), &Silent).unwrap();
    assert_eq!((rep.converted, rep.failed.len()), (0, 1), "{rep:?}");
    assert_eq!(lib.get(game.id).unwrap().path, game.path);
    assert!(lib.roms(&[], "trashed").unwrap().is_empty());
    assert!(fs::read_dir(lib.root.join("roms/psx")).unwrap().all(|e| !e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .ends_with(".chd")));
}

/// The SHA1s a CHD carries: of its data alone, and of data plus metadata.
fn sha1s(path: &Path) -> ([u8; 20], [u8; 20]) {
    let c = ::chd::Chd::open(fs::File::open(path).unwrap(), None).unwrap();
    (c.header().raw_sha1().unwrap(), c.header().sha1().unwrap())
}

/// The installed chdman and the commands it knows (older ones have no
/// `createdvd`).
fn chdman() -> Option<(std::path::PathBuf, String)> {
    let out = std::process::Command::new("chdman")
        .arg("help")
        .output()
        .ok()?;
    let text =
        String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    text.contains("chdman").then(|| ("chdman".into(), text))
}

/// Write the sheets and tracks of several kinds of disc.
fn discs(dir: &Path) -> Vec<(&'static str, &'static str)> {
    // One .bin with a data track and two audio tracks, gaps in the file.
    write(
        &dir.join("single.cue"),
        b"FILE \"single.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n\
          TRACK 02 AUDIO\n    INDEX 00 00:04:00\n    INDEX 01 00:06:00\n\
          TRACK 03 AUDIO\n    INDEX 00 00:09:10\n    INDEX 01 00:11:10\n",
    );
    write(&dir.join("single.bin"), &track(75 * 14 + 7, 9));
    // Redump style: one file per track, pregap in the file (INDEX 00).
    write(
        &dir.join("multi.cue"),
        b"FILE \"multi (Track 1).bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n\
          FILE \"multi (Track 2).bin\" BINARY\n  TRACK 02 AUDIO\n    INDEX 00 00:00:00\n    INDEX 01 00:02:00\n\
          FILE \"multi (Track 3).bin\" BINARY\n  TRACK 03 AUDIO\n    PREGAP 00:02:00\n    INDEX 01 00:00:00\n",
    );
    write(&dir.join("multi (Track 1).bin"), &track(301, 4));
    write(&dir.join("multi (Track 2).bin"), &track(333, 6));
    write(&dir.join("multi (Track 3).bin"), &track(150, 8));
    // A cooked 2048-byte data track.
    write(
        &dir.join("cooked.cue"),
        b"FILE \"cooked.iso\" BINARY\n  TRACK 01 MODE1/2048\n    INDEX 01 00:00:00\n",
    );
    write(&dir.join("cooked.iso"), &track(90, 2)[..2048 * 101]);
    // A Dreamcast .gdi: low-density tracks, then the high-density area.
    write(
        &dir.join("dc.gdi"),
        b"3\n1 0 4 2352 track01.bin 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2352 \"track 03.bin\" 0\n",
    );
    write(&dir.join("track01.bin"), &track(300, 3));
    write(&dir.join("track02.raw"), &track(152, 5));
    write(&dir.join("track 03.bin"), &track(523, 7));
    // A PlayStation 2 DVD image.
    write(&dir.join("ps2.iso"), &track(40, 11)[..2048 * 45]);
    vec![
        ("single.cue", "createcd"),
        ("multi.cue", "createcd"),
        ("cooked.cue", "createcd"),
        ("dc.gdi", "createcd"),
        ("ps2.iso", "createdvd"),
    ]
}

#[test]
fn chds_hold_exactly_what_chdman_would_make() {
    let Some((chdman, commands)) = chdman() else {
        eprintln!("chdman isn't installed; skipping the comparison");
        return;
    };
    let t = tempfile::tempdir().unwrap();
    for (sheet, cmd) in discs(t.path()) {
        if !commands.contains(cmd) {
            eprintln!("this chdman has no {cmd}; skipping {sheet}");
            continue;
        }
        let src = t.path().join(sheet);
        let theirs = t.path().join(format!("{sheet}.chdman.chd"));
        let ok = std::process::Command::new(&chdman)
            .args([cmd, "-i"])
            .arg(&src)
            .arg("-o")
            .arg(&theirs)
            .output()
            .unwrap();
        assert!(
            ok.status.success(),
            "{sheet}: {}",
            String::from_utf8_lossy(&ok.stderr)
        );
        let ours = t.path().join(format!("{sheet}.ours.chd"));
        let kind = if cmd == "createcd" {
            chd::Kind::Cd
        } else {
            chd::Kind::Dvd
        };
        chd::write_file(&src, kind, &ours, &Silent).unwrap();
        assert_eq!(sha1s(&ours), sha1s(&theirs), "{sheet}");
        // And chdman accepts ours.
        let v = std::process::Command::new(&chdman)
            .args(["verify", "-i"])
            .arg(&ours)
            .output()
            .unwrap();
        assert!(
            v.status.success(),
            "{sheet}: {}",
            String::from_utf8_lossy(&v.stderr)
        );
    }
}

#[test]
fn a_gdi_with_a_missing_track_is_refused() {
    // A missing track used to read as 0 bytes and become blank padding:
    // a CHD that passed its check but couldn't be played.
    let t = tempfile::tempdir().unwrap();
    let dir = t.path();
    write(
        &dir.join("dc.gdi"),
        b"3\n1 0 4 2352 track01.bin 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2352 track03.bin 0\n",
    );
    write(&dir.join("track01.bin"), &track(300, 3));
    write(&dir.join("track03.bin"), &track(523, 7));
    let err = chd::toc::parse(&dir.join("dc.gdi")).unwrap_err();
    assert!(err.contains("track02.raw"), "{err}");
    let out = dir.join("dc.chd");
    assert!(chd::write_file(&dir.join("dc.gdi"), chd::Kind::Cd, &out, &Silent).is_err());
    assert!(!out.exists());
}
