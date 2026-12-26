//! QA B14b: workspace.yml, the switcher order, Recents and the terminal
//! command checked against Bruno's own code. The expected outputs in
//! `workspaces_qa_fixtures/` came from running Bruno's
//! `utils/workspace-config.js` under node (see the README there).
use super::tests::abs;
use super::*;
use serde_json::Value as Json;
use std::fs;

const CASES: &str = include_str!("workspaces_qa_fixtures/cases.json");
const EXPECTED: &str = include_str!("workspaces_qa_fixtures/expected.json");
const GIT_SCENARIOS: &str = include_str!("workspaces_qa_fixtures/gitscen.json");
const GIT_EXPECTED: &str = include_str!("workspaces_qa_fixtures/gitexp.json");
#[cfg(unix)]
const RELATIVE: &str = include_str!("workspaces_qa_fixtures/rel.json");

fn opt(v: &Json) -> Option<String> {
    v.as_str().map(str::to_owned)
}

/// A JS case (name, type, opencollection, collections, specs, docs) as the
/// Rust config.
fn config_of(case: &Json) -> Config {
    Config {
        opencollection: opt(&case["opencollection"]),
        name: opt(&case["name"]),
        kind: opt(&case["type"]),
        collections: case["collections"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| Entry {
                name: opt(&c["name"]),
                path: opt(&c["path"]),
                remote: opt(&c["remote"]),
            })
            .collect(),
        specs: case["specs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| Spec {
                name: opt(&s["name"]),
                path: opt(&s["path"]),
            })
            .collect(),
        docs: case["docs"].as_str().unwrap_or_default().to_owned(),
        ..Default::default()
    }
}

#[test]
fn qa_generate_matches_bruno_generator_output() {
    let cases: Vec<Json> = serde_json::from_str(CASES).unwrap();
    let expected: Vec<String> = serde_json::from_str(EXPECTED).unwrap();
    assert_eq!(cases.len(), expected.len());
    for (i, (case, want)) in cases.iter().zip(&expected).enumerate() {
        assert_eq!(config_of(case).generate(), *want, "case {i}: {case}");
    }
}

#[test]
fn qa_bruno_written_files_read_back_and_rewrite_byte_for_byte() {
    // Bruno's own outputs, read by Rust and written again, stay the same
    // (cases whose docs Bruno's block scalar cannot keep are left out:
    // trailing newlines and CR are lost there in Bruno too).
    let expected: Vec<String> = serde_json::from_str(EXPECTED).unwrap();
    for i in [0usize, 1, 2, 3, 4, 5, 9, 10, 11] {
        let config = Config::parse(&expected[i]).unwrap();
        assert_eq!(config.generate(), expected[i], "case {i}");
    }
    // Control characters written as escapes come back as themselves.
    let config = Config::parse(&expected[4]).unwrap();
    assert_eq!(
        config.name.as_deref(),
        Some("a\"b\\c\td\ne\rf\u{1}g\u{7f}h\u{85}i\u{2028}j\u{9f}k")
    );
}

#[test]
fn qa_unknown_keys_are_read_and_dropped_on_write_as_bruno_does() {
    // Bruno's generateYamlContent writes only the known keys, so a rewrite
    // drops extras in both apps; the file is only rewritten on a change.
    let text = "opencollection: 1.0.0\ninfo:\n  name: \"Team\"\n  type: workspace\n  summary: extra\nx-custom:\n  nested: [1, 2]\nenvironments:\n  - a\ncollections:\n  - name: \"api\"\n    path: \"collections/api\"\n    uid: abc123\n    type: http\n    remote: \"https://h/r\"\nspecs:\n  - name: \"s\"\n    path: \"specs/s.yaml\"\n    extra: 1\ndocs: 'hello'\n";
    let config = Config::parse(text).unwrap();
    config.validate().unwrap();
    assert_eq!(
        config.generate(),
        "opencollection: 1.0.0\ninfo:\n  name: \"Team\"\n  type: workspace\n\ncollections:\n  - name: \"api\"\n    path: \"collections/api\"\n    remote: \"https://h/r\"\n\nspecs:\n  - name: \"s\"\n    path: \"specs/s.yaml\"\n\ndocs: \"hello\"\n"
    );
    // Opening the workspace in the app (set_members with the same
    // collections) leaves Bruno's file and its extras alone.
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(FILE), text).unwrap();
    let path = dir.path().join("collections/api");
    assert!(!set_members(dir.path(), &[], &[(path, "api".into())]).unwrap());
    assert_eq!(fs::read_to_string(dir.path().join(FILE)).unwrap(), text);
}

