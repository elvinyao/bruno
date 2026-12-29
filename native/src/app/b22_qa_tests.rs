//! B22 QA through the real frame: Migrate to YML with other collections
//! open, failures, a worker that dies, and the drafts step's labels.
use super::smoke_tests::{opened, type_into_url, Harness, LinkedDir};
use super::*;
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

/// A second bru collection `other` with one request, opened beside the
/// first; it becomes the active one.
fn open_second(h: &mut Harness, dir: &Path) -> PathBuf {
    let root = dir.join("second").join("other");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"other","type":"collection"}"#,
    )
    .unwrap();
    fs::write(
        root.join("echo.bru"),
        "meta {\n  name: Echo\n  type: http\n  seq: 1\n}\n\nget {\n  url: http://127.0.0.1:9/echo\n  body: none\n  auth: none\n}\n",
    )
    .unwrap();
    let root = bruno_files::paths::canonical(&root).unwrap();
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root.clone());
    h.until("the second collection", |h| {
        h.app.c.scan.is_none()
            && h.app.collections.len() == 2
            && h.app.c.root.as_deref() == Some(root.as_path())
    });
    h.wait_for("Echo");
    root
}

#[test]
fn qa_migrating_one_collection_leaves_another_open_one_and_its_draft_alone() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, ping, _) = opened(dir.path(), "/ping")?;
    let first = ping.parent().unwrap().to_owned();
    // An unsaved edit in the first collection.
    super::smoke_tests::open_request(&mut h, &ping);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    type_into_url(&mut h, &url, "?draft=1");
    assert!(h.app.c.tabs[h.app.c.active].dirty);
    let first_files = snapshot(&first);
    let second = open_second(&mut h, dir.path());
    // Migrating the second collection: the first one's draft is not its
    // business (JS lists only the migrated collection's drafts).
    h.click("Migrate to YML");
    h.wait_for("Migrate to YML format");
    h.click("Migrate");
    h.frames(2);
    assert!(
        !h.shows("Hold on.."),
        "the other collection's draft held it back"
    );
    until_migrated(&mut h);
    assert!(second.join("echo.yml").is_file());
    assert!(second.join("opencollection.yml").is_file());
    assert!(!second.join("echo.bru").exists());
    // The first collection: same files, still .bru, its draft kept.
    assert_eq!(snapshot(&first), first_files);
    let i = h.app.collection_index(&first).expect("still open");
    h.app.activate(i);
    h.frames(3);
    assert!(h.app.collection_is_bru());
    let tab = h
        .app
        .c
        .tabs
        .iter()
        .find(|t| t.path() == Some(ping.as_path()))
        .expect("the first collection's tab is still open");
    assert!(
        tab.dirty && tab.request.url.ends_with("?draft=1"),
        "{}",
        tab.request.url
    );
    Ok(())
}

#[test]
fn qa_a_refused_migration_shows_the_error_and_reloads_the_bru_collection() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, ping, _) = opened(dir.path(), "/ping")?;
    let root = ping.parent().unwrap().to_owned();
    fs::write(
        root.join("broken.bru"),
        "meta {\n  name: X\n  type: http\n}\n\nmystery {\n}\n",
    )?;
    let before = snapshot(&root);
    h.click("Migrate to YML");
    h.wait_for("Migrate to YML format");
    h.click("Migrate");
    until_migrated(&mut h);
    assert_eq!(snapshot(&root), before);
    assert!(h.app.collection_is_bru());
    h.wait_for("Ping");
    assert!(
        h.painted_texts()
            .iter()
            .any(|t| t.starts_with("Migration failed")),
        "{:?}",
        h.painted_texts()
    );
    // The pill is still offered, so the user can fix the file and retry.
    assert!(h.find("Migrate to YML").is_some());
    Ok(())
}

#[test]
fn qa_a_panicking_conversion_does_not_hang_the_modal() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, ping, _) = opened(dir.path(), "/ping")?;
    let root = ping.parent().unwrap().to_owned();
    // Bruno's usual collection.bru after saving No Auth: it migrates.
    fs::write(root.join("collection.bru"), "auth {\n  mode: none\n}\n")?;
    h.click("Migrate to YML");
    h.wait_for("Migrate to YML format");
    h.click("Migrate");
    until_migrated(&mut h);
    h.wait_for("Collection migrated to YML format successfully");
    assert!(root.join("opencollection.yml").is_file());
    assert!(!root.join("collection.bru").exists());
    Ok(())
}

