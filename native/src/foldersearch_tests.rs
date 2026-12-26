//! B15c: the Choose folder search and its outcomes, My computer's
//! locations and scan.
use super::foldersearch::*;
use super::mycomputer::{self as mc, Kind, LocStatus};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

fn bru(parent: &Path, folder: &str, name: &str) -> PathBuf {
    let root = parent.join(folder);
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("bruno.json"),
        format!(r#"{{"version":"1","name":"{name}","type":"collection"}}"#),
    )
    .unwrap();
    root.canonicalize().unwrap()
}

fn yml(parent: &Path, folder: &str, name: &str) -> PathBuf {
    let root = parent.join(folder);
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("opencollection.yml"),
        format!("opencollection: 1.0.0\ninfo:\n  name: {name}\n"),
    )
    .unwrap();
    root.canonicalize().unwrap()
}

fn search(paths: &[PathBuf]) -> Found {
    find_in_folders(paths, &AtomicBool::new(false), MAX_FOLDERS).unwrap()
}

fn none() -> HashSet<String> {
    HashSet::new()
}

#[test]
fn a_search_finds_nested_collections_and_skips_pruned_folders() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let a = bru(&base.join("team"), "a", "A API");
    let b = yml(&base.join("team/deep/er"), "b", "B 東京");
    // Not gone into: hidden and dependency folders, and a collection's own
    // folders.
    bru(&base.join(".hidden"), "h", "Hidden");
    bru(&base.join("team/node_modules/pkg"), "n", "Nested");
    bru(&a, "inner", "Inner");
    // A pruned folder that is itself a collection still counts.
    let built = bru(&base.join("team"), "build", "Built");
    let found = search(std::slice::from_ref(&base));
    let mut paths: Vec<PathBuf> = found.collections.iter().map(|(p, _)| p.clone()).collect();
    paths.sort();
    let mut expected = vec![a.clone(), b.clone(), built.clone()];
    expected.sort();
    assert_eq!(paths, expected);
    assert!(found.collections.contains(&(b, "B 東京".into())));
    assert_eq!(found.folders.len(), 1);
    assert_eq!(found.folders[0].status, Status::Folder);
    assert!(!found.stopped_early);
    assert_eq!(found.unreadable, 0);
}

#[test]
fn broken_configs_are_reported_not_listed() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let good = bru(&base, "good", "Good");
    let bad = base.join("bad");
    fs::create_dir(&bad).unwrap();
    fs::write(bad.join("bruno.json"), "{not json").unwrap();
    let wrong = base.join("wrong");
    fs::create_dir(&wrong).unwrap();
    fs::write(wrong.join("bruno.json"), r#"{"name":"x","type":"folder"}"#).unwrap();
    let found = search(std::slice::from_ref(&base));
    assert_eq!(found.collections, vec![(good, "Good".into())]);
    assert_eq!(found.broken.len(), 2);
    match outcome(&found, &none(), 0) {
        Outcome::List { note, .. } => {
            assert_eq!(note.tone, Tone::Warning);
            assert!(note
                .text
                .contains("2 collections were skipped because their config can’t be read."));
        }
        other => panic!("{other:?}"),
    }
    // Picked directly, a broken collection is a problem.
    let found = search(std::slice::from_ref(&bad));
    assert_eq!(found.folders[0].status, Status::BrokenCollection);
    match outcome(&found, &none(), 0) {
        Outcome::Message(note) => assert!(note.text.contains("because its config can’t be read")),
        other => panic!("{other:?}"),
    }
}

