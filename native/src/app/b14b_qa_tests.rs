//! QA B14b: workspaces in the app checked against Bruno: what stays in a
//! workspace.yml, removing workspaces with unsaved work, switching many
//! times, Recents on workspace loads, the start page and the per-frame cost
//! with many workspaces.
use super::workspace_ui::{CreateForm, OpenPage, WsDialog};
use super::*;
use crate::workspaces as wsm;
use std::{
    fs,
    time::{Duration, Instant},
};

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
    let mut app = App::new(ctx)?;
    app.prefs.recent_collections.clear();
    Ok(app)
}

fn pump(app: &mut App, ctx: &egui::Context, mut done: impl FnMut(&mut App) -> bool) {
    let start = Instant::now();
    while !done(app) {
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(20)),
            "timed out waiting"
        );
        app.receive(ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn scanned(app: &mut App) -> bool {
    let mut all = true;
    app.each_collection(|app| all &= app.c.scan.is_none() && app.c.root.is_some());
    all
}

/// A workspace as Bruno writes it: `entries` are (name, stored path).
fn workspace_file(ws: &Path, title: &str, entries: &[(&str, &str)]) -> Result<()> {
    fs::create_dir_all(ws.join("collections"))?;
    let mut config = wsm::Config::new(title);
    for (name, path) in entries {
        config.collections.push(wsm::Entry {
            name: Some((*name).into()),
            path: Some((*path).into()),
            remote: None,
        });
    }
    fs::write(ws.join(wsm::FILE), config.generate())?;
    Ok(())
}

fn js_workspace(parent: &Path, folder: &str, title: &str, names: &[&str]) -> Result<PathBuf> {
    let ws = parent.join(folder);
    fs::create_dir_all(ws.join("collections"))?;
    for name in names {
        collection(&ws.join("collections"), name)?;
    }
    let paths: Vec<String> = names.iter().map(|n| format!("collections/{n}")).collect();
    let entries: Vec<(&str, &str)> = names
        .iter()
        .zip(&paths)
        .map(|(n, p)| (*n, p.as_str()))
        .collect();
    workspace_file(&ws, title, &entries)?;
    Ok(bruno_files::paths::canonical(&ws)?)
}

fn roots(app: &App) -> Vec<PathBuf> {
    app.collections.iter().map(|o| o.root.clone()).collect()
}

fn listed(ws: &Path) -> Vec<String> {
    wsm::read(ws)
        .unwrap()
        .collections
        .iter()
        .filter_map(|e| e.path.clone())
        .collect()
}

fn painted(output: &egui::FullOutput) -> String {
    let mut text = String::new();
    for shape in &output.shapes {
        if let egui::epaint::Shape::Text(t) = &shape.shape {
            text.push_str(&t.galley.job.text);
            text.push('\n');
        }
    }
    text
}

fn frame(app: &mut App, ctx: &egui::Context) -> String {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240., 810.))),
        ..Default::default()
    };
    let mut run = || {
        ctx.run(input.clone(), |ctx| {
            TopBottomPanel::top("toolbar").show(ctx, |ui| app.toolbar(ui));
            SidePanel::left("files").show(ctx, |ui| app.side(ui));
            CentralPanel::default().show(ctx, |ui| {
                if app.workspace_ui.manage {
                    app.manage_page(ui);
                } else if let Some(home) = app.workspace_ui.home {
                    app.workspace_home(ui, home);
                } else {
                    app.collection_bar(ui);
                    app.strip(ui);
                    app.content(ui);
                }
            });
            app.workspace_dialogs(ctx);
            app.open_modal(ctx);
        })
    };
    run();
    painted(&run())
}

