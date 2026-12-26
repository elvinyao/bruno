use super::*;
use crate::transfer::zip::{File, Writer};

fn workspace(dir: &Path, name: &str) -> PathBuf {
    wsm::create(name, &crate::fsops::sanitize_name(name), dir).unwrap()
}

fn names(bytes: &[u8]) -> Vec<String> {
    let mut out: Vec<String> = zip::read(bytes)
        .unwrap()
        .into_iter()
        .map(|f| f.path.to_string_lossy().replace('\\', "/"))
        .collect();
    out.sort();
    out
}

fn archive(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut w = Writer::default();
    for (name, text) in entries {
        w.add(name, text.as_bytes()).unwrap();
    }
    w.finish()
}

const YML: &str = "opencollection: 1.0.0\ninfo:\n  name: \"Team 東京\"\n  type: workspace\n\ncollections:\n  - name: \"api\"\n    path: \"collections/api\"\n\nspecs:\n\ndocs: ''\n";

#[test]
fn docs_are_written_and_everything_else_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path(), "Docs");
    let mut config = wsm::read(&ws).unwrap();
    config.collections.push(wsm::Entry {
        name: Some("A".into()),
        path: Some("collections/a".into()),
        remote: Some("https://example.com/a.git".into()),
    });
    wsm::write(&ws, &config).unwrap();
    set_docs(&ws, "# 見出し\n\n- one\n- two").unwrap();
    let back = wsm::read(&ws).unwrap();
    assert_eq!(back.docs, "# 見出し\n\n- one\n- two");
    assert_eq!(back.collections, config.collections);
    assert_eq!(back.name.as_deref(), Some("Docs"));
    let text = fs::read_to_string(ws.join(wsm::FILE)).unwrap();
    assert!(
        text.ends_with("docs: |-\n  # 見出し\n  \n  - one\n  - two\n"),
        "{text}"
    );
    set_docs(&ws, "").unwrap();
    assert!(fs::read_to_string(ws.join(wsm::FILE))
        .unwrap()
        .ends_with("docs: ''\n"));
}

#[test]
fn export_has_no_enclosing_folder_and_skips_like_bruno_plus_env() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path(), "Export Me");
    let api = ws.join("collections/api");
    fs::create_dir_all(api.join("node_modules/x")).unwrap();
    fs::create_dir_all(api.join(".git")).unwrap();
    fs::create_dir_all(ws.join(".GIT")).unwrap();
    fs::write(api.join("bruno.json"), "{\"name\":\"api\"}").unwrap();
    fs::write(api.join("get.bru"), "meta {}").unwrap();
    fs::write(api.join(".env"), "SECRET=1").unwrap();
    fs::write(api.join(".env.local"), "SECRET=2").unwrap();
    fs::write(api.join("node_modules/x/i.js"), "").unwrap();
    fs::write(api.join(".git/HEAD"), "ref").unwrap();
    fs::write(ws.join(".GIT/config"), "").unwrap();
    // A `.git` file (a worktree's pointer) is kept, as Bruno skips folders only.
    fs::write(api.join(".git-keep"), "").unwrap();
    let bytes = export(&ws).unwrap();
    assert_eq!(
        names(&bytes),
        [
            ".gitignore",
            "collections/api/.git-keep",
            "collections/api/bruno.json",
            "collections/api/get.bru",
            "workspace.yml"
        ]
    );
    assert_eq!(export_file_name("Export: Me/2"), "Export- Me-2.zip");
    assert!(export(&tmp.path().join("missing")).is_err());
}

#[cfg(unix)]
#[test]
fn export_does_not_follow_links() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path(), "Links");
    let outside = tmp.path().join("secret.txt");
    fs::write(&outside, "x").unwrap();
    std::os::unix::fs::symlink(&outside, ws.join("link.txt")).unwrap();
    assert!(!names(&export(&ws).unwrap()).contains(&"link.txt".to_owned()));
}

