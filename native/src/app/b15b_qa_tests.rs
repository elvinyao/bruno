//! QA B15b: data safety of Delete / Move into Workspace / Import through the
//! app, with collections open in more than one workspace, and the Welcome
//! and drop helpers. Every test works in its own temp folder under /tmp,
//! with a trash of its own.
#![cfg_attr(not(unix), allow(dead_code, unused_imports))]
use super::workspace_files::{classify_drop, confirmed, Deleted, Dropped};
use super::*;
use crate::{workspaces as wsm, wsops};
use std::{fs, time::Duration};

fn tmp() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("qa-b15b-app-")
        .tempdir_in(if cfg!(unix) {
            PathBuf::from("/tmp")
        } else {
            std::env::temp_dir()
        })
        .unwrap()
}

fn collection(parent: &Path, name: &str) -> Result<PathBuf> {
    let root = parent.join(name);
    fs::create_dir_all(&root)?;
    fs::write(
        root.join("bruno.json"),
        format!(r#"{{"version":"1","name":"{name}","type":"collection"}}"#),
    )?;
    fs::write(
        root.join("ping.bru"),
        format!("meta {{\n  name: ping {name}\n  seq: 1\n}}\n\nget {{\n  url: http://localhost:1/{name}\n}}\n"),
    )?;
    Ok(bruno_files::paths::canonical(&root)?)
}

fn app(ctx: &egui::Context) -> Result<App> {
    crate::theme::install(ctx);
    App::new(ctx)
}

fn pump(app: &mut App, ctx: &egui::Context, mut done: impl FnMut(&mut App) -> bool) {
    let start = std::time::Instant::now();
    while !done(app) {
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(10)),
            "timed out waiting"
        );
        app.receive(ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn scanned(app: &mut App) -> bool {
    let mut all = true;
    app.each_collection(|app| {
        all &= app.c.scan.is_none() && (app.c.root.is_some() || app.current.is_none())
    });
    all
}

fn workspace(parent: &Path, folder: &str, title: &str) -> Result<PathBuf> {
    let ws = parent.join(folder);
    fs::create_dir_all(ws.join("collections"))?;
    fs::write(ws.join(wsm::FILE), wsm::Config::new(title).generate())?;
    Ok(bruno_files::paths::canonical(&ws)?)
}

fn listed(ws: &Path) -> Vec<String> {
    wsm::read(ws)
        .unwrap()
        .collections
        .iter()
        .filter_map(|e| e.path.clone())
        .collect()
}

fn roots(app: &App) -> Vec<PathBuf> {
    app.collections.iter().map(|o| o.root.clone()).collect()
}

fn test_trash(dir: &Path) -> PathBuf {
    let trash = dir.join("Trash");
    wsops::TEST_TRASH.with(|t| *t.borrow_mut() = Some(trash.clone()));
    trash
}

/// Open `file` of the active collection in a tab and mark it edited.
fn dirty_tab(app: &mut App, ctx: &egui::Context, root: &Path, file: &Path) {
    let i = app.collection_index(root).unwrap();
    app.activate(i);
    app.open(ctx, file);
    pump(app, ctx, |a| a.c.tabs[a.c.active].path() == Some(file));
    let active = app.c.active;
    app.c.tabs[active].dirty = true;
}

/// Whether the parked workspace at `ws` still has unsaved work in `root`.
fn parked_dirty(app: &mut App, ws: &Path, root: &Path) -> bool {
    let i = app
        .parked_workspaces
        .iter()
        .position(|(r, _)| r == ws)
        .expect("parked");
    let root = root.to_owned();
    app.with_workspace(i, move |app| app.drafts_of(&root).count() > 0)
}

#[test]
fn qa_delete_workspace_refuses_while_another_workspace_has_unsaved_work_inside() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tmp();
    test_trash(dir.path());
    let ws = workspace(dir.path(), "team", "Team")?;
    let api = collection(&ws.join("collections"), "api")?;
    let mut app = app(&ctx)?;
    let default = app.default_workspace.clone();
    // The collection inside the team folder has an edit in the default
    // workspace.
    app.request_open(&ctx, api.clone());
    pump(&mut app, &ctx, scanned);
    dirty_tab(&mut app, &ctx, &api, &api.join("ping.bru"));
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    assert!(parked_dirty(&mut app, &default, &api));
    let error = app.delete_workspace(&ctx, &ws).unwrap_err();
    assert!(format!("{error:#}").contains("unsaved"), "{error:#}");
    assert!(api.join("ping.bru").is_file());
    assert!(app.prefs.workspaces.last_opened_workspaces.contains(&ws));
    Ok(())
}

#[test]
fn qa_delete_collection_refuses_while_another_workspace_has_unsaved_work() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tmp();
    test_trash(dir.path());
    let ws = workspace(dir.path(), "team", "Team")?;
    let shared = collection(&dir.path().join("elsewhere"), "shared")?;
    let mut app = app(&ctx)?;
    let default = app.default_workspace.clone();
    app.request_open(&ctx, shared.clone());
    pump(&mut app, &ctx, scanned);
    dirty_tab(&mut app, &ctx, &shared, &shared.join("ping.bru"));
    app.open_workspace(&ctx, &ws)?;
    app.open_collection(&ctx, shared.clone(), None);
    pump(&mut app, &ctx, scanned);
    assert!(parked_dirty(&mut app, &default, &shared));
    let result = app.delete_collection(&ctx, &shared);
    let still_there = shared.join("ping.bru").is_file();
    assert!(
        result.is_err() && still_there,
        "deleted with an unsaved tab in the default workspace: {result:?}"
    );
    Ok(())
}