#[test]
fn qa_js_yaml_scalars_bruno_reads_the_same_way() {
    // js-yaml: `name: 123` is the number 123, written back as "123".
    let config = Config::parse("info:\n  name: 123\n  type: workspace\n").unwrap();
    assert!(config.generate().contains("  name: \"123\"\n"));
    // A quoted number stays a string.
    let config =
        Config::parse("opencollection: \"1.0\"\ninfo:\n  name: x\n  type: workspace\n").unwrap();
    assert!(config.generate().starts_with("opencollection: 1.0\n"));
    // `yes`/`no`/`on` are strings in js-yaml (YAML 1.2 core schema).
    let config = Config::parse("info:\n  name: yes\n  type: workspace\n").unwrap();
    assert_eq!(config.name.as_deref(), Some("yes"));
    // A mapping as `collections` is no list (Bruno's sanitize gives []).
    let config =
        Config::parse("info:\n  name: x\n  type: workspace\ncollections:\n  a: 1\n").unwrap();
    assert!(config.collections.is_empty());
    // A list holding a bare string entry is skipped.
    let config = Config::parse(
        "info:\n  name: x\n  type: workspace\ncollections:\n  - just-a-string\n  - name: ok\n    path: p\n",
    )
    .unwrap();
    assert_eq!(sanitize_collections(&config.collections).len(), 1);
    // Not a mapping at all: malformed, as Bruno says.
    for text in ["", "- a\n- b\n", "just text\n", "42\n"] {
        let error = Config::parse(text).unwrap_err().to_string();
        assert_eq!(
            error, "Invalid workspace: workspace.yml is malformed",
            "{text:?}"
        );
    }
    // Duplicate keys: js-yaml refuses the file, so must we.
    assert!(Config::parse("info:\n  name: a\n  name: b\n  type: workspace\n").is_err());
}

#[test]
fn qa_float_opencollection_is_written_like_js() {
    let config =
        Config::parse("opencollection: 1.0\ninfo:\n  name: x\n  type: workspace\n").unwrap();
    assert!(
        config.generate().starts_with("opencollection: 1\n"),
        "{}",
        config.generate()
    );
}

#[test]
fn qa_falsy_scalar_names_are_untitled_like_js() {
    let config = Config::parse("info:\n  name: false\n  type: workspace\n").unwrap();
    assert!(config
        .generate()
        .contains("  name: \"Untitled Workspace\"\n"));
    assert!(config.validate().is_err());
}

#[test]
fn qa_top_level_name_and_type_without_info_are_invalid_like_js() {
    let config = Config::parse("name: Team\ntype: workspace\ncollections:\n").unwrap();
    assert_eq!(
        config.validate().unwrap_err().to_string(),
        "Invalid workspace: not a bruno workspace"
    );
    // And a rewrite would not keep the top-level name.
    assert!(config
        .generate()
        .contains("  name: \"Untitled Workspace\"\n"));
}

#[test]
fn qa_numeric_name_is_invalid_like_js() {
    let config = Config::parse("info:\n  name: 5\n  type: workspace\n").unwrap();
    assert_eq!(
        config.validate().unwrap_err().to_string(),
        "Workspace must have a valid name"
    );
}

