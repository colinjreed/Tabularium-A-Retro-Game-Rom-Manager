//! RetroAchievements: looking games up by fingerprint, spotting other
//! versions that earn achievements, and keeping the site's lists cached.

use md5::{Digest, Md5};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tabularium_core::http::{Fetcher, HttpError};
use tabularium_core::import::{import, ImportOptions};
use tabularium_core::library::Library;
use tabularium_core::progress::Silent;
use tabularium_core::retroachievements::{self as ra, Status};

fn write(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

fn md5_hex(data: &[u8]) -> String {
    Md5::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A stand-in for the site: the Game Boy list, counting requests.
fn fake_site(calls: Arc<AtomicUsize>, urls: Arc<Mutex<Vec<String>>>) -> Fetcher {
    let listed = md5_hex(b"tetris usa").to_uppercase();
    Arc::new(move |url: &str| {
        calls.fetch_add(1, Ordering::SeqCst);
        urls.lock().unwrap().push(url.to_string());
        if !url.contains("i=4&") {
            return Ok(Some(b"[]".to_vec()));
        }
        let body = format!(
            r#"[
              {{"Title":"Tetris","ID":1234,"ConsoleID":4,"NumAchievements":30,"Points":250,"Hashes":["{listed}"]}},
              {{"Title":"~Hack~ Obscure Game","ID":99,"ConsoleID":4,"NumAchievements":5,"Points":10,"Hashes":["abc"]}},
              {{"Title":"Kirby's Dream Land","ID":55,"ConsoleID":4,"NumAchievements":0,"Points":0,"Hashes":[]}}
            ]"#
        );
        Ok(Some(body.into_bytes()))
    })
}

fn library_with_games(root: &Path) -> Library {
    let src = root.join("src");
    write(&src.join("Tetris (USA).gb"), b"tetris usa");
    write(&src.join("Tetris (Japan).gb"), b"tetris japan");
    write(&src.join("Obscure Game (USA).gb"), b"obscure");
    write(&src.join("Kirby's Dream Land (USA).gb"), b"kirby");
    write(&src.join("Crazy Taxi (USA).cdi"), b"not checkable");
    let lib = Library::create(&root.join("lib")).unwrap();
    import(&lib, &[src], &ImportOptions::default(), &Silent).unwrap();
    lib
}

#[test]
fn games_are_looked_up_by_fingerprint_and_name() {
    let t = tempfile::tempdir().unwrap();
    let lib = library_with_games(t.path());
    let calls = Arc::new(AtomicUsize::new(0));
    let urls = Arc::new(Mutex::new(vec![]));
    let fetch = fake_site(calls.clone(), urls.clone());

    let rep = ra::check_library(&lib, &fetch, "my-key", &[], &Silent).unwrap();
    assert_eq!(rep.checked, 4, "{rep:?}");
    assert_eq!((rep.yes, rep.other_version, rep.no), (1, 1, 2), "{rep:?}");
    assert!(urls.lock().unwrap()[0].contains("y=my%2Dkey"));

    let e = ra::entries(&lib).unwrap();
    let by_stem = |s: &str| {
        let r = lib
            .active()
            .unwrap()
            .into_iter()
            .find(|r| r.stem == s)
            .unwrap();
        e.get(&r.id).cloned()
    };
    let usa = by_stem("Tetris (USA)").unwrap();
    assert_eq!(usa.status, Status::Yes);
    assert_eq!((usa.achievements, usa.points), (30, 250));
    assert_eq!(
        usa.url().unwrap(),
        "https://retroachievements.org/game/1234"
    );
    assert_eq!(
        by_stem("Tetris (Japan)").unwrap().status,
        Status::OtherVersion
    );
    // Hacks and games without achievements yet don't count as other versions.
    assert_eq!(by_stem("Obscure Game (USA)").unwrap().status, Status::No);
    assert_eq!(
        by_stem("Kirby's Dream Land (USA)").unwrap().status,
        Status::No
    );
    // Dreamcast discs can't be fingerprinted, so they're left alone.
    assert!(by_stem("Crazy Taxi (USA)").is_none());

    let others = ra::other_versions(&lib).unwrap();
    assert_eq!(others.len(), 1);
    assert_eq!(others[0].1.ra_title.as_deref(), Some("Tetris"));
    assert_eq!(ra::unchecked_count(&lib).unwrap(), 0);
    assert_eq!(ra::counts(&lib).unwrap().get("yes"), Some(&1));

    // The list is cached: checking again doesn't ask the site.
    let before = calls.load(Ordering::SeqCst);
    let again = ra::check_library(&lib, &fetch, "my-key", &[], &Silent).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), before);
    assert_eq!(again.yes, 1);
    let cache = tabularium_core::metadata::cache_dir(&lib).join("retroachievements/4.json");
    assert!(cache.is_file());
    assert!(!fs::read_to_string(cache).unwrap().contains("my-key"));
}

#[test]
fn a_wrong_key_stops_the_check_with_a_clear_message() {
    let t = tempfile::tempdir().unwrap();
    let lib = library_with_games(t.path());
    let fetch: Fetcher = Arc::new(|_: &str| Err(HttpError::Status(401)));
    let err = ra::check_library(&lib, &fetch, "wrong", &[], &Silent).unwrap_err();
    assert!(err.to_string().contains("API key"), "{err}");
    assert!(!err.to_string().contains("wrong"));
    assert!(ra::entries(&lib).unwrap().is_empty());

    let no_key = ra::check_library(&lib, &fetch, "", &[], &Silent).unwrap_err();
    assert!(no_key.to_string().contains("API key"), "{no_key}");
}

#[test]
fn an_unreachable_site_falls_back_to_the_last_list() {
    let t = tempfile::tempdir().unwrap();
    let lib = library_with_games(t.path());
    let fetch = fake_site(Default::default(), Default::default());
    ra::check_library(&lib, &fetch, "k", &[], &Silent).unwrap();

    // Make the cached list a month old, then lose the network.
    let cache = tabularium_core::metadata::cache_dir(&lib).join("retroachievements/4.json");
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(30 * 86400);
    fs::File::options()
        .write(true)
        .open(&cache)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let offline: Fetcher = Arc::new(|_: &str| Err(HttpError::Transport("offline".into())));
    let rep = ra::check_library(&lib, &offline, "k", &[], &Silent).unwrap();
    assert_eq!(rep.yes, 1);
    assert!(
        rep.warnings
            .iter()
            .any(|w| w.contains("using the list from")),
        "{rep:?}"
    );
}

#[test]
fn cards_can_take_only_games_with_achievements() {
    use tabularium_core::collection::{resolve, Collection};
    let t = tempfile::tempdir().unwrap();
    let lib = library_with_games(t.path());
    let col = Collection {
        name: "RA".into(),
        systems: vec!["gb".into()],
        only_achievements: true,
        ..Default::default()
    };
    // Before a check nothing is known, so nothing goes on.
    assert!(resolve(&lib, &col).unwrap().roms.is_empty());
    let fetch = fake_site(Default::default(), Default::default());
    ra::check_library(&lib, &fetch, "k", &[], &Silent).unwrap();
    let sel = resolve(&lib, &col).unwrap();
    let names: Vec<_> = sel.roms.iter().map(|r| r.stem.as_str()).collect();
    assert_eq!(names, ["Tetris (USA)"]);
    assert!(sel
        .rejected
        .iter()
        .any(|r| r.reason == "no achievements for this version"));
}