#[test]
fn qa_move_refuses_while_another_workspace_has_unsaved_work() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tmp();
    let ws = workspace(dir.path(), "team", "Team")?;
    let shared = collection(&dir.path().join("elsewhere"), "shared")?;
    let mut app = app(&ctx)?;
    let default = app.default_workspace.clone();
    app.request_open(&ctx, shared.clone());
    pump(&mut app, &ctx, scanned);
    dirty_tab(&mut app, &ctx, &shared, &shared.join("ping.bru"));
    app.open_workspace(&ctx, &ws)?;
    app.open_collection(&ctx, shared.clone(), None);
    pump(&mut app, &ctx, scanned);
    // The move dialog shows no "Hold on.." because the active copy is clean.
    assert_eq!(app.drafts_of(&shared).count(), 0);
    assert!(parked_dirty(&mut app, &default, &shared));
    let result = app.move_into_workspace(&ctx, &shared);
    assert!(
        result.is_err() && shared.join("ping.bru").is_file(),
        "moved with an unsaved tab in the default workspace: {result:?}"
    );
    Ok(())
}

#[test]
fn qa_move_closes_tabs_reopens_at_the_new_place_and_keeps_git() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tmp();
    let ws = workspace(dir.path(), "team", "Team")?;
    // A collection of the same name is already in the workspace.
    let existing = collection(&ws.join("collections"), "api")?;
    let outside = collection(&dir.path().join("elsewhere"), "api")?;
    fs::create_dir_all(outside.join(".git/refs/heads"))?;
    fs::write(outside.join(".git/HEAD"), "ref: refs/heads/main\n")?;
    fs::write(outside.join(".env"), "TOKEN=1")?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    app.open_collection(&ctx, outside.clone(), None);
    pump(&mut app, &ctx, scanned);
    let i = app.collection_index(&outside).unwrap();
    app.activate(i);
    let file = outside.join("ping.bru");
    app.open(&ctx, &file);
    pump(&mut app, &ctx, |a| {
        a.c.tabs[a.c.active].path() == Some(file.as_path())
    });
    let moved = app.move_into_workspace(&ctx, &outside)?;
    pump(&mut app, &ctx, scanned);
    assert_eq!(moved, ws.join("collections/api - 1"));
    assert!(
        existing.join("ping.bru").is_file(),
        "the collection already there"
    );
    assert_eq!(
        fs::read_to_string(moved.join(".git/HEAD"))?,
        "ref: refs/heads/main\n"
    );
    assert_eq!(fs::read_to_string(moved.join(".env"))?, "TOKEN=1");
    assert!(!outside.exists());
    // Nothing points at the old place any more.
    assert!(!roots(&app).contains(&outside));
    let mut old_tabs = 0;
    app.each_collection(|app| {
        old_tabs += app
            .c
            .tabs
            .iter()
            .filter(|t| t.path().is_some_and(|p| p.starts_with(&outside)))
            .count();
    });
    assert_eq!(old_tabs, 0);
    assert_eq!(listed(&ws), ["collections/api - 1"]);
    // The moved collection works from its new folder: its request is there.
    let j = app.collection_index(&moved).unwrap();
    app.activate(j);
    app.open(&ctx, &moved.join("ping.bru"));
    pump(&mut app, &ctx, |a| {
        a.c.tabs[a.c.active].path() == Some(moved.join("ping.bru").as_path())
    });
    // Saving does not bring the old folder back.
    assert!(!outside.exists());
    Ok(())
}

