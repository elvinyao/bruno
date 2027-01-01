//! B22 through the real frame: Migrate to YML, API Specs.
use super::smoke_tests::{
    find_in, long_folder, open_request, opened, type_into_url, Harness, LinkedDir,
};
use super::*;
use std::fs;

/// Run frames until the migration has ended and the collection is read
/// again.
fn until_migrated(h: &mut Harness) {
    h.until("the migration and the reload", |h| {
        h.app.migration.is_none() && h.app.c.scan.is_none() && h.app.c.root.is_some()
    });
    h.frames(3);
}

#[test]
fn smoke_migrate_to_yml_saves_the_draft_and_converts_every_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    let root = path.parent().unwrap().to_owned();
    open_request(&mut h, &path);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    type_into_url(&mut h, &url, "?q=1");
    assert!(h.app.c.tabs[h.app.c.active].dirty);
    // The header's pill opens the modal.
    h.click("Migrate to YML");
    h.wait_for("Migrate to YML format");
    assert!(h.shows("What will happen:"));
    assert!(h.find("Export Collection").is_some());
    h.click("Migrate");
    // The unsaved request holds it back until it is saved or discarded.
    h.wait_for("Hold on..");
    assert!(h.shows("Request: ping.bru"), "{:?}", h.painted_texts());
    assert!(h.find("Discard All").is_some());
    h.click("Save and Migrate");
    until_migrated(&mut h);
    assert!(!root.join("ping.bru").exists());
    assert!(!root.join("bruno.json").exists());
    assert!(root.join("opencollection.yml").is_file());
    assert!(root.join("environments").join("Local.yml").is_file());
    let yml = fs::read_to_string(root.join("ping.yml"))?;
    assert!(yml.contains("/ping?q=1"), "{yml}");
    // It reloads as a YML collection, on its Overview, its tab open again
    // at the new file (the tabPathMap) and none at an old one.
    assert!(h.app.c.page == Page::Overview);
    let yml_path = root.join("ping.yml");
    assert!(
        h.app
            .c
            .tabs
            .iter()
            .any(|t| t.path() == Some(yml_path.as_path())),
        "the tab follows the file"
    );
    assert!(h.app.c.tabs.iter().all(|t| t
        .path()
        .is_none_or(|p| p.extension().is_some_and(|e| e == "yml"))));
    h.wait_for("Collection migrated to YML format successfully");
    assert!(h.find("Migrate to YML").is_none());
    assert!(!h.app.collection_is_bru());
    h.wait_for("Ping");
    Ok(())
}

#[test]
fn smoke_migrate_discard_all_drops_the_draft() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    let root = path.parent().unwrap().to_owned();
    open_request(&mut h, &path);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    type_into_url(&mut h, &url, "?q=1");
    h.click("Migrate to YML");
    h.click("Migrate");
    h.wait_for("Hold on..");
    // Back returns to the first step.
    h.click("Back");
    h.wait_for("What will happen:");
    h.click("Migrate");
    h.click("Discard All");
    until_migrated(&mut h);
    let yml = fs::read_to_string(root.join("ping.yml"))?;
    assert!(!yml.contains("?q=1"), "{yml}");
    Ok(())
}

#[test]
fn smoke_a_cancelled_migration_leaves_the_bru_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    // A location as long as macOS's and Windows' temporary paths wraps,
    // and the Overview's last section is below the fold.
    let (mut h, path, _) = opened(&long_folder(dir.path())?, "/ping")?;
    let root = path.parent().unwrap().to_owned();
    let before = fs::read(&path)?;
    super::migrate_ui::set_test_control(crate::migrate::Control {
        cancel_after: Some((crate::migrate::Phase::Finalizing, 1)),
        ..Default::default()
    });
    // The Overview's Convert to YML opens the same modal.
    h.app.c.page = Page::Overview;
    h.wait_for("Migrate to YML file format");
    let convert = h.scroll_to("Convert to YML", pos2(500., 500.));
    h.click_at(convert.center());
    h.click("Migrate");
    until_migrated(&mut h);
    h.wait_for("Migration cancelled");
    assert_eq!(fs::read(&path)?, before);
    assert!(root.join("bruno.json").is_file());
    assert!(!root.join("opencollection.yml").exists());
    assert!(!root.join("ping.yml").exists());
    assert!(h.app.collection_is_bru());
    h.wait_for("Ping");
    Ok(())
}

