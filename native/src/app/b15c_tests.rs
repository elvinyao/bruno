//! B15c: Create Collection, the sidebar's inline creator and their
//! entry points (welcome modal, start page, workspace overview).
use super::create_collection::CollectionForm;
use super::welcome::{Welcome, WelcomeAction};
use super::*;
use crate::workspaces as wsm;
use std::{fs, time::Duration};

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
    app.each_collection(|app| all &= app.c.scan.is_none() && app.c.root.is_some());
    all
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

fn screen(events: Vec<egui::Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240., 810.))),
        events,
        ..Default::default()
    }
}

/// Draw the sidebar, the start page or overview, and the dialogs.
fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> String {
    let output = ctx.run(screen(events), |ctx| {
        SidePanel::left("files").show(ctx, |ui| app.side(ui));
        CentralPanel::default().show(ctx, |ui| match app.workspace_ui.home {
            Some(home) => app.workspace_home(ui, home),
            None => app.start_page(ui),
        });
        app.create_collection_dialog(ctx);
    });
    painted(&output)
}

fn key(key: Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn the_dialog_shows_bruno_s_fields() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.prefs.app.general.default_location = "/data/bruno".into();
    app.open_create_collection("");
    let form = app.create_collection.clone().unwrap();
    assert_eq!(form.location, "/data/bruno");
    assert_eq!(form.format, crate::transfer::write::FileFormat::Yml);
    frame(&mut app, &ctx, vec![]);
    let text = frame(&mut app, &ctx, vec![]);
    for label in [
        "Create Collection",
        "Name",
        "Location",
        "/data/bruno",
        "Browse",
        "Options",
        "Cancel",
        "Create",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // Folder Name only once there is a name; File Format only with the
    // advanced options.
    assert!(!text.contains("Folder Name") && !text.contains("File Format"));
    let form = app.create_collection.as_mut().unwrap();
    form.set_name("Orders: API");
    form.advanced = true;
    let text = frame(&mut app, &ctx, vec![]);
    for label in [
        "Folder Name",
        "Orders- API",
        "File Format",
        "OpenCollection (YAML)",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // The errors show once Create was pressed.
    let form = app.create_collection.as_mut().unwrap();
    form.set_name("");
    form.location.clear();
    assert_eq!(form.error("name"), None);
    form.touched = true;
    let text = frame(&mut app, &ctx, vec![]);
    assert!(text.contains("Collection name is required"), "{text}");
    assert!(text.contains("Location is required"), "{text}");
    Ok(())
}

#[test]
fn the_folder_name_follows_the_name_until_edited() {
    let mut form = CollectionForm::new("", "/x");
    assert_eq!(form.folder, "");
    form.set_name("A/B ");
    assert_eq!(form.folder, "A-B");
    form.toggle_editing();
    form.folder = "custom".into();
    form.set_name("Other");
    assert_eq!(form.folder, "custom");
    // Undo follows the name again.
    form.toggle_editing();
    assert_eq!(form.folder, "Other");
    let prefilled = CollectionForm::new("My API", "/x");
    assert_eq!(prefilled.folder, "My API");
    assert!(prefilled.focus);
}

#[test]
fn creating_opens_the_collection_and_records_it() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    let location = dir.path().to_string_lossy().into_owned();
    let root = app.create_collection_now(
        &ctx,
        "Orders API",
        "orders",
        &location,
        crate::transfer::write::FileFormat::Bru,
    )?;
    assert!(app.toasts.contains("Collection created!"));
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.c.root.as_deref(), Some(root.as_path()));
    assert_eq!(app.c.sidebar.tree.title, "Orders API");
    assert!(root.join("bruno.json").is_file() && root.join(".gitignore").is_file());
    assert!(app.prefs.recent_collections.iter().any(|r| r.path == root));
    // A taken, non-empty folder is numbered rather than reused.
    let again = app.create_collection_now(
        &ctx,
        "Orders API",
        "orders",
        &location,
        crate::transfer::write::FileFormat::Yml,
    )?;
    assert_eq!(again.file_name().unwrap(), "orders 1");
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.collections.len(), 2);
    Ok(())
}

