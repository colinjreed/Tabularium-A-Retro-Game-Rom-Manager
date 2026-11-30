//! Device compatibility: lists, hand ratings, and what goes on a card.

use std::fs;
use std::path::Path;
use tabularium_core::collection::{resolve, Collection};
use tabularium_core::compat::{self, CardRule, Rating};
use tabularium_core::import::{import, ImportOptions};
use tabularium_core::library::Library;
use tabularium_core::progress::Silent;

fn write(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

#[test]
fn cards_leave_out_what_the_device_cant_run() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    write(&src.join("Super Mario 64 (USA).z64"), b"mario 64 data");
    write(&src.join("Conker's Bad Fur Day (USA).z64"), b"conker data");
    write(&src.join("Mario Kart 64 (USA).z64"), b"kart data");
    write(&src.join("Banjo-Kazooie (USA).z64"), b"banjo data");
    write(&src.join("Metroid Fusion (USA).gba"), b"fusion data");
    let lib = Library::create(&tmp.path().join("lib")).unwrap();
    import(&lib, &[src], &ImportOptions::default(), &Silent).unwrap();
    let id = |stem: &str| {
        lib.active()
            .unwrap()
            .into_iter()
            .find(|r| r.stem.starts_with(stem))
            .unwrap()
            .id
    };

    let list = "Game,Platform,Device,Status\n\
                Super Mario 64,Nintendo 64,RG35XX Plus,Playable\n\
                Mario Kart 64,Nintendo 64,RG40XX H,Some slowdown\n\
                Conker's Bad Fur Day,N64,RG35XX H,Not compatible\n";
    assert_eq!(
        compat::add_list(&lib, "N64 on H700", None, None, list).unwrap(),
        3
    );
    let applied = compat::apply_lists(&lib).unwrap();
    assert_eq!(applied.games, 3);

    let mut col = Collection {
        name: "rg".into(),
        ..Default::default()
    };
    col.set_device(Some("rg28xx"));
    assert_eq!(col.profile, "muos", "the device's usual layout");
    let names = |col: &Collection| {
        let mut v: Vec<String> = resolve(&lib, col)
            .unwrap()
            .roms
            .into_iter()
            .map(|r| r.stem)
            .collect();
        v.sort();
        v
    };
    // Default: leave out what won't run; untested Banjo stays.
    let sel = resolve(&lib, &col).unwrap();
    assert_eq!(sel.roms.len(), 4);
    assert_eq!(sel.compat.left_out, 1);
    assert_eq!(sel.compat.untested.get("n64"), Some(&1));
    assert_eq!(sel.compat.slowdown, 1);
    col.card_rule = CardRule::OnlyKnown;
    assert_eq!(
        names(&col),
        [
            "Mario Kart 64 (USA)",
            "Metroid Fusion (USA)",
            "Super Mario 64 (USA)"
        ]
    );
    col.card_rule = CardRule::OnlyPlayable;
    assert_eq!(names(&col).len(), 2);

    // A hand rating beats the list, and survives the list being applied again.
    compat::set_rating(&lib, &[id("Conker")], "h700", Some(Rating::Playable)).unwrap();
    compat::apply_lists(&lib).unwrap();
    col.card_rule = CardRule::LeaveOutBroken;
    assert_eq!(resolve(&lib, &col).unwrap().roms.len(), 5);

    // A Miyoo Mini can't run N64 at all, whatever the ratings say.
    col.set_device(Some("miyoo-mini-plus"));
    assert_eq!(col.profile, "onion");
    assert_eq!(names(&col), ["Metroid Fusion (USA)"]);
    // A random pick only draws from games the device runs.
    for seed in 0..8 {
        col.random_count = Some(1);
        col.random_seed = seed;
        assert_eq!(names(&col), ["Metroid Fusion (USA)"], "seed {seed}");
    }
    col.random_count = None;
    // Hand-picked games go on anyway, flagged.
    col.picked = vec![id("Super Mario")];
    let sel = resolve(&lib, &col).unwrap();
    assert_eq!(sel.roms.len(), 2);
    assert_eq!(sel.compat.picked_broken.len(), 1);

    // Games imported later are rated from the lists straight away.
    let more = tmp.path().join("more");
    write(&more.join("Mario Kart 64 (Europe).z64"), b"kart pal");
    let rep = import(&lib, &[more], &ImportOptions::default(), &Silent).unwrap();
    assert_eq!(rep.compat_rated, 3, "the new game joins the rated ones");
    let pal = id("Mario Kart 64 (Europe)");
    assert_eq!(
        compat::ratings_for(&lib, "h700").unwrap()[&pal].rating,
        Rating::Slowdown
    );

    // Removing a list removes its ratings, not hand ones.
    compat::remove_list(&lib, "N64 on H700").unwrap();
    let left = compat::ratings_for(&lib, "h700").unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[&id("Conker")].source, compat::BY_YOU);
}
