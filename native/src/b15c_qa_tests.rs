//! QA B15c: Create Collection's files and checks, the sample collection,
//! the Choose folder search, My computer's scan and the Install packages
//! runner, against Bruno's JS. Every test works in its own folder (under
//! /tmp on Unix); no test runs npm (a small shell script stands in for Node).
use crate::collnew::*;
use crate::foldersearch::{self as fsearch, find_in_folders, Status};
use crate::mycomputer::{self as mc, Kind, LocStatus, Location};
use crate::npminstall::{self as npm, Report};
use crate::transfer::write::FileFormat;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
// Only the Unix runner tests use a stand-in Node.
#[cfg(unix)]
use crate::npminstall::Invocation;

fn tmp() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("qa-b15c-")
        .tempdir_in(if cfg!(unix) {
            PathBuf::from("/tmp")
        } else {
            std::env::temp_dir()
        })
        .unwrap()
}

fn bru(parent: &Path, folder: &str, name: &str) -> PathBuf {
    let root = parent.join(folder);
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("bruno.json"),
        format!(r#"{{"version":"1","name":"{name}","type":"collection"}}"#),
    )
    .unwrap();
    root
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// Every file under `dir` with its bytes, sorted.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if e.file_type().unwrap().is_dir() {
                stack.push(p);
            } else {
                out.push((p.clone(), fs::read(&p).unwrap()));
            }
        }
    }
    out.sort();
    out
}

// ---------------------------------------------------------------- create

#[test]
fn qa_create_cjk_and_emoji_names_round_trip_in_both_formats() -> anyhow::Result<()> {
    let dir = tmp();
    let name = "東京 API 🚀";
    let yml = create(
        name,
        &crate::fsops::sanitize_name(name),
        dir.path(),
        FileFormat::Yml,
    )?;
    assert_eq!(yml, dir.path().join("東京 API 🚀"));
    let text = fs::read_to_string(yml.join("opencollection.yml"))?;
    assert!(text.contains("  name: 東京 API 🚀\n"), "{text}");
    let doc: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text)?;
    assert_eq!(doc["info"]["name"].as_str(), Some(name));
    assert_eq!(
        fs::read_to_string(yml.join(".gitignore"))?,
        DEFAULT_GITIGNORE
    );
    let b = create(name, "日本語", dir.path(), FileFormat::Bru)?;
    let json: serde_json::Value = serde_json::from_str(&fs::read_to_string(b.join("bruno.json"))?)?;
    assert_eq!(json["name"], name);
    assert!(!b.join("opencollection.yml").exists());
    assert!(!yml.join("bruno.json").exists());
    Ok(())
}

#[test]
fn qa_bruno_json_matches_json_stringify_bytes_for_awkward_names() {
    // JSON.stringify(config, null, 2): two-space indent, no trailing
    // newline, \uXXXX for controls (lower-case hex), U+2028 kept literally.
    let text = bruno_json("tab\there \u{1f} \u{2028} \\ \"q\"");
    assert_eq!(
        text,
        "{\n  \"version\": \"1\",\n  \"name\": \"tab\\there \\u001f \u{2028} \\\\ \\\"q\\\"\",\n  \"type\": \"collection\",\n  \"ignore\": [\n    \"node_modules\",\n    \".git\"\n  ]\n}"
    );
    assert!(!text.ends_with('\n'));
}

#[test]
fn qa_reserved_device_names_are_refused_any_case_but_not_with_an_extension() -> anyhow::Result<()> {
    let dir = tmp();
    for reserved in ["con", "Prn", "AUX", "nul", "COM1", "lpt9", "com0"] {
        assert!(
            create("x", reserved, dir.path(), FileFormat::Yml).is_err(),
            "{reserved}"
        );
        // Nothing was made (on Windows `con` names a device in any folder).
        assert_eq!(fs::read_dir(dir.path())?.count(), 0, "{reserved}");
        assert!(
            !create_errors("x", reserved, "/tmp").is_empty(),
            "{reserved}"
        );
    }
    // Bruno's regex is anchored: "con.txt" and "COM10" are allowed (older
    // Windows itself still takes "con.txt" for the device).
    assert!(create_errors("x", "con.txt", "/tmp").is_empty());
    if cfg!(unix) {
        assert!(create("x", "con.txt", dir.path(), FileFormat::Yml).is_ok());
    }
    assert!(create("x", "COM10", dir.path(), FileFormat::Yml).is_ok());
    Ok(())
}

