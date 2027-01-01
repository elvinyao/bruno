//! B14a: several open collections in one window.
use super::slots::{display_order, natural_cmp, reorder, RemovalChoice, SortOrder};
use super::*;
use std::{fs, time::Duration};

/// A collection named `name` with one request, `ping.bru`.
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

/// Handle events until `done` holds (at most ten seconds).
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

/// Every open collection has finished its scan.
fn scanned(app: &mut App) -> bool {
    let mut all = true;
    app.each_collection(|app| all &= app.c.scan.is_none() && app.c.root.is_some());
    all
}

/// Three collections, opened one after the other; the last is active.
fn three(ctx: &egui::Context) -> Result<(tempfile::TempDir, App, [PathBuf; 3])> {
    let dir = tempfile::tempdir()?;
    let roots = [
        collection(dir.path(), "alpha")?,
        collection(dir.path(), "beta")?,
        collection(dir.path(), "gamma")?,
    ];
    let mut app = app(ctx)?;
    for root in &roots {
        app.open_collection(ctx, root.clone(), None);
    }
    pump(&mut app, ctx, scanned);
    Ok((dir, app, roots))
}

/// Open `ping.bru` of the active collection in a tab and wait for it.
fn open_ping(app: &mut App, ctx: &egui::Context) -> u64 {
    let path = app.c.root.clone().unwrap().join("ping.bru");
    app.open(ctx, &path);
    pump(app, ctx, |app| app.files_idle());
    app.c.tabs[app.c.active].id
}

#[test]
fn opening_adds_collections_and_reopening_goes_to_the_open_one() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, roots) = three(&ctx)?;
    assert_eq!(app.collections.len(), 3);
    assert_eq!(app.current, Some(2));
    assert_eq!(app.c.root.as_ref(), Some(&roots[2]));
    assert_eq!(app.c.sidebar.tree.title, "gamma");
    // Each parked collection kept its own scanned tree.
    for i in 0..3 {
        assert_eq!(app.collection_title(i), ["alpha", "beta", "gamma"][i]);
    }
    app.open_collection(&ctx, roots[0].clone(), None);
    assert_eq!(app.collections.len(), 3, "no duplicate");
    assert_eq!(app.current, Some(0));
    assert_eq!(app.c.root.as_ref(), Some(&roots[0]));
    assert_eq!(app.c.sidebar.tree.title, "alpha");
    Ok(())
}

#[test]
fn tabs_belong_to_their_collection_and_events_find_it() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, roots) = three(&ctx)?;
    app.activate(0);
    let alpha_tab = open_ping(&mut app, &ctx);
    app.c.tabs[app.c.active].dirty = true;
    app.activate(1);
    // Beta shows only its own tabs.
    assert!(app.c.tabs.iter().all(|tab| tab.id != alpha_tab));
    assert!(!app.has_drafts());
    // A save finishing for alpha's tab is handled in alpha.
    let event = Event::Saved(alpha_tab, Err(anyhow::anyhow!("disk full")));
    assert_eq!(app.event_owner(&event), Some(0));
    // Opening alpha's request from beta goes back to alpha's tab.
    app.open(&ctx, &roots[0].join("ping.bru"));
    assert_eq!(app.current, Some(0));
    assert_eq!(app.c.tabs[app.c.active].id, alpha_tab);
    assert!(app.c.tabs[app.c.active].dirty);
    // The tab strip's request tabs are alpha's.
    assert!(app
        .c
        .tabs
        .iter()
        .filter_map(Tab::path)
        .all(|path| path.starts_with(&roots[0])));
    Ok(())
}

#[test]
fn environments_runners_and_sessions_stay_with_their_collection() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, _roots) = three(&ctx)?;
    app.activate(0);
    app.c.selection.environment = Some("Local.bru".into());
    app.c.selection.dotenv = Some(".env.alpha".into());
    app.run_collection(&ctx);
    assert!(app.c.runner.is_some() && app.c.runner_tab);
    let alpha_jar = app.c.engine.cookie_client();
    app.activate(1);
    assert_eq!(app.c.selection.environment, None);
    assert_eq!(app.c.selection.dotenv, None);
    assert!(app.c.runner.is_none() && !app.c.runner_tab);
    assert!(!app.c.engine.cookie_client().shares_cookies_with(&alpha_jar));
    app.activate(0);
    assert_eq!(app.c.selection.environment.as_deref(), Some("Local.bru"));
    assert_eq!(app.c.selection.dotenv.as_deref(), Some(".env.alpha"));
    assert!(app.c.runner.is_some() && app.c.runner_tab);
    assert!(app.c.engine.cookie_client().shares_cookies_with(&alpha_jar));
    // A switch is counted, so a frame does not take it for an edit.
    let before = app.switches;
    app.activate(2);
    assert_eq!(app.switches, before + 1);
    app.activate(2);
    assert_eq!(app.switches, before + 1);
    Ok(())
}