#[test]
fn smoke_the_migrate_pill_can_be_dismissed_and_the_modal_cancelled() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    let root = path.parent().unwrap().to_owned();
    h.click("Migrate to YML");
    h.wait_for("Migrate to YML format");
    h.click("Cancel");
    h.until("the modal to close", |h| h.app.migration.is_none());
    // The pill's ✕ hides it for this collection.
    let pill = h.wait_for("Migrate to YML");
    let x = find_in(&h, "✕", |r| (r.center().y - pill.center().y).abs() < 8.).unwrap();
    h.click_at(x.center());
    h.frames(2);
    assert!(h.find("Migrate to YML").is_none());
    assert!(h.app.prefs.migrate_pill_dismissed.contains(&root));
    Ok(())
}

const PETS: &str = "openapi: 3.0.0\ninfo:\n  title: Pets\n  version: 1.0.0\npaths:\n  /pets:\n    get:\n      summary: List pets\n      responses:\n        '200':\n          description: ok\n";

/// A harness in a workspace of its own (tests run side by side), with
/// its workspace.yml.
fn spec_harness() -> Result<(Harness, tempfile::TempDir)> {
    let mut h = Harness::new()?;
    let dir = tempfile::tempdir()?;
    let ws = crate::workspaces::canonical(dir.path()).join("ws");
    fs::create_dir_all(&ws)?;
    crate::workspaces::write(&ws, &crate::workspaces::Config::new("Specs"))?;
    h.app.workspace = ws;
    // The sidebar's API Specs section starts folded (Bruno's accordion).
    h.app.api_specs.collapsed = false;
    h.frames(2);
    h.until("the API specs to list", |h| h.app.api_specs.jobs == 0);
    h.wait_for("API Specs");
    Ok((h, dir))
}

/// The + of the API Specs header.
fn spec_plus(h: &mut Harness) -> Rect {
    let header = h.wait_for("API Specs");
    find_in(h, &super::smoke_tests::glyph(Icon::Plus), |r| {
        (r.center().y - header.center().y).abs() < 6.
    })
    .expect("the API Specs +")
}

