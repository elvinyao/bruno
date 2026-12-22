//! B14b: workspace.yml as Bruno's utils/workspace-config.js writes it,
//! the workspace list, Recents and the terminal command.
use super::*;
use std::fs;

/// The file Bruno's `generateYamlContent` writes for a new workspace
/// (`createWorkspaceConfig('Team API')`).
const JS_NEW: &str = "opencollection: 1.0.0\ninfo:\n  name: \"Team API\"\n  type: workspace\n\ncollections:\n\nspecs:\n\ndocs: ''\n";

/// What Bruno writes for a workspace with two collections, one with a
/// remote, a spec and two lines of docs.
const JS_FULL: &str = "opencollection: 1.0.0\ninfo:\n  name: \"Pet \\\"store\\\" C:\\\\x\"\n  type: workspace\n\ncollections:\n  - name: \"api\"\n    path: \"collections/api\"\n  - name: \"shared\"\n    path: \"../shared\"\n    remote: \"https://github.com/o/shared\"\n\nspecs:\n  - name: \"openapi\"\n    path: \"specs/openapi.yaml\"\n\ndocs: |-\n  # Team\n  notes\n";

#[test]
fn a_new_workspace_file_matches_bruno_byte_for_byte() {
    assert_eq!(Config::new("Team API").generate(), JS_NEW);
    let parsed = Config::parse(JS_NEW).unwrap();
    assert_eq!(parsed.name.as_deref(), Some("Team API"));
    assert_eq!(parsed.kind.as_deref(), Some("workspace"));
    assert!(parsed.collections.is_empty() && parsed.specs.is_empty());
    assert!(parsed.validate().is_ok());
}

#[test]
fn a_full_js_file_round_trips_unchanged() {
    let config = Config::parse(JS_FULL).unwrap();
    assert_eq!(config.name.as_deref(), Some("Pet \"store\" C:\\x"));
    assert_eq!(config.collections.len(), 2);
    assert_eq!(
        config.collections[1].remote.as_deref(),
        Some("https://github.com/o/shared")
    );
    assert_eq!(config.docs, "# Team\nnotes");
    assert_eq!(config.generate(), JS_FULL);
}

#[test]
fn quoting_escapes_control_characters_like_bruno() {
    assert_eq!(quote(""), "\"\"");
    assert_eq!(quote("a\tb\nc\rd"), "\"a\\tb\\nc\\rd\"");
    assert_eq!(quote("x\u{1}y\u{7f}z\u{85}"), "\"x\\x01y\\x7fz\\x85\"");
    assert_eq!(quote("日本語 ワーク"), "\"日本語 ワーク\"");
    // Every one of them reads back as written.
    for name in [
        "Pet\u{1}store",
        "Pet\nstore",
        "Pet\tstore",
        "Pet \"v2\" C:\\specs",
        "工作区 🚀",
    ] {
        let text = Config::new(name).generate();
        assert_eq!(
            Config::parse(&text).unwrap().name.as_deref(),
            Some(name),
            "{text}"
        );
    }
}

#[test]
fn js_layouts_bruno_accepts_are_read() {
    // A top-level name/type (Bruno's normalizeWorkspaceConfig reads only
    // `info`, so no workspace), a numeric version, a map where a list
    // belongs, entries with non-string fields.
    let text = "opencollection: 1\nname: Old\ntype: workspace\ncollections:\n  - name: 5\n    path: a\n  - name: ok\n    path: b\n    remote: 7\nspecs:\n  a: b\ndocs: 3\nextra: kept?\n";
    let config = Config::parse(text).unwrap();
    assert_eq!(config.name, None);
    assert_eq!(
        config.validate().unwrap_err().to_string(),
        "Invalid workspace: not a bruno workspace"
    );
    assert_eq!(config.opencollection.as_deref(), Some("1"));
    assert!(config.specs.is_empty());
    assert_eq!(config.docs, "");
    // Bruno drops the entry without a string name, and keys it does not
    // know, when it writes the file again.
    let written = config.generate();
    assert!(written.starts_with("opencollection: 1\n"));
    assert!(!written.contains("extra"));
    assert!(written.contains("  - name: \"ok\"\n    path: \"b\"\n\n"));
    assert!(!written.contains("remote"));
    for bad in ["", "- a\n- b\n", "just text", "a: [unclosed"] {
        assert!(Config::parse(bad).is_err(), "{bad:?}");
    }
    let wrong = Config::parse("info:\n  name: x\n  type: collection\n").unwrap();
    assert_eq!(
        wrong.validate().unwrap_err().to_string(),
        "Invalid workspace: not a bruno workspace"
    );
    let nameless = Config::parse("info:\n  type: workspace\n").unwrap();
    assert_eq!(
        nameless.validate().unwrap_err().to_string(),
        "Workspace must have a valid name"
    );
}