#[test]
fn removing_collections_moves_to_a_neighbour_and_ends_empty() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, roots) = three(&ctx)?;
    // Bruno goes to a neighbour with tabs open: alpha and gamma have some.
    for i in [0, 2] {
        app.activate(i);
        open_ping(&mut app, &ctx);
    }
    app.activate(1);
    app.run_collection(&ctx);
    app.remove_now(&roots[1]);
    assert_eq!(app.collections.len(), 2);
    // The next one down (gamma) comes up.
    assert_eq!(app.c.root.as_ref(), Some(&roots[2]));
    assert_eq!(app.current, Some(1));
    // Its runner is kept for a later open, like a switch.
    assert!(app.runners.iter().any(|(root, _)| *root == roots[1]));
    app.remove_now(&roots[2]);
    assert_eq!(app.c.root.as_ref(), Some(&roots[0]));
    assert_eq!(app.current, Some(0));
    app.remove_now(&roots[0]);
    assert!(app.collections.is_empty());
    assert_eq!(app.current, None);
    assert_eq!(app.c.root, None);
    assert_eq!(app.c.tabs.len(), 1);
    assert!(app.c.tabs[0].empty());
    // Opening again starts from the app's empty state.
    app.open_collection(&ctx, roots[1].clone(), None);
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.c.root.as_ref(), Some(&roots[1]));
    // Its runner came back with it.
    assert!(app.c.runner.is_some());
    assert!(!app.runners.iter().any(|(root, _)| *root == roots[1]));
    Ok(())
}

#[test]
fn a_collection_that_fails_to_open_leaves_the_list() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), "alpha")?;
    let mut app = app(&ctx)?;
    app.open_collection(&ctx, root.clone(), None);
    pump(&mut app, &ctx, scanned);
    let missing = dir.path().join("missing");
    app.open_collection(&ctx, missing.clone(), None);
    assert_eq!(app.collections.len(), 2);
    pump(&mut app, &ctx, |app| app.collections.len() == 1);
    assert!(app.error.is_some());
    assert_eq!(app.c.root.as_ref(), Some(&root));
    Ok(())
}

#[test]
fn sort_orders_and_drag_reorder_follow_bruno() {
    assert_eq!(SortOrder::Default.label(), "Sort A-Z");
    assert_eq!(SortOrder::Alphabetical.label(), "Sort Z-A");
    assert_eq!(SortOrder::ReverseAlphabetical.label(), "Clear sort");
    assert_eq!(
        SortOrder::ReverseAlphabetical.next(),
        SortOrder::Default,
        "the cycle"
    );
    let names = ["beta", "Alpha", "api 10", "api 2"];
    assert_eq!(display_order(&names, SortOrder::Default), [0, 1, 2, 3]);
    assert_eq!(display_order(&names, SortOrder::Alphabetical), [1, 3, 2, 0]);
    assert_eq!(
        display_order(&names, SortOrder::ReverseAlphabetical),
        [0, 2, 3, 1]
    );
    assert_eq!(natural_cmp("a", "A"), std::cmp::Ordering::Equal);
    assert_eq!(natural_cmp("x9", "x10"), std::cmp::Ordering::Less);
    // Dropped above the target, as Bruno's moveCollection.
    let mut items = vec!['a', 'b', 'c', 'd'];
    reorder(&mut items, 0, 2);
    assert_eq!(items, ['b', 'a', 'c', 'd']);
    reorder(&mut items, 3, 0);
    assert_eq!(items, ['d', 'b', 'a', 'c']);
    reorder(&mut items, 1, 1);
    reorder(&mut items, 9, 0);
    assert_eq!(items, ['d', 'b', 'a', 'c']);
}