// The expected values are node's POSIX `path.relative`.
#[cfg(unix)]
#[test]
fn qa_make_relative_matches_bruno_path_relative() {
    let cases: Vec<(String, String)> = serde_json::from_str(RELATIVE).unwrap();
    let all: Json = serde_json::from_str(GIT_EXPECTED).unwrap();
    let want: Vec<String> = serde_json::from_value(all["rel"].clone()).unwrap();
    for (i, ((ws, path), want)) in cases.iter().zip(&want).enumerate() {
        // The workspace folder itself: Bruno gives "" (and then drops the
        // entry); see the ignored test below.
        if ws.trim_end_matches('/') == path.trim_end_matches('/') {
            continue;
        }
        assert_eq!(
            make_relative(Path::new(ws), Path::new(path)),
            *want,
            "case {i}: {ws} -> {path}"
        );
    }
}

#[test]
#[ignore = "D21: a collection that is the workspace folder itself is stored as \".\" (Bruno's makeRelativePath gives \"\" and sanitize then drops the entry); Rust keeps it"]
fn qa_make_relative_of_the_workspace_itself_is_empty_like_js() {
    assert_eq!(make_relative(Path::new("/w/ws"), Path::new("/w/ws")), "");
}

/// Run each JS scenario of set/clear remote in a temp workspace.
#[test]
fn qa_git_remote_and_gitignore_match_bruno_byte_for_byte() {
    let scenarios: Vec<Json> = serde_json::from_str(GIT_SCENARIOS).unwrap();
    let all: Json = serde_json::from_str(GIT_EXPECTED).unwrap();
    let expected = all["git"].as_array().unwrap();
    for (i, (s, want)) in scenarios.iter().zip(expected).enumerate() {
        // 10: a Windows-style stored path read on Linux (Bruno does not
        // posixify there and finds nothing; Rust finds it).
        if i == 10 {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path();
        let yml = serde_json::to_string(&s["config"]).unwrap();
        let gitignore = ws.join(".gitignore");
        fs::write(ws.join(FILE), &yml).unwrap();
        if let Some(text) = s["gitignore"].as_str() {
            fs::write(&gitignore, text).unwrap();
        }
        let collection = normalize(&ws.join(s["collection"].as_str().unwrap()));
        let read_gi = || fs::read_to_string(&gitignore).ok();
        let set = set_remote(ws, &collection, s["url"].as_str().unwrap());
        assert_eq!(
            set.as_ref().err().map(|e| e.to_string()),
            opt(&want["setErr"]),
            "set {i}"
        );
        assert_eq!(
            fs::read_to_string(ws.join(FILE)).unwrap(),
            if want["setErr"].is_null() {
                want["ymlAfterSet"].as_str().unwrap().to_owned()
            } else {
                yml.clone()
            },
            "yml after set {i}"
        );
        assert_eq!(
            read_gi(),
            opt(&want["giAfterSet"]),
            "gitignore after set {i}"
        );
        fs::write(ws.join(FILE), &yml).unwrap();
        let clear = clear_remote(ws, &collection);
        assert_eq!(
            clear.as_ref().err().map(|e| e.to_string()),
            opt(&want["clearErr"]),
            "clear {i}"
        );
        if want["clearErr"].is_null() {
            assert_eq!(
                fs::read_to_string(ws.join(FILE)).unwrap(),
                want["ymlAfterClear"].as_str().unwrap(),
                "yml after clear {i}"
            );
        }
        assert_eq!(
            read_gi(),
            opt(&want["giAfterClear"]),
            "gitignore after clear {i}"
        );
    }
}

#[test]
fn qa_remote_is_set_on_every_entry_of_the_folder_like_js() {
    let scenarios: Vec<Json> = serde_json::from_str(GIT_SCENARIOS).unwrap();
    let all: Json = serde_json::from_str(GIT_EXPECTED).unwrap();
    let (s, want) = (&scenarios[12], &all["git"][12]);
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path();
    fs::write(ws.join(FILE), serde_json::to_string(&s["config"]).unwrap()).unwrap();
    let collection = ws.join("collections/api");
    set_remote(ws, &collection, "https://h/r").unwrap();
    assert_eq!(
        fs::read_to_string(ws.join(FILE)).unwrap(),
        want["ymlAfterSet"].as_str().unwrap()
    );
}

#[test]
fn qa_members_resolve_relative_absolute_parent_and_dedupe() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("ws");
    let outside = dir.path().join("outside");
    let text = format!(
        "opencollection: 1.0.0\ninfo:\n  name: W\n  type: workspace\ncollections:\n  - name: a\n    path: collections/a\n  - name: a-again\n    path: ./collections/a/\n  - name: up\n    path: ../outside\n  - name: abs\n    path: \"{}\"\n  - name: win\n    path: \"collections\\\\b\"\n  - name: \"\"\n    path: collections/unnamed\n  - name: gone\n    path: collections/gone\n  - name: nopath\n",
        // A double-quoted YAML string: Windows' backslashes escaped.
        outside.display().to_string().replace('\\', "\\\\")
    );
    fs::create_dir_all(&ws).unwrap();
    fs::write(ws.join(FILE), text).unwrap();
    let config = read(&ws).unwrap();
    let got: Vec<(String, PathBuf)> = members(&ws, &config)
        .into_iter()
        .map(|m| (m.name, m.path))
        .collect();
    assert_eq!(
        got,
        [
            ("a".to_owned(), ws.join("collections/a")),
            ("up".to_owned(), outside.clone()),
            ("win".to_owned(), ws.join("collections/b")),
            ("unnamed".to_owned(), ws.join("collections/unnamed")),
            ("gone".to_owned(), ws.join("collections/gone")),
        ]
    );
    // A missing collection without a remote is not a ghost row.
    assert!(!members(&ws, &config).iter().any(Member::not_cloned));
}