#[test]
fn qa_unopenable_entries_stay_listed_in_bruno_workspace_file() -> Result<()> {
    // Bruno keeps entries it cannot open (getUnopenableWorkspaceCollections)
    // and only drops one when the user removes it.
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = dir.path().join("team");
    collection(&ws.join("collections"), "api")?;
    workspace_file(
        &ws,
        "Team",
        &[("api", "collections/api"), ("gone", "collections/gone")],
    )?;
    let ws = bruno_files::paths::canonical(&ws)?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    app.store();
    assert_eq!(listed(&ws), ["collections/api", "collections/gone"]);
    // Reopening the app keeps it too.
    let prefs = serde_json::to_string(&app.prefs)?;
    let mut next = self::app(&ctx)?;
    next.prefs = serde_json::from_str(&prefs)?;
    next.start_with(&ctx, None);
    pump(&mut next, &ctx, scanned);
    next.store();
    assert_eq!(listed(&ws), ["collections/api", "collections/gone"]);
    Ok(())
}

#[test]
fn qa_a_listed_folder_that_is_no_collection_stays_listed() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = dir.path().join("team");
    collection(&ws.join("collections"), "api")?;
    fs::create_dir_all(ws.join("collections/plain"))?;
    fs::write(ws.join("collections/plain/readme.txt"), "not a collection")?;
    workspace_file(
        &ws,
        "Team",
        &[("api", "collections/api"), ("plain", "collections/plain")],
    )?;
    let ws = bruno_files::paths::canonical(&ws)?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, |app| {
        let mut idle = true;
        app.each_collection(|app| idle &= app.c.scan.is_none());
        idle
    });
    for _ in 0..20 {
        app.receive(&ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    app.store();
    assert_eq!(listed(&ws), ["collections/api", "collections/plain"]);
    Ok(())
}

#[test]
fn qa_removing_a_workspace_keeps_or_asks_about_unsaved_work() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let one = js_workspace(dir.path(), "one", "One", &["a1"])?;
    let two = js_workspace(dir.path(), "two", "Two", &["b1"])?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &one)?;
    pump(&mut app, &ctx, scanned);
    app.new_tab();
    app.c.tabs[app.c.active].dirty = true;
    app.open_workspace(&ctx, &two)?;
    pump(&mut app, &ctx, scanned);
    assert!(app.any_drafts());
    // Remove "One" (parked, with an unsaved tab) from Manage Workspace.
    assert!(!app.close_workspace(&ctx, &one)?, "it asks first");
    assert!(
        app.any_drafts(),
        "the unsaved tab of the removed workspace was dropped silently"
    );
    assert!(matches!(
        &app.workspace_ui.dialog,
        Some(WsDialog::RemoveUnsaved(k)) if k.path == one
    ));
    assert!(app.prefs.workspaces.last_opened_workspaces.contains(&one));
    // "Don't Save" removes it with its tabs.
    app.workspace_ui.dialog = None;
    app.close_workspace_now(&ctx, &one)?;
    assert!(!app.any_drafts());
    assert!(!app.prefs.workspaces.last_opened_workspaces.contains(&one));
    // A workspace without unsaved work goes at once.
    assert!(app.close_workspace(&ctx, &two)?);
    assert!(app.workspace_ui.dialog.is_none());
    Ok(())
}

#[test]
fn qa_removing_a_workspace_keeps_or_asks_about_its_global_env_draft() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let one = js_workspace(dir.path(), "one", "One", &["a1"])?;
    let two = js_workspace(dir.path(), "two", "Two", &["b1"])?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &one)?;
    pump(&mut app, &ctx, scanned);
    app.sync_global(&ctx);
    let mut doc = crate::dotenvrows::Doc::new(".env", String::new(), true);
    doc.raw = "TOKEN=draft\n".into();
    app.global.dotenv.doc = Some(doc);
    assert!(app.global.dirty());
    app.open_workspace(&ctx, &two)?;
    pump(&mut app, &ctx, scanned);
    app.sync_global(&ctx);
    assert!(app.any_drafts());
    assert!(!app.close_workspace(&ctx, &one)?, "it asks first");
    assert!(
        app.any_drafts(),
        "the parked .env draft was dropped silently"
    );
    assert!(matches!(
        &app.workspace_ui.dialog,
        Some(WsDialog::RemoveUnsaved(k)) if k.path == one
    ));
    Ok(())
}