#[test]
fn export_then_import_round_trips() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = workspace(tmp.path(), "Round 東京");
    set_docs(&ws, "Notes").unwrap();
    fs::create_dir_all(ws.join("collections/api/sub")).unwrap();
    fs::write(ws.join("collections/api/bruno.json"), "{}").unwrap();
    fs::write(ws.join("collections/api/sub/a.bru"), "a").unwrap();
    let bytes = export(&ws).unwrap();
    assert!(is_workspace_zip(&bytes));
    let dest = tmp.path().join("dest");
    fs::create_dir(&dest).unwrap();
    let first = import(&bytes, &dest, 1).unwrap();
    assert_eq!(first.file_name().unwrap(), "Round 東京");
    assert_eq!(
        fs::read(first.join(wsm::FILE)).unwrap(),
        fs::read(ws.join(wsm::FILE)).unwrap()
    );
    assert_eq!(
        fs::read_to_string(first.join("collections/api/sub/a.bru")).unwrap(),
        "a"
    );
    assert_eq!(wsm::read(&first).unwrap().docs, "Notes");
    // Bruno numbers a taken name `Name (1)`, `Name (2)`.
    let second = import(&bytes, &dest, 2).unwrap();
    assert_eq!(second.file_name().unwrap(), "Round 東京 (1)");
    let third = import(&bytes, &dest, 3).unwrap();
    assert_eq!(third.file_name().unwrap(), "Round 東京 (2)");
    // No temporary folder is left.
    let left: Vec<_> = fs::read_dir(&dest)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("_bruno_temp_"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn import_takes_one_enclosing_folder_and_drops_git() {
    let tmp = tempfile::tempdir().unwrap();
    let bytes = archive(&[
        ("wrapped/workspace.yml", YML),
        ("wrapped/collections/api/bruno.json", "{}"),
        ("wrapped/.git/HEAD", "ref"),
        ("wrapped/collections/api/.Git/config", "x"),
        (".git/config", "x"),
    ]);
    assert!(is_workspace_zip(&bytes));
    let out = import(&bytes, tmp.path(), 7).unwrap();
    assert_eq!(out.file_name().unwrap(), "Team 東京");
    assert!(out.join("collections/api/bruno.json").is_file());
    assert!(!out.join(".git").exists());
    assert!(!out.join("collections/api/.Git").exists());
    assert!(!out.join("wrapped").exists());
}

#[test]
fn import_refuses_what_is_not_a_workspace_and_leaves_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let cases: Vec<(Vec<u8>, &str)> = vec![
        (
            archive(&[("a/bruno.json", "{}")]),
            "workspace.yml not found",
        ),
        // Two top folders: workspace.yml must then be at the root.
        (
            archive(&[("a/workspace.yml", YML), ("b/x", "")]),
            "workspace.yml not found",
        ),
        (
            archive(&[("workspace.yml", "info:\n  name: x\n  type: collection\n")]),
            "not a bruno workspace",
        ),
        (
            archive(&[("workspace.yml", "info:\n  type: workspace\n")]),
            "valid name",
        ),
        (b"not a zip".to_vec(), "not a ZIP"),
    ];
    for (bytes, message) in cases {
        assert!(!is_workspace_zip(&bytes));
        let error = format!("{:#}", import(&bytes, tmp.path(), 1).unwrap_err());
        assert!(error.contains(message), "{error} / {message}");
    }
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    assert!(import(
        &archive(&[("workspace.yml", YML)]),
        &tmp.path().join("no"),
        1
    )
    .unwrap_err()
    .to_string()
    .contains("Extract location does not exist"));
}

#[test]
fn import_root_level_archive_and_odd_names() {
    let tmp = tempfile::tempdir().unwrap();
    // The archive Bruno's own export makes: files at the root.
    let bytes = archive(&[("workspace.yml", YML), ("collections/api/bruno.json", "{}")]);
    let out = import(&bytes, tmp.path(), 1).unwrap();
    assert!(out.join("collections/api/bruno.json").is_file());
    // A name with characters a folder cannot hold is sanitized; one with
    // nothing usable becomes Imported Workspace.
    let odd = YML.replace("Team 東京", "a/b:c");
    let out = import(&archive(&[("workspace.yml", &odd)]), tmp.path(), 2).unwrap();
    assert_eq!(out.file_name().unwrap(), "a-b-c");
    let dots = YML.replace("Team 東京", "...");
    let out = import(&archive(&[("workspace.yml", &dots)]), tmp.path(), 3).unwrap();
    assert_eq!(out.file_name().unwrap(), IMPORTED_NAME);
    // A single file at the root is not an enclosing folder.
    let files = [File {
        path: PathBuf::from("workspace.yml"),
        contents: YML.as_bytes().to_vec(),
    }];
    assert_eq!(workspace_in(&files).unwrap().0, PathBuf::new());
    // An oversized workspace.yml does not make an export.
    let big = format!("{YML}#{}", "x".repeat(MAX_ARCHIVED_FILE));
    assert!(!is_workspace_zip(&archive(&[("workspace.yml", &big)])));
}