#[test]
fn qa_folder_names_never_escape_the_location() -> anyhow::Result<()> {
    let dir = tmp();
    let location = dir.path().join("loc");
    fs::create_dir(&location)?;
    for folder in ["../evil", "..\\evil", "/abs", "a/../../b", "~/x"] {
        let made = create("x", folder, &location, FileFormat::Bru)?;
        assert_eq!(
            made.parent(),
            Some(location.as_path()),
            "{folder} -> {made:?}"
        );
    }
    // Only dots or spaces sanitize to nothing: refused, nothing made.
    for folder in [".", "..", "...", " . ", "  "] {
        assert!(
            create("x", folder, &location, FileFormat::Bru).is_err(),
            "{folder:?}"
        );
    }
    assert!(!dir.path().join("evil").exists() && !dir.path().join("b").exists());
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    Ok(())
}

#[test]
fn qa_a_taken_folder_is_never_written_into() -> anyhow::Result<()> {
    let dir = tmp();
    let taken = dir.path().join("orders");
    fs::create_dir(&taken)?;
    fs::write(taken.join("bruno.json"), "{\"mine\":true}")?;
    fs::write(taken.join(".gitignore"), "keep\n")?;
    let before = snapshot(&taken);
    let made = create("Orders", "orders", dir.path(), FileFormat::Bru)?;
    assert_eq!(made, dir.path().join("orders 1"));
    assert_eq!(snapshot(&taken), before);
    // An empty folder holding only a hidden subfolder is not empty.
    let hidden = dir.path().join("h");
    fs::create_dir_all(hidden.join(".git"))?;
    let made = create("H", "h", dir.path(), FileFormat::Yml)?;
    assert_eq!(made, dir.path().join("h 1"));
    assert!(!hidden.join("opencollection.yml").exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn qa_a_link_in_the_way_is_never_followed() -> anyhow::Result<()> {
    let dir = tmp();
    let target = dir.path().join("elsewhere");
    fs::create_dir(&target)?;
    std::os::unix::fs::symlink(&target, dir.path().join("api"))?;
    std::os::unix::fs::symlink(dir.path().join("gone"), dir.path().join("dangling"))?;
    let made = create("API", "api", dir.path(), FileFormat::Yml)?;
    assert_ne!(made, dir.path().join("api"));
    assert_eq!(
        fs::read_dir(&target)?.count(),
        0,
        "nothing written through the link"
    );
    let made = create("D", "dangling", dir.path(), FileFormat::Yml)?;
    assert_eq!(made, dir.path().join("dangling 1"));
    assert!(!dir.path().join("gone").exists());
    Ok(())
}

#[test]
#[ignore = "QA B15c: JS create-collection throws (readdirSync ENOTDIR) when a FILE has the folder's name; Rust silently makes 'name 1'"]
fn qa_a_file_with_the_folder_name_is_an_error_like_js() -> anyhow::Result<()> {
    let dir = tmp();
    fs::write(dir.path().join("orders"), "a file")?;
    assert!(create("Orders", "orders", dir.path(), FileFormat::Bru).is_err());
    Ok(())
}

#[test]
fn qa_a_missing_location_is_made_like_create_directory() -> anyhow::Result<()> {
    let dir = tmp();
    let deep = dir.path().join("a/b/c");
    let made = create("x", "x", &deep, FileFormat::Yml)?;
    assert_eq!(made, deep.join("x"));
    // A location that is a file fails without leaving anything behind.
    let file = dir.path().join("file");
    fs::write(&file, "x")?;
    assert!(create("x", "x", &file, FileFormat::Yml).is_err());
    assert_eq!(fs::read(&file)?, b"x");
    Ok(())
}

#[test]
fn qa_form_lengths_count_utf16_like_yup() {
    // 255 BMP characters pass; 128 emoji are 256 UTF-16 units.
    let cjk = "東".repeat(255);
    assert!(create_errors(&cjk, &cjk, "/tmp").is_empty());
    let emoji = "🚀".repeat(128);
    let errors = create_errors(&emoji, "ok", "/tmp");
    assert_eq!(
        errors,
        vec![("name", "Must be 255 characters or less".to_owned())]
    );
    // The folder name is not trimmed by the schema: a leading space is an
    // invalid first character.
    let errors = create_errors("ok", " ok", "/tmp");
    assert_eq!(errors.len(), 1);
    assert!(errors[0].1.contains("Invalid character ' '"), "{errors:?}");
    // Ideographic space (U+3000) is JS whitespace too.
    assert_eq!(crate::fsops::sanitize_name("\u{3000}名前\u{3000}"), "名前");
}

#[test]
fn qa_inline_creator_checks_the_trimmed_name_not_the_folder() {
    // Bruno validates the typed name itself: "api." is refused even though
    // its folder would sanitize to "api".
    match inline_outcome("api.", false, "/x") {
        InlineOutcome::Error { message, close } => {
            assert!(message.contains("Invalid character '.'"), "{message}");
            assert!(!close);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        inline_outcome("\t東京\n", false, "/x"),
        InlineOutcome::Create("東京".into())
    );
    assert!(matches!(
        inline_outcome("NUL", true, "/x"),
        InlineOutcome::Error { close: true, .. }
    ));
}

#[test]
fn qa_yaml_names_read_back_unchanged() {
    for name in [
        "yes",
        "on",
        "off",
        "1_000",
        "12:30",
        "2024-01-01",
        "x:y",
        "a,b",
        "{x}",
        "&anchor",
        "*alias",
        "!tag",
        "|pipe",
        ">fold",
        "%pct",
        "`tick",
        "?",
        "? q",
        "a\tb",
        "東京: 大阪",
        "it's",
        "\"both' quotes\"",
        "trailing\\",
    ] {
        let text = opencollection_yml(name);
        let doc: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).unwrap();
        assert_eq!(doc["info"]["name"].as_str(), Some(name), "{name}: {text}");
        assert_eq!(doc["bundled"].as_bool(), Some(false));
    }
}

#[test]
#[ignore = "QA B15c: yaml 2.9 plainString only quotes a document marker at indent ''; a nested `name: ---doc` / `...x` is written plain by JS, Rust quotes it (from the yaml source, not run here)"]
fn qa_document_markers_in_nested_values_stay_plain_like_js() {
    assert!(opencollection_yml("---doc").contains("  name: ---doc\n"));
    assert!(opencollection_yml("...more").contains("  name: ...more\n"));
}

// ---------------------------------------------------------------- sample

#[test]
fn qa_sample_import_never_touches_an_existing_folder_or_file() -> anyhow::Result<()> {
    let dir = tmp();
    let mine = dir.path().join("Sample API Collection");
    fs::create_dir(&mine)?;
    fs::write(mine.join("opencollection.yml"), "my own\n")?;
    fs::write(mine.join("notes.txt"), "keep")?;
    fs::write(
        dir.path().join("Sample API Collection - 1"),
        "a file, not a folder",
    )?;
    let before = snapshot(dir.path());
    let root = import_sample(dir.path())?;
    assert_eq!(
        root,
        bruno_files::paths::canonical(dir.path())?.join("Sample API Collection - 2")
    );
    let after: Vec<_> = snapshot(dir.path())
        .into_iter()
        .filter(|(p, _)| {
            !p.starts_with(&root) && !p.starts_with(dir.path().join("Sample API Collection - 2"))
        })
        .collect();
    assert_eq!(after, before);
    let name = fsearch::collection_config(&root).0;
    assert_eq!(name, "Sample API Collection - 2");
    Ok(())
}

#[test]
fn qa_sample_import_into_a_missing_or_file_location_fails_cleanly() {
    let dir = tmp();
    assert!(import_sample(&dir.path().join("missing")).is_err());
    let file = dir.path().join("f");
    fs::write(&file, "x").unwrap();
    assert!(import_sample(&file).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"x");
}

// ---------------------------------------------------------- folder search

#[cfg(unix)]
#[test]
fn qa_search_survives_link_loops_and_links_to_ancestors() {
    let dir = tmp();
    let root = dir.path().join("root");
    let deep = root.join("a/b");
    fs::create_dir_all(&deep).unwrap();
    std::os::unix::fs::symlink(&root, deep.join("up")).unwrap();
    std::os::unix::fs::symlink(deep.join("self"), deep.join("self")).unwrap();
    std::os::unix::fs::symlink(deep.join("l2"), deep.join("l1")).unwrap();
    std::os::unix::fs::symlink(deep.join("l1"), deep.join("l2")).unwrap();
    bru(&root, "a/c", "C");
    let start = Instant::now();
    let found =
        find_in_folders(std::slice::from_ref(&root), &AtomicBool::new(false), 1000).unwrap();
    assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)));
    assert_eq!(found.collections.len(), 1, "{found:?}");
    assert!(!found.stopped_early);
    // A picked folder that is itself a loop.
    let lp = dir.path().join("loop");
    std::os::unix::fs::symlink(&lp, &lp).unwrap();
    let found = find_in_folders(std::slice::from_ref(&lp), &AtomicBool::new(false), 1000).unwrap();
    assert_eq!(found.folders[0].status, Status::Unreadable, "{found:?}");
    assert!(found.collections.is_empty());
}