#[test]
fn qa_removing_workspaces_default_active_and_parked() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let one = js_workspace(dir.path(), "one", "One", &["a1"])?;
    let two = js_workspace(dir.path(), "two", "Two", &["b1"])?;
    let mut app = app(&ctx)?;
    let default = app.default_workspace.clone();
    app.open_workspace(&ctx, &one)?;
    app.open_workspace(&ctx, &two)?;
    pump(&mut app, &ctx, scanned);
    app.sync_global(&ctx);
    app.set_global_active(Some("prod.yml".into()));
    assert!(app.prefs.global_environments.contains_key(&two));
    app.prefs.workspaces.toggle_pin(&two);
    // Removing the active one: the default one comes up, its choices go.
    app.close_workspace(&ctx, &two)?;
    assert_eq!(app.workspace, default);
    assert!(!app.prefs.global_environments.contains_key(&two));
    assert!(!app.prefs.workspaces.pinned(&two));
    assert!(!app.prefs.workspaces.last_opened_workspaces.contains(&two));
    assert!(!app.parked_workspaces.iter().any(|(r, _)| *r == two));
    // "One" is still there and comes back as it was.
    assert!(app.known_workspaces().iter().any(|k| k.path == one));
    app.switch_workspace(&ctx, one.clone());
    assert_eq!(roots(&app), [one.join("collections/a1")]);
    // Files stay on disk.
    assert!(two.join(wsm::FILE).is_file());
    // The default one is refused however it is spelled.
    assert!(app.close_workspace(&ctx, &default).is_err());
    assert!(app.known_workspaces().iter().any(|k| k.default));
    Ok(())
}

#[test]
fn qa_duplicate_names_cjk_rename_and_rename_onto_another_name() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let mut app = app(&ctx)?;
    let form = |name: &str| CreateForm {
        name: name.into(),
        folder: crate::fsops::sanitize_name(name),
        location: dir.path().to_string_lossy().into_owned(),
        ..Default::default()
    };
    let a = app.create_workspace(&ctx, &form("チーム"))?;
    let b = app.create_workspace(&ctx, &form("Other"))?;
    // Renaming onto the other's name is allowed (names are not unique in
    // Bruno); the folders stay.
    app.rename_workspace(&b, "チーム")?;
    assert!(b.ends_with("Other"));
    let names: Vec<_> = app
        .known_workspaces()
        .iter()
        .filter(|k| !k.default)
        .map(|k| (k.display_name().to_owned(), k.path.clone()))
        .collect();
    assert_eq!(names.len(), 2);
    assert!(names.iter().all(|(n, _)| n == "チーム"));
    // Odd characters in a name only go into workspace.yml.
    app.rename_workspace(&a, "a/b\\c:d*?\"<>|")?;
    assert_eq!(wsm::open(&a)?.name.as_deref(), Some("a/b\\c:d*?\"<>|"));
    assert!(a.is_dir());
    // Renaming a workspace whose file went missing fails and says so.
    fs::remove_file(b.join(wsm::FILE))?;
    assert!(app.rename_workspace(&b, "x").is_err());
    Ok(())
}