#[test]
fn paths_are_stored_relative_unless_far_away() {
    let ws = Path::new("/home/u/ws");
    assert_eq!(
        make_relative(ws, Path::new("/home/u/ws/collections/api")),
        "collections/api"
    );
    assert_eq!(make_relative(ws, Path::new("/home/u/other")), "../other");
    assert_eq!(make_relative(ws, Path::new("/home/x")), "../../x");
    assert_eq!(make_relative(ws, Path::new("/a/b")), "/a/b");
    assert_eq!(make_relative(ws, Path::new("/home/u/ws")), ".");
    assert_eq!(
        resolve(ws, "collections\\api"),
        Path::new("/home/u/ws/collections/api")
    );
    assert_eq!(resolve(ws, "./a/../b"), Path::new("/home/u/ws/b"));
    assert_eq!(resolve(ws, "/abs/c"), Path::new("/abs/c"));
}

#[test]
fn members_resolve_and_dedupe_and_ghosts_are_kept() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ws = dir.path();
    fs::create_dir_all(ws.join("collections/api"))?;
    fs::write(ws.join("collections/api/bruno.json"), "{}")?;
    fs::write(
        ws.join(FILE),
        "info:\n  name: W\n  type: workspace\ncollections:\n  - name: api\n    path: collections/api\n  - name: dup\n    path: ./collections/api\n  - name: ghost\n    path: collections/ghost\n    remote: https://github.com/o/ghost\n  - name: gone\n    path: collections/gone\n",
    )?;
    let config = read(ws)?;
    let list = members(ws, &config);
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].name, "api");
    assert!(!list[0].not_cloned());
    assert!(list[1].not_cloned());
    assert!(!list[2].not_cloned());
    // Closing "gone" and opening a new one: only those two change; the
    // second entry for api and the ghost stay, the new one goes last.
    let new = ws.join("collections/new");
    let changed = set_members(
        ws,
        &[ws.join("collections/api"), ws.join("collections/gone")],
        &[
            (ws.join("collections/api"), "API".into()),
            (new.clone(), "New".into()),
        ],
    )?;
    assert!(changed);
    let after = read(ws)?;
    let names: Vec<_> = after
        .collections
        .iter()
        .map(|e| e.name.clone().unwrap())
        .collect();
    assert_eq!(
        names,
        ["api", "dup", "ghost", "New"],
        "existing names are kept"
    );
    assert_eq!(
        after.collections[3].path.as_deref(),
        Some("collections/new")
    );
    // The same list again writes nothing.
    let stamp = fs::read_to_string(ws.join(FILE))?;
    assert!(!set_members(
        ws,
        &[ws.join("collections/api"), new.clone()],
        &[(ws.join("collections/api"), "x".into()), (new, "y".into())]
    )?);
    assert_eq!(fs::read_to_string(ws.join(FILE))?, stamp);
    Ok(())
}