#[test]
fn qa_set_members_keeps_unlisted_ghosts_and_names_new_ones() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path();
    let mut config = Config::new("W");
    config.collections = vec![
        Entry {
            name: Some("ghost".into()),
            path: Some("collections/ghost".into()),
            remote: Some("https://h/ghost".into()),
        },
        Entry {
            name: Some("kept".into()),
            path: Some("collections/kept".into()),
            remote: None,
        },
    ];
    write(ws, &config).unwrap();
    // Sidebar order: a new one far away, then the listed one.
    let far = abs("/q/a/b/c/far 远");
    let changed = set_members(
        ws,
        &[ws.join("collections/kept")],
        &[
            (far.clone(), "Far \"远\"".into()),
            (ws.join("collections/kept"), "ignored".into()),
        ],
    )
    .unwrap();
    assert!(changed);
    let got = read(ws).unwrap().collections;
    assert_eq!(got[0].name.as_deref(), Some("Far \"远\""));
    // Two folders up from /tmp/<dir>: relative, as Bruno stores it.
    assert_eq!(got[0].path, Some(make_relative(ws, &far)));
    assert!(got[0].path.as_deref().unwrap().ends_with("q/a/b/c/far 远"));
    assert_eq!(got[1].name.as_deref(), Some("kept"));
    assert_eq!(got[2].remote.as_deref(), Some("https://h/ghost"));
    // The same set again changes nothing.
    assert!(!set_members(
        ws,
        &[far.clone(), ws.join("collections/kept")],
        &[(far, "x".into()), (ws.join("collections/kept"), "y".into())]
    )
    .unwrap());
}

#[test]
fn qa_rename_with_odd_names_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path();
    write(ws, &Config::new("Old")).unwrap();
    for name in [
        "团队 チーム",
        "a: b # c",
        "\"quoted\" \\ back",
        "line\nbreak\ttab",
        "- dash",
        "{curly}",
        "'single'",
        "😀 emoji",
        "../../etc/passwd",
        "CON",
    ] {
        rename(ws, name).unwrap();
        let config = open(ws).unwrap();
        assert_eq!(config.name.as_deref(), Some(name), "{name:?}");
    }
}

