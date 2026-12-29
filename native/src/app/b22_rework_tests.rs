//! B22 rework through the real frame: Migrate to YML holds the window
//! open, rolls an interrupted run back on the next open, waits for other
//! file work, carries tabs over, covers copies open in other workspaces
//! and checks environment drafts as Bruno's Save All does.
use super::smoke_tests::{long_folder, open_request, opened, type_into_url, Harness};
use super::*;
use crate::migrate::{Control, Phase};
use std::fs;

fn until_migrated(h: &mut Harness) {
    h.until("the migration and the reload", |h| {
        h.app.migration.is_none() && h.app.c.scan.is_none() && h.app.c.root.is_some()
    });
    h.frames(3);
}

/// Every file under `root` with its bytes.
fn snapshot(root: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    let mut out = std::collections::BTreeMap::new();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        for e in fs::read_dir(&dir).unwrap().flatten() {
            if e.file_type().unwrap().is_dir() {
                stack.push(e.path());
            } else {
                out.insert(e.path(), fs::read(e.path()).unwrap());
            }
        }
    }
    out
}

/// `n` more requests, so a slowed migration takes a while.
fn many_requests(root: &Path, n: usize) {
    fs::create_dir_all(root.join("many")).unwrap();
    for i in 0..n {
        fs::write(
            root.join("many").join(format!("r{i}.bru")),
            format!("meta {{\n  name: R{i}\n  type: http\n  seq: {i}\n}}\n\nget {{\n  url: http://127.0.0.1:9/{i}\n  body: none\n  auth: none\n}}\n"),
        )
        .unwrap();
    }
}

fn start(h: &mut Harness) {
    h.click("Migrate to YML");
    h.wait_for("Migrate to YML format");
    h.click("Migrate");
}

#[test]
fn rework_closing_the_window_waits_for_the_migration_then_closes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, ping, _) = opened(dir.path(), "/ping")?;
    let root = ping.parent().unwrap().to_owned();
    many_requests(&root, 20);
    // About a second of converting.
    super::migrate_ui::set_test_control(Control {
        file_delay: Some(std::time::Duration::from_millis(50)),
        ..Default::default()
    });
    start(&mut h);
    h.until("the migration to run", |h| h.app.migration_running());
    // The close button while it runs: the close is refused, nothing asks,
    // and the migration goes on.
    let commands = h.request_close();
    assert!(
        commands.contains(&egui::ViewportCommand::CancelClose),
        "{commands:?}"
    );
    assert!(!commands.contains(&egui::ViewportCommand::Close));
    assert!(h.app.migration_running());
    assert!(h.app.confirm.is_none());
    // A second press is refused the same way.
    assert!(h
        .request_close()
        .contains(&egui::ViewportCommand::CancelClose));
    let mut closed = false;
    let start = std::time::Instant::now();
    while h.app.migration.is_some() {
        assert!(
            start.elapsed() < super::smoke_tests::WAIT,
            "still migrating"
        );
        let commands = h.step_commands();
        assert!(
            !commands.contains(&egui::ViewportCommand::Close) || h.app.migration.is_none(),
            "closed before the migration ended"
        );
        closed |= commands.contains(&egui::ViewportCommand::Close);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    super::migrate_ui::set_test_control(Default::default());
    // It ended, every file converted, and then the window was closed.
    assert!(closed, "the window was not closed after the migration");
    assert!(root.join("opencollection.yml").is_file());
    assert!(root.join("many/r19.yml").is_file());
    assert!(!root.join("many/r19.bru").exists());
    assert!(!root.join("bruno.json").exists());
    Ok(())
}

#[test]
fn rework_an_interrupted_migration_is_rolled_back_when_the_collection_opens() -> Result<()> {
    let dir = tempfile::tempdir()?;
    // A path as long as macOS's and Windows' temporary paths: the toast
    // that names it is wide and tall enough to cover the header's pill.
    let (mut h, ping, _) = opened(&long_folder(dir.path())?, "/ping")?;
    let root = ping.parent().unwrap().to_owned();
    many_requests(&root, 3);
    let before = snapshot(&root);
    // An earlier session lost power while removing the bru files.
    let control = Control {
        halt_after: Some((Phase::Finalizing, 2)),
        ..Default::default()
    };
    let backups = crate::migrate::backup_root();
    assert!(crate::migrate::migrate(&root, &backups, &control, &Default::default()).is_err());
    assert!(!ping.exists(), "the halt left the collection half migrated");
    // The collection is read again (as when the app starts).
    let ctx = h.ctx.clone();
    h.app.c.root = None;
    h.app.scan(&ctx, root.clone());
    h.until("the reload and its message", |h| {
        h.app.c.scan.is_none()
            && h.app.c.root.is_some()
            && h.painted_texts()
                .iter()
                .any(|t| t.contains("was interrupted") && t.contains("restored from its backup"))
    });
    assert_eq!(snapshot(&root), before);
    assert!(h.app.collection_is_bru());
    // Nothing is left to recover, and it migrates.
    assert!(crate::migrate::recover(&root, &backups).is_empty());
    // The toast goes by itself after two seconds, uncovering the pill.
    h.until("the toast to go", |h| h.app.toasts.texts().is_empty());
    start(&mut h);
    until_migrated(&mut h);
    h.wait_for("Collection migrated to YML format successfully");
    assert!(root.join("ping.yml").is_file());
    Ok(())
}