#[test]
fn remotes_and_the_managed_gitignore_block() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ws = dir.path();
    let api = ws.join("collections/api");
    fs::create_dir_all(&api)?;
    write(ws, &Config::new("W"))?;
    set_members(ws, &[], &[(api.clone(), "api".into())])?;
    fs::write(ws.join(".gitignore"), "# user notes\nnode_modules")?;
    set_remote(ws, &api, " https://github.com/o/api ")?;
    assert_eq!(
        read(ws)?.collections[0].remote.as_deref(),
        Some("https://github.com/o/api")
    );
    let ignore = fs::read_to_string(ws.join(".gitignore"))?;
    assert_eq!(
        ignore,
        "# user notes\nnode_modules\n# Bruno managed collection remotes\ncollections/api/\n# End Bruno managed collection remotes\n"
    );
    // Twice adds nothing.
    gitignore_add(ws, &api)?;
    assert_eq!(fs::read_to_string(ws.join(".gitignore"))?, ignore);
    clear_remote(ws, &api)?;
    assert_eq!(read(ws)?.collections[0].remote, None);
    assert_eq!(
        fs::read_to_string(ws.join(".gitignore"))?,
        "# user notes\nnode_modules\n"
    );
    assert!(set_remote(ws, &ws.join("nope"), "https://x/y").is_err());
    assert!(set_remote(ws, &api, "  ").is_err());
    assert_eq!(remote_error(""), Some("Git remote URL is required"));
    assert_eq!(remote_error("ftp://x"), Some("Enter a valid Git URL"));
    assert_eq!(remote_error("git@github.com:o/r.git"), None);
    Ok(())
}

#[test]
fn creating_a_workspace_names_and_numbers_its_folder() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let made = create("团队 API", "团队 API", dir.path())?;
    assert_eq!(made, dir.path().join("团队 API"));
    assert!(made.join("collections").is_dir());
    assert_eq!(
        fs::read_to_string(made.join(".gitignore"))?,
        DEFAULT_GITIGNORE
    );
    let config = open(&made)?;
    assert_eq!(config.name.as_deref(), Some("团队 API"));
    // Taken and not empty: numbered.
    let second = create("团队 API", "团队 API", dir.path())?;
    assert_eq!(second, dir.path().join("团队 API 1"));
    // An empty folder of that name is used as it is.
    fs::create_dir(dir.path().join("empty"))?;
    assert_eq!(create("E", "empty", dir.path())?, dir.path().join("empty"));
    // Illegal characters become dashes, as sanitizeName does.
    let odd = create("a/b:c", "a/b:c", dir.path())?;
    assert_eq!(odd, dir.path().join("a-b-c"));
    assert!(create("x", "CON", dir.path()).is_err());
    Ok(())
}

#[test]
fn create_form_errors_match_bruno() {
    assert_eq!(
        create_errors("  ", "", ""),
        vec![
            ("name", "Workspace name is required".to_owned()),
            ("folder", "Folder name is required".to_owned()),
            ("location", "Location is required".to_owned()),
        ]
    );
    let errors = create_errors("ok", "bad|name", "/tmp");
    assert_eq!(errors.len(), 1);
    assert!(errors[0].1.contains("Invalid character '|'"), "{errors:?}");
    let long = "a".repeat(256);
    assert_eq!(
        create_errors(&long, "x", "/tmp"),
        vec![("name", "Must be 255 characters or less".to_owned())]
    );
    assert!(create_errors("名前", "名前", "/tmp").is_empty());
}

#[test]
fn renaming_keeps_the_collections() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join(FILE), JS_FULL)?;
    rename(dir.path(), "新しい名前")?;
    let config = read(dir.path())?;
    assert_eq!(config.name.as_deref(), Some("新しい名前"));
    assert_eq!(config.collections.len(), 2);
    assert_eq!(config.docs, "# Team\nnotes");
    Ok(())
}

#[test]
fn the_default_workspace_migrates_the_open_collections_once() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ws = dir.path().join("default-workspace");
    let a = dir.path().join("a");
    ensure_default(&ws, &[a.clone(), a.clone(), dir.path().join("b")])?;
    let config = open(&ws)?;
    assert_eq!(config.name.as_deref(), Some(DEFAULT_NAME));
    assert!(ws.join("collections").is_dir() && ws.join("environments").is_dir());
    let paths: Vec<_> = members(&ws, &config).into_iter().map(|m| m.path).collect();
    assert_eq!(paths, [a, dir.path().join("b")]);
    // A valid file is left alone.
    ensure_default(&ws, &[])?;
    assert_eq!(members(&ws, &read(&ws)?).len(), 2);
    Ok(())
}

fn known_ws(path: &str, name: &str, default: bool) -> Known {
    Known {
        path: path.into(),
        name: Some(name.into()),
        default,
    }
}