#[test]
fn qa_move_keeps_the_active_workspace_yml_only() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tmp();
    let ws = workspace(dir.path(), "team", "Team")?;
    let other = workspace(dir.path(), "other", "Other")?;
    let outside = collection(&dir.path().join("elsewhere"), "api")?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &other)?;
    app.open_collection(&ctx, outside.clone(), None);
    pump(&mut app, &ctx, scanned);
    let other_yml = fs::read_to_string(other.join(wsm::FILE))?;
    app.open_workspace(&ctx, &ws)?;
    app.open_collection(&ctx, outside.clone(), None);
    pump(&mut app, &ctx, scanned);
    let moved = app.move_into_workspace(&ctx, &outside)?;
    assert_eq!(listed(&ws), ["collections/api"]);
    assert!(moved.join("bruno.json").is_file());
    // The other workspace's file is not rewritten by the move.
    assert_eq!(fs::read_to_string(other.join(wsm::FILE))?, other_yml);
    Ok(())
}

#[test]
fn qa_delete_collection_trash_failure_keeps_everything() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tmp();
    let ws = workspace(dir.path(), "team", "Team")?;
    let api = collection(&ws.join("collections"), "api")?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    app.open_collection(&ctx, api.clone(), None);
    pump(&mut app, &ctx, scanned);
    app.sync_workspace_file();
    // No trash: the delete fails and nothing is lost.
    wsops::TEST_TRASH.with(|t| *t.borrow_mut() = None);
    assert!(app.delete_collection(&ctx, &api).is_err());
    pump(&mut app, &ctx, scanned);
    assert!(api.join("ping.bru").is_file());
    assert!(roots(&app).contains(&api));
    assert_eq!(listed(&ws), ["collections/api"]);
    // Unsaved work stops it before anything closes.
    test_trash(dir.path());
    dirty_tab(&mut app, &ctx, &api, &api.join("ping.bru"));
    assert!(app.delete_collection(&ctx, &api).is_err());
    assert!(api.join("ping.bru").is_file());
    assert!(roots(&app).contains(&api));
    Ok(())
}

#[cfg(unix)]
#[test]
fn qa_delete_workspace_through_a_link_and_nested_open_workspace() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tmp();
    let trash = test_trash(dir.path());
    let outer = workspace(dir.path(), "outer", "Outer")?;
    let inner = workspace(&outer, "inner", "Inner")?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &inner)?;
    app.open_workspace(&ctx, &outer)?;
    // Another open workspace inside: refused, nothing moves.
    assert!(app.delete_workspace(&ctx, &outer).is_err());
    assert!(inner.join(wsm::FILE).is_file());
    assert!(app.prefs.workspaces.last_opened_workspaces.contains(&outer));
    // The default workspace never goes, whatever path names it.
    let default = app.default_workspace.clone();
    let link = dir.path().join("default-link");
    std::os::unix::fs::symlink(&default, &link)?;
    assert!(app.delete_workspace(&ctx, &link).is_err());
    assert!(default.join(wsm::FILE).is_file());
    // The inner one can go; its info names the real folder.
    app.switch_workspace(&ctx, inner.clone());
    assert_eq!(app.delete_workspace(&ctx, &inner)?, Deleted::Trashed);
    let info = fs::read_to_string(trash.join("info/inner.trashinfo"))?;
    assert!(
        info.contains(&format!("Path={}\n", wsops::trash_info_path(&inner))),
        "{info}"
    );
    assert!(outer.join(wsm::FILE).is_file());
    Ok(())
}

#[test]
fn qa_import_through_the_app_numbers_and_leaves_no_temp() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tmp();
    let ws = workspace(dir.path(), "Team", "Team")?;
    collection(&ws.join("collections"), "api")?;
    let zip = dir.path().join("team.zip");
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    workspace_files::export_workspace_to(&ws, &zip)?;
    let imported = app.import_workspace(&ctx, &zip, dir.path())?;
    assert_eq!(imported.file_name().unwrap(), "Team (1)");
    assert_eq!(app.workspace, imported);
    assert!(app
        .prefs
        .workspaces
        .last_opened_workspaces
        .contains(&imported));
    // A broken archive: nothing new beside it.
    let bad = dir.path().join("bad.zip");
    fs::write(&bad, b"PK\x05\x06 not really")?;
    let before = fs::read_dir(dir.path())?.count();
    assert!(app.import_workspace(&ctx, &bad, dir.path()).is_err());
    assert_eq!(fs::read_dir(dir.path())?.count(), before);
    assert!(!fs::read_dir(dir.path())?.any(|e| e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with("_bruno_temp_")));
    Ok(())
}