#[test]
fn qa_search_stays_within_its_folder_budget_on_wide_and_deep_trees() {
    let dir = tmp();
    let wide = dir.path().join("wide");
    for i in 0..300 {
        fs::create_dir_all(wide.join(format!("d{i}/e"))).unwrap();
    }
    bru(&wide, "d299/e/zz", "Far");
    let found = find_in_folders(std::slice::from_ref(&wide), &AtomicBool::new(false), 50).unwrap();
    assert!(found.stopped_early);
    // Deep: no recursion limit, the breadth-first walk reaches the bottom
    // (450 levels keep the full path inside macOS's 1024 bytes).
    let mut deep = dir.path().join("deep");
    for _ in 0..450 {
        deep.push("d");
    }
    fs::create_dir_all(&deep).unwrap();
    bru(&deep, "c", "Bottom");
    let found = find_in_folders(
        &[dir.path().join("deep")],
        &AtomicBool::new(false),
        fsearch::MAX_FOLDERS,
    )
    .unwrap();
    assert_eq!(found.collections.len(), 1);
    assert_eq!(found.collections[0].1, "Bottom");
}

/// A tree deeper than the longest path the system takes: the folders
/// past it cannot be read, which the search counts and gets past.
#[cfg(unix)]
#[test]
fn qa_search_gets_past_folders_whose_path_is_too_long() {
    // 2200 levels: 4400 bytes, past Linux's 4096 and macOS's 1024.
    search_past_a_chain_of(2200);
}