#[test]
fn qa_create_collisions_cjk_and_illegal_names() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let loc = dir.path();
    // An empty folder of that name is used as it is.
    fs::create_dir(loc.join("empty"))?;
    assert_eq!(create("E", "empty", loc)?, loc.join("empty"));
    // A file of that name: the next number.
    fs::write(loc.join("file"), "x")?;
    assert_eq!(create("F", "file", loc)?, loc.join("file 1"));
    // Taken twice: 1 and 2.
    assert_eq!(create("T", "工作区", loc)?, loc.join("工作区"));
    assert_eq!(create("T", "工作区", loc)?, loc.join("工作区 1"));
    assert_eq!(create("T", "工作区", loc)?, loc.join("工作区 2"));
    // Illegal characters are replaced as Bruno's sanitizeName does.
    let made = create("odd", "a<b>c:d|e?f*g", loc)?;
    assert_eq!(
        made.file_name().unwrap().to_string_lossy(),
        crate::fsops::sanitize_name("a<b>c:d|e?f*g")
    );
    assert!(made.starts_with(loc));
    // A folder name that escapes the location is never used as a path.
    for bad in ["..", ".", "a/../../x"] {
        if let Ok(made) = create("x", bad, loc) {
            assert!(made.parent() == Some(loc), "{bad:?} -> {}", made.display());
        }
    }
    // Every made workspace opens.
    for name in ["empty", "file 1", "工作区 2"] {
        open(&loc.join(name))?;
        assert_eq!(
            fs::read_to_string(loc.join(name).join(".gitignore"))?,
            DEFAULT_GITIGNORE
        );
        assert!(loc.join(name).join("collections").is_dir());
    }
    Ok(())
}

#[test]
fn qa_prefs_add_remove_and_pins_follow_bruno() {
    let a = PathBuf::from("/w/a");
    let b = PathBuf::from("/w/b");
    let mut prefs = Prefs::default();
    prefs.add(&a);
    prefs.add(&b);
    prefs.add(&a);
    assert_eq!(prefs.last_opened_workspaces, [b.clone(), a.clone()]);
    prefs.toggle_pin(&a);
    assert!(prefs.pinned(&a));
    assert_eq!(prefs.pinned_order, std::slice::from_ref(&a));
    prefs.toggle_pin(&a);
    assert!(!prefs.pinned(&a));
    assert!(prefs.pinned_order.is_empty());
    assert_eq!(prefs.unpinned_order, std::slice::from_ref(&a));
    prefs.toggle_pin(&a);
    assert!(prefs.unpinned_order.is_empty());
    prefs.active_workspace_path = Some(a.clone());
    prefs.last_active_collections.insert(a.clone(), "/c".into());
    prefs.remove(&a);
    assert_eq!(prefs.last_opened_workspaces, [b]);
    assert!(prefs.pinned_workspaces.is_empty() && prefs.pinned_order.is_empty());
    assert!(prefs.last_active_collections.is_empty());
    assert_eq!(prefs.active_workspace_path, None);
}

fn named(names: &[&str]) -> Vec<Known> {
    names
        .iter()
        .map(|n| Known {
            path: PathBuf::from(format!("/w/{n}")),
            name: Some((*n).into()),
            default: false,
        })
        .collect()
}

#[test]
fn qa_sort_orders_pinned_then_unpinned_order_then_names() {
    let list = named(&["c", "a", "b", "d"]);
    let prefs = Prefs {
        // d unpinned by hand earlier: it comes before the rest of the rest.
        unpinned_order: vec!["/w/d".into()],
        pinned_workspaces: vec!["/w/b".into(), "/w/c".into()],
        pinned_order: vec!["/w/c".into()],
        ..Default::default()
    };
    let got: Vec<String> = sort(&list, &prefs)
        .iter()
        .map(|k| k.display_name().to_owned())
        .collect();
    // Pinned: c (ordered), then b; rest: d (ordered), then a.
    assert_eq!(got, ["c", "b", "d", "a"]);
}

