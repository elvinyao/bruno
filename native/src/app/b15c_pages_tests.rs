//! B15c: the Open collection modal's Choose folder search, My computer
//! and Locations, through the app.
use super::open_pages::ScanState;
use super::workspace_files::NoteAction;
use super::workspace_ui::OpenPage;
use super::*;
use std::{fs, time::Duration};

fn app(ctx: &egui::Context) -> Result<App> {
    crate::theme::install(ctx);
    App::new(ctx)
}

fn bru(parent: &Path, folder: &str, name: &str) -> PathBuf {
    let root = parent.join(folder);
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("bruno.json"),
        format!(r#"{{"version":"1","name":"{name}","type":"collection"}}"#),
    )
    .unwrap();
    bruno_files::paths::canonical(&root).unwrap()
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

fn frame_with(app: &mut App, ctx: &egui::Context, dropped: Vec<PathBuf>) -> String {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240., 810.))),
        dropped_files: dropped
            .into_iter()
            .map(|path| egui::DroppedFile {
                path: Some(path),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |_| {});
        app.open_modal(ctx);
    });
    painted(&output)
}

fn frame(app: &mut App, ctx: &egui::Context) -> String {
    frame_with(app, ctx, vec![])
}

/// Frames until `done`, then one more to draw the result.
fn settle(app: &mut App, ctx: &egui::Context, mut done: impl FnMut(&App) -> bool) -> String {
    let start = std::time::Instant::now();
    while !done(app) {
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(10)),
            "timed out"
        );
        frame(app, ctx);
        app.receive(ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    frame(app, ctx);
    frame(app, ctx)
}

#[test]
fn the_choose_folder_page_shows_bruno_s_drop_zone() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.open_collection_modal(Some(OpenPage::ChooseFolder));
    frame(&mut app, &ctx);
    let text = frame(&mut app, &ctx);
    for label in [
        "Choose folder",
        "Collections from any folder you pick or drop here",
        "Drop Bruno collection folders here",
        "choose folders",
        "Bruno Collection folder has opencollection.yml or bruno.json at the root",
        "Sources",
        "My computer",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    Ok(())
}

#[test]
fn a_dropped_folder_is_searched_and_its_collections_listed() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let base = bruno_files::paths::canonical(dir.path())?;
    let a = bru(&base.join("group"), "a", "Alpha");
    let b = bru(&base.join("group/x"), "b", "Beta 東京");
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.open_collection_modal(Some(OpenPage::Recents));
    frame_with(&mut app, &ctx, vec![base.join("group")]);
    assert_eq!(app.workspace_ui.open_page, OpenPage::ChooseFolder);
    let text = settle(&mut app, &ctx, |app| {
        app.workspace_ui.pages.search.is_none()
    });
    for label in [
        "Selected folder",
        "2 collections found in",
        "Show this folder in My computer every time?",
        "Add to search locations",
        "Search 2 collections",
        "Select all",
        "Alpha",
        "Beta 東京",
        "Open 0 collections",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // Ticking and opening.
    let result = app.workspace_ui.pages.result.as_mut().unwrap();
    result.list.selected = vec![a.clone(), b.clone()];
    assert!(frame(&mut app, &ctx).contains("Open 2 collections"));
    app.open_from_modal(&ctx, vec![a.clone(), b.clone()]);
    assert!(app.toasts.contains("Collections added to workspace"));
    assert!(!app.workspace_ui.open_modal);
    Ok(())
}

#[test]
fn a_dropped_collection_opens_and_an_empty_folder_gets_a_note() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let base = bruno_files::paths::canonical(dir.path())?;
    let api = bru(&base, "api", "API");
    let empty = base.join("empty");
    fs::create_dir(&empty)?;
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.open_collection_modal(Some(OpenPage::ChooseFolder));
    frame_with(&mut app, &ctx, vec![empty.clone()]);
    let text = settle(&mut app, &ctx, |app| {
        app.workspace_ui.pages.search.is_none()
    });
    assert!(text.contains("empty isn’t a Bruno collection."), "{text}");
    assert!(app.workspace_ui.open_note.as_ref().unwrap().danger);
    frame_with(&mut app, &ctx, vec![api.clone()]);
    settle(&mut app, &ctx, |app| {
        app.workspace_ui.pages.search.is_none() && !app.workspace_ui.open_modal
    });
    assert!(app.collections.iter().any(|o| o.root == api));
    Ok(())
}