/// The same on a thread with a small stack and a deeper tree: neither the
/// search nor the test's setup and cleanup may use stack per level (std's
/// `remove_dir_all`, behind `TempDir`'s drop, does, and overflowed a
/// macOS test thread's 2 MB at 2200 levels, aborting the whole binary).
#[cfg(unix)]
#[test]
fn qa_search_and_cleanup_of_a_deep_tree_fit_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(|| search_past_a_chain_of(6000))
        .unwrap()
        .join()
        .unwrap();
}

#[cfg(unix)]
fn search_past_a_chain_of(levels: usize) {
    let dir = tmp();
    let deep = dir.path().join("deep");
    fs::create_dir(&deep).unwrap();
    let chain = crate::test_fs::deep_chain(&deep, "d", levels, "bruno.json", b"{}").unwrap();
    bru(dir.path(), "near", "Near");
    let found = find_in_folders(&[dir.path().to_owned()], &AtomicBool::new(false), 10_000).unwrap();
    let names: Vec<&str> = found.collections.iter().map(|c| c.1.as_str()).collect();
    assert_eq!(names, ["Near"], "{found:?}");
    chain.remove().unwrap();
    assert_eq!(fs::read_dir(&deep).unwrap().count(), 0);
}

#[test]
fn qa_search_cancels_promptly_from_another_thread() {
    let dir = tmp();
    for i in 0..60 {
        for j in 0..60 {
            fs::create_dir_all(dir.path().join(format!("{i}/{j}"))).unwrap();
        }
    }
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let root = dir.path().to_owned();
    let handle = std::thread::spawn(move || find_in_folders(&[root], &flag, fsearch::MAX_FOLDERS));
    cancel.store(true, Ordering::Relaxed);
    let start = Instant::now();
    let result = handle.join().unwrap();
    assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)));
    // Either it had already finished or it reports the cancel.
    if let Some(found) = result {
        assert!(!found.stopped_early);
    }
    let set = AtomicBool::new(true);
    assert!(find_in_folders(&[dir.path().to_owned()], &set, 10).is_none());
}

#[cfg(unix)]
#[test]
fn qa_search_handles_unicode_and_non_utf8_names_without_panicking() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tmp();
    bru(dir.path(), "コレクション/中", "名前 🚀");
    let odd = dir.path().join(std::ffi::OsStr::from_bytes(b"bad\xffname"));
    // APFS (macOS) refuses names that are not UTF-8; the unicode part
    // still runs there.
    match fs::create_dir_all(&odd) {
        Err(e) if e.raw_os_error() == Some(libc::EILSEQ) => {}
        made => made.unwrap(),
    }
    let found = find_in_folders(&[dir.path().to_owned()], &AtomicBool::new(false), 100).unwrap();
    assert_eq!(found.collections.len(), 1);
    assert_eq!(found.collections[0].1, "名前 🚀");
    assert!(fsearch::matches(
        "名前 🚀",
        &found.collections[0].0,
        "名前",
        None
    ));
}