#[test]
fn qa_type_to_confirm_is_exact_like_js() {
    // JS: confirmText.toLowerCase() === 'delete'
    for yes in ["delete", "DELETE", "DeLeTe"] {
        assert!(confirmed(yes), "{yes}");
    }
    for no in [
        "",
        " delete",
        "delete ",
        "delete\n",
        "\tdelete",
        "de lete",
        "ｄｅｌｅｔｅ",
        "削除",
        "удалить",
        "delete\u{200b}",
        "dеlete", // Cyrillic е
        "deletee",
        "Delete!",
    ] {
        assert!(!confirmed(no), "{no:?}");
    }
}

#[test]
fn qa_onboarding_flags_round_trip_like_js() -> Result<()> {
    use crate::prefs::Onboarding;
    // A JS preferences.onboarding with a key Native does not keep.
    let js = r#"{"hasLaunchedBefore":true,"hasSeenWelcomeModal":false,"lastSeenVersion":"2.0.0"}"#;
    let read: Onboarding = serde_json::from_str(js)?;
    assert!(read.show_welcome());
    // Missing object, empty object, explicit true: no modal.
    for text in ["{}", r#"{"hasSeenWelcomeModal":true}"#] {
        let read: Onboarding = serde_json::from_str(text)?;
        assert!(!read.show_welcome(), "{text}");
    }
    let prefs: crate::prefs::AppPrefs = serde_json::from_str("{}")?;
    assert!(!prefs.onboarding.show_welcome());
    assert!(!prefs.onboarding.has_launched_before);
    // An existing user: launched, the seen flag stays absent (as JS).
    let mut existing = Onboarding::default();
    assert!(existing.first_start(true));
    assert_eq!(
        serde_json::to_string(&existing)?,
        r#"{"hasLaunchedBefore":true}"#
    );
    // Dismissed once: never again, also after another first_start.
    let mut new_user = Onboarding::default();
    new_user.first_start(false);
    new_user.has_seen_welcome_modal = Some(true);
    assert!(!new_user.first_start(false));
    assert!(!new_user.show_welcome());
    let text = serde_json::to_string(&serde_json::json!({ "onboarding": new_user }))?;
    assert_eq!(
        text,
        r#"{"onboarding":{"hasLaunchedBefore":true,"hasSeenWelcomeModal":true}}"#
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn qa_drop_classification_edges() -> Result<()> {
    use std::os::unix::fs::symlink;
    let dir = tmp();
    let api = collection(dir.path(), "api")?;
    let ws = workspace(dir.path(), "team", "Team")?;
    let file = dir.path().join("spec 東京.yaml");
    fs::write(&file, "openapi: 3.0.0")?;
    // Folders win over files, as Bruno's openDroppedItems.
    assert_eq!(
        classify_drop(&[file.clone(), api.clone()]),
        Dropped::Open(vec![api.clone()])
    );
    // A link to a collection folder opens it.
    let link = dir.path().join("api-link");
    symlink(&api, &link)?;
    assert_eq!(
        classify_drop(std::slice::from_ref(&link)),
        Dropped::Open(vec![link.clone()])
    );
    // A workspace with a broken workspace.yml is just a folder.
    let broken = dir.path().join("broken");
    fs::create_dir(&broken)?;
    fs::write(broken.join(wsm::FILE), "info: [\n")?;
    match classify_drop(std::slice::from_ref(&broken)) {
        Dropped::Note(note) => assert!(note.danger && note.workspace.is_none()),
        other => panic!("{other:?}"),
    }
    // Two folders, one a workspace: no "Open workspace" offer.
    let plain = dir.path().join("plain");
    fs::create_dir(&plain)?;
    match classify_drop(&[ws.clone(), plain.clone()]) {
        Dropped::Note(note) => {
            assert!(note.text.starts_with("None of the dropped folders"));
            assert!(note.workspace.is_none());
        }
        other => panic!("{other:?}"),
    }
    // A folder named oddly never panics.
    let odd = dir.path().join("\u{202e}gnp.exe");
    fs::create_dir(&odd)?;
    assert!(matches!(
        classify_drop(std::slice::from_ref(&odd)),
        Dropped::Note(_)
    ));
    // A root path never panics either.
    let _ = classify_drop(&[PathBuf::from("/")]);
    Ok(())
}