#[test]
fn qa_switching_back_and_forth_keeps_every_workspace_as_left() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let wss: Vec<PathBuf> = (0..3)
        .map(|i| {
            js_workspace(
                dir.path(),
                &format!("ws{i}"),
                &format!("WS {i}"),
                &[&format!("c{i}a"), &format!("c{i}b")],
            )
        })
        .collect::<Result<_>>()?;
    let mut app = app(&ctx)?;
    for (i, ws) in wss.iter().enumerate() {
        app.open_workspace(&ctx, ws)?;
        pump(&mut app, &ctx, scanned);
        app.activate(1);
        app.new_tab();
        let tab = app.c.active;
        app.c.tabs[tab].dirty = true;
        app.c.tabs[tab].request.url = format!("draft {i}");
    }
    let default = app.default_workspace.clone();
    for round in 0..4 {
        for (i, ws) in wss.iter().enumerate().rev() {
            app.switch_workspace(&ctx, ws.clone());
            assert_eq!(app.workspace, *ws);
            assert_eq!(
                roots(&app),
                [
                    ws.join(format!("collections/c{i}a")),
                    ws.join(format!("collections/c{i}b"))
                ],
                "round {round}"
            );
            assert_eq!(
                app.c.root.as_ref(),
                Some(&ws.join(format!("collections/c{i}b")))
            );
            assert!(
                app.c
                    .tabs
                    .iter()
                    .any(|t| t.dirty && t.request.url == format!("draft {i}")),
                "round {round} ws {i}"
            );
        }
        app.switch_workspace(&ctx, default.clone());
    }
    // One parked set per workspace, never more.
    assert_eq!(app.parked_workspaces.len(), 3);
    assert!(app.any_drafts());
    // The files list each workspace's own collections only.
    for (i, ws) in wss.iter().enumerate() {
        assert_eq!(
            listed(ws),
            [format!("collections/c{i}a"), format!("collections/c{i}b")]
        );
    }
    Ok(())
}

#[test]
fn qa_one_collection_open_in_two_workspaces_keeps_each_draft() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let shared = collection(dir.path(), "shared")?;
    let one = js_workspace(dir.path(), "one", "One", &[])?;
    let two = js_workspace(dir.path(), "two", "Two", &[])?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &one)?;
    app.open_collection(&ctx, shared.clone(), None);
    pump(&mut app, &ctx, scanned);
    app.new_tab();
    let tab = app.c.active;
    app.c.tabs[tab].dirty = true;
    app.c.tabs[tab].request.url = "draft in one".into();
    app.open_workspace(&ctx, &two)?;
    app.open_collection(&ctx, shared.clone(), None);
    pump(&mut app, &ctx, scanned);
    assert_eq!(roots(&app), std::slice::from_ref(&shared));
    assert!(!app.c.tabs.iter().any(|t| t.request.url == "draft in one"));
    app.switch_workspace(&ctx, one.clone());
    assert!(app
        .c
        .tabs
        .iter()
        .any(|t| t.dirty && t.request.url == "draft in one"));
    // Both files list it, relative to each workspace.
    assert_eq!(listed(&one), ["../shared"]);
    assert_eq!(listed(&two), ["../shared"]);
    Ok(())
}

#[test]
fn qa_loading_a_workspace_records_no_recents() -> Result<()> {
    // Bruno records only opens the user starts: not restoring a session
    // and not loading a workspace.
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = js_workspace(dir.path(), "team", "Team", &["a", "b"])?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    app.switch_workspace(&ctx, app.default_workspace.clone());
    app.switch_workspace(&ctx, ws.clone());
    assert!(
        app.prefs.recent_collections.is_empty(),
        "{:?}",
        app.prefs.recent_collections
    );
    Ok(())
}

#[test]
fn qa_start_page_when_nothing_is_open_and_after_the_last_is_removed() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let solo = collection(dir.path(), "solo")?;
    let mut app = app(&ctx)?;
    assert!(frame(&mut app, &ctx).contains("Collections stored as files"));
    app.open_collection(&ctx, solo.clone(), None);
    pump(&mut app, &ctx, scanned);
    let text = frame(&mut app, &ctx);
    assert!(!text.contains("Collections stored as files"), "{text}");
    app.request_remove(vec![solo]);
    app.removal_choice(&ctx, slots::RemovalChoice::Remove);
    assert!(app.collections.is_empty());
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Collections stored as files"), "{text}");
    Ok(())
}