#[test]
fn inside_and_external() {
    let ws = Path::new("/w/team");
    assert!(inside(ws, Path::new("/w/team")));
    assert!(inside(ws, Path::new("/w/team/collections/a")));
    assert!(inside(ws, Path::new("/w/team/./x/../y")));
    assert!(!inside(ws, Path::new("/w/teammate")));
    assert!(!inside(ws, Path::new("/w")));
    assert!(is_external(ws, Path::new("/elsewhere/api")));
    assert!(is_external(ws, Path::new("/w/teammate/api")));
    assert!(!is_external(ws, Path::new("/w/team/collections/api")));
    // The workspace folder itself, or a folder holding it, cannot move in.
    assert!(!is_external(ws, Path::new("/w/team")));
    assert!(!is_external(ws, Path::new("/w")));
}

#[test]
fn delete_check_refuses_unsafe_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let default = workspace(tmp.path(), "Default");
    let ws = workspace(tmp.path(), "Team");
    // The form the app keeps (no verbatim prefix on Windows).
    let ws = bruno_files::paths::canonical(&ws).unwrap();
    let open = vec![ws.clone()];
    assert_eq!(delete_check(&ws, &open, &default, None).unwrap(), ws);
    // Not in the list of open workspaces.
    assert!(delete_check(&ws, &[], &default, None)
        .unwrap_err()
        .to_string()
        .contains("Only an open workspace"));
    // The default workspace.
    assert!(
        delete_check(&default, std::slice::from_ref(&default), &default, None)
            .unwrap_err()
            .to_string()
            .contains("default workspace")
    );
    // Another open workspace inside it.
    let inner = workspace(&ws, "Inner");
    let both = vec![ws.clone(), inner.clone()];
    assert!(delete_check(&ws, &both, &default, None)
        .unwrap_err()
        .to_string()
        .contains("Another open workspace is inside this folder"));
    // A folder holding the home folder or the default workspace.
    let home = ws.join("home");
    fs::create_dir(&home).unwrap();
    assert!(delete_check(&ws, &open, &default, Some(&home))
        .unwrap_err()
        .to_string()
        .contains("home folder"));
    let holder = fs::canonicalize(tmp.path()).unwrap();
    fs::write(holder.join(wsm::FILE), YML).unwrap();
    assert!(
        delete_check(&holder, std::slice::from_ref(&holder), &default, None)
            .unwrap_err()
            .to_string()
            .contains("holds the default workspace")
    );
    // No workspace.yml.
    fs::remove_file(inner.join(wsm::FILE)).unwrap();
    assert!(
        delete_check(&inner, std::slice::from_ref(&inner), &default, None)
            .unwrap_err()
            .to_string()
            .contains("workspace.yml not found")
    );
    assert!(delete_check(&tmp.path().join("gone"), &open, &default, None).is_err());
}

#[test]
fn trash_info_encoding_and_date() {
    assert_eq!(
        trash_info_path(Path::new("/home/me/My Work/東京#1")),
        "/home/me/My%20Work/%E6%9D%B1%E4%BA%AC%231"
    );
    // 2026-12-23 04:05:06 UTC.
    assert_eq!(trash_date(1_797_998_706_000, 0), "2026-12-23T04:05:06");
    // Local time: the zone's offset is added (Tokyo, UTC+9; and west).
    assert_eq!(
        trash_date(1_797_998_706_000, 9 * 3600),
        "2026-12-23T13:05:06"
    );
    assert_eq!(
        trash_date(1_797_998_706_000, -5 * 3600),
        "2026-12-22T23:05:06"
    );
    assert_eq!(trash_date(0, -3600), "1970-01-01T00:00:00");
    // The info file's date is the local one.
    let ms = 1_797_998_706_000;
    assert_eq!(local_trash_date(ms), trash_date(ms, local_offset(ms)));
}