#[test]
fn smoke_create_an_api_spec_edit_save_and_generate_a_collection() -> Result<()> {
    let (mut h, _ws) = spec_harness()?;
    assert!(h.shows("No API Specs found."));
    let plus = spec_plus(&mut h);
    h.click_at(plus.center());
    h.click("Create API Spec");
    h.wait_for("Blank Spec");
    // "Bruno Collection" needs an OpenAPI exporter (D45): not offered.
    assert!(h.find("Bruno Collection").is_none() && h.find("Spec URL").is_some());
    // The location fills in with the workspace's apispec folder.
    let apispec = h.app.workspace.join("apispec");
    h.until("the default location", |h| {
        h.shows(&apispec.display().to_string())
    });
    // Create with no name: the field says why.
    let create =
        |h: &Harness| find_in(h, "Create", |r| !super::smoke_tests::in_sidebar(r)).unwrap();
    let at = create(&h);
    h.click_at(at.center());
    h.wait_for("Name is required");
    // Type the name in the field under its label.
    let label = h.wait_for("Name");
    h.click_at(label.center() + vec2(40., 24.));
    h.type_text("pets");
    h.frames(1);
    let at = create(&h);
    h.click_at(at.center());
    let path = apispec.join("pets.yaml");
    h.until("the spec page", |h| {
        h.app.api_specs.page_shown() && h.app.api_specs.open.as_deref() == Some(path.as_path())
    });
    assert_eq!(fs::read_to_string(&path)?, "");
    h.wait_for("ApiSpec created");
    let ws = fs::read_to_string(h.app.workspace.join("workspace.yml"))?;
    assert!(ws.contains("path: \"apispec/pets.yaml\""), "{ws}");
    // The empty spec's preview message, then type the spec.
    h.wait_for("Unable to render preview: No API definition provided.");
    let pane = h.app.api_specs.files.contains_key(&path);
    assert!(pane);
    let editor = h
        .find("Unable to render preview: No API definition provided.")
        .unwrap();
    // The editor is the left half of the page.
    let at = pos2(editor.left() - 200., editor.top() + 10.);
    h.click_at(at);
    h.step(vec![egui::Event::Text(PETS.into())]);
    h.frames(2);
    assert!(
        h.app.api_specs.dirty(&path),
        "typing did not change the spec"
    );
    h.key(Key::S, super::smoke_tests::primary());
    h.until("the save", |_| {
        fs::read_to_string(&path).is_ok_and(|t| t == PETS)
    });
    h.wait_for("Saved API spec successfully!");
    assert!(!h.app.api_specs.dirty(&path));
    // The outline shows the operation.
    h.wait_for("/pets");
    assert!(h.shows("List pets"));
    // The row's menu: Generate Collection opens the import's location step.
    let row = find_in(&h, "pets", super::smoke_tests::in_sidebar).expect("the spec's row");
    h.hover(row.center());
    let dots = find_in(&h, &super::smoke_tests::glyph(Icon::Dots), |r| {
        (r.center().y - row.center().y).abs() < 6.
    })
    .expect("the row's menu button");
    h.click_at(dots.center());
    h.click("Generate Collection");
    h.until("the import location step", |h| {
        h.app.transfer.dialog_kind() == Some("location")
    });
    // A location typed through a link: the collection opens at its real
    // path (macOS's /var, Windows' 8.3 names).
    let target = LinkedDir::new()?;
    let location = h.app.transfer.location_for_test().unwrap();
    assert_eq!(location.name, "Pets");
    location.location = target.path().display().to_string();
    h.click("Import");
    let real = crate::workspaces::canonical(target.path());
    h.until("the generated collection", |h| {
        h.app.c.root.as_ref().is_some_and(|r| r.starts_with(&real)) && h.app.c.scan.is_none()
    });
    let root = h.app.c.root.clone().unwrap();
    assert!(root.join("opencollection.yml").is_file() || root.join("bruno.json").is_file());
    Ok(())
}

#[test]
fn smoke_api_spec_rename_clone_remove_and_unsaved_close() -> Result<()> {
    let (mut h, _ws) = spec_harness()?;
    let ws = h.app.workspace.clone();
    let location = crate::apispec::default_location(&ws, false, "")?;
    let path = crate::apispec::create(&ws, "pets.yaml", &location, PETS)?;
    h.app.api_specs.refresh(&h.ctx.clone(), &ws);
    h.until("the list", |h| h.app.api_specs.jobs == 0);
    let row = h.wait_for("Pets");
    // Rename from the row's context menu.
    h.click_with(row.center(), egui::PointerButton::Secondary);
    h.click("Rename");
    h.wait_for("Rename API Spec");
    let label = h.wait_for("Name");
    h.click_at(label.center() + vec2(40., 24.));
    h.key(Key::A, super::smoke_tests::primary());
    h.type_text("Animals");
    h.click("Rename");
    h.until("the rename", |h| {
        h.app.api_specs.specs.iter().any(|s| s.name == "Animals")
    });
    h.wait_for("API Spec renamed");
    // Clone it.
    let row = h.wait_for("Animals");
    h.click_with(row.center(), egui::PointerButton::Secondary);
    h.click("Clone");
    h.wait_for("Clone API Spec");
    h.until("the clone's location", |h| {
        matches!(&h.app.api_specs.dialog, Some(crate::apispec::ui::Dialog::Clone(f)) if !f.location.is_empty())
    });
    h.click("Clone");
    let copy = location.join("Animals copy.yaml");
    h.until("the clone", |h| {
        h.app.api_specs.specs.len() == 2 && copy.is_file()
    });
    assert_eq!(fs::read(&copy)?, fs::read(&path)?);
    // Open the first, edit it, and close: Hold on.. with Cancel keeps it.
    h.click("Animals");
    h.until("the page", |h| {
        h.app.api_specs.open.as_deref() == Some(path.as_path())
    });
    h.app.api_specs.files.get_mut(&path).unwrap().draft = Some(format!("{PETS}# more\n"));
    h.frames(2);
    h.app.api_specs.request_close();
    h.wait_for("Hold on..");
    assert!(h.shows("Don't Save"));
    h.click("Cancel");
    h.frames(2);
    assert!(h.app.api_specs.page_shown());
    // Remove the clone: its file stays.
    let clone_row = h.wait_for("Animals copy");
    h.click_with(clone_row.center(), egui::PointerButton::Secondary);
    h.click("Remove");
    h.wait_for("Remove API Spec");
    assert!(h.shows("The file stays on disk at the above location and can be opened again later."));
    h.click("Remove");
    h.until("the removal", |h| h.app.api_specs.specs.len() == 1);
    h.wait_for("API Spec removed from workspace");
    assert!(copy.is_file());
    // Don't Save drops the draft.
    h.app.api_specs.request_close();
    h.click("Don't Save");
    h.frames(2);
    assert!(!h.app.api_specs.page_shown());
    assert!(!h.app.api_specs.dirty(&path));
    assert_eq!(fs::read_to_string(&path)?, PETS);
    Ok(())
}