#[test]
fn a_running_search_can_be_cancelled() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.open_collection_modal(Some(OpenPage::ChooseFolder));
    // A search that runs until it is cancelled.
    let running = super::open_pages::Running::spawn(|cancel| {
        while !cancel.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(2));
        }
        None::<crate::foldersearch::Found>
    });
    let cancel = running.cancel.clone();
    app.workspace_ui.pages.search = Some(running);
    app.workspace_ui.pages.search_label = "2 folders".into();
    frame(&mut app, &ctx);
    let text = frame(&mut app, &ctx);
    assert!(
        text.contains("Looking for collections in 2 folders…"),
        "{text}"
    );
    assert!(text.contains("Cancel"), "{text}");
    // Another page or closing the modal stops it.
    app.open_collection_modal(Some(OpenPage::Recents));
    assert!(app.workspace_ui.pages.search.is_none());
    assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
    app.close_open_modal();
    assert!(!app.workspace_ui.open_modal);
    Ok(())
}

#[test]
fn my_computer_scans_the_default_and_workspace_folders() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let base = bruno_files::paths::canonical(dir.path())?;
    let default = base.join("default");
    let found = bru(&default, "found", "Found");
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.prefs.app.general.default_location = default.to_string_lossy().into_owned();
    fs::create_dir_all(&app.default_workspace)?;
    app.open_collection_modal(Some(OpenPage::MyComputer));
    assert_eq!(app.workspace_ui.pages.scan_state, ScanState::Scanning);
    let text = settle(&mut app, &ctx, |app| {
        app.workspace_ui.pages.scan_state == ScanState::Done
    });
    for label in [
        "My computer",
        "Collections found in 2 locations ·",
        "Manage",
        "Showing collections from default and workspace folders",
        "Add more folders to find other collections on this computer.",
        "Manage locations",
        "Search 1 collection",
        "Found",
        "Modified",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    assert_eq!(app.workspace_ui.pages.computer_rows[0].path, found);
    // The Locations page lists them with their state.
    app.open_collection_modal(Some(OpenPage::Locations));
    let text = frame(&mut app, &ctx);
    for label in [
        "Locations",
        "Search locations",
        "Folders Bruno searches for collections.",
        "Default collection location",
        "All open workspace folders",
        "1 found",
        "+ Add folder",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // A folder of the user's own, then removed again.
    let mine = base.join("mine");
    bru(&mine, "m", "Mine");
    app.add_search_folders(std::slice::from_ref(&mine));
    assert_eq!(
        app.prefs.app.open_collection.search_folders,
        vec![mine.to_string_lossy().into_owned()]
    );
    settle(&mut app, &ctx, |app| {
        app.workspace_ui.pages.scan_state == ScanState::Done
    });
    assert_eq!(app.workspace_ui.pages.computer_rows.len(), 2);
    app.open_collection_modal(Some(OpenPage::Locations));
    let text = frame(&mut app, &ctx);
    assert!(text.contains("mine"), "{text}");
    app.remove_search_folder(&mine);
    assert!(app.prefs.app.open_collection.search_folders.is_empty());
    // Dismissing the banner sticks.
    app.prefs.app.open_collection.my_computer_banner_dismissed = true;
    settle(&mut app, &ctx, |app| {
        app.workspace_ui.pages.scan_state == ScanState::Done
    });
    app.open_collection_modal(Some(OpenPage::MyComputer));
    let text = frame(&mut app, &ctx);
    assert!(!text.contains("Showing collections from default"), "{text}");
    Ok(())
}

#[test]
fn my_computer_s_empty_state() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.prefs.app.general.default_location = dir.path().to_string_lossy().into_owned();
    fs::create_dir_all(&app.default_workspace)?;
    app.open_collection_modal(Some(OpenPage::MyComputer));
    let text = settle(&mut app, &ctx, |app| {
        app.workspace_ui.pages.scan_state == ScanState::Done
    });
    for label in [
        "No collections found on this computer",
        "Bruno searched 2 locations. Open a collection folder from anywhere, or add more places to search.",
        "Open a collection folder…",
        "Manage search locations",
        "Have a .yml, .zip or a Postman export?",
        "Import it",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    Ok(())
}

#[test]
fn adding_a_found_list_s_folders_to_the_search() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let base = bruno_files::paths::canonical(dir.path())?;
    bru(&base.join("group"), "a", "A");
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.start_folder_search(&ctx, vec![base.join("group")], 0);
    settle(&mut app, &ctx, |app| {
        app.workspace_ui.pages.search.is_none()
    });
    let folders = app
        .workspace_ui
        .open_note
        .as_ref()
        .unwrap()
        .add_folders
        .clone();
    assert_eq!(folders, vec![base.join("group")]);
    app.note_action(&ctx, NoteAction::AddToSearch(folders));
    assert_eq!(
        app.prefs.app.open_collection.search_folders,
        vec![base.join("group").to_string_lossy().into_owned()]
    );
    let text = frame(&mut app, &ctx);
    assert!(
        text.contains("Bruno now also searches group. Its collections show up in My computer too."),
        "{text}"
    );
    assert!(!text.contains("Add to search locations"), "{text}");
    Ok(())
}