#[test]
fn a_workspace_s_collections_go_into_its_collections_folder() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.prefs.app.general.default_location = "/data/bruno".into();
    assert_eq!(app.new_collection_location(), "/data/bruno");
    let ws = wsm::create("Team", "team", dir.path())?;
    app.open_workspace(&ctx, &ws)?;
    let ws = wsm::canonical(&ws);
    assert_eq!(
        app.new_collection_location(),
        ws.join("collections").to_string_lossy()
    );
    app.start_inline_create();
    assert_eq!(
        app.shell.creating.as_ref().map(|c| c.name.as_str()),
        Some("Untitled Collection")
    );
    app.inline_create(&ctx, "Billing", false);
    assert!(app.shell.creating.is_none());
    pump(&mut app, &ctx, scanned);
    let root = ws.join("collections").join("Billing");
    assert!(root.join("opencollection.yml").is_file());
    assert_eq!(app.c.root.as_deref(), Some(root.as_path()));
    app.store();
    let listed: Vec<String> = wsm::read(&ws)?
        .collections
        .iter()
        .filter_map(|e| e.path.clone())
        .collect();
    assert_eq!(listed, vec!["collections/Billing".to_owned()]);
    Ok(())
}

#[test]
fn the_inline_creator_names_reports_and_cancels() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    // No default location: Bruno's toast, and the creator goes away.
    app.prefs.app.general.default_location.clear();
    app.hide_sidebar = true;
    app.start_inline_create();
    assert!(!app.hide_sidebar);
    assert_eq!(
        app.shell.creating.as_ref().unwrap().name,
        "Untitled Collection"
    );
    app.inline_create(&ctx, "API", false);
    assert!(app
        .toasts
        .contains("Please set a default location in Preferences > General"));
    assert!(app.shell.creating.is_none());
    // A taken name starts numbered.
    app.prefs.app.general.default_location = dir.path().to_string_lossy().into_owned();
    fs::create_dir(dir.path().join("Untitled Collection"))?;
    app.start_inline_create();
    assert_eq!(
        app.shell.creating.as_ref().unwrap().name,
        "Untitled Collection - 1"
    );
    // An empty name is an error that keeps the box; from a click
    // elsewhere it only closes it.
    app.inline_create(&ctx, " ", false);
    assert!(app.toasts.contains("Collection name is required"));
    assert!(app.shell.creating.is_some());
    app.inline_create(&ctx, "", true);
    assert!(app.shell.creating.is_none());
    // A name that is not a valid file name.
    app.start_inline_create();
    app.inline_create(&ctx, "a:b", false);
    assert!(app.shell.creating.is_some());
    assert!(!dir.path().join("a-b").exists());
    // Advanced options hand the name to the dialog.
    frame(&mut app, &ctx, vec![]);
    app.open_create_collection("Typed so far");
    assert!(app.shell.creating.is_none());
    assert_eq!(app.create_collection.as_ref().unwrap().name, "Typed so far");
    Ok(())
}

#[test]
fn the_sidebar_offers_new_collection_and_the_empty_state() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    frame(&mut app, &ctx, vec![]);
    let text = frame(&mut app, &ctx, vec![]);
    for label in ["No collections found.", "Create", "Open", "Collection."] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // The inline creator replaces the empty state, its name selected.
    app.prefs.app.general.default_location = std::env::temp_dir().to_string_lossy().into_owned();
    app.shell.start_create("Untitled Collection".into());
    frame(&mut app, &ctx, vec![]);
    let text = frame(&mut app, &ctx, vec![]);
    assert!(text.contains("Untitled Collection"), "{text}");
    assert!(!text.contains("No collections found."), "{text}");
    let id = Id::new("inline-collection-input");
    assert!(ctx.memory(|m| m.has_focus(id)));
    let state = egui::TextEdit::load_state(&ctx, id).unwrap();
    let range = state.cursor.char_range().unwrap();
    assert_eq!(
        (
            range.primary.index.min(range.secondary.index),
            range.primary.index.max(range.secondary.index)
        ),
        (0, "Untitled Collection".chars().count())
    );
    // Escape cancels without creating anything.
    frame(&mut app, &ctx, vec![key(Key::Escape)]);
    frame(&mut app, &ctx, vec![]);
    assert!(app.shell.creating.is_none());
    assert!(app.collections.is_empty());
    Ok(())
}