#[test]
fn qa_search_of_files_and_missing_paths_reports_statuses() {
    let dir = tmp();
    let file = dir.path().join("f.txt");
    fs::write(&file, "x").unwrap();
    let found = find_in_folders(
        &[file, dir.path().join("missing")],
        &AtomicBool::new(false),
        10,
    )
    .unwrap();
    assert_eq!(found.folders[0].status, Status::NotAFolder);
    assert_eq!(found.folders[1].status, Status::NotFound);
}

#[test]
fn qa_huge_config_files_are_not_read_whole() {
    let dir = tmp();
    let root = dir.path().join("big");
    fs::create_dir(&root).unwrap();
    let f = fs::File::create(root.join("bruno.json")).unwrap();
    f.set_len(64 * 1024 * 1024).unwrap();
    let start = Instant::now();
    let (name, broken) = fsearch::collection_config(&root);
    assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(2)));
    assert_eq!((name.as_str(), broken), ("big", false));
}

// ------------------------------------------------------------ my computer

#[test]
fn qa_my_computer_scan_lists_overlapping_locations_once() {
    let dir = tmp();
    let docs = dir.path().join("Documents");
    let inner = bru(&docs.join("bruno"), "api", "API");
    let loc = |path: &Path, kind| Location {
        id: path.to_string_lossy().into_owned(),
        path: path.to_owned(),
        kind,
    };
    let locations = vec![
        loc(&docs, Kind::User),
        loc(&docs.join("bruno"), Kind::Documents),
        loc(&dir.path().join("missing"), Kind::User),
    ];
    let scanned = mc::scan(&locations, &AtomicBool::new(false)).unwrap();
    assert_eq!(scanned.rows.len(), 1);
    assert_eq!(scanned.rows[0].path, inner);
    assert_eq!(scanned.statuses[2], LocStatus::Missing);
    assert!(mc::scan(&locations, &AtomicBool::new(true)).is_none());
}

#[test]
fn qa_my_computer_locations_ignore_relative_and_empty_paths() {
    let dir = tmp();
    let locations = mc::locations(
        "",
        Some(dir.path()),
        &[],
        &["relative/path".into(), String::new()],
    );
    assert!(locations.is_empty(), "{locations:?}");
}

// --------------------------------------------------------- install packages

#[test]
fn qa_package_names_are_ascii_only_like_js() {
    for bad in [
        "l\u{043e}dash",
        "\u{212a}oa",
        "lodash\u{200d}",
        "a\u{0663}",
        "pkgé",
        "@scope/\u{017f}x",
    ] {
        assert!(!npm::valid_name(bad), "{bad:?}");
    }
}

#[test]
fn qa_package_names_with_shell_syntax_never_reach_the_report() {
    let report = Report::from_value(&serde_json::json!({
        "needsInstall": ["ok", "a;b", "$(id)", "`id`", "x && y", "-rf", "--save-dev", "a\nb", 7, null, "ok"],
        "unsupported": ["postman-collection"],
    }));
    assert_eq!(report.needs_install, names(&["ok", "ok"]));
    assert_eq!(report.command(), "npm install --save ok ok");
    // A report of only bad names has nothing to install.
    let none = Report::from_value(&serde_json::json!({"needsInstall": ["--global"]}));
    assert!(!none.actionable());
}

/// A stand-in for Node: a shell script that runs npm's "CLI" with sh.
#[cfg(unix)]
fn fake_node(dir: &Path, cli_body: &str) -> Invocation {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("bin");
    fs::create_dir_all(bin.join("node_modules/npm/bin")).unwrap();
    let node = bin.join("node");
    fs::write(&node, "#!/bin/sh\nexec /bin/sh \"$@\"\n").unwrap();
    fs::set_permissions(&node, fs::Permissions::from_mode(0o755)).unwrap();
    let cli = bin.join("node_modules/npm/bin/npm-cli.js");
    fs::write(&cli, cli_body).unwrap();
    Invocation { node, cli }
}