#[test]
fn moving_a_collection_keeps_the_active_one() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, roots) = three(&ctx)?;
    app.activate(0);
    app.move_collection(0, 2);
    let order: Vec<&PathBuf> = app.collections.iter().map(|o| &o.root).collect();
    assert_eq!(order, [&roots[1], &roots[0], &roots[2]]);
    assert_eq!(app.current, Some(1));
    assert_eq!(app.c.root.as_ref(), Some(&roots[0]));
    assert_eq!(
        app.prefs.open,
        [roots[1].clone(), roots[0].clone(), roots[2].clone()]
    );
    app.collection_sort = SortOrder::ReverseAlphabetical;
    let titles: Vec<String> = app
        .sidebar_order()
        .into_iter()
        .map(|i| app.collection_title(i))
        .collect();
    assert_eq!(titles, ["gamma", "beta", "alpha"]);
    Ok(())
}

#[test]
fn preferences_from_before_b14_open_their_one_collection() -> Result<()> {
    let old: Preferences = serde_json::from_str(r#"{"last":"/work/api","selections":{}}"#)?;
    assert_eq!(old.open, [PathBuf::from("/work/api")]);
    assert_eq!(old.last.as_deref(), Some(Path::new("/work/api")));
    let none: Preferences = serde_json::from_str(r#"{"last":null}"#)?;
    assert!(none.open.is_empty());
    let broken: Preferences = serde_json::from_str(r#"{"last":"/a","open":"oops"}"#)?;
    assert_eq!(broken.open, [PathBuf::from("/a")]);
    let new: Preferences = serde_json::from_str(r#"{"last":"/b","open":["/a","/b",7],"tabs":{}}"#)?;
    assert_eq!(new.open, [PathBuf::from("/a"), PathBuf::from("/b")]);
    // Closing every collection is kept as an empty list.
    let empty: Preferences = serde_json::from_str(r#"{"last":"/a","open":[]}"#)?;
    assert!(empty.open.is_empty());
    let json = serde_json::to_value(&new)?;
    assert_eq!(json["open"], serde_json::json!(["/a", "/b"]));
    assert_eq!(json["last"], "/b");
    Ok(())
}

#[test]
fn the_last_session_reopens_in_order_with_its_active_collection() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let a = collection(dir.path(), "alpha")?;
    let b = collection(dir.path(), "beta")?;
    let c = collection(dir.path(), "gamma")?;
    let mut app = app(&ctx)?;
    // A pre-B14 file names only `last`.
    app.prefs = serde_json::from_str(&format!(r#"{{"last":{}}}"#, serde_json::to_string(&b)?))?;
    app.start_with(&ctx, None);
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.collections.len(), 1);
    assert_eq!(app.c.root.as_ref(), Some(&b));
    let mut app = self::app(&ctx)?;
    app.prefs.open = vec![a.clone(), dir.path().join("gone"), b.clone(), c.clone()];
    app.prefs.last = Some(b.clone());
    // A request given on the command line opens its collection, active.
    app.start_with(&ctx, Some(c.join("ping.bru")));
    pump(&mut app, &ctx, |app| {
        scanned(app) && !app.c.tabs[app.c.active].empty()
    });
    let order: Vec<&PathBuf> = app.collections.iter().map(|o| &o.root).collect();
    assert_eq!(order, [&a, &b, &c]);
    assert_eq!(app.c.root.as_ref(), Some(&c));
    assert_eq!(
        app.c.tabs[app.c.active].path(),
        Some(c.join("ping.bru").as_path())
    );
    // What is stored for the next start.
    app.store();
    // A folder that is gone is not pruned: it stays listed (Bruno's
    // "Failed to open") until removed.
    let gone = dir.path().join("gone");
    assert_eq!(app.missing, std::slice::from_ref(&gone));
    assert_eq!(
        app.prefs.open,
        [a.clone(), b.clone(), c.clone(), gone.clone()]
    );
    assert_eq!(app.prefs.last.as_ref(), Some(&c));
    let text = painted(&draw(&mut app, &ctx));
    assert!(text.contains("Failed to open"), "{text}");
    // Remove takes it off for good.
    app.missing.retain(|p| *p != gone);
    app.store();
    assert_eq!(app.prefs.open, [a, b, c]);
    Ok(())
}

/// Every text the frame painted.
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

fn draw(app: &mut App, ctx: &egui::Context) -> egui::FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240., 810.))),
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        SidePanel::left("files").show(ctx, |ui| app.side(ui));
        CentralPanel::default().show(ctx, |ui| {
            app.collection_bar(ui);
            app.strip(ui);
            app.content(ui);
        });
        app.removal_dialog(ctx);
    })
}