#[test]
fn qa_sort_names_like_locale_compare() {
    // node: [...].sort((a, b) => a.localeCompare(b))
    let input = [
        "b",
        "A",
        "a",
        "é",
        "f",
        "Écrire",
        "ecrire",
        "工作",
        "Zeta",
        "_x",
        "10",
        "9",
        "zeta",
        "Ångström",
        "ab",
        "a b",
    ];
    let want = [
        "_x",
        "10",
        "9",
        "a",
        "A",
        "a b",
        "ab",
        "Ångström",
        "b",
        "é",
        "ecrire",
        "Écrire",
        "f",
        "zeta",
        "Zeta",
        "工作",
    ];
    let got: Vec<String> = sort(&named(&input), &Prefs::default())
        .iter()
        .map(|k| k.display_name().to_owned())
        .collect();
    assert_eq!(got, want);
}

#[test]
fn qa_known_hides_bad_files_and_the_default_once() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let default = dir.path().join("default");
    let good = dir.path().join("good");
    let bad = dir.path().join("bad");
    let gone = dir.path().join("gone");
    for d in [&default, &good, &bad] {
        fs::create_dir_all(d)?;
    }
    write(&good, &Config::new("Good"))?;
    fs::write(bad.join(FILE), "info:\n  type: collection\n  name: x\n")?;
    let prefs = Prefs {
        last_opened_workspaces: vec![
            gone,
            bad,
            good.clone(),
            default.clone(),
            good.clone(),
            dir.path().join("default/."),
        ],
        ..Default::default()
    };
    let list = known(&default, &prefs);
    let paths: Vec<_> = list.iter().map(|k| k.path.clone()).collect();
    assert_eq!(paths, [default, good]);
    Ok(())
}

/// Rows for `paths`; one starting with `/` is absolute (see `abs`).
fn recents(paths: &[&str]) -> Vec<(PathBuf, String)> {
    paths
        .iter()
        .map(|p| {
            let path = if p.starts_with('/') {
                abs(p)
            } else {
                PathBuf::from(p)
            };
            (path, p.rsplit('/').next().unwrap().to_owned())
        })
        .collect()
}

#[test]
fn qa_recents_order_cap_dedupe_and_relative_paths() {
    let mut list = Vec::new();
    assert!(record(&mut list, &recents(&["/c/a", "/c/b"]), 1000));
    // The first given is on top.
    assert_eq!(list[0].path, abs("/c/a"));
    assert_eq!(list[0].updated_at, 1001);
    assert_eq!(list[1].updated_at, 1000);
    // A clock that went back still puts the new one on top.
    assert!(record(&mut list, &recents(&["/c/b"]), 5));
    assert_eq!(list[0].path, abs("/c/b"));
    assert_eq!(list.len(), 2);
    // Spellings of one path share a row; relative ones are never stored.
    assert!(record(
        &mut list,
        &recents(&["/c/x/../a/", "/c/./a", "rel/a", "./b"]),
        6
    ));
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].path, abs("/c/a"));
    assert!(!record(&mut list, &recents(&["rel/only"]), 7));
    // Seventy opens keep the newest fifty.
    let many: Vec<String> = (0..70).map(|i| format!("/m/{i}")).collect();
    let refs: Vec<&str> = many.iter().map(String::as_str).collect();
    record(&mut list, &recents(&refs), 10_000);
    assert_eq!(list.len(), MAX_RECENTS);
    assert_eq!(list[0].path, abs("/m/0"));
    assert_eq!(list[49].path, abs("/m/49"));
    // A root folder's row is named after its path.
    let mut root = Vec::new();
    record(&mut root, &[(abs("/"), String::new())], 1);
    assert_eq!(root[0].label(), normalize(&abs("/")).to_string_lossy());
    // Names over 256 UTF-16 units are cut, whole characters kept.
    let mut long = Vec::new();
    record(&mut long, &[(abs("/l"), "字".repeat(300))], 1);
    assert_eq!(
        long[0].name.as_deref().map(|n| n.chars().count()),
        Some(256)
    );
    // forget and rename by any spelling.
    assert!(forget(&mut list, &[abs("/m/0/")]));
    assert!(!forget(&mut list, &[abs("/m/0")]));
    assert!(rename_recent(&mut list, &abs("/m/1/."), "New"));
    assert!(!rename_recent(&mut list, &abs("/m/1"), "New"));
    assert!(!rename_recent(&mut list, &abs("/m/1"), "   "));
}