#[test]
fn the_switcher_lists_default_pinned_then_the_rest() {
    let list = vec![
        known_ws("/w/zeta", "Zeta", false),
        known_ws("/d", DEFAULT_NAME, true),
        known_ws("/w/alpha", "alpha", false),
        known_ws("/w/beta", "Beta", false),
    ];
    let mut prefs = Prefs::default();
    let names = |prefs: &Prefs| -> Vec<String> {
        sort(&list, prefs)
            .iter()
            .map(|k| k.display_name().to_owned())
            .collect()
    };
    assert_eq!(names(&prefs), [DEFAULT_NAME, "alpha", "Beta", "Zeta"]);
    prefs.toggle_pin(Path::new("/w/zeta"));
    prefs.toggle_pin(Path::new("/w/beta"));
    assert_eq!(names(&prefs), [DEFAULT_NAME, "Zeta", "Beta", "alpha"]);
    // Unpinned again: Bruno remembers it first among the rest.
    prefs.toggle_pin(Path::new("/w/zeta"));
    assert_eq!(names(&prefs), [DEFAULT_NAME, "Beta", "Zeta", "alpha"]);
    let untitled = Known {
        path: "/x".into(),
        name: None,
        default: false,
    };
    assert_eq!(untitled.display_name(), "Untitled Workspace");
}

#[test]
fn remembered_workspaces_go_first_and_invalid_ones_are_hidden() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let default = dir.path().join("default");
    let one = create("One", "one", dir.path())?;
    let two = create("Two", "two", dir.path())?;
    let mut prefs = Prefs::default();
    prefs.add(&one);
    prefs.add(&two);
    prefs.add(&one);
    assert_eq!(prefs.last_opened_workspaces, [two.clone(), one.clone()]);
    fs::write(two.join(FILE), "info:\n  type: collection\n")?;
    prefs.add(&dir.path().join("missing"));
    let list = known(&default, &prefs);
    let paths: Vec<_> = list.iter().map(|k| k.path.clone()).collect();
    assert_eq!(paths, [default, one.clone()]);
    prefs.toggle_pin(&one);
    prefs
        .last_active_collections
        .insert(one.clone(), "/c".into());
    prefs.remove(&one);
    assert!(!prefs.pinned(&one));
    assert!(prefs.last_active_collections.is_empty());
    Ok(())
}

#[test]
fn recents_put_new_opens_on_top_and_keep_fifty() {
    let mut list = Vec::new();
    assert!(record(
        &mut list,
        &[("/c/a".into(), "A".into()), ("/c/b".into(), "".into())],
        1_000
    ));
    // The first given is the newest.
    let paths: Vec<_> = list.iter().map(|r| r.path.clone()).collect();
    assert_eq!(paths, [PathBuf::from("/c/a"), "/c/b".into()]);
    assert_eq!(list[1].label(), "b", "no name: the folder name");
    // Again with an older clock: still on top, never at the same time.
    record(&mut list, &[("/c/b/../b".into(), "B".into())], 10);
    assert_eq!(list[0].path, Path::new("/c/b"));
    assert_eq!(list[0].label(), "B");
    assert!(list[0].updated_at > list[1].updated_at);
    assert!(!record(&mut list, &[("relative".into(), "x".into())], 5));
    for i in 0..60 {
        record(
            &mut list,
            &[(format!("/many/{i}").into(), format!("n{i}"))],
            2_000 + i,
        );
    }
    assert_eq!(list.len(), MAX_RECENTS);
    assert_eq!(list[0].label(), "n59");
    assert_eq!(list.last().unwrap().label(), "n10");
    assert!(forget(&mut list, &["/many/59".into()]));
    assert_eq!(list[0].label(), "n58");
    // A long CJK name is cut at 256 UTF-16 units.
    record(&mut list, &[("/long".into(), "名".repeat(300))], 9_999_999);
    assert_eq!(list[0].label().chars().count(), 256);
    assert!(rename_recent(&mut list, Path::new("/long"), "短"));
    assert_eq!(list[0].label(), "短");
}