#[test]
fn the_collection_list_ticks_a_row_and_shift_ticks_a_range() {
    use super::open_pages::{ListRow, ListState};
    let rows: Vec<ListRow> = ["a", "b", "c", "d"]
        .iter()
        .map(|n| ListRow {
            path: PathBuf::from(n),
            name: (*n).into(),
            meta: String::new(),
        })
        .collect();
    let mut state = ListState::default();
    state.show_all_for_tests(&rows);
    state.toggle(&rows, Path::new("a"), false);
    assert_eq!(state.selected, vec![PathBuf::from("a")]);
    // Shift ticks from the last clicked row down to this one.
    state.toggle(&rows, Path::new("c"), true);
    assert_eq!(state.selected.len(), 3);
    // A plain click unticks again.
    state.toggle(&rows, Path::new("b"), false);
    assert!(!state.selected.contains(&PathBuf::from("b")));
}

#[test]
fn smoke_a_failed_discovery_offers_try_again() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    h.app
        .open_collection_modal(Some(super::workspace_ui::OpenPage::MyComputer));
    h.until("the scan", |h| {
        h.app.workspace_ui.pages.scan_state != super::open_pages::ScanState::Scanning
    });
    // As when the scan's thread fails.
    h.app.workspace_ui.pages.computer_rows.clear();
    h.app.workspace_ui.pages.scan_state = super::open_pages::ScanState::Failed;
    h.wait_for("Collection discovery isn’t available");
    h.click("Try again");
    h.until("the new scan to end", |h| {
        h.app.workspace_ui.pages.scan_state == super::open_pages::ScanState::Done
    });
    assert!(h.find("Collection discovery isn’t available").is_none());
    Ok(())
}

#[test]
fn smoke_generate_documentation_filters_with_the_tag_picker() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/ping")?;
    let root = path.parent().unwrap().to_owned();
    h.app.transfer.open_docs(
        &root,
        "Smoke",
        Vec::new(),
        vec!["smoke".into(), "slow".into()],
    );
    h.wait_for("Generate Documentation");
    h.click("▸ Advanced");
    h.click("Filter by Tags");
    h.wait_for("Include Tags");
    assert!(h.shows("Exclude Tags"));
    h.click("e.g. Production ready");
    h.type_text("smoke");
    h.key(Key::Enter, Modifiers::NONE);
    h.until("the include tag", |h| {
        h.app.transfer.docs_tags_for_test() == Some(("smoke", ""))
    });
    // An unknown tag is refused as in the Runner.
    h.click("e.g. Work in progress");
    h.type_text("nope");
    h.key(Key::Enter, Modifiers::NONE);
    h.wait_for("Tag does not exist");
    assert_eq!(h.app.transfer.docs_tags_for_test(), Some(("smoke", "")));
    Ok(())
}