#[test]
fn qa_recents_keep_the_old_name_when_none_is_given() {
    let mut list = Vec::new();
    record(&mut list, &[(abs("/c/orders"), "Orders API".into())], 1);
    record(&mut list, &[(abs("/c/orders"), "  ".into())], 2);
    assert_eq!(list[0].label(), "Orders API");
}

#[test]
fn qa_prune_drops_deleted_folders_and_keeps_unplugged_ones() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let live = dir.path().join("live");
    let deleted = dir.path().join("deleted");
    let file = dir.path().join("now-a-file");
    let link = dir.path().join("broken-link");
    fs::create_dir_all(&live)?;
    fs::write(&file, "x")?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.path().join("nowhere"), &link)?;
    let mut list = Vec::new();
    record(
        &mut list,
        &[
            (live.clone(), "live".into()),
            (deleted, "deleted".into()),
            (file, "file".into()),
            (link.clone(), "link".into()),
            (super::tests::unplugged_drive(), "unplugged".into()),
        ],
        1,
    );
    assert!(prune(&mut list));
    let kept: Vec<_> = list.iter().map(|r| r.path.clone()).collect();
    let mut want = vec![live];
    if cfg!(unix) {
        want.push(link);
    }
    want.push(super::tests::unplugged_drive());
    assert_eq!(kept, want);
    Ok(())
}

#[test]
fn qa_prune_drops_a_row_whose_parent_folder_is_gone_too() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("sibling"), "x")?;
    let col = dir.path().join("parent/col");
    fs::create_dir_all(&col)?;
    let mut list = Vec::new();
    record(&mut list, &[(col, "col".into())], 1);
    fs::remove_dir_all(dir.path().join("parent"))?;
    prune(&mut list);
    assert!(list.is_empty());
    Ok(())
}

#[test]
fn qa_relative_time_edges() {
    const MIN: u64 = 60_000;
    const DAY: u64 = 86_400_000;
    let now = 1_766_000_000_000; // 2025-12-17
    assert_eq!(relative_time(now, now), "just now");
    assert_eq!(
        relative_time(now + 5 * MIN, now),
        "just now",
        "a future time"
    );
    assert_eq!(relative_time(now - 59_999, now), "just now");
    assert_eq!(relative_time(now - MIN, now), "1m ago");
    assert_eq!(relative_time(now - 60 * MIN, now), "1h ago");
    assert_eq!(relative_time(now - 7 * DAY, now), "1w ago");
    assert_eq!(relative_time(now - 29 * DAY, now), "4w ago");
    assert_eq!(relative_time(0, now), "Jan 1, 1970");
}

