//! Fix round 1: the example scan stays inside the collection and reads
//! only files of a sane size; mock files are replaced, never half-written.
use super::store::*;
use std::fs;

const EXAMPLE_BRU: &str = "meta {\n  name: Get item\n  type: http\n  seq: 1\n}\n\nget {\n  url: http://x/items\n  body: none\n  auth: none\n}\n\nexample {\n  name: Found\n  description: An item\n  \n  request: {\n    url: http://x/items\n    method: GET\n    mode: none\n  }\n\n  response: {\n    status: {\n      code: 200\n      text: OK\n    }\n\n    body: {\n      type: json\n      content: '''\n        {\"id\": 1}\n      '''\n    }\n  }\n}\n";

#[cfg(unix)]
#[test]
fn the_example_scan_does_not_follow_links() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("col");
    let outside = dir.path().join("outside");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(root.join("bruno.json"), "{}").unwrap();
    fs::write(root.join("item.bru"), EXAMPLE_BRU).unwrap();
    fs::write(outside.join("other.bru"), EXAMPLE_BRU).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("linked")).unwrap();
    std::os::unix::fs::symlink(outside.join("other.bru"), root.join("link.bru")).unwrap();
    // A loop.
    std::os::unix::fs::symlink(&root, root.join("again")).unwrap();
    let found = super::ui::collect_examples(&root);
    let paths: Vec<_> = found.iter().map(|e| e.path.clone()).collect();
    assert_eq!(found.len(), 1, "{paths:?}");
}

#[test]
fn the_example_scan_skips_files_past_the_cap() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("col");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("item.bru"), EXAMPLE_BRU).unwrap();
    let big = fs::File::create(root.join("big.bru")).unwrap();
    big.set_len(super::ui::MAX_EXAMPLE_FILE + 1).unwrap();
    drop(big);
    let found = super::ui::collect_examples(&root);
    assert_eq!(found.len(), 1);
}

fn input(name: &str) -> InstanceInput {
    InstanceInput {
        name: name.into(),
        port: 4001,
        ..Default::default()
    }
}

#[cfg(unix)]
#[test]
fn a_mock_file_is_replaced_not_written_through() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("ws");
    let mut store = Store::default();
    let created = store.save_instance(&ws, &input("Dogs")).unwrap();
    // The file is a link to a file outside the workspace: a save replaces
    // the link in place and leaves the other file alone.
    let outside = dir.path().join("elsewhere.yml");
    fs::rename(&created.pathname, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &created.pathname).unwrap();
    let before = fs::read_to_string(&outside).unwrap();
    let mut edit = created.input();
    edit.global_delay = 9;
    store.save_instance(&ws, &edit).unwrap();
    assert_eq!(fs::read_to_string(&outside).unwrap(), before);
    assert!(fs::symlink_metadata(&created.pathname)
        .unwrap()
        .file_type()
        .is_file());
    assert!(fs::read_to_string(&created.pathname)
        .unwrap()
        .contains("delay: 9"));
}

#[test]
fn a_mock_save_leaves_no_temporary_files() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("ws");
    let mut store = Store::default();
    let created = store.save_instance(&ws, &input("Dogs")).unwrap();
    let mut edit = created.input();
    edit.global_delay = 3;
    store.save_instance(&ws, &edit).unwrap();
    let names: Vec<String> = fs::read_dir(ws.join("mocks"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["Dogs.yml".to_owned()]);
}
