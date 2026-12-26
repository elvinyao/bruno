//! B17: the workspace's mock server files (mock-server-store.test.js).
use super::file::{self, Route};
use super::store::*;
use std::fs;

#[test]
fn uids_hash_as_the_js_store_hashes_them() {
    // Values printed by @usebruno/common's generateUidBasedOnHash.
    assert_eq!(uid_of("/w/mocks/Dog API.yml"), "c3z8pf000000000000000");
    assert_eq!(
        uid_of("/w/mocks/Dog API.yml::route::get user"),
        "ftfdnv000000000000000"
    );
    assert_eq!(uid_of("é漢字🙂"), "hz5pvn000000000000000");
    assert_eq!(uid_of(""), "000000000000000000000");
}

fn input(name: &str) -> InstanceInput {
    InstanceInput {
        name: name.into(),
        port: 4001,
        ..Default::default()
    }
}

#[test]
fn servers_are_created_listed_renamed_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path();
    let mut store = Store::default();
    let created = store.save_instance(ws, &input("Dog: API")).unwrap();
    // The file name is sanitized; the name in the file is kept.
    assert_eq!(created.pathname, ws.join("mocks").join("Dog- API.yml"));
    assert_eq!(created.name, "Dog: API");
    assert_eq!(created.port, 4001);
    assert_eq!(created.source_type, SourceType::Manual);
    assert_eq!(
        fs::read_to_string(&created.pathname).unwrap(),
        "mockserver: 2.0.0\n\ninfo:\n  name: \"Dog: API\"\n  type: mock\nconfig:\n  port: 4001\n"
    );
    // Names are unique, case aside; a second file gets a number.
    let err = store.save_instance(ws, &input(" dog: api ")).unwrap_err();
    assert_eq!(
        err.to_string(),
        "A mock server with this name already exists"
    );
    let other = store.save_instance(ws, &input("Dog- API")).unwrap();
    assert_eq!(other.pathname, ws.join("mocks").join("Dog- API 2.yml"));
    // Settings change the file; the file name stays.
    let mut edit = created.input();
    edit.name = "Cats".into();
    edit.global_delay = 250;
    edit.source_type = SourceType::Collection;
    edit.collection_path = Some("/c/cats".into());
    let saved = store.save_instance(ws, &edit).unwrap();
    assert_eq!(saved.uid, created.uid);
    assert_eq!(saved.pathname, created.pathname);
    assert_eq!(saved.global_delay, 250);
    assert_eq!(saved.collection_path.as_deref(), Some("/c/cats"));
    let (servers, skipped) = store.list(ws);
    assert!(skipped.is_empty());
    let names: Vec<&str> = servers.iter().map(|(i, _)| i.name.as_str()).collect();
    assert_eq!(names, ["Dog- API", "Cats"]);
    // A collection server needs its collection.
    let mut bad = input("Bad");
    bad.source_type = SourceType::Collection;
    assert_eq!(
        store.save_instance(ws, &bad).unwrap_err().to_string(),
        "Collection path is required."
    );
    store.delete(ws, &saved.uid).unwrap();
    assert!(!saved.pathname.exists());
    assert_eq!(
        store.delete(ws, &saved.uid).unwrap_err().to_string(),
        NOT_FOUND
    );
}

