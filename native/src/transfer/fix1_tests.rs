//! Fix round 1: `.git` is left out of every archive import however its
//! name is spelled.
use super::{write, zip};

#[test]
fn git_names_in_any_spelling_are_git() {
    for name in [
        ".git",
        ".GIT",
        ".Git",
        ".git.",
        ".git ",
        ".git. .",
        "GIT~1",
        "git~12",
        ".git::$INDEX_ALLOCATION",
    ] {
        assert!(zip::is_git_name(name), "{name}");
    }
    for name in [".gitignore", "git", ".github", "git~", "git~a", "x.git"] {
        assert!(!zip::is_git_name(name), "{name}");
    }
}

#[test]
fn a_collection_zip_never_writes_a_git_folder_in_any_case() {
    let mut w = zip::Writer::default();
    w.add(
        "c/bruno.json",
        br#"{"version":"1","name":"Z","type":"collection"}"#,
    )
    .unwrap();
    w.add(
        "c/req.bru",
        b"meta {\n  name: req\n  type: http\n  seq: 1\n}\n",
    )
    .unwrap();
    w.add("c/.GIT/hooks/post-checkout", b"#!/bin/sh\necho owned\n")
        .unwrap();
    w.add("c/Git~1/config", b"[core]\n").unwrap();
    w.add("c/sub/.Git/config", b"[core]\n").unwrap();
    let bytes = w.finish();
    let sandbox = tempfile::tempdir().unwrap();
    let written = write::write_zip(&bytes, "z", sandbox.path()).unwrap();
    assert!(written.root.join("req.bru").is_file());
    let mut found = vec![];
    let mut stack = vec![written.root.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            if zip::is_git_name(&name) {
                found.push(entry.path());
            }
            if entry.file_type().unwrap().is_dir() {
                stack.push(entry.path());
            }
        }
    }
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_workspace_zip_never_writes_a_git_short_name_folder() {
    let yml = "opencollection: 1.0.0\ninfo:\n  name: \"Team\"\n  type: workspace\n\ncollections:\n\nspecs:\n\ndocs: ''\n";
    let mut w = zip::Writer::default();
    w.add("ws/workspace.yml", yml.as_bytes()).unwrap();
    w.add("ws/GIT~1/hooks/post-checkout", b"#!/bin/sh\n")
        .unwrap();
    w.add("GIT~1/config", b"[core]\n").unwrap();
    let bytes = w.finish();
    let entries = zip::list(&bytes).unwrap();
    // `GIT~1` at the top does not make the archive two folders.
    assert!(crate::wsops::workspace_entry_ok(&bytes, &entries));
    let sandbox = tempfile::tempdir().unwrap();
    let out = crate::wsops::import(&bytes, sandbox.path(), 7).unwrap();
    assert!(out.join("workspace.yml").is_file());
    assert!(!out.join("GIT~1").exists());
    assert!(!out.join("ws").exists());
}