#[test]
fn the_sidebar_draws_three_collections_and_the_active_ones_tabs() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, _roots) = three(&ctx)?;
    app.activate(1);
    open_ping(&mut app, &ctx);
    // Two frames: the first lays out, the second paints settled sizes.
    draw(&mut app, &ctx);
    let text = painted(&draw(&mut app, &ctx));
    for name in ["alpha", "beta", "gamma", "ping beta"] {
        assert!(text.contains(name), "{name} missing:\n{text}");
    }
    // Other collections' requests show in the tree, not in the tab strip.
    assert!(text.contains("ping alpha"));
    assert_eq!(app.c.tabs.iter().filter(|t| !t.empty()).count(), 1);
    // A sorted, collapsed sidebar still draws.
    app.collection_sort = SortOrder::Alphabetical;
    app.with_parked(0, |app| app.c.sidebar.collapse_all());
    let text = painted(&draw(&mut app, &ctx));
    assert!(!text.contains("ping alpha"));
    assert!(text.contains("alpha"));
    assert!(text.contains("ping gamma"));
    Ok(())
}

#[test]
fn search_filters_across_collections() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, _roots) = three(&ctx)?;
    app.shell.set_filter("ping gam");
    draw(&mut app, &ctx);
    let text = painted(&draw(&mut app, &ctx));
    assert!(text.contains("ping gamma"));
    assert!(!text.contains("ping alpha"));
    // A collection with nothing that matches is hidden.
    assert!(!text.contains("beta"), "{text}");
    app.shell.set_filter("ping");
    draw(&mut app, &ctx);
    let text = painted(&draw(&mut app, &ctx));
    for name in ["ping alpha", "ping beta", "ping gamma"] {
        assert!(text.contains(name));
    }
    Ok(())
}

#[test]
fn file_checks_stay_in_their_collection() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, roots) = three(&ctx)?;
    app.activate(2);
    // Let every collection finish a first check.
    let checked = |app: &mut App| {
        let mut all = true;
        app.each_collection(|app| all &= app.c.monitor.last.is_some());
        all
    };
    app.each_collection(|app| app.check_files(&ctx));
    pump(&mut app, &ctx, checked);
    fs::write(roots[0].join(".env.staging"), "TOKEN=a\n")?;
    fs::write(roots[0].join("ping.bru"), "meta {\n  name: changed\n}\n")?;
    // The next check of alpha (parked) sees its new .env file.
    app.each_collection(|app| app.c.monitor.last = None);
    app.each_collection(|app| app.check_files(&ctx));
    let seen = |app: &mut App| {
        app.with_parked(0, |app| {
            app.c
                .sidebar
                .tree
                .dotenv
                .iter()
                .any(|n| n == ".env.staging")
        })
    };
    pump(&mut app, &ctx, seen);
    pump(&mut app, &ctx, checked);
    assert!(!app
        .c
        .sidebar
        .tree
        .dotenv
        .iter()
        .any(|n| n == ".env.staging"));
    app.with_parked(1, |app| {
        assert!(!app
            .c
            .sidebar
            .tree
            .dotenv
            .iter()
            .any(|n| n == ".env.staging"));
    });
    // A refresh of alpha rescans alpha only.
    let gamma_rows = app.c.sidebar.tree.rows.len();
    app.with_parked(0, |app| app.scan(&ctx, roots[0].clone()));
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.c.sidebar.tree.rows.len(), gamma_rows);
    assert_eq!(app.c.root.as_ref(), Some(&roots[2]));
    Ok(())
}