#[cfg(unix)]
#[test]
fn qa_install_passes_each_name_as_its_own_argument_in_a_unicode_folder() {
    let scripts = tmp();
    let parent = tmp();
    let collection = parent.path().join("コレクション with space");
    fs::create_dir(&collection).unwrap();
    let fake = fake_node(
        scripts.path(),
        "for a in \"$@\"; do echo \"[$a]\"; done; pwd; echo \"PATH=$PATH\"\n",
    );
    assert_eq!(
        npm::resolve_cli(&fake.node).as_deref(),
        Some(fake.cli.as_path())
    );
    let outcome = npm::run(
        Some(&fake),
        &collection,
        &names(&["@scope/pkg", "uuid.v4"]),
        npm::TIMEOUT,
        npm::MAX_OUTPUT,
    );
    assert!(outcome.success, "{outcome:?}");
    assert!(
        outcome
            .stdout
            .starts_with("[install]\n[--save]\n[@scope/pkg]\n[uuid.v4]\n"),
        "{}",
        outcome.stdout
    );
    assert!(
        outcome.stdout.contains("コレクション with space\n"),
        "{}",
        outcome.stdout
    );
    let bin = fake.node.parent().unwrap().display().to_string();
    assert!(
        outcome.stdout.contains(&format!("PATH={bin}:")),
        "Node's folder first on PATH: {}",
        outcome.stdout
    );
}

#[cfg(unix)]
#[test]
fn qa_a_timed_out_install_is_killed_and_returns_even_if_a_grandchild_holds_the_pipe() {
    let scripts = tmp();
    let collection = tmp();
    let pidfile = scripts.path().join("pid");
    let fake = fake_node(
        scripts.path(),
        &format!(
            "echo $$ > '{}'; sleep 8 & sleep 8; echo never\n",
            pidfile.display()
        ),
    );
    let start = Instant::now();
    let outcome = npm::run(
        Some(&fake),
        collection.path(),
        &names(&["x"]),
        Duration::from_millis(300),
        npm::MAX_OUTPUT,
    );
    assert!(
        start.elapsed() < crate::test_time::scaled(Duration::from_secs(4)),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(outcome.error_code, Some("TIMEOUT"));
    assert!(!outcome.stdout.contains("never"));
    let pid = fs::read_to_string(&pidfile).unwrap();
    let alive = std::process::Command::new("kill")
        .args(["-0", pid.trim()])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success();
    assert!(!alive, "the direct child is killed like child.kill()");
}

#[cfg(unix)]
#[test]
fn qa_bad_names_or_folders_start_nothing() {
    let scripts = tmp();
    let marker = scripts.path().join("ran");
    let fake = fake_node(scripts.path(), &format!("touch '{}'\n", marker.display()));
    let dir = tmp();
    for bad in [names(&["ok", "a b"]), names(&[]), names(&["$(touch x)"])] {
        let outcome = npm::run(Some(&fake), dir.path(), &bad, npm::TIMEOUT, 64);
        assert_eq!(outcome.error_code, Some("SPAWN_FAILED"), "{bad:?}");
    }
    let file = dir.path().join("file");
    fs::write(&file, "x").unwrap();
    let outcome = npm::run(Some(&fake), &file, &names(&["ok"]), npm::TIMEOUT, 64);
    assert_eq!(outcome.error_code, Some("SPAWN_FAILED"));
    assert!(!marker.exists(), "nothing was started");
    assert!(!dir.path().join("x").exists());
    let none = npm::run(None, dir.path(), &names(&["ok"]), npm::TIMEOUT, 64);
    assert_eq!(none.error_code, Some("NPM_NOT_FOUND"));
    assert_eq!(none.stderr, npm::NPM_NOT_FOUND);
}

#[test]
fn qa_output_caps_and_log_tail_never_split_characters() {
    let outcome = npm::Outcome {
        stderr: "東".repeat(2000),
        ..Default::default()
    };
    let tail = outcome.log_tail();
    assert_eq!(tail.chars().count(), 1200);
    assert!(tail.chars().all(|c| c == '東'));
}

#[test]
#[ignore = "QA B15c: JS (yaml 1.2 core) and Rust both write `name: 0b101` plain, but the folder search reads it with serde_yaml_ng as the number 5 and lists it as \"Untitled Collection\"; JS lists \"0b101\""]
fn qa_folder_search_names_a_binary_looking_yml_collection_like_js() -> anyhow::Result<()> {
    let dir = tmp();
    let root = create("0b101", "bin", dir.path(), FileFormat::Yml)?;
    // The collection itself opens with its name.
    assert_eq!(crate::workspace::Tree::scan(&root)?.title, "0b101");
    assert_eq!(
        fsearch::collection_config(&root),
        ("0b101".to_owned(), false)
    );
    Ok(())
}