#[test]
fn enter_in_the_inline_creator_creates() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.prefs.app.general.default_location = dir.path().to_string_lossy().into_owned();
    app.start_inline_create();
    frame(&mut app, &ctx, vec![]);
    frame(&mut app, &ctx, vec![egui::Event::Text("Pets 東京".into())]);
    frame(&mut app, &ctx, vec![key(Key::Enter)]);
    frame(&mut app, &ctx, vec![]);
    assert!(app.shell.creating.is_none());
    pump(&mut app, &ctx, scanned);
    let root = bruno_files::paths::canonical(dir.path())?.join("Pets 東京");
    assert_eq!(app.c.root.as_deref(), Some(root.as_path()));
    assert_eq!(app.c.sidebar.tree.title, "Pets 東京");
    Ok(())
}

#[test]
fn entry_points_reach_the_creators() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    // The welcome modal's card opens the dialog.
    app.workspace_ui.welcome = Some(Welcome::new(""));
    app.dismiss_welcome(WelcomeAction::Create);
    assert!(app.create_collection.is_some());
    app.create_collection = None;
    // The start page's "Or create new" row has a collection button.
    frame(&mut app, &ctx, vec![]);
    let text = frame(&mut app, &ctx, vec![]);
    assert!(text.contains("Collection"), "{text}");
    // The overview's Quick Actions start with Create Collection.
    app.workspace_ui.home = Some(super::workspace_ui::Home::Overview);
    frame(&mut app, &ctx, vec![]);
    let text = frame(&mut app, &ctx, vec![]);
    let quick = text.find("Quick Actions").expect("quick actions");
    let create = text.find("Create Collection").expect("create");
    let open = text.find("Open Collection").expect("open");
    assert!(quick < create && create < open, "{text}");
    Ok(())
}

#[test]
fn the_install_packages_dialog_waits_for_the_user() -> Result<()> {
    use super::install_packages::PackageDialog;
    let dir = tempfile::tempdir()?;
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    let report = serde_json::json!({
        "needsInstall": ["left-pad", "uuid"],
        "unsupported": ["postman-collection"],
        "devMode": [],
        "hasAny": true
    });
    let dialog = PackageDialog::for_import(&report, dir.path()).expect("actionable");
    assert_eq!(dialog.confirm_label(), "Install 2 packages");
    assert!(!dialog.dismisses() && dialog.shows_skip());
    app.package_report = Some(dialog);
    let draw = |app: &mut App| {
        let mut run = || {
            ctx.run(screen(vec![]), |ctx| {
                CentralPanel::default().show(ctx, |_| {});
                app.package_dialog(ctx);
            })
        };
        run();
        painted(&run())
    };
    let text = draw(&mut app);
    for label in [
        "Install packages",
        "Packages used in scripts",
        "These npm packages are referenced by scripts in your imported collection but aren't installed in this collection's folder.",
        "left-pad",
        "Or install manually",
        "npm install --save left-pad uuid",
        "Not supported in Bruno",
        "Postman-specific packages without a Bruno equivalent. Scripts that call these will fail at runtime.",
        "postman-collection",
        "Install 2 packages",
        "Skip",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // Drawing never starts an install on its own.
    assert!(app.package_report.as_ref().unwrap().installing.is_none());
    assert!(!dir.path().join("node_modules").exists());
    // Only "Developer Mode" libraries: Done closes, no Skip.
    let dev = PackageDialog::for_import(&serde_json::json!({"devMode": ["fs"]}), dir.path())
        .expect("actionable");
    assert_eq!(dev.confirm_label(), "Done");
    assert!(dev.dismisses() && !dev.shows_skip());
    app.package_report = Some(dev);
    let text = draw(&mut app);
    assert!(
        text.contains("Scripts use libraries that need Developer Mode")
            && text.contains("Your imported scripts call `fs`, which need Developer Mode to run."),
        "{text}"
    );
    // A report with nothing to do shows no dialog.
    assert!(
        PackageDialog::for_import(&serde_json::json!({"safeMode": ["moment"]}), dir.path())
            .is_none()
    );
    Ok(())
}