/// A collection on a removable drive that is not connected.
pub(super) fn unplugged_drive() -> PathBuf {
    if cfg!(target_os = "macos") {
        "/Volumes/no-such-drive-b14b/c".into()
    } else if cfg!(windows) {
        r"Q:\no-such-drive-b14b\c".into()
    } else {
        "/mnt/no-such-drive-b14b/c".into()
    }
}

#[test]
fn recents_of_deleted_folders_are_pruned() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let kept = dir.path().join("kept");
    fs::create_dir(&kept)?;
    let file = dir.path().join("file");
    fs::write(&file, "x")?;
    let mut list = Vec::new();
    record(
        &mut list,
        &[
            (kept.clone(), "k".into()),
            (dir.path().join("deleted"), "d".into()),
            (file, "f".into()),
            (unplugged_drive(), "unplugged".into()),
        ],
        1,
    );
    assert!(prune(&mut list));
    let labels: Vec<_> = list.iter().map(Recent::label).collect();
    assert_eq!(labels, ["k", "unplugged"]);
    Ok(())
}

#[test]
fn relative_times_read_like_bruno() {
    let now = 1_766_400_000_000; // 2025-12-22
    assert_eq!(relative_time(now - 5_000, now), "just now");
    assert_eq!(relative_time(now - 5 * 60_000, now), "5m ago");
    assert_eq!(relative_time(now - 3 * 3_600_000, now), "3h ago");
    assert_eq!(relative_time(now - 86_400_000 * 3, now), "3d ago");
    assert_eq!(relative_time(now - 86_400_000 * 15, now), "2w ago");
    assert_eq!(relative_time(now - 86_400_000 * 40, now), "Nov 12");
    assert_eq!(relative_time(now - 86_400_000 * 400, now), "Nov 17, 2024");
}

#[test]
fn terminal_commands_never_put_the_folder_through_a_shell() -> Result<()> {
    let evil = Path::new("/tmp/x\"; rm -rf ~; echo \"$(id)`id`&|;");
    let mac = terminal_launches(evil, Platform::Mac, None)?;
    assert_eq!(mac.len(), 1);
    assert_eq!(mac[0].program, "/usr/bin/open");
    assert_eq!(
        mac[0].args,
        [
            OsString::from("-a"),
            "Terminal".into(),
            evil.as_os_str().to_owned()
        ]
    );
    assert_eq!(mac[0].cwd, evil);
    let windows = terminal_launches(evil, Platform::Windows, None)?;
    // Windows' own cmd.exe by its full path, never one found elsewhere.
    let cmd = PathBuf::from(&windows[0].program);
    assert!(
        cmd.ends_with("System32/cmd.exe")
            || windows[0]
                .program
                .to_string_lossy()
                .ends_with(r"\System32\cmd.exe"),
        "{cmd:?}"
    );
    assert!(
        windows[0].args.is_empty(),
        "the folder is only the working directory"
    );
    let linux = terminal_launches(evil, Platform::Linux, Some("kitty"))?;
    assert_eq!(linux[0].program, "kitty");
    assert!(linux.iter().all(|l| l.args.is_empty() && l.cwd == evil));
    assert_eq!(linux.last().unwrap().program, "xterm");
    // $TERMINAL with arguments is not run through a shell either: skipped.
    let skipped = terminal_launches(evil, Platform::Linux, Some("sh -c 'id'"))?;
    assert_eq!(skipped[0].program, "x-terminal-emulator");
    assert!(terminal_launches(Path::new("relative"), Platform::Linux, None).is_err());
    assert!(open_terminal(Path::new("/no/such/folder")).is_err());
    Ok(())
}