#[test]
fn removing_a_collection_with_changes_asks_first() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, roots) = three(&ctx)?;
    app.activate(0);
    let id = open_ping(&mut app, &ctx);
    app.c.tabs[app.c.active].request.url = "http://localhost:1/edited".into();
    app.c.tabs[app.c.active].dirty = true;
    app.new_tab();
    app.c.tabs[app.c.active].dirty = true;
    app.activate(2);
    // Quitting sees a parked collection's changes.
    assert!(!app.has_drafts());
    assert!(app.any_drafts());
    app.request_remove(vec![roots[0].clone()]);
    let drafts = app.drafts_of(&roots[0]);
    assert_eq!(drafts.requests, [(id, "ping.bru".to_string())]);
    assert_eq!(drafts.transient.len(), 1);
    assert_eq!(drafts.count(), 2);
    draw(&mut app, &ctx);
    let text = painted(&draw(&mut app, &ctx));
    for line in [
        "Hold on..",
        "Saved Request (1)",
        "Transient Request (1)",
        "Discard All and Remove",
    ] {
        assert!(text.contains(line), "{line}:\n{text}");
    }
    // Save All waits for the unsaved new request.
    app.removal_choice(&ctx, RemovalChoice::SaveAll);
    assert!(app.removal.is_some());
    assert_eq!(app.collections.len(), 3);
    app.removal_choice(&ctx, RemovalChoice::Cancel);
    assert!(app.removal.is_none());
    assert_eq!(app.collections.len(), 3);
    // Without the new request, Save and Remove writes the request first.
    app.activate(0);
    let transient: Vec<u64> = app.drafts().transient.iter().map(|(id, _)| *id).collect();
    app.close_now(&transient, false);
    app.activate(2);
    app.request_remove(vec![roots[0].clone()]);
    app.removal_choice(&ctx, RemovalChoice::SaveAll);
    assert!(app.removal.is_none());
    assert_eq!(app.collections.len(), 2);
    assert!(fs::read_to_string(roots[0].join("ping.bru"))?.contains("/edited"));
    assert!(app.toasts.contains("1 Collection removed from workspace"));
    Ok(())
}

#[test]
fn close_all_without_changes_removes_every_collection() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, roots) = three(&ctx)?;
    app.request_remove(roots.to_vec());
    draw(&mut app, &ctx);
    let text = painted(&draw(&mut app, &ctx));
    assert!(text.contains("Remove Collections"));
    assert!(text.contains("Are you sure you want to close all 3 collections from this workspace?"));
    app.removal_choice(&ctx, RemovalChoice::Remove);
    assert!(app.collections.is_empty());
    assert_eq!(app.c.root, None);
    assert!(app.toasts.contains("Collections removed from workspace"));
    assert!(app.prefs.open.is_empty());
    Ok(())
}

#[test]
fn discard_all_and_remove_drops_the_changes() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, roots) = three(&ctx)?;
    app.activate(1);
    open_ping(&mut app, &ctx);
    app.c.tabs[app.c.active].request.url = "http://localhost:1/lost".into();
    app.c.tabs[app.c.active].dirty = true;
    app.request_remove(vec![roots[1].clone()]);
    app.removal_choice(&ctx, RemovalChoice::Remove);
    assert_eq!(app.collections.len(), 2);
    assert!(!fs::read_to_string(roots[1].join("ping.bru"))?.contains("/lost"));
    assert!(!app.any_drafts());
    Ok(())
}

#[test]
fn save_all_writes_requests_of_every_open_collection() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, roots) = three(&ctx)?;
    for i in [0, 2] {
        app.activate(i);
        open_ping(&mut app, &ctx);
        let tab = &mut app.c.tabs[app.c.active];
        tab.request.url = format!("http://localhost:1/saved{i}");
        tab.dirty = true;
    }
    app.activate(1);
    // The sidebar's Save all is enabled by a parked collection's draft.
    draw(&mut app, &ctx);
    assert!(app.shell.has_drafts);
    app.save_all_collections(&ctx);
    // The request files are written off the UI thread.
    pump(&mut app, &ctx, |app| app.files_idle());
    assert!(fs::read_to_string(roots[0].join("ping.bru"))?.contains("/saved0"));
    assert!(fs::read_to_string(roots[2].join("ping.bru"))?.contains("/saved2"));
    assert!(!app.any_drafts());
    pump(&mut app, &ctx, scanned);
    draw(&mut app, &ctx);
    assert!(!app.shell.has_drafts);
    Ok(())
}

#[test]
fn unsaved_work_outside_a_collection_is_asked_about_before_the_first_open() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), "alpha")?;
    let other = collection(dir.path(), "beta")?;
    let mut app = app(&ctx)?;
    app.c.tabs[0].request.url = "http://localhost:1/draft".into();
    app.c.tabs[0].dirty = true;
    app.request_open(&ctx, root.clone());
    assert!(matches!(app.confirm, Some(Confirm::Switch(_))));
    assert!(app.collections.is_empty());
    let action = app.confirm.take().unwrap();
    app.perform(&ctx, action);
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.c.root.as_ref(), Some(&root));
    assert!(!app.has_drafts());
    // With a collection open, opening another asks nothing: nothing is lost.
    open_ping(&mut app, &ctx);
    app.c.tabs[app.c.active].dirty = true;
    app.request_open(&ctx, other.clone());
    assert!(app.confirm.is_none());
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.c.root.as_ref(), Some(&other));
    assert!(app.any_drafts());
    Ok(())
}