fn found_collection(dir: &Path, name: &str) -> PathBuf {
    let root = dir.join(name);
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("bruno.json"),
        format!(r#"{{"version":"1","name":"{name}","type":"collection"}}"#),
    )
    .unwrap();
    bruno_files::paths::canonical(&root).unwrap()
}

#[test]
fn smoke_the_collection_list_moves_with_the_arrow_keys() -> Result<()> {
    let dir = LinkedDir::new()?;
    let found = dir.path().join("found");
    found_collection(&found, "alphacol");
    found_collection(&found, "betacol");
    let mut h = Harness::new()?;
    h.app
        .open_collection_modal(Some(super::workspace_ui::OpenPage::MyComputer));
    h.app.add_search_folders(std::slice::from_ref(&found));
    h.app.scan_my_computer();
    h.until("the two collections", |h| {
        h.app.workspace_ui.pages.scan_state == super::open_pages::ScanState::Done
            && h.app.workspace_ui.pages.computer_rows.len() == 2
    });
    h.wait_for("alphacol");
    h.wait_for("betacol");
    let rows: Vec<PathBuf> = h
        .app
        .workspace_ui
        .pages
        .computer_rows
        .iter()
        .map(|r| r.path.clone())
        .collect();
    let selected = |h: &Harness| h.app.workspace_ui.pages.computer.selected.clone();
    // The first row's checkbox has focus; Down moves to the second, Space
    // ticks it.
    h.app.workspace_ui.pages.computer.focus_for_tests(0);
    h.frames(2);
    h.key(Key::ArrowDown, Modifiers::NONE);
    h.frames(2);
    h.key(Key::Space, Modifiers::NONE);
    h.frames(1);
    assert_eq!(selected(&h), vec![rows[1].clone()]);
    // Up goes back; Down past the last row stays on it.
    h.key(Key::ArrowUp, Modifiers::NONE);
    h.frames(2);
    h.key(Key::Space, Modifiers::NONE);
    h.frames(1);
    assert_eq!(selected(&h).len(), 2);
    // Enter on a row's checkbox opens that collection, at its real path
    // (the rows keep the folder as the search spelled it).
    h.key(Key::Enter, Modifiers::NONE);
    let real = |row: &PathBuf| crate::workspaces::canonical(row);
    h.until("the first row to open", |h| {
        h.app.collection_index(&real(&rows[0])).is_some()
    });
    assert!(h.app.collection_index(&real(&rows[1])).is_none());
    Ok(())
}

#[test]
fn smoke_a_spec_edited_outside_shows_on_its_page() -> Result<()> {
    let (mut h, _ws) = spec_harness()?;
    let ws = h.app.workspace.clone();
    let loc = crate::apispec::default_location(&ws, false, "")?;
    let path = crate::apispec::create(&ws, "pets.yaml", &loc, "openapi: 3.0.0\ninfo:\n  title: Pets\n  version: 1.0.0\nservers:\n  - url: https://api.test/v1\npaths:\n  /pets:\n    get:\n      summary: List pets\n")?;
    h.app.api_specs.refresh(&h.ctx.clone(), &ws);
    h.until("the list", |h| {
        h.app.api_specs.jobs == 0 && !h.app.api_specs.specs.is_empty()
    });
    h.click("Pets");
    h.wait_for("https://api.test/v1");
    h.wait_for("List pets");
    fs::write(
        &path,
        "openapi: 3.0.0\ninfo:\n  title: Pets\n  version: 1.0.0\npaths:\n  /cats:\n    get:\n      summary: List cats\n",
    )?;
    // The window loses and gets focus back: the file is read again.
    h.app.api_specs.refresh(&h.ctx.clone(), &ws);
    h.wait_for("List cats");
    assert!(h.find("List pets").is_none());
    assert!(!h.app.api_specs.dirty(&path));
    Ok(())
}