#[test]
fn route_uids_survive_renames_and_new_routes_take_fresh_ones() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path();
    let mut store = Store::default();
    let server = store.save_instance(ws, &input("M")).unwrap();
    let first = store
        .save_response(ws, &server.uid, empty_response("Get user"))
        .unwrap();
    assert!(!first.uid.is_empty());
    let err = store
        .save_response(ws, &server.uid, empty_response("GET USER"))
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "A mock response with this name already exists"
    );
    let mut renamed = first.clone();
    renamed.name = "Get one user".into();
    store.save_response(ws, &server.uid, renamed).unwrap();
    // Read again (as after a restart of the reading): the uid holds.
    let routes = store.routes(ws, &server.uid).unwrap();
    assert_eq!(routes[0].uid(), first.uid);
    assert_eq!(routes[0].name(), "Get one user");
    // A new route under the old name gets another uid.
    let again = store
        .save_response(ws, &server.uid, empty_response("Get user"))
        .unwrap();
    assert_ne!(again.uid, first.uid);
    store.delete_response(ws, &server.uid, &again.uid).unwrap();
    assert_eq!(store.routes(ws, &server.uid).unwrap().len(), 1);
    assert_eq!(
        store
            .delete_response(ws, &server.uid, &again.uid)
            .unwrap_err()
            .to_string(),
        "Mock response not found."
    );
    // Same-named routes in a file are told apart.
    let mut fresh = Store::default();
    let mut entry = fresh.entry(ws, &server.uid).unwrap();
    entry
        .data
        .routes
        .push(Route::Http(empty_response("Get one user")));
    fresh.write(&mut entry).unwrap();
    let routes = Store::default().routes(ws, &server.uid).unwrap();
    assert_ne!(routes[0].uid(), routes[1].uid());
}

#[test]
fn responses_clone_with_new_uids() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path();
    let mut store = Store::default();
    let a = store.save_instance(ws, &input("A")).unwrap();
    let b = store.save_instance(ws, &input("B")).unwrap();
    store
        .save_response(ws, &a.uid, empty_response("One"))
        .unwrap();
    store
        .save_response(ws, &a.uid, empty_response("Two"))
        .unwrap();
    assert_eq!(store.clone_responses(ws, &a.uid, &b.uid).unwrap(), 2);
    let from = store.routes(ws, &a.uid).unwrap();
    let to = store.routes(ws, &b.uid).unwrap();
    assert_eq!(to.len(), 2);
    assert_ne!(from[0].uid(), to[0].uid());
    assert_eq!(from[0].name(), to[0].name());
}

#[test]
fn a_v1_file_is_backed_up_before_its_first_write() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path();
    let mocks = ws.join("mocks");
    fs::create_dir_all(&mocks).unwrap();
    let v1 = "info:\n  name: Old\nmock:\n  port: 4300\nroutes:\n  - name: R\n    request:\n      url: /r\n";
    fs::write(mocks.join("old.yml"), v1).unwrap();
    let mut store = Store::default();
    let (servers, _) = store.list(ws);
    let uid = servers[0].0.uid.clone();
    store
        .save_response(ws, &uid, empty_response("New"))
        .unwrap();
    let backup = mocks.join(".backup").join("old.v1.yml");
    assert_eq!(fs::read_to_string(&backup).unwrap(), v1);
    assert_eq!(
        fs::read_to_string(mocks.join(".backup").join(".gitignore")).unwrap(),
        "*\n"
    );
    let text = fs::read_to_string(mocks.join("old.yml")).unwrap();
    assert!(text.starts_with("mockserver: 2.0.0\n"));
    // Deleting the server takes its backup, and the emptied folder.
    store.delete(ws, &uid).unwrap();
    assert!(!mocks.join(".backup").exists());
}

#[test]
fn a_newer_format_is_read_only_and_bad_files_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path();
    let mocks = ws.join("mocks");
    fs::create_dir_all(&mocks).unwrap();
    fs::write(
        mocks.join("new.yml"),
        "mockserver: 2.1.0\ninfo:\n  name: New\n  type: mock\nconfig:\n  port: 4000\n",
    )
    .unwrap();
    fs::write(mocks.join("broken.yml"), "mockserver: 9.0.0\n").unwrap();
    fs::write(mocks.join("notes.txt"), "x").unwrap();
    let mut store = Store::default();
    let (servers, skipped) = store.list(ws);
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].0.newer_format.as_deref(), Some("2.1.0"));
    assert_eq!(skipped.len(), 1);
    assert!(skipped[0].1.contains("newer version of Bruno"));
    let uid = servers[0].0.uid.clone();
    let err = store
        .save_response(ws, &uid, empty_response("X"))
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "This mock server was saved by a newer version of Bruno (format 2.1.0). Update Bruno to edit it."
    );
    assert!(
        file::parse(&fs::read_to_string(mocks.join("new.yml")).unwrap())
            .unwrap()
            .routes
            .is_empty()
    );
}