#[test]
fn rework_a_migration_waits_for_file_work_in_progress() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, ping, _) = opened(dir.path(), "/ping")?;
    let root = ping.parent().unwrap().to_owned();
    let before = snapshot(&root);
    h.click("Migrate to YML");
    h.wait_for("Migrate to YML format");
    // A sidebar move still writing.
    h.app.side_state.jobs += 1;
    h.click("Migrate");
    h.frames(3);
    assert!(!h.app.migration_running());
    assert!(
        h.painted_texts()
            .iter()
            .any(|t| t.starts_with("Wait for the files being saved or moved")),
        "{:?}",
        h.painted_texts()
    );
    assert_eq!(snapshot(&root), before);
    // Once it is done, the same button migrates.
    h.app.side_state.jobs -= 1;
    h.click("Migrate");
    until_migrated(&mut h);
    assert!(root.join("ping.yml").is_file());
    Ok(())
}

#[test]
fn rework_a_cancelled_migration_keeps_the_open_tabs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, ping, _) = opened(dir.path(), "/ping")?;
    open_request(&mut h, &ping);
    super::migrate_ui::set_test_control(Control {
        cancel_after: Some((Phase::Writing, 1)),
        ..Default::default()
    });
    start(&mut h);
    until_migrated(&mut h);
    super::migrate_ui::set_test_control(Default::default());
    h.wait_for("Migration cancelled");
    h.until("the tabs to reopen", |h| {
        h.app
            .c
            .tabs
            .iter()
            .any(|t| t.path() == Some(ping.as_path()))
    });
    assert!(h.app.collection_is_bru());
    Ok(())
}

/// A workspace folder with an empty workspace.yml.
fn workspace(dir: &Path, name: &str) -> PathBuf {
    let ws = dir.join(name);
    fs::create_dir_all(ws.join("collections")).unwrap();
    fs::write(
        ws.join(crate::workspaces::FILE),
        crate::workspaces::Config::new(name).generate(),
    )
    .unwrap();
    bruno_files::paths::canonical(&ws).unwrap()
}

#[test]
fn rework_a_copy_open_in_another_workspace_is_saved_and_reloaded() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, ping, _) = opened(dir.path(), "/ping")?;
    let root = ping.parent().unwrap().to_owned();
    let ctx = h.ctx.clone();
    // A draft of ping in the default workspace…
    open_request(&mut h, &ping);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    type_into_url(&mut h, &url, "?parked=1");
    assert!(h.app.c.tabs[h.app.c.active].dirty);
    let default = h.app.workspace.clone();
    // …which is parked when another workspace with the same collection
    // comes up.
    let other = workspace(dir.path(), "other");
    h.app.open_workspace(&ctx, &other)?;
    h.app.open_collection(&ctx, root.clone(), None);
    h.until("the collection in the other workspace", |h| {
        h.app.c.scan.is_none() && h.app.c.root.as_deref() == Some(root.as_path())
    });
    h.wait_for("Ping");
    assert_eq!(h.app.workspace, other);
    assert!(h.app.parked_workspaces.iter().any(|(w, _)| *w == default));
    // The drafts step lists the parked copy's draft.
    start(&mut h);
    h.wait_for("Hold on..");
    assert!(
        h.painted_texts()
            .iter()
            .any(|t| t.starts_with("• Request: ping.bru (workspace")),
        "{:?}",
        h.painted_texts()
    );
    h.click("Save and Migrate");
    until_migrated(&mut h);
    h.wait_for("Collection migrated to YML format successfully");
    // The parked draft was saved before the files were converted.
    let yml = fs::read_to_string(root.join("ping.yml"))?;
    assert!(yml.contains("?parked=1"), "{yml}");
    // The parked copy was read again: its tab follows the file.
    h.app.switch_workspace(&ctx, default.clone());
    h.until("the default workspace", |h| {
        h.app.c.scan.is_none() && h.app.c.root.as_deref() == Some(root.as_path())
    });
    h.frames(3);
    assert!(!h.app.collection_is_bru());
    assert!(
        h.app
            .c
            .tabs
            .iter()
            .any(|t| t.path() == Some(root.join("ping.yml").as_path())),
        "the parked copy's tab follows the file"
    );
    assert!(h.app.c.tabs.iter().all(|t| !t.dirty));
    assert!(!h
        .app
        .c
        .tabs
        .iter()
        .any(|t| t.path() == Some(ping.as_path())));
    Ok(())
}

#[test]
fn rework_an_invalid_environment_variable_name_blocks_save_all() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _ping, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    h.app.c.page = Page::Overview;
    h.app.c.collection_section = collection::Section::Environments;
    h.app.c.viewed_environment = Some("Local.bru".into());
    h.frames(3);
    h.wait_for("path");
    let doc = h.app.c.env_editor.doc.as_mut().expect("loaded");
    if let Some((_, field)) = doc.variables_mut().next() {
        field.name = "bad name!".into();
    }
    assert!(h.app.c.env_editor.dirty());
    let before = snapshot(&root);
    start(&mut h);
    h.wait_for("Hold on..");
    assert!(h.shows("• Environment: Local"), "{:?}", h.painted_texts());
    h.click("Save and Migrate");
    h.frames(3);
    // Bruno's message; the drafts step stays and nothing was written.
    assert!(
        h.painted_texts()
            .contains(&"Cannot save environment \"Local\": invalid variable name(s) — bad name!"),
        "{:?}",
        h.painted_texts()
    );
    assert!(h.shows("Hold on.."));
    assert_eq!(snapshot(&root), before);
    // Discard All resolves it and the migration completes.
    h.click("Discard All");
    until_migrated(&mut h);
    h.wait_for("Collection migrated to YML format successfully");
    let env = fs::read_to_string(root.join("environments/Local.yml"))?;
    assert!(!env.contains("bad name"), "{env}");
    Ok(())
}