#[test]
fn removing_another_collection_keeps_the_active_one() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, roots) = three(&ctx)?;
    app.activate(0);
    let id = open_ping(&mut app, &ctx);
    app.remove_now(&roots[2]);
    app.remove_now(&roots[1]);
    assert_eq!(app.current, Some(0));
    assert_eq!(app.c.root.as_ref(), Some(&roots[0]));
    assert_eq!(app.c.tabs[app.c.active].id, id);
    assert_eq!(app.prefs.open, [roots[0].clone()]);
    Ok(())
}

#[test]
fn the_active_collection_is_one_box_swapped_whole() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, roots) = three(&ctx)?;
    // Activation moves boxes: the state's address travels with it.
    app.activate(0);
    let alpha: *const slots::CollectionState = &*app.c;
    app.activate(1);
    let parked: *const slots::CollectionState = app.collections[0].parked.as_deref().unwrap();
    assert_eq!(alpha, parked);
    app.activate(0);
    assert_eq!(&*app.c as *const _, alpha);
    assert_eq!(app.c.root.as_ref(), Some(&roots[0]));
    Ok(())
}

#[test]
fn idle_parked_collections_are_not_swapped_in_each_frame() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, _roots) = three(&ctx)?;
    pump(&mut app, &ctx, |app| {
        app.collections
            .iter()
            .filter_map(|open| open.parked.as_deref())
            .all(|slot| !slot.monitor.busy())
    });
    for i in app.parked_indices() {
        let slot = app.collections[i].parked.as_deref_mut().unwrap();
        // Checked a moment ago, nothing unsaved.
        slot.monitor.last = Some(std::time::Instant::now());
        assert!(!slot.file_check_due(&ctx));
        assert!(!slot.auto_save_pending());
        // A second later its files are due for a look.
        slot.monitor.last = Some(std::time::Instant::now() - Duration::from_secs(2));
        assert!(slot.file_check_due(&ctx));
        slot.tabs[0].dirty = true;
        assert!(!slot.auto_save_pending(), "an unsaved tab without a file");
    }
    Ok(())
}

/// A workspace folder `name` holding one collection, `api`.
fn workspace(parent: &Path, name: &str) -> Result<PathBuf> {
    let ws = parent.join(name);
    fs::create_dir_all(&ws)?;
    fs::write(
        ws.join("workspace.yml"),
        format!("opencollection: 1.0.0\ninfo:\n  name: {name}\n  type: workspace\ncollections:\n  - name: api\n    path: api\n"),
    )?;
    collection(&ws, "api")
}

#[test]
fn global_environment_drafts_stay_with_their_workspace() -> Result<()> {
    // B14b: global environments belong to the active workspace, so a
    // workspace's draft waits while another workspace is active.
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let one = workspace(dir.path(), "one")?;
    let two = workspace(dir.path(), "two")?;
    let ws_one = one.parent().unwrap().to_owned();
    let ws_two = two.parent().unwrap().to_owned();
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws_one)?;
    pump(&mut app, &ctx, scanned);
    app.sync_global(&ctx);
    assert_eq!(app.c.root.as_ref(), Some(&one));
    assert_eq!(app.global.root.as_ref(), Some(&ws_one));
    let mut doc = crate::dotenvrows::Doc::new(".env", String::new(), true);
    doc.raw = "TOKEN=draft\n".into();
    app.global.dotenv.doc = Some(doc);
    assert!(app.global.dirty());
    // Another workspace: its global environments show, the first
    // workspace's draft waits.
    app.open_workspace(&ctx, &ws_two)?;
    pump(&mut app, &ctx, scanned);
    app.sync_global(&ctx);
    assert_eq!(app.c.root.as_ref(), Some(&two));
    assert_eq!(app.global.root.as_ref(), Some(&ws_two));
    assert!(!app.global.dirty());
    assert!(
        app.any_drafts(),
        "the parked draft still asks before quitting"
    );
    app.switch_workspace(&ctx, ws_one.clone());
    app.sync_global(&ctx);
    assert_eq!(app.global.root.as_ref(), Some(&ws_one));
    assert!(app.global.dirty());
    assert_eq!(app.global.dotenv.doc.as_ref().unwrap().raw, "TOKEN=draft\n");
    assert!(app.parked_globals.is_empty());
    Ok(())
}