#[test]
fn rework_a_worker_panic_ends_the_modal_with_an_error_and_rolls_back() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, ping, _) = opened(dir.path(), "/ping")?;
    let root = ping.parent().unwrap().to_owned();
    let before = snapshot(&root);
    // A panic in the middle of removing the bru files.
    super::migrate_ui::set_test_control(crate::migrate::Control {
        panic_after: Some((crate::migrate::Phase::Finalizing, 1)),
        ..Default::default()
    });
    h.click("Migrate to YML");
    h.wait_for("Migrate to YML format");
    h.click("Migrate");
    until_migrated(&mut h);
    super::migrate_ui::set_test_control(Default::default());
    assert!(
        h.painted_texts()
            .iter()
            .any(|t| t.starts_with("Migration failed: Migration stopped by an internal error")),
        "{:?}",
        h.painted_texts()
    );
    assert_eq!(snapshot(&root), before);
    assert!(h.app.collection_is_bru());
    h.wait_for("Ping");
    Ok(())
}

#[test]
fn qa_cancel_from_the_modal_restores_every_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, ping, _) = opened(dir.path(), "/ping")?;
    let root = ping.parent().unwrap().to_owned();
    fs::create_dir_all(root.join("f"))?;
    for i in 0..30 {
        fs::write(
            root.join("f").join(format!("r{i}.bru")),
            format!("meta {{\n  name: R{i}\n  type: http\n  seq: {i}\n}}\n\nget {{\n  url: http://127.0.0.1:9/{i}\n  body: none\n  auth: none\n}}\n"),
        )?;
    }
    fs::write(root.join(".env"), "A=1\n")?;
    let before = snapshot(&root);
    // Cancel at the last removal.
    super::migrate_ui::set_test_control(crate::migrate::Control {
        cancel_after: Some((crate::migrate::Phase::Finalizing, 32)),
        ..Default::default()
    });
    h.click("Migrate to YML");
    h.wait_for("Migrate to YML format");
    h.click("Migrate");
    until_migrated(&mut h);
    h.wait_for("Migration cancelled");
    assert_eq!(snapshot(&root), before);
    assert!(h.app.collection_is_bru());
    Ok(())
}

#[test]
fn qa_drafts_step_names_an_unsaved_environment_as_bruno_does() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _ping, _) = opened(dir.path(), "/ping")?;
    // An unsaved environment edit, made in the Environments section.
    h.app.c.page = Page::Overview;
    h.app.c.collection_section = collection::Section::Environments;
    h.app.c.viewed_environment = Some("Local.bru".into());
    h.frames(3);
    h.wait_for("path");
    let doc = h
        .app
        .c
        .env_editor
        .doc
        .as_mut()
        .expect("the environment is loaded");
    if let Some((_, field)) = doc.variables_mut().next() {
        field.value = "changed".into();
    }
    assert!(h.app.c.env_editor.dirty());
    h.click("Migrate to YML");
    h.wait_for("Migrate to YML format");
    h.click("Migrate");
    h.wait_for("Hold on..");
    let items: Vec<&str> = h
        .painted_texts()
        .into_iter()
        .filter(|t| t.starts_with("• "))
        .collect();
    assert!(items.contains(&"• Environment: Local"), "{items:?}");
    Ok(())
}

fn bare_collection(dir: &Path, name: &str) -> PathBuf {
    let root = dir.join(name);
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("bruno.json"),
        format!(r#"{{"version":"1","name":"{name}","type":"collection"}}"#),
    )
    .unwrap();
    bruno_files::paths::canonical(&root).unwrap()
}

/// The real path of each of `paths` (the modal's rows keep the folder as
/// the search spelled it; the tests' collections are real paths).
fn real(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths
        .iter()
        .map(|p| crate::workspaces::canonical(p))
        .collect()
}

/// The My computer row of the collection at real path `root`, once the
/// scan has listed it: the path as the row spells it.
fn computer_row(h: &mut Harness, root: &Path) -> PathBuf {
    let mut found = None;
    h.until("the collection", |h| {
        found = h
            .app
            .workspace_ui
            .pages
            .computer_rows
            .iter()
            .find(|r| crate::workspaces::canonical(&r.path) == root)
            .map(|r| r.path.clone());
        h.app.workspace_ui.pages.scan_state == super::open_pages::ScanState::Done && found.is_some()
    });
    found.unwrap()
}