#[cfg(unix)]
#[test]
fn freedesktop_trash_moves_and_numbers() {
    let tmp = tempfile::tempdir().unwrap();
    let trash = tmp.path().join("data/Trash");
    let make = |name: &str| {
        let dir = tmp.path().join("ws").join(name);
        fs::create_dir_all(dir.join("collections")).unwrap();
        fs::write(dir.join("collections/a.bru"), "a").unwrap();
        dir
    };
    let first = make("Team");
    let moved = freedesktop_trash(&first, &trash, 1_797_998_706_000).unwrap();
    assert!(!first.exists());
    assert_eq!(moved, trash.join("files/Team"));
    assert_eq!(
        fs::read_to_string(moved.join("collections/a.bru")).unwrap(),
        "a"
    );
    let info = fs::read_to_string(trash.join("info/Team.trashinfo")).unwrap();
    assert_eq!(
        info,
        format!(
            "[Trash Info]\nPath={}\nDeletionDate=2026-12-23T04:05:06\n",
            trash_info_path(&first)
        )
    );
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&trash).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
    }
    // The same name again is numbered; nothing in the trash is replaced.
    let second = make("Team");
    let moved = freedesktop_trash(&second, &trash, 1).unwrap();
    assert_eq!(moved, trash.join("files/Team.2"));
    assert!(trash.join("info/Team.2.trashinfo").is_file());
    assert!(trash.join("files/Team/collections/a.bru").is_file());
    // A failed move leaves no info file behind.
    assert!(freedesktop_trash(&tmp.path().join("ws/gone"), &trash, 1).is_err());
    assert!(!trash.join("info/gone.trashinfo").exists());
}

#[cfg(unix)]
#[test]
fn folder_trash_numbers_like_finder() {
    let tmp = tempfile::tempdir().unwrap();
    let trash = tmp.path().join(".Trash");
    for expected in ["Team", "Team 2", "Team 3"] {
        let dir = tmp.path().join("Team");
        fs::create_dir(&dir).unwrap();
        assert_eq!(folder_trash(&dir, &trash).unwrap(), trash.join(expected));
        assert!(!dir.exists());
    }
}

#[test]
fn move_collection_into_workspace() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = wsm::canonical(&workspace(tmp.path(), "Team"));
    let outside = tmp.path().join("outside");
    // Windows has no `:` in names, so there the folder needs no change.
    let api = outside.join(if cfg!(windows) { "my-api" } else { "my:api" });
    fs::create_dir_all(api.join("sub")).unwrap();
    fs::write(api.join("bruno.json"), "{\"name\":\"API\"}").unwrap();
    fs::write(api.join("sub/r.bru"), "r").unwrap();
    // A folder already there takes the name: Bruno's ` - 1`.
    fs::create_dir_all(ws.join("collections/my-api")).unwrap();
    let moved = move_collection(&ws, &api).unwrap();
    assert_eq!(moved, ws.join("collections/my-api - 1"));
    assert!(!api.exists());
    assert_eq!(fs::read_to_string(moved.join("sub/r.bru")).unwrap(), "r");
    // Already inside: refused.
    assert!(move_collection(&ws, &moved)
        .unwrap_err()
        .to_string()
        .contains("already inside"));
    assert!(move_collection(&ws, &outside.join("gone"))
        .unwrap_err()
        .to_string()
        .contains("does not exist"));
    // Not a workspace.
    assert!(move_collection(&outside, &moved).is_err());
    assert_eq!(unique_folder("x", &tmp.path().join("none")).unwrap(), "x");
}

#[test]
fn recents_follow_a_moved_collection() {
    let mut list = vec![
        wsm::Recent {
            path: "/a/one".into(),
            name: Some("One".into()),
            folder_name: "one".into(),
            updated_at: 3,
        },
        wsm::Recent {
            path: "/w/collections/one".into(),
            name: None,
            folder_name: "one".into(),
            updated_at: 2,
        },
        wsm::Recent {
            path: "/b/two".into(),
            name: None,
            folder_name: "two".into(),
            updated_at: 1,
        },
    ];
    assert!(move_recent(
        &mut list,
        Path::new("/a/one"),
        Path::new("/w/collections/one - 1")
    ));
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].path, PathBuf::from("/w/collections/one - 1"));
    assert_eq!(list[0].name.as_deref(), Some("One"));
    assert_eq!(list[0].folder_name, "one - 1");
    assert_eq!(list[0].updated_at, 3);
    // A row already at the new place gives way.
    assert!(move_recent(
        &mut list,
        Path::new("/b/two"),
        Path::new("/w/collections/one")
    ));
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].path, PathBuf::from("/w/collections/one"));
    assert!(!move_recent(&mut list, Path::new("/none"), Path::new("/x")));
}