#[test]
fn prefs_round_trip_under_bruno_like_keys() -> Result<()> {
    let mut prefs = Prefs::default();
    prefs.add(Path::new("/w/one"));
    prefs.active_workspace_path = Some("/w/one".into());
    let json = serde_json::to_value(&prefs)?;
    assert_eq!(json["lastOpenedWorkspaces"][0], "/w/one");
    assert_eq!(json["activeWorkspacePath"], "/w/one");
    let back: Prefs = serde_json::from_value(json)?;
    assert_eq!(back, prefs);
    let partial: Prefs = serde_json::from_str(r#"{"pinnedWorkspaces":["/p"]}"#)?;
    assert!(partial.pinned(Path::new("/p")));
    Ok(())
}

#[test]
fn set_members_touches_only_what_changed_and_keeps_entries_added_elsewhere() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ws = dir.path();
    let mut config = Config::new("W");
    for name in ["a", "b"] {
        config.collections.push(Entry {
            name: Some(name.into()),
            path: Some(format!("collections/{name}")),
            remote: None,
        });
    }
    write(ws, &config)?;
    let (a, b, c) = (
        ws.join("collections/a"),
        ws.join("collections/b"),
        ws.join("collections/c"),
    );
    // The app opened only "a"; a git pull then added "pulled" to the file.
    let mut pulled = read(ws)?;
    pulled.collections.push(Entry {
        name: Some("pulled".into()),
        path: Some("collections/pulled".into()),
        remote: None,
    });
    write(ws, &pulled)?;
    // Opening "c": "b" and "pulled", never open here, stay.
    assert!(set_members(
        ws,
        std::slice::from_ref(&a),
        &[(a.clone(), "a".into()), (c.clone(), "c".into())]
    )?);
    let paths = |ws: &Path| -> Result<Vec<String>> {
        Ok(read(ws)?
            .collections
            .into_iter()
            .filter_map(|e| e.path)
            .collect())
    };
    assert_eq!(
        paths(ws)?,
        [
            "collections/a",
            "collections/b",
            "collections/pulled",
            "collections/c"
        ]
    );
    // Closing "a" takes off only "a".
    assert!(set_members(
        ws,
        &[a.clone(), c.clone()],
        &[(c.clone(), "c".into())]
    )?);
    assert_eq!(
        paths(ws)?,
        ["collections/b", "collections/pulled", "collections/c"]
    );
    // Reordering the open ones moves them to the front, the rest after.
    assert!(set_members(
        ws,
        &[c.clone(), b.clone()],
        &[(c.clone(), "c".into()), (b.clone(), "b".into())]
    )?);
    assert_eq!(
        paths(ws)?,
        ["collections/c", "collections/b", "collections/pulled"]
    );
    Ok(())
}

#[test]
fn verbatim_windows_paths_are_simplified_as_text() {
    // Pure string work: the same on every system.
    assert_eq!(
        simplified_str(r"\\?\C:\Users\me\ws").as_deref(),
        Some(r"C:\Users\me\ws")
    );
    assert_eq!(simplified_str(r"\\?\d:").as_deref(), Some("d:"));
    assert_eq!(
        simplified_str(r"\\?\UNC\server\share\ws").as_deref(),
        Some(r"\\server\share\ws")
    );
    // The same with forward slashes (a posixified stored path).
    assert_eq!(simplified_str("//?/C:/ws/a").as_deref(), Some("C:/ws/a"));
    assert_eq!(
        simplified_str("//?/UNC/server/share").as_deref(),
        Some("//server/share")
    );
    // Not verbatim, or a path that needs the prefix: left alone.
    for keep in [
        r"C:\Users\me",
        "/home/me",
        r"\\server\share",
        r"\\?\Volume{0b1c}\x",
        r"\\?\C:\dir\CON",
        r"\\?\C:\dir\lpt1.txt",
        r"\\?\C:\trailing.",
        r"\\?\C:\space ",
        r"\\?\C:\a\..\b",
        r"\\?\UNC\",
        r"\\.\C:\x",
    ] {
        assert_eq!(simplified_str(keep), None, "{keep}");
    }
    let long = format!(r"\\?\C:\{}", "a".repeat(300));
    assert_eq!(simplified_str(&long), None);
    assert_eq!(
        simplified(PathBuf::from(r"\\?\C:\x")),
        PathBuf::from(r"C:\x")
    );
    assert_eq!(simplified(PathBuf::from("/a/b")), PathBuf::from("/a/b"));
}