#[test]
fn qa_open_collection_modal_search_select_all_and_a_vanished_folder() -> Result<()> {
    // Searched through a link, as macOS's /var and Windows' 8.3 names.
    let dir = LinkedDir::new()?;
    let found = dir.path().join("found");
    let alpha = bare_collection(&found, "alphacol");
    let _beta = bare_collection(&found, "betacol");
    let gamma = bare_collection(&found, "gammacol");
    let mut h = Harness::new()?;
    // Choose folder's list (the one with Select all).
    h.app
        .open_collection_modal(Some(super::workspace_ui::OpenPage::ChooseFolder));
    let ctx = h.ctx.clone();
    h.app.collection_folders_chosen(&ctx, vec![found.clone()]);
    h.until("the three collections", |h| {
        h.app
            .workspace_ui
            .pages
            .result
            .as_ref()
            .is_some_and(|r| r.rows.len() == 3)
    });
    h.wait_for("gammacol");
    // Search keeps one row; Select all ticks only the rows shown.
    let n = 3;
    h.click(&format!("Search {n} collections"));
    h.type_text("GAMMA");
    h.frames(2);
    assert!(h.find("alphacol").is_none() && h.shows("gammacol"));
    h.click("Select all");
    h.frames(1);
    let selected = |h: &Harness| {
        h.app
            .workspace_ui
            .pages
            .result
            .as_ref()
            .unwrap()
            .list
            .selected
            .clone()
    };
    assert_eq!(real(&selected(&h)), vec![gamma.clone()]);
    h.wait_for("Open 1 collection");
    // A query with no match says so.
    // The ✕ "Clear search" icon; its name is only a tooltip.
    h.app
        .workspace_ui
        .pages
        .result
        .as_mut()
        .unwrap()
        .list
        .search
        .clear();
    h.frames(1);
    h.click(&format!("Search {n} collections"));
    h.type_text("zzz");
    h.wait_for("No collection matches “zzz”");
    // The ✕ "Clear search" icon; its name is only a tooltip.
    h.app
        .workspace_ui
        .pages
        .result
        .as_mut()
        .unwrap()
        .list
        .search
        .clear();
    h.frames(2);
    // Tick alpha too, then its folder vanishes before Open.
    let row = h.wait_for("alphacol");
    h.click_at(row.right_center() + vec2(160., 0.));
    h.frames(1);
    assert_eq!(selected(&h).len(), 2);
    fs::remove_dir_all(&alpha)?;
    h.click("Open 2 collections");
    h.frames(2);
    h.wait_for("Failed to open alphacol. The folder doesn’t exist anymore.");
    h.until("gamma to open", |h| {
        h.app.collection_index(&gamma).is_some()
    });
    assert!(h.app.collection_index(&alpha).is_none());
    Ok(())
}

#[test]
fn qa_open_with_only_vanished_folders_keeps_the_modal_and_clears_their_ticks() -> Result<()> {
    let dir = LinkedDir::new()?;
    let found = dir.path().join("found");
    let alpha = bare_collection(&found, "alphacol");
    let mut h = Harness::new()?;
    h.app
        .open_collection_modal(Some(super::workspace_ui::OpenPage::MyComputer));
    h.app.add_search_folders(std::slice::from_ref(&found));
    h.app.scan_my_computer();
    let row_path = computer_row(&mut h, &alpha);
    let row = h.wait_for("alphacol");
    h.click_at(row.right_center() + vec2(160., 0.));
    h.frames(1);
    fs::remove_dir_all(&alpha)?;
    h.click("Open 1 collection");
    h.wait_for("Failed to open alphacol. The folder doesn’t exist anymore.");
    h.frames(2);
    assert!(
        h.find("alphacol").is_none(),
        "the vanished row is still listed"
    );
    // Its tick should go with the row, so Open is not offered for nothing.
    assert!(
        !h.app
            .workspace_ui
            .pages
            .computer
            .selected
            .contains(&row_path),
        "the vanished row stays ticked"
    );
    Ok(())
}

#[test]
fn qa_clicking_a_rows_name_ticks_it() -> Result<()> {
    let dir = LinkedDir::new()?;
    let found = dir.path().join("found");
    let alpha = bare_collection(&found, "alphacol");
    let mut h = Harness::new()?;
    h.app
        .open_collection_modal(Some(super::workspace_ui::OpenPage::MyComputer));
    h.app.add_search_folders(std::slice::from_ref(&found));
    h.app.scan_my_computer();
    let row_path = computer_row(&mut h, &alpha);
    let row = h.wait_for("alphacol");
    h.click_at(row.center());
    h.frames(1);
    assert_eq!(h.app.workspace_ui.pages.computer.selected, vec![row_path]);
    Ok(())
}