#[test]
fn a_collection_folder_holding_a_listed_workspace_is_not_deleted() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = tmp.path().join("ws");
    let default = tmp.path().join("default");
    for d in [&ws, &default] {
        fs::create_dir_all(d).unwrap();
        fs::write(d.join(wsm::FILE), wsm::Config::new("W").generate()).unwrap();
    }
    let outer = tmp.path().join("outer");
    let held = outer.join("team");
    fs::create_dir_all(&held).unwrap();
    fs::write(
        outer.join("bruno.json"),
        r#"{"version":"1","name":"outer","type":"collection"}"#,
    )
    .unwrap();
    assert!(collection_delete_check(&outer, &ws, &default, None, &[]).is_ok());
    let error = collection_delete_check(&outer, &ws, &default, None, std::slice::from_ref(&held))
        .unwrap_err()
        .to_string();
    assert!(error.contains("holds the workspace"), "{error}");
    // A listed workspace elsewhere does not matter.
    assert!(
        collection_delete_check(&outer, &ws, &default, None, std::slice::from_ref(&ws)).is_ok()
    );
}

#[test]
fn renames_never_replace_what_is_there() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("a");
    fs::create_dir(&a).unwrap();
    fs::write(a.join("f"), "a").unwrap();
    // An empty folder (which a plain rename would replace) and a file.
    let empty = tmp.path().join("empty");
    fs::create_dir(&empty).unwrap();
    let file = tmp.path().join("file");
    fs::write(&file, "keep").unwrap();
    for to in [&empty, &file] {
        let e = rename_noreplace(&a, to).unwrap_err();
        assert!(taken(&e), "{e:?}");
        assert_eq!(fs::read_to_string(a.join("f")).unwrap(), "a");
    }
    assert!(empty.is_dir());
    assert_eq!(fs::read_to_string(&file).unwrap(), "keep");
    rename_noreplace(&a, &tmp.path().join("b")).unwrap();
    assert!(!a.exists());
    assert_eq!(fs::read_to_string(tmp.path().join("b/f")).unwrap(), "a");
}

#[cfg(unix)]
#[test]
fn the_trash_skips_an_empty_folder_in_the_way() {
    let tmp = tempfile::tempdir().unwrap();
    let trash = tmp.path().join("Trash");
    fs::create_dir_all(trash.join("files/ws")).unwrap();
    fs::create_dir_all(trash.join("info")).unwrap();
    let victim = tmp.path().join("ws");
    fs::create_dir(&victim).unwrap();
    fs::write(victim.join("x"), "x").unwrap();
    let moved = freedesktop_trash(&victim, &trash, 0).unwrap();
    assert_eq!(moved, trash.join("files/ws.2"));
    assert!(trash.join("files/ws").is_dir());
    assert_eq!(fs::read_dir(trash.join("files/ws")).unwrap().count(), 0);
    assert!(!trash.join("info/ws.trashinfo").exists());
    assert!(trash.join("info/ws.2.trashinfo").is_file());
    // The same in a macOS-style trash folder.
    let mac = tmp.path().join(".Trash");
    fs::create_dir_all(mac.join("m")).unwrap();
    let m = tmp.path().join("m");
    fs::create_dir(&m).unwrap();
    assert_eq!(folder_trash(&m, &mac).unwrap(), mac.join("m 2"));
}

#[test]
fn only_a_missing_name_is_free() {
    let tmp = tempfile::tempdir().unwrap();
    // A path under a file cannot be read: an error, not a free name.
    let file = tmp.path().join("file");
    fs::write(&file, "").unwrap();
    assert!(unique_folder("x", &file).is_err());
    assert!(!free(&file).unwrap());
    assert!(free(&tmp.path().join("none")).unwrap());
    assert!(free(&file.join("x")).is_err());
}

#[test]
fn the_trash_is_checked_before_anything_moves() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("ws");
    fs::create_dir(&dir).unwrap();
    TEST_TRASH.with(|t| *t.borrow_mut() = None);
    assert!(trash_check(&dir).is_err());
    TEST_TRASH.with(|t| *t.borrow_mut() = Some(tmp.path().join("Trash")));
    assert_eq!(trash_check(&dir).is_ok(), TRASH_AVAILABLE);
    TEST_TRASH.with(|t| *t.borrow_mut() = None);
}

#[test]
fn a_git_file_is_told_apart_from_a_git_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let c = tmp.path().join("c");
    fs::create_dir_all(c.join(".git")).unwrap();
    assert!(!git_is_link(&c));
    let w = tmp.path().join("w");
    fs::create_dir(&w).unwrap();
    assert!(!git_is_link(&w));
    fs::write(w.join(".git"), "gitdir: ../repo/.git/worktrees/w\n").unwrap();
    assert!(git_is_link(&w));
}