#[test]
fn one_picked_folder_decides_like_bruno() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let api = bru(&base, "api", "API");
    // A collection opens; an open one is switched to.
    let found = search(std::slice::from_ref(&api));
    assert_eq!(
        outcome(&found, &none(), 0),
        Outcome::Open {
            paths: vec![api.clone()],
            skipped: String::new()
        }
    );
    let open: HashSet<String> = [path_key(&api)].into();
    assert_eq!(
        outcome(&found, &open, 0),
        Outcome::Switch {
            path: api.clone(),
            name: "API".into(),
            skipped: String::new()
        }
    );
    // A folder with collections is listed and offered to My computer.
    let found = search(std::slice::from_ref(&base));
    match outcome(&found, &none(), 0) {
        Outcome::List {
            collections,
            folders,
            preselect,
            note,
        } => {
            assert_eq!(collections, vec![(api.clone(), "API".into())]);
            assert_eq!(folders, vec![base.clone()]);
            assert!(preselect.is_empty());
            assert_eq!(note.text, "Show this folder in My computer every time?");
            assert_eq!(note.tone, Tone::Info);
        }
        other => panic!("{other:?}"),
    }
    // Nothing there.
    let empty = base.join("empty");
    fs::create_dir(&empty).unwrap();
    match outcome(&search(std::slice::from_ref(&empty)), &none(), 0) {
        Outcome::Message(note) => {
            assert_eq!(note.tone, Tone::Danger);
            assert_eq!(
                note.text,
                format!("empty isn’t a Bruno collection. {COLLECTION_FOLDER_HINT}")
            );
        }
        other => panic!("{other:?}"),
    }
    // Missing and a file.
    let gone = base.join("gone");
    match outcome(&search(std::slice::from_ref(&gone)), &none(), 0) {
        Outcome::Message(note) => assert_eq!(note.text, "gone doesn’t exist anymore."),
        other => panic!("{other:?}"),
    }
    let file = base.join("notes.txt");
    fs::write(&file, "x").unwrap();
    match outcome(&search(std::slice::from_ref(&file)), &none(), 0) {
        Outcome::Message(note) => assert_eq!(note.text, "notes.txt isn’t a folder."),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_workspace_folder_lists_its_collections() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let ws = crate::workspaces::create("Team", "team", &base).unwrap();
    let ws = ws.canonicalize().unwrap();
    match outcome(&search(std::slice::from_ref(&ws)), &none(), 0) {
        Outcome::List {
            note, collections, ..
        } => {
            assert!(collections.is_empty());
            assert_eq!(note.text, "team is a Bruno workspace, not a collection.");
            assert_eq!(note.workspace.as_ref(), Some(&ws));
        }
        other => panic!("{other:?}"),
    }
    let one = bru(&ws.join("collections"), "one", "One");
    match outcome(&search(std::slice::from_ref(&ws)), &none(), 0) {
        Outcome::List {
            note, collections, ..
        } => {
            assert_eq!(collections, vec![(one, "One".into())]);
            assert_eq!(
                note.text,
                "These collections are part of the team workspace."
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn export_files_in_a_folder_go_to_import() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    fs::write(
        base.join("petstore.json"),
        r#"{"openapi": "3.0.0", "info": {}}"#,
    )
    .unwrap();
    fs::write(base.join("old.postman_collection.json"), "{}").unwrap();
    fs::write(base.join("insomnia.yaml"), "_type: export\n").unwrap();
    fs::write(base.join("readme.json"), r#"{"a": 1}"#).unwrap();
    let files = importable_files(&base);
    let names: Vec<(&str, &str)> = files.iter().map(|f| (f.name.as_str(), f.format)).collect();
    assert_eq!(
        names,
        vec![
            ("insomnia.yaml", "insomnia"),
            ("old.postman_collection.json", "postman"),
            ("petstore.json", "openapi"),
        ]
    );
    match outcome(&search(std::slice::from_ref(&base)), &none(), 0) {
        Outcome::Import { files, skipped } => {
            assert_eq!(files.len(), 3);
            assert!(skipped.is_empty());
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn several_folders_open_the_picked_collections_and_list_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let a = bru(&base, "a", "A");
    let b = bru(&base, "b", "B");
    let plain = base.join("plain");
    fs::create_dir(&plain).unwrap();
    // Collections only: they open, the plain folder is mentioned.
    match outcome(&search(&[a.clone(), b.clone(), plain.clone()]), &none(), 0) {
        Outcome::Open { paths, skipped } => {
            assert_eq!(paths, vec![a.clone(), b.clone()]);
            assert_eq!(skipped, "plain isn’t a collection, so it was skipped.");
        }
        other => panic!("{other:?}"),
    }
    // All open already.
    let open: HashSet<String> = [path_key(&a), path_key(&b)].into();
    assert!(matches!(
        outcome(&search(&[a.clone(), b.clone()]), &open, 0),
        Outcome::AlreadyOpen { .. }
    ));
    // A folder holding collections makes it a list, the picked ones ticked.
    let group = base.join("group");
    let c = bru(&group, "c", "C");
    match outcome(&search(&[a.clone(), group.clone()]), &none(), 2) {
        Outcome::List {
            collections,
            preselect,
            note,
            folders,
        } => {
            assert_eq!(
                collections,
                vec![(a.clone(), "A".into()), (c.clone(), "C".into())]
            );
            assert_eq!(preselect, vec![a.clone()]);
            assert_eq!(folders, vec![group.clone(), a.clone()]);
            assert_eq!(
                note.text,
                "Show these folders in My computer every time? 2 dropped files weren’t opened. Use Import file or URL to import them."
            );
        }
        other => panic!("{other:?}"),
    }
    // None of them.
    match outcome(&search(&[plain.clone(), base.join("nope")]), &none(), 0) {
        Outcome::Message(note) => assert_eq!(
            note.text,
            format!("None of those folders is a Bruno collection. {COLLECTION_FOLDER_HINT} Bruno couldn’t read nope.")
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_search_stops_after_its_folder_budget_and_on_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    for i in 0..5 {
        fs::create_dir_all(base.join(format!("f{i}/g"))).unwrap();
    }
    bru(&base.join("f4/g"), "z", "Z");
    let found = find_in_folders(std::slice::from_ref(&base), &AtomicBool::new(false), 3).unwrap();
    assert!(found.stopped_early);
    match outcome(&found, &none(), 0) {
        Outcome::Message(note) => assert!(note
            .text
            .contains("Bruno stopped searching after too many folders")),
        other => panic!("{other:?}"),
    }
    assert!(find_in_folders(&[base], &AtomicBool::new(true), MAX_FOLDERS).is_none());
}

#[cfg(unix)]
#[test]
fn linked_collections_open_at_their_target() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let real = bru(&base.join("elsewhere"), "real", "Real");
    let picked = base.join("picked");
    fs::create_dir(&picked).unwrap();
    std::os::unix::fs::symlink(&real, picked.join("link")).unwrap();
    let found = search(std::slice::from_ref(&picked));
    assert_eq!(found.collections, vec![(real.clone(), "Real".into())]);
    assert_eq!(found.folders[0].collections, vec![real]);
}

#[test]
fn rows_match_by_name_and_tilde_path() {
    let home = PathBuf::from("/home/me");
    // Joined, so Windows spells it with its own separator as real paths do.
    let path = home.join("work").join("api");
    assert_eq!(
        tildify(&path, Some(&home)),
        format!(
            "~{}work{}api",
            std::path::MAIN_SEPARATOR,
            std::path::MAIN_SEPARATOR
        )
    );
    assert_eq!(tildify(&home, Some(&home)), "~");
    assert_eq!(tildify(Path::new("/srv/x"), Some(&home)), "/srv/x");
    assert!(matches("Orders API", &path, "orders", Some(&home)));
    assert!(matches("Orders API", &path, "~/work", Some(&home)));
    assert!(matches(
        "Orders API",
        &path,
        "\"/home/me/work\"",
        Some(&home)
    ));
    assert!(matches("東京 API", &path, "東京", Some(&home)));
    assert!(!matches("Orders API", &path, "billing", Some(&home)));
    assert!(matches("x", &path, "  ", None));
    assert_eq!(search_label(std::slice::from_ref(&path)), "api");
    assert_eq!(search_label(&[path.clone(), home]), "2 folders");
    assert_eq!(count_of(1, "collection"), "1 collection");
    assert_eq!(count_of(0, "collection"), "0 collections");
}

#[test]
fn my_computer_locations_follow_build_scan_locations() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let default = base.join("default");
    let docs = base.join("docs");
    let ws = base.join("ws");
    fs::create_dir_all(&default).unwrap();
    fs::create_dir_all(docs.join("bruno")).unwrap();
    fs::create_dir_all(&ws).unwrap();
    let user = base.join("mine").to_string_lossy().into_owned();
    let locations = mc::locations(
        &default.to_string_lossy(),
        Some(&docs),
        &[ws.clone(), base.join("missing-ws")],
        &[
            user.clone(),
            "relative/path".into(),
            default.to_string_lossy().into_owned(),
        ],
    );
    let kinds: Vec<(Kind, PathBuf)> = locations.iter().map(|l| (l.kind, l.path.clone())).collect();
    // A missing built-in folder and a relative one are left out; the user's
    // own folder takes over the default location's row.
    assert_eq!(
        kinds,
        vec![
            (Kind::Documents, docs.join("bruno")),
            (Kind::Workspace, ws.clone()),
            (Kind::User, PathBuf::from(&user)),
            (Kind::User, default.clone()),
        ]
    );
    assert_eq!(mc::count_locations(&locations), 4);
    // The scan: a missing user folder is "Not found".
    let a = bru(&ws, "a", "A");
    bru(&default, "d", "D");
    let scanned = mc::scan(&locations, &AtomicBool::new(false)).unwrap();
    assert_eq!(
        scanned.statuses,
        vec![
            LocStatus::Done(0),
            LocStatus::Done(1),
            LocStatus::Missing,
            LocStatus::Done(1)
        ]
    );
    assert_eq!(scanned.rows.len(), 2);
    assert!(scanned
        .rows
        .iter()
        .any(|r| r.path == a && r.name == "A" && r.mtime > 0));
    let rows = mc::location_rows(&locations, &scanned.statuses);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[1].kind, Kind::Workspace);
    assert_eq!(rows[1].status.text(), "1 found");
    assert_eq!(rows[2].status.text(), "Not found");
    assert!(rows[2].status.problem());
    assert_eq!(LocStatus::Idle.text(), "Not scanned");
    assert_eq!(LocStatus::Scanning.text(), "Scanning…");
    assert_eq!(LocStatus::Denied.text(), "No access");
    assert_eq!(
        mc::added_folders(
            std::slice::from_ref(&user),
            &[PathBuf::from(&user), base.join("new")]
        ),
        vec![base.join("new").to_string_lossy().into_owned()]
    );
}

#[test]
fn workspace_locations_count_once_and_group_their_state() {
    let locations = vec![
        mc::Location {
            id: "a".into(),
            path: "/a".into(),
            kind: Kind::Workspace,
        },
        mc::Location {
            id: "b".into(),
            path: "/b".into(),
            kind: Kind::Workspace,
        },
    ];
    assert_eq!(mc::count_locations(&locations), 1);
    let rows = mc::location_rows(&locations, &[LocStatus::Done(2), LocStatus::Scanning]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].status, LocStatus::Scanning);
    let rows = mc::location_rows(&locations, &[LocStatus::Done(2), LocStatus::Done(3)]);
    assert_eq!(rows[0].status, LocStatus::Done(5));
    let rows = mc::location_rows(&locations, &[]);
    assert_eq!(rows[0].status, LocStatus::Idle);
}