#[test]
fn opening_several_cloned_collections_asks_once_and_opens_them_all() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let roots = [
        collection(dir.path(), "alpha")?,
        collection(dir.path(), "beta")?,
        collection(dir.path(), "gamma")?,
    ];
    let mut app = app(&ctx)?;
    app.c.tabs[0].request.url = "http://localhost:1/draft".into();
    app.c.tabs[0].dirty = true;
    app.request_open_several(&ctx, roots.to_vec());
    let Some(Confirm::Switch(paths)) = &app.confirm else {
        panic!("no confirmation");
    };
    assert_eq!(paths.len(), 3);
    let action = app.confirm.take().unwrap();
    app.perform(&ctx, action);
    pump(&mut app, &ctx, scanned);
    let open: Vec<&PathBuf> = app.collections.iter().map(|o| &o.root).collect();
    assert_eq!(open, roots.iter().collect::<Vec<_>>());
    // The first comes up.
    assert_eq!(app.c.root.as_ref(), Some(&roots[0]));
    Ok(())
}

#[test]
#[should_panic(expected = "only the active collection's own code changes the list")]
fn background_code_cannot_switch_collections() {
    let ctx = egui::Context::default();
    let (_dir, mut app, _roots) = three(&ctx).unwrap();
    app.with_parked(0, |app| app.activate(1));
}

#[test]
fn save_and_remove_writes_every_kind_of_draft() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, roots) = three(&ctx)?;
    fs::create_dir_all(roots[0].join("users"))?;
    app.activate(0);
    open_ping(&mut app, &ctx);
    app.c.tabs[app.c.active].request.url = "http://localhost:1/saved".into();
    app.c.tabs[app.c.active].dirty = true;
    app.open_folder_settings(roots[0].join("users"), None);
    app.c
        .folder
        .as_mut()
        .unwrap()
        .draft_docs(&roots[0], "folder docs");
    app.c.settings.draft_docs(&roots[0], "collection docs");
    let mut doc = crate::dotenvrows::Doc::new(".env", String::new(), true);
    doc.raw = "A=1\n".into();
    app.c.dotenv_pane.doc = Some(doc);
    app.activate(1);
    let drafts = app.drafts_of(&roots[0]);
    assert_eq!(drafts.requests.len(), 1);
    assert_eq!((drafts.folders, drafts.collections), (1, 2));
    assert!(drafts.unsaveable.is_empty());
    // The dialog offers Save and Remove, enabled.
    app.request_remove(vec![roots[0].clone()]);
    draw(&mut app, &ctx);
    let text = painted(&draw(&mut app, &ctx));
    assert!(text.contains("Save All and Remove"), "{text}");
    app.removal_choice(&ctx, RemovalChoice::SaveAll);
    assert_eq!(app.collections.len(), 2);
    assert!(fs::read_to_string(roots[0].join("ping.bru"))?.contains("/saved"));
    assert!(fs::read_to_string(roots[0].join("users/folder.bru"))?.contains("folder docs"));
    assert!(fs::read_to_string(roots[0].join("collection.bru"))?.contains("collection docs"));
    assert_eq!(fs::read_to_string(roots[0].join(".env"))?, "A=1\n");
    Ok(())
}

#[test]
fn a_drag_moves_the_collection_it_started_on() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, roots) = three(&ctx)?;
    // The payload names a root, so a list that changed under the drag
    // still moves the right collection.
    let from = app.collection_index(&roots[2]).unwrap();
    app.move_collection(from, 0);
    let order: Vec<&PathBuf> = app.collections.iter().map(|o| &o.root).collect();
    assert_eq!(order, [&roots[2], &roots[0], &roots[1]]);
    Ok(())
}

#[test]
fn the_sidebar_lays_out_only_the_rows_in_view() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let root = collection(dir.path(), "big")?;
    for i in 0..400 {
        fs::write(
            root.join(format!("r{i:03}.bru")),
            format!(
                "meta {{\n  name: request {i:03}\n  seq: {}\n}}\n\nget {{\n  url: x\n}}\n",
                i + 2
            ),
        )?;
    }
    let mut app = app(&ctx)?;
    app.open_collection(&ctx, root, None);
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.c.sidebar.shown_rows().len(), 401);
    draw(&mut app, &ctx);
    let text = painted(&draw(&mut app, &ctx));
    assert!(text.contains("request 000"));
    assert!(!text.contains("request 399"));
    let shown = text.lines().filter(|l| l.starts_with("request ")).count();
    assert!(shown < 60, "{shown} rows painted");
    Ok(())
}