#[test]
fn qa_terminal_launch_never_gives_the_folder_to_a_shell() -> Result<()> {
    let odd = [
        "/tmp/with space/dir",
        "/tmp/q\"uote's/dir",
        "/tmp/semi;rm -rf ~/dir",
        "/tmp/$(touch pwned)/`id`",
        "/tmp/-leading/--help",
        "/tmp/统一 コード/ü",
        "/tmp/new\nline",
        "/tmp/amp & pipe | gt >",
        "/tmp/percent %PATH% !x!",
    ];
    let shells = [
        "sh",
        "bash",
        "zsh",
        "-c",
        "/c",
        "/k",
        "powershell",
        "osascript",
    ];
    for dir in odd {
        let dir = abs(dir);
        let dir = dir.as_path();
        for platform in [Platform::Mac, Platform::Windows, Platform::Linux] {
            for terminal in [
                None,
                Some("$(rm)"),
                Some("xterm;id"),
                Some("kitty -e sh"),
                Some("  "),
            ] {
                let launches = terminal_launches(dir, platform, terminal)?;
                assert!(!launches.is_empty());
                for launch in &launches {
                    assert_eq!(launch.cwd, dir);
                    let program = launch.program.to_string_lossy();
                    assert!(!shells.contains(&program.as_ref()), "{program}");
                    for arg in &launch.args {
                        assert!(!shells.contains(&arg.to_string_lossy().as_ref()));
                    }
                    match platform {
                        // `open -a Terminal <dir>`: the folder is one
                        // argument and begins with `/`, so it is never an
                        // option of `open`.
                        Platform::Mac => {
                            assert_eq!(program, "/usr/bin/open");
                            assert_eq!(
                                launch.args,
                                [OsString::from("-a"), "Terminal".into(), dir.into()]
                            );
                        }
                        _ => assert!(launch.args.is_empty()),
                    }
                }
                if platform == Platform::Linux {
                    let first = launches[0].program.to_string_lossy().into_owned();
                    match terminal {
                        // A $TERMINAL with no space is only a program name.
                        Some(t @ ("$(rm)" | "xterm;id")) => assert_eq!(first, t),
                        _ => assert_eq!(first, "x-terminal-emulator"),
                    }
                }
            }
        }
    }
    // A relative folder is refused (it could start with `-`).
    assert!(terminal_launches(Path::new("-rf"), Platform::Mac, None).is_err());
    assert!(terminal_launches(Path::new("dir"), Platform::Linux, None).is_err());
    // Opening a folder that is not there fails before anything starts.
    assert!(open_terminal(&abs("/no/such/folder/qa-b14b")).is_err());
    Ok(())
}

#[test]
fn qa_relative_terminal_program_is_not_taken() -> Result<()> {
    for relative in ["./run.sh", "bin/term", "..\\x.exe", "sub\\t"] {
        let launches = terminal_launches(&abs("/tmp/col"), Platform::Linux, Some(relative))?;
        assert_eq!(launches[0].program, OsString::from("x-terminal-emulator"));
        assert!(launches.iter().all(|l| l.program != relative));
    }
    // An absolute one and a bare name are taken.
    let term = abs("/opt/t/term");
    let term = term.to_str().unwrap();
    let launches = terminal_launches(&abs("/tmp/col"), Platform::Linux, Some(term))?;
    assert_eq!(launches[0].program, OsString::from(term));
    let launches = terminal_launches(&abs("/tmp/col"), Platform::Linux, Some("foot"))?;
    assert_eq!(launches[0].program, OsString::from("foot"));
    Ok(())
}

#[test]
fn qa_bare_terminal_names_are_found_only_in_absolute_path_folders() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let bin = dir.path().join("bin");
    fs::create_dir_all(&bin)?;
    fs::write(bin.join("myterm"), "")?;
    let path = std::env::join_paths([PathBuf::from("."), PathBuf::from(""), bin.clone()])?;
    assert_eq!(
        in_path(&"myterm".into(), Some(&path)),
        Some(bin.join("myterm").into_os_string())
    );
    // Only "." and "" would find it in the working folder: never used.
    let relative = std::env::join_paths([PathBuf::from("."), PathBuf::from("bin")])?;
    assert_eq!(in_path(&"myterm".into(), Some(&relative)), None);
    assert_eq!(in_path(&"missing".into(), Some(&path)), None);
    let t = abs("/abs/t").into_os_string();
    assert_eq!(in_path(&t, None), Some(t.clone()));
    Ok(())
}