#[test]
fn qa_open_modal_prunes_deleted_recents_and_remembers_its_page() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let keep = collection(dir.path(), "keep")?;
    let doomed = collection(dir.path(), "doomed")?;
    let mut app = app(&ctx)?;
    app.record_recent(&[
        (keep.clone(), "keep".into()),
        (doomed.clone(), "doomed".into()),
    ]);
    fs::remove_dir_all(&doomed)?;
    app.open_collection_modal(None);
    assert!(app.workspace_ui.open_modal);
    assert_eq!(app.workspace_ui.open_page, OpenPage::Recents);
    let paths: Vec<_> = app
        .prefs
        .recent_collections
        .iter()
        .map(|r| r.path.clone())
        .collect();
    assert_eq!(paths, [keep]);
    let text = frame(&mut app, &ctx);
    assert!(text.contains("keep") && !text.contains("doomed"), "{text}");
    // Git shows Bruno's inline clone form on the modal's Git page (B21).
    app.open_collection_modal(Some(OpenPage::Git));
    assert!(app.workspace_ui.open_modal);
    assert!(app.workspace_ui.git_page.is_some());
    assert!(app.git_clone.is_none());
    Ok(())
}

#[test]
fn qa_frame_cost_with_fifty_workspaces_of_twenty_collections() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let mut wss = Vec::new();
    for w in 0..50 {
        let names: Vec<String> = (0..20).map(|c| format!("w{w}c{c}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        wss.push(js_workspace(
            dir.path(),
            &format!("ws{w}"),
            &format!("Workspace {w}"),
            &refs,
        )?);
    }
    let mut app = app(&ctx)?;
    for ws in &wss {
        app.prefs.workspaces.add(ws);
    }
    app.workspace_ui.known = None;
    app.open_workspace(&ctx, &wss[0])?;
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.collections.len(), 20);
    assert_eq!(app.known_workspaces().len(), 51);
    // Warm up, then time frames.
    for _ in 0..3 {
        frame(&mut app, &ctx);
    }
    let frames = 20;
    let start = Instant::now();
    for _ in 0..frames {
        frame(&mut app, &ctx);
    }
    let per_frame = start.elapsed() / frames;
    // The switcher list is cached: asking for it a thousand times reads no
    // workspace.yml.
    let start = Instant::now();
    for _ in 0..1000 {
        assert_eq!(app.known_workspaces().len(), 51);
    }
    let per_list = start.elapsed() / 1000;
    // Compare with one workspace of one collection.
    let small = js_workspace(dir.path(), "small", "Small", &["only"])?;
    let mut base = self::app(&ctx)?;
    base.open_workspace(&ctx, &small)?;
    pump(&mut base, &ctx, scanned);
    for _ in 0..3 {
        frame(&mut base, &ctx);
    }
    let start = Instant::now();
    for _ in 0..frames {
        frame(&mut base, &ctx);
    }
    let base_frame = start.elapsed() / frames;
    eprintln!(
        "QA B14b frame: {per_frame:?} with 50x20 vs {base_frame:?} with 1x1; switcher list {per_list:?}"
    );
    assert!(
        per_list < crate::test_time::scaled(Duration::from_millis(2)),
        "{per_list:?}"
    );
    assert!(
        per_frame < base_frame * 8 + crate::test_time::scaled(Duration::from_millis(40)),
        "{per_frame:?} vs {base_frame:?}"
    );
    // Switching through all fifty parks each set once.
    let start = Instant::now();
    for ws in &wss[1..] {
        app.switch_workspace(&ctx, ws.clone());
    }
    eprintln!("QA B14b: 49 switches took {:?}", start.elapsed());
    // The 49 left behind and the default one the app started in.
    assert_eq!(app.parked_workspaces.len(), 50);
    Ok(())
}