#[test]
fn stored_paths_resolve_part_by_part_and_never_store_verbatim_prefixes() -> Result<()> {
    // '/' and '..' are taken apart by hand, so they work under any base.
    assert_eq!(
        resolve(Path::new("/w/ws"), "collections/../other/./api/"),
        Path::new("/w/ws/other/api")
    );
    assert_eq!(resolve(Path::new("/w/ws"), "../../../x"), Path::new("/x"));
    assert_eq!(
        resolve(Path::new("/w/ws"), "a\\..\\b"),
        Path::new("/w/ws/b")
    );
    // A stored verbatim absolute path is read without its prefix.
    assert_eq!(
        resolve(Path::new("/w/ws"), "//?/UNC/srv/share/c"),
        normalize(Path::new("//srv/share/c"))
    );
    // A verbatim collection path written by the app is never stored as is.
    let dir = tempfile::tempdir()?;
    let ws = dir.path();
    write(ws, &Config::new("W"))?;
    let verbatim = PathBuf::from(r"\\?\C:\Users\me\api");
    set_members(ws, &[], &[(verbatim, "api".into())])?;
    let text = fs::read_to_string(ws.join(FILE))?;
    assert!(!text.contains("//?/") && !text.contains("\\\\?"), "{text}");
    assert!(text.contains("C:/Users/me/api"), "{text}");
    // Default workspace migration too.
    let default = dir.path().join("default");
    ensure_default(&default, &[PathBuf::from(r"\\?\D:\c")])?;
    let text = fs::read_to_string(default.join(FILE))?;
    assert!(text.contains("path: \"D:/c\""), "{text}");
    Ok(())
}

#[test]
fn path_key_follows_links_and_spellings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let real = dir.path().join("real");
    fs::create_dir_all(&real)?;
    assert_eq!(path_key(&real), path_key(&dir.path().join("real/./")));
    assert_eq!(path_key(&real), path_key(&dir.path().join("x/../real")));
    #[cfg(unix)]
    {
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&real, &link)?;
        assert_eq!(path_key(&real), path_key(&link));
    }
    // Not there: spelled out the same way.
    assert_eq!(
        path_key(Path::new("/no/such/./a/")),
        path_key(Path::new("/no/such/a"))
    );
    Ok(())
}

#[test]
fn workspace_prefs_are_read_field_by_field() {
    let value = serde_json::json!({
        "lastOpenedWorkspaces": ["/w/a", 5, null, "", "/w/b"],
        "activeWorkspacePath": 12,
        "pinnedWorkspaces": "not a list",
        "pinnedOrder": ["/w/b"],
        "unpinnedOrder": [{}],
        "lastActiveCollections": {"/w/a": "/w/a/c", "/w/b": 3},
    });
    let prefs = Prefs::lenient(&value);
    assert_eq!(
        prefs.last_opened_workspaces,
        [PathBuf::from("/w/a"), PathBuf::from("/w/b")]
    );
    assert_eq!(prefs.active_workspace_path, None);
    assert!(prefs.pinned_workspaces.is_empty());
    assert_eq!(prefs.pinned_order, [PathBuf::from("/w/b")]);
    assert!(prefs.unpinned_order.is_empty());
    assert_eq!(prefs.last_active_collections.len(), 1);
    // What it writes reads back the same.
    let text = serde_json::to_value(&prefs).unwrap();
    assert_eq!(Prefs::lenient(&text), prefs);
    assert_eq!(Prefs::lenient(&serde_json::json!("junk")), Prefs::default());
}

#[test]
fn rewriting_keeps_file_permissions_and_backs_up_a_bad_default() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ws = dir.path();
    write(ws, &Config::new("W"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(ws.join(FILE), fs::Permissions::from_mode(0o644))?;
        rename(ws, "W2")?;
        let mode = fs::metadata(ws.join(FILE))?.permissions().mode() & 0o777;
        assert_eq!(mode, 0o644);
    }
    let default = dir.path().join("default");
    fs::create_dir_all(&default)?;
    fs::write(default.join(FILE), "info: [broken\n")?;
    assert!(ensure_default(&default, &[])?);
    assert_eq!(
        fs::read_to_string(default.join("workspace.yml.bak"))?,
        "info: [broken\n"
    );
    assert!(open(&default).is_ok());
    // A valid one is left alone, and no backup is made.
    fs::remove_file(default.join("workspace.yml.bak"))?;
    assert!(!ensure_default(&default, &[])?);
    assert!(!default.join("workspace.yml.bak").exists());
    Ok(())
}