#[test]
fn sorting_ignores_accents_like_bruno_collator() {
    use std::cmp::Ordering;
    assert_eq!(natural_cmp("Été", "ete"), Ordering::Equal);
    assert_eq!(natural_cmp("Ünïcode", "unicode"), Ordering::Equal);
    assert_eq!(natural_cmp("Ångström", "Zebra"), Ordering::Less);
    let names = ["Zebra", "Éclair", "apple", "ñandu", "Ostrich"];
    let order = display_order(&names, SortOrder::Alphabetical);
    let sorted: Vec<&str> = order.iter().map(|&i| names[i]).collect();
    assert_eq!(sorted, ["apple", "Éclair", "ñandu", "Ostrich", "Zebra"]);
    use crate::theme::Glyph;
    assert_eq!(SortOrder::Default.glyph(), Glyph::SortAscending);
    assert_eq!(SortOrder::Alphabetical.glyph(), Glyph::SortDescending);
    assert_eq!(SortOrder::ReverseAlphabetical.glyph(), Glyph::ArrowsSort);
}

#[test]
fn a_collection_whose_folder_is_gone_can_be_retried_or_removed() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let a = collection(dir.path(), "alpha")?;
    let later = dir.path().join("later");
    let mut app = app(&ctx)?;
    app.prefs.open = vec![a.clone(), later.clone()];
    app.prefs.last = Some(a.clone());
    app.start_with(&ctx, None);
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.missing, std::slice::from_ref(&later));
    // The folder comes back: Retry opens it. Retry takes the listed path
    // (`Action::Retry`); the reopened root is the canonical one, which on
    // Windows may be spelled otherwise (a temp folder's 8.3 short name).
    let gone = later;
    let later = collection(dir.path(), "later")?;
    app.missing.retain(|p| *p != gone);
    app.open_collection(&ctx, gone, None);
    pump(&mut app, &ctx, scanned);
    assert!(app.missing.is_empty());
    assert_eq!(app.c.root.as_ref(), Some(&later));
    app.store();
    assert_eq!(app.prefs.open, [a, later]);
    Ok(())
}

#[test]
fn websocket_requests_are_saved_like_requests_and_new_ones_disable_save() -> Result<()> {
    let ctx = egui::Context::default();
    let (_dir, mut app, roots) = three(&ctx)?;
    let path = roots[0].join("chat.bru");
    fs::write(
        &path,
        "meta {\n  name: chat\n  type: ws\n  seq: 2\n}\n\nws {\n  url: ws://localhost/a\n  auth: inherit\n}\n",
    )?;
    app.activate(0);
    let mut doc = crate::ws::Document::open(&path)?;
    doc.edit_url("ws://localhost/b");
    app.c.ws.doc = doc;
    assert!(app.c.ws.is_dirty());
    app.activate(1);
    let drafts = app.drafts_of(&roots[0]);
    assert_eq!(drafts.sockets, ["chat.bru"]);
    assert!(drafts.unsaveable.is_empty());
    app.request_remove(vec![roots[0].clone()]);
    app.removal_choice(&ctx, RemovalChoice::SaveAll);
    assert_eq!(app.collections.len(), 2);
    assert!(fs::read_to_string(&path)?.contains("ws://localhost/b"));
    // A new WebSocket request without a file cannot be saved from here:
    // Save and Remove is disabled with a hint, and a press keeps it all.
    let beta = app.collection_index(&roots[1]).unwrap();
    app.activate(beta);
    let mut doc = crate::ws::Document::default();
    doc.edit_url("ws://localhost/new");
    app.c.ws.doc = doc;
    let gamma = app.collection_index(&roots[2]).unwrap();
    app.activate(gamma);
    let drafts = app.drafts_of(&roots[1]);
    assert_eq!(drafts.unsaveable.len(), 1, "{drafts:?}");
    assert!(drafts.unsaveable[0].contains("WebSocket"));
    app.request_remove(vec![roots[1].clone()]);
    draw(&mut app, &ctx);
    let text = painted(&draw(&mut app, &ctx));
    assert!(text.contains("Save and Remove"), "{text}");
    app.removal_choice(&ctx, RemovalChoice::SaveAll);
    assert_eq!(app.collections.len(), 2);
    app.removal_choice(&ctx, RemovalChoice::Cancel);
    Ok(())
}
