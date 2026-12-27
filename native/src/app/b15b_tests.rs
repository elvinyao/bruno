//! B15b: workspace Docs, Export / Import, Delete to the trash, Move into
//! Workspace, Delete collection and the Import collection hand-over.
#[cfg(unix)]
use super::workspace_files::Deleted;
use super::workspace_files::{confirmed, WsAction};
use super::workspace_ui::{Home, WsDialog};
use super::*;
use crate::{workspaces as wsm, wsops};
use std::{fs, time::Duration};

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
    app.each_collection(|app| all &= app.c.scan.is_none() && app.c.root.is_some());
    all
}

fn workspace(parent: &Path, folder: &str, title: &str, names: &[&str]) -> Result<PathBuf> {
    let ws = parent.join(folder);
    fs::create_dir_all(ws.join("collections"))?;
    let mut config = wsm::Config::new(title);
    for name in names {
        collection(&ws.join("collections"), name)?;
        config.collections.push(wsm::Entry {
            name: Some((*name).into()),
            path: Some(format!("collections/{name}")),
            remote: None,
        });
    }
    fs::write(ws.join(wsm::FILE), config.generate())?;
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

fn frame_with(app: &mut App, ctx: &egui::Context, input: RawInput) -> String {
    let mut run = |input: RawInput| {
        ctx.run(input, |ctx| {
            SidePanel::left("files").show(ctx, |ui| app.side(ui));
            CentralPanel::default().show(ctx, |ui| {
                if let Some(home) = app.workspace_ui.home {
                    app.workspace_home(ui, home);
                } else {
                    app.collection_bar(ui);
                    app.strip(ui);
                    app.content(ui);
                }
            });
            app.workspace_dialogs(ctx);
        })
    };
    run(input.clone());
    painted(&run(RawInput {
        dropped_files: Vec::new(),
        ..input
    }))
}

fn frame(app: &mut App, ctx: &egui::Context) -> String {
    frame_with(app, ctx, screen())
}

fn screen() -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240., 810.))),
        ..Default::default()
    }
}

/// A trash of the test's own for this thread; the real one is never used.
fn test_trash(dir: &Path) -> PathBuf {
    let trash = dir.join("Trash");
    wsops::TEST_TRASH.with(|t| *t.borrow_mut() = Some(trash.clone()));
    trash
}

#[test]
fn workspace_docs_show_edit_save_and_discard() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = workspace(dir.path(), "team", "Team", &["api"])?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    app.workspace_ui.home = Some(Home::Overview);
    let text = frame(&mut app, &ctx);
    for label in [
        "Documentation",
        "Add documentation to help your team work smoothly.",
        "You can include:",
        "• Project overview",
        "• Setup instructions",
        "• Key workflows",
        "• Resources & FAQs",
        "+ Add Documentation",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // Edit, discard: the file is untouched.
    let before = fs::read(ws.join(wsm::FILE))?;
    app.workspace_ui.docs = Some(super::workspace_ui::DocsDraft {
        workspace: ws.clone(),
        text: "throwaway".into(),
    });
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Save"), "{text}");
    app.workspace_ui.docs = None;
    assert_eq!(fs::read(ws.join(wsm::FILE))?, before);
    // Edit and save CJK Markdown: written, shown, entries kept.
    app.workspace_ui.docs = Some(super::workspace_ui::DocsDraft {
        workspace: ws.clone(),
        text: "# 開発メモ\n\n手順は **こちら**".into(),
    });
    app.save_workspace_docs()?;
    assert!(app.workspace_ui.docs.is_none());
    let config = wsm::read(&ws)?;
    assert_eq!(config.docs, "# 開発メモ\n\n手順は **こちら**");
    assert_eq!(listed(&ws), ["collections/api"]);
    let text = frame(&mut app, &ctx);
    assert!(text.contains("開発メモ"), "{text}");
    assert!(!text.contains("+ Add Documentation"), "{text}");
    // A draft of another workspace is dropped when this one shows.
    app.workspace_ui.docs = Some(super::workspace_ui::DocsDraft {
        workspace: dir.path().join("other"),
        text: "x".into(),
    });
    frame(&mut app, &ctx);
    assert!(app.workspace_ui.docs.is_none());
    Ok(())
}

#[test]
fn export_and_import_a_workspace_through_the_app() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = workspace(dir.path(), "team", "Team 团队", &["api", "auth"])?;
    fs::write(ws.join("collections/api/.env"), "TOKEN=secret")?;
    let mut app = app(&ctx)?;
    let zip = dir.path().join("team.zip");
    workspace_files::export_workspace_to(&ws, &zip)?;
    let dest = dir.path().join("dest");
    fs::create_dir(&dest)?;
    let imported = app.import_workspace(&ctx, &zip, &dest)?;
    pump(&mut app, &ctx, scanned);
    assert_eq!(
        imported,
        bruno_files::paths::canonical(&dest.join("Team 团队"))?
    );
    assert_eq!(app.workspace, imported);
    assert!(app
        .prefs
        .workspaces
        .last_opened_workspaces
        .contains(&imported));
    assert_eq!(
        roots(&app),
        [
            imported.join("collections/api"),
            imported.join("collections/auth")
        ]
    );
    // D14: the .env file did not travel.
    assert!(!imported.join("collections/api/.env").exists());
    // The dialog's labels.
    app.open_import_workspace(None);
    let text = frame(&mut app, &ctx);
    for label in [
        "Import Workspace",
        "Workspace File",
        "Drop workspace zip file here or ",
        "choose a file",
        "Supports exported Bruno workspace zip files",
        "Extract Location",
        "Browse",
        "Import",
        "Cancel",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // A dropped ZIP becomes the file; anything else is refused.
    let mut input = screen();
    input.dropped_files.push(egui::DroppedFile {
        path: Some(dir.path().join("notes.txt")),
        ..Default::default()
    });
    frame_with(&mut app, &ctx, input);
    assert!(matches!(
        &app.workspace_ui.dialog,
        Some(WsDialog::Import { file: None, .. })
    ));
    let mut input = screen();
    input.dropped_files.push(egui::DroppedFile {
        path: Some(zip.clone()),
        ..Default::default()
    });
    let text = frame_with(&mut app, &ctx, input);
    assert!(matches!(
        &app.workspace_ui.dialog,
        Some(WsDialog::Import { file: Some(f), .. }) if *f == zip
    ));
    assert!(
        text.contains("team.zip") && text.contains("Remove"),
        "{text}"
    );
    // A failed import keeps the dialog and says why.
    assert!(app
        .import_workspace(&ctx, &dir.path().join("missing.zip"), &dest)
        .is_err());
    Ok(())
}

#[test]
fn the_import_collection_page_hands_a_workspace_zip_over() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ws = workspace(dir.path(), "team", "Team", &["api"])?;
    let zip = dir.path().join("team.zip");
    fs::write(&zip, wsops::export(&ws)?)?;
    let error = crate::transfer::detect::read_file(&zip).unwrap_err();
    let found = error
        .downcast_ref::<crate::transfer::detect::WorkspaceZip>()
        .expect("a workspace hand-over");
    assert_eq!(found.0, zip);
    // A collection ZIP still imports as a collection.
    let api = ws.join("collections/api");
    let collection_zip = dir.path().join("api.zip");
    fs::write(
        &collection_zip,
        crate::transfer::zip::archive_collection(&api)?,
    )?;
    assert!(crate::transfer::detect::read_file(&collection_zip).is_ok());
    Ok(())
}

// Delete moves to the trash, which this version has only on Unix (D22).
#[cfg(unix)]
#[test]
fn deleting_a_workspace_moves_its_folder_to_the_trash() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let trash = test_trash(dir.path());
    let ws = workspace(dir.path(), "team", "Team", &["api"])?;
    let mut app = app(&ctx)?;
    // A collection inside the folder is also open in the default one.
    app.request_open(&ctx, ws.join("collections/api"));
    pump(&mut app, &ctx, scanned);
    let outside = collection(dir.path(), "outside")?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    app.open_collection(&ctx, outside.clone(), None);
    pump(&mut app, &ctx, scanned);
    // The default one cannot be deleted.
    let default = app.default_workspace.clone();
    assert!(app.delete_workspace(&ctx, &default).is_err());
    // Unsaved work stops it.
    app.new_tab();
    app.c.tabs[app.c.active].dirty = true;
    assert!(
        format!("{:#}", app.delete_workspace(&ctx, &ws).unwrap_err()).contains("unsaved changes")
    );
    assert!(ws.exists());
    let active = app.c.active;
    app.c.tabs.remove(active);
    app.c.active = 0;
    assert!(!app.collection_drafts(), "drafts left");
    assert_eq!(app.delete_workspace(&ctx, &ws)?, Deleted::Trashed);
    assert!(!ws.exists());
    assert!(trash
        .join("files/team/collections/api/bruno.json")
        .is_file());
    assert!(trash.join("info/team.trashinfo").is_file());
    assert_eq!(app.workspace, default);
    assert!(!app.prefs.workspaces.last_opened_workspaces.contains(&ws));
    // The collection inside the folder left the default workspace too;
    // the one outside the folder is untouched.
    assert!(
        !roots(&app).iter().any(|r| r.starts_with(&ws)),
        "{:?}",
        roots(&app)
    );
    assert!(outside.join("bruno.json").is_file());
    // Without a trash nothing happens: the workspace stays listed and
    // active, its collections open, its folder where it is.
    wsops::TEST_TRASH.with(|t| *t.borrow_mut() = None);
    let other = workspace(dir.path(), "other", "Other", &["kept"])?;
    app.open_workspace(&ctx, &other)?;
    pump(&mut app, &ctx, scanned);
    let error = app.delete_workspace(&ctx, &other).unwrap_err();
    assert!(format!("{error:#}").contains("No trash"), "{error:#}");
    assert!(other.join(wsm::FILE).is_file());
    assert!(app.prefs.workspaces.last_opened_workspaces.contains(&other));
    assert_eq!(app.workspace, other);
    assert_eq!(roots(&app), [other.join("collections/kept")]);
    assert_eq!(listed(&other), ["collections/kept"]);
    Ok(())
}

#[test]
fn the_delete_dialog_waits_for_the_keyword() -> Result<()> {
    assert!(confirmed("delete") && confirmed("DELETE") && confirmed("Delete"));
    assert!(!confirmed("delete ") && !confirmed("del") && !confirmed("削除"));
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    test_trash(dir.path());
    let ws = workspace(dir.path(), "team", "Team", &[])?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    app.workspace_ui.home = Some(Home::Overview);
    app.workspace_action(&ctx, WsAction::Delete);
    let text = frame(&mut app, &ctx);
    // Without a trash (Windows, D22) Delete shows a hint, not the dialog.
    let labels: &[&str] = if wsops::TRASH_AVAILABLE {
        &[
            "Delete Workspace",
            "Are you sure you want to delete ",
            "\"Team\"",
            "? It goes to the trash.",
            super::workspace_files::DELETE_WARNING,
            "Type ",
            "delete",
            " to confirm",
            "Delete",
            "Cancel",
        ]
    } else {
        assert!(app.workspace_ui.dialog.is_none());
        assert!(app.toasts.contains(wsops::NO_TRASH_HINT));
        &[]
    };
    for label in labels {
        assert!(text.contains(label), "{label}: {text}");
    }
    // Typing something else and pressing Enter deletes nothing.
    if let Some(WsDialog::Delete { typed, .. }) = &mut app.workspace_ui.dialog {
        *typed = "削除".into();
    }
    frame(&mut app, &ctx);
    assert!(ws.exists());
    // The header menu lists Bruno's workspace actions.
    let labels: Vec<&str> = WsAction::ALL.iter().map(|a| a.label()).collect();
    assert_eq!(
        labels,
        [
            "Workspace Overview",
            "Rename",
            crate::fsops::reveal_label(),
            "Open in Terminal",
            "Export",
            "Remove",
            "Delete"
        ]
    );
    // The default workspace offers none of them.
    app.workspace_ui.dialog = None;
    let default = app.default_workspace.clone();
    app.switch_workspace(&ctx, default);
    app.workspace_action(&ctx, WsAction::Delete);
    assert!(app.workspace_ui.dialog.is_none());
    Ok(())
}

#[test]
fn moving_a_collection_into_the_workspace() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = workspace(dir.path(), "team", "Team", &["api"])?;
    let outside = collection(&dir.path().join("elsewhere"), "日本語 api")?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    app.open_collection(&ctx, outside.clone(), None);
    pump(&mut app, &ctx, scanned);
    assert_eq!(listed(&ws), ["collections/api", "../elsewhere/日本語 api"]);
    assert!(wsops::is_external(&app.workspace, &outside));
    assert!(!wsops::is_external(
        &app.workspace,
        &ws.join("collections/api")
    ));
    // Inside already: refused with Bruno's message.
    app.request_move(ws.join("collections/api"));
    assert!(app.workspace_ui.dialog.is_none());
    app.request_move(outside.clone());
    let text = frame(&mut app, &ctx);
    for label in [
        "Move into Workspace",
        "This will move the following collection's files into Team workspace.",
        "Destination",
        "The collection reloads from its new location, so any open request tabs will close.",
        "Move",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // With a draft, ConfirmMoveDrafts.
    let i = app.collection_index(&outside).unwrap();
    app.activate(i);
    let file = outside.join("ping.bru");
    app.open(&ctx, &file);
    pump(&mut app, &ctx, |a| {
        a.c.tabs[a.c.active].path() == Some(file.as_path())
    });
    app.c.tabs[app.c.active].dirty = true;
    let text = frame(&mut app, &ctx);
    for label in [
        "Hold on..",
        "You have unsaved changes in ",
        "Saved Request (1)",
        "• ping.bru",
        "Discard All and Move",
        "Save and Move",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    app.c.tabs[app.c.active].dirty = false;
    let moved = app.move_into_workspace(&ctx, &outside)?;
    pump(&mut app, &ctx, scanned);
    assert_eq!(moved, ws.join("collections/日本語 api"));
    assert!(!outside.exists());
    assert!(moved.join("ping.bru").is_file());
    assert!(roots(&app).contains(&moved));
    assert!(!roots(&app).contains(&outside));
    // workspace.yml lists the new place and not the old one.
    assert_eq!(listed(&ws), ["collections/api", "collections/日本語 api"]);
    // Recents follows it.
    assert!(app.prefs.recent_collections.iter().any(|r| r.path == moved));
    assert!(!app
        .prefs
        .recent_collections
        .iter()
        .any(|r| r.path == outside));
    // A collection that is not external any more cannot move again.
    assert!(app.move_into_workspace(&ctx, &moved).is_err());
    Ok(())
}

#[test]
fn a_failed_move_opens_the_collection_where_it_was() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = workspace(dir.path(), "team", "Team", &[])?;
    let outside = collection(dir.path(), "api")?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    app.open_collection(&ctx, outside.clone(), None);
    pump(&mut app, &ctx, scanned);
    // A file where the collections folder should be makes the move fail.
    fs::remove_dir_all(ws.join("collections"))?;
    fs::write(ws.join("collections"), "")?;
    assert!(app.move_into_workspace(&ctx, &outside).is_err());
    pump(&mut app, &ctx, scanned);
    assert!(outside.join("bruno.json").is_file());
    assert!(roots(&app).contains(&outside));
    Ok(())
}

// Delete moves to the trash, which this version has only on Unix (D22).
#[cfg(unix)]
#[test]
fn deleting_a_collection_moves_it_to_the_trash() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let trash = test_trash(dir.path());
    let ws = workspace(dir.path(), "team", "Team", &["api", "auth"])?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    let api = ws.join("collections/api");
    app.workspace_ui.dialog = Some(WsDialog::DeleteCollection {
        root: api.clone(),
        name: "api".into(),
        typed: String::new(),
    });
    let text = frame(&mut app, &ctx);
    for label in [
        "Delete Collection",
        super::workspace_files::DELETE_COLLECTION_WARNING,
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    app.workspace_ui.dialog = None;
    // The workspace folder itself cannot be deleted as a collection.
    assert!(app.delete_collection(&ctx, &ws).is_err());
    app.delete_collection(&ctx, &api)?;
    assert!(!api.exists());
    assert!(trash.join("files/api/bruno.json").is_file());
    assert_eq!(roots(&app), [ws.join("collections/auth")]);
    assert_eq!(listed(&ws), ["collections/auth"]);
    assert!(!app.prefs.recent_collections.iter().any(|r| r.path == api));
    // The overview card menu offers Delete for an open collection only.
    assert!(super::workspace_ui::test_card_menu("open", false, false).contains(&"Delete"));
    assert!(!super::workspace_ui::test_card_menu("failed", false, false).contains(&"Delete"));
    assert!(!super::workspace_ui::test_card_menu("ghost", true, false).contains(&"Delete"));
    // Delete is offered where a trash can be used (not on Windows, where
    // the menus show it disabled with a hint).
    assert_eq!(wsops::TRASH_AVAILABLE, cfg!(unix));
    assert!(wsops::NO_TRASH_HINT.contains("Recycle Bin"));
    Ok(())
}

// Delete moves to the trash, which this version has only on Unix (D22).
#[cfg(unix)]
#[test]
fn deleting_a_collection_closes_it_in_every_workspace() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let trash = test_trash(dir.path());
    let ws = workspace(dir.path(), "team", "Team", &[])?;
    let shared = collection(&dir.path().join("elsewhere"), "shared")?;
    let mut app = app(&ctx)?;
    let default = app.default_workspace.clone();
    app.request_open(&ctx, shared.clone());
    pump(&mut app, &ctx, scanned);
    app.open_workspace(&ctx, &ws)?;
    app.open_collection(&ctx, shared.clone(), None);
    pump(&mut app, &ctx, scanned);
    app.delete_collection(&ctx, &shared)?;
    assert!(!shared.exists());
    assert!(trash.join("files/shared/bruno.json").is_file());
    assert!(roots(&app).is_empty());
    // The default workspace, parked, closed it too and its file says so.
    app.switch_workspace(&ctx, default.clone());
    assert!(!roots(&app).contains(&shared), "{:?}", roots(&app));
    assert!(!wsm::read(&default)?
        .collections
        .iter()
        .any(|e| e.path.as_deref().is_some_and(|p| p.contains("shared"))));
    Ok(())
}

#[test]
fn a_collection_holding_a_listed_workspace_is_not_deleted() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    test_trash(dir.path());
    let outer = collection(dir.path(), "outer")?;
    let inner = workspace(&outer, "inner-ws", "Inner", &[])?;
    let mut app = app(&ctx)?;
    app.request_open(&ctx, outer.clone());
    pump(&mut app, &ctx, scanned);
    app.prefs.workspaces.add(&inner);
    let error = app.delete_collection(&ctx, &outer).unwrap_err();
    assert!(
        format!("{error:#}").contains("holds the workspace"),
        "{error:#}"
    );
    assert!(inner.join(wsm::FILE).is_file());
    assert!(roots(&app).contains(&outer));
    Ok(())
}

#[test]
fn delete_without_a_trash_leaves_the_collection_open() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = workspace(dir.path(), "team", "Team", &["api"])?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    wsops::TEST_TRASH.with(|t| *t.borrow_mut() = None);
    let api = ws.join("collections/api");
    let before = app.collections.len();
    assert!(app.delete_collection(&ctx, &api).is_err());
    // Refused before it closed: no reopen, nothing scanned again.
    assert_eq!(app.collections.len(), before);
    assert!(roots(&app).contains(&api));
    Ok(())
}

#[test]
fn moving_closes_the_collection_in_other_workspaces() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = workspace(dir.path(), "team", "Team", &[])?;
    let shared = collection(&dir.path().join("elsewhere"), "shared")?;
    let mut app = app(&ctx)?;
    let default = app.default_workspace.clone();
    app.request_open(&ctx, shared.clone());
    pump(&mut app, &ctx, scanned);
    app.open_workspace(&ctx, &ws)?;
    app.open_collection(&ctx, shared.clone(), None);
    pump(&mut app, &ctx, scanned);
    let moved = app.move_into_workspace(&ctx, &shared)?;
    pump(&mut app, &ctx, scanned);
    assert_eq!(roots(&app), [moved]);
    let default_yml = fs::read_to_string(default.join(wsm::FILE))?;
    app.switch_workspace(&ctx, default.clone());
    app.store();
    let left = roots(&app);
    assert!(!left.contains(&shared), "{left:?}");
    // There it shows as missing, as Bruno shows the old path; the default
    // workspace's file is not rewritten.
    assert!(app.missing.contains(&shared));
    assert_eq!(fs::read_to_string(default.join(wsm::FILE))?, default_yml);
    Ok(())
}

#[test]
fn the_move_dialog_warns_about_a_git_file() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = workspace(dir.path(), "team", "Team", &[])?;
    let outside = collection(dir.path(), "wt")?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    app.open_collection(&ctx, outside.clone(), None);
    pump(&mut app, &ctx, scanned);
    app.request_move(outside.clone());
    let text = frame(&mut app, &ctx);
    assert!(
        !text.contains(super::workspace_files::GIT_LINK_WARNING),
        "{text}"
    );
    fs::write(outside.join(".git"), "gitdir: ../repo/.git/worktrees/wt\n")?;
    assert!(wsops::git_is_link(&outside));
    let text = frame(&mut app, &ctx);
    assert!(
        text.contains(super::workspace_files::GIT_LINK_WARNING),
        "{text}"
    );
    Ok(())
}

#[test]
fn workspace_docs_being_edited_count_as_unsaved() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    test_trash(dir.path());
    let ws = workspace(dir.path(), "team", "Team", &[])?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    assert!(!app.any_drafts());
    // Editing without a change is not unsaved work.
    app.workspace_ui.docs = Some(super::workspace_ui::DocsDraft {
        workspace: ws.clone(),
        text: String::new(),
    });
    assert!(!app.any_drafts());
    app.workspace_ui.docs = Some(super::workspace_ui::DocsDraft {
        workspace: ws.clone(),
        text: "notes".into(),
    });
    assert!(app.any_drafts());
    assert!(app.workspace_drafts(&ws));
    assert!(app.delete_workspace(&ctx, &ws).is_err());
    assert!(ws.join(wsm::FILE).is_file());
    app.save_workspace_docs()?;
    assert!(!app.any_drafts());
    Ok(())
}

#[test]
fn the_import_dialog_imports_off_the_ui_thread() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = workspace(dir.path(), "team", "Team", &["api"])?;
    let mut app = app(&ctx)?;
    let zip = dir.path().join("team.zip");
    workspace_files::export_workspace_to(&ws, &zip)?;
    let dest = dir.path().join("dest");
    fs::create_dir(&dest)?;
    app.workspace_ui.dialog = Some(WsDialog::Import {
        file: Some(zip.clone()),
        location: dest.to_string_lossy().into_owned(),
    });
    app.start_import_workspace(zip.clone(), dest.clone());
    assert!(app.workspace_ui.importing.is_some());
    let start = std::time::Instant::now();
    while app.workspace_ui.importing.is_some() {
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(10)),
            "timed out"
        );
        frame(&mut app, &ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    let imported = bruno_files::paths::canonical(&dest.join("Team"))?;
    assert_eq!(app.workspace, imported);
    assert!(app.workspace_ui.dialog.is_none());
    assert!(app
        .prefs
        .workspaces
        .last_opened_workspaces
        .contains(&imported));
    // A failed one keeps the dialog open.
    app.workspace_ui.dialog = Some(WsDialog::Import {
        file: Some(dir.path().join("missing.zip")),
        location: dest.to_string_lossy().into_owned(),
    });
    app.start_import_workspace(dir.path().join("missing.zip"), dest.clone());
    let start = std::time::Instant::now();
    while app.workspace_ui.importing.is_some() {
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(10)),
            "timed out"
        );
        frame(&mut app, &ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(
        app.workspace_ui.dialog,
        Some(WsDialog::Import { .. })
    ));
    assert_eq!(app.workspace, imported);
    Ok(())
}

#[test]
fn the_workspace_menu_offers_import_workspace() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    let output = ctx.run(screen(), |ctx| {
        CentralPanel::default().show(ctx, |ui| app.workspace_menu(ui));
    });
    let text = painted(&output);
    let open = text.find("Open workspace").expect("Open workspace");
    let import = text.find("Import workspace").expect("Import workspace");
    let manage = text.find("Manage workspaces").expect("Manage workspaces");
    assert!(open < import && import < manage, "{text}");
    Ok(())
}

#[test]
fn the_welcome_modal_steps_and_persists() -> Result<()> {
    use super::welcome::{Welcome, WelcomeAction, HIGHLIGHTS};
    // First start: a new user sees it, an existing one does not.
    let mut new_user = crate::prefs::Onboarding::default();
    assert!(new_user.first_start(false));
    assert!(new_user.show_welcome());
    assert!(!new_user.first_start(false), "only once");
    let mut existing = crate::prefs::Onboarding::default();
    assert!(existing.first_start(true));
    assert!(!existing.show_welcome());
    assert_eq!(existing.has_seen_welcome_modal, None);
    // Bruno's keys: absent means seen.
    let read: crate::prefs::Onboarding = serde_json::from_str(r#"{"hasLaunchedBefore":true}"#)?;
    assert!(!read.show_welcome());
    let read: crate::prefs::Onboarding =
        serde_json::from_str(r#"{"hasLaunchedBefore":true,"hasSeenWelcomeModal":false}"#)?;
    assert!(read.show_welcome());
    assert_eq!(
        serde_json::to_string(&new_user)?,
        r#"{"hasLaunchedBefore":true,"hasSeenWelcomeModal":false}"#
    );
    // Steps and labels.
    let mut w = Welcome::new("");
    assert_eq!(
        (w.heading(), w.next_label()),
        ("Welcome to Bruno", Some("Get Started"))
    );
    w.go(2);
    assert_eq!(
        (w.heading(), w.next_label()),
        ("Set up Bruno", Some("Next"))
    );
    w.go(4);
    assert_eq!((w.heading(), w.next_label()), ("Ready to go!", None));
    w.go(9);
    assert_eq!(w.step, 4);
    w.go(0);
    assert_eq!(w.step, 1);
    // Drawn, step by step.
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.prefs.app.general.default_location = String::new();
    app.workspace_ui.welcome = Some(Welcome::new(""));
    let draw = |app: &mut App| {
        let mut run = || {
            ctx.run(screen(), |ctx| {
                CentralPanel::default().show(ctx, |_| {});
                app.welcome_modal(ctx);
            })
        };
        run();
        painted(&run())
    };
    let text = draw(&mut app);
    assert!(
        text.contains("Welcome to Bruno") && text.contains("Skip"),
        "{text}"
    );
    assert!(text.contains("A fast, Git-friendly, and open-source API client."));
    for (title, line) in HIGHLIGHTS {
        assert!(text.contains(title) && text.contains(line), "{title}");
    }
    let expected: [&[&str]; 3] = [
        &["Set up Bruno", "Appearance", "Choose your theme", "Light", "Dark", "System", "Back", "Next"],
        &[
            "Storage",
            "Where should we store your collections?",
            "Click to choose a folder...",
            "Browse",
            "Each collection and workspace gets its own folder inside this directory. You can change this later.",
        ],
        &[
            "Ready to go!",
            "You're all set! What's next?",
            "Create Collection",
            "Import Collection",
            "Open existing collection",
            "Get started with a request",
            "I'll explore on my own",
        ],
    ];
    for (step, labels) in (2..=4).zip(expected) {
        app.workspace_ui.welcome.as_mut().unwrap().go(step);
        let text = draw(&mut app);
        for label in labels {
            assert!(text.contains(label), "step {step}: {label}: {text}");
        }
    }
    // Dismissing keeps a new storage folder and the seen flag.
    app.workspace_ui.welcome.as_mut().unwrap().location = "/data/bruno 東京".into();
    app.dismiss_welcome(WelcomeAction::Open);
    assert!(app.workspace_ui.welcome.is_none());
    assert_eq!(app.prefs.app.general.default_location, "/data/bruno 東京");
    assert_eq!(app.prefs.app.onboarding.has_seen_welcome_modal, Some(true));
    assert!(app.workspace_ui.open_modal);
    assert_eq!(
        app.workspace_ui.open_page,
        super::workspace_ui::OpenPage::ChooseFolder
    );
    // An empty folder does not clear the default location.
    app.workspace_ui.welcome = Some(Welcome::new(""));
    app.dismiss_welcome(WelcomeAction::Dismiss);
    assert_eq!(app.prefs.app.general.default_location, "/data/bruno 東京");
    Ok(())
}

#[test]
fn dropping_on_the_open_collection_modal() -> Result<()> {
    use super::workspace_files::{classify_drop, Dropped};
    let dir = tempfile::tempdir()?;
    let api = collection(dir.path(), "api")?;
    let ws = workspace(dir.path(), "team", "Team", &[])?;
    let plain = dir.path().join("plain");
    fs::create_dir(&plain)?;
    let file = dir.path().join("petstore.json");
    fs::write(&file, "{}")?;
    assert_eq!(classify_drop(&[]), Dropped::Nothing);
    assert_eq!(
        classify_drop(&[api.clone(), plain.clone()]),
        Dropped::Open(vec![api.clone()])
    );
    assert_eq!(
        classify_drop(std::slice::from_ref(&file)),
        Dropped::Import(vec![file.clone()])
    );
    match classify_drop(std::slice::from_ref(&ws)) {
        Dropped::Note(note) => {
            assert_eq!(note.text, "team is a Bruno workspace, not a collection.");
            assert_eq!(note.workspace.as_ref(), Some(&ws));
            assert!(!note.danger);
        }
        other => panic!("{other:?}"),
    }
    match classify_drop(std::slice::from_ref(&plain)) {
        Dropped::Note(note) => {
            assert!(
                note.text.starts_with("plain isn’t a Bruno collection."),
                "{}",
                note.text
            );
            assert!(note
                .text
                .ends_with(super::workspace_files::COLLECTION_FOLDER_HINT));
            assert!(note.danger && note.workspace.is_none());
        }
        other => panic!("{other:?}"),
    }
    // Through the modal: a collection folder opens, the overlay shows.
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.open_collection_modal(Some(super::workspace_ui::OpenPage::Recents));
    let draw = |app: &mut App, input: RawInput| {
        painted(&ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |_| {});
            app.open_modal(ctx);
        }))
    };
    let mut hover = screen();
    hover.hovered_files.push(egui::HoveredFile::default());
    let text = draw(&mut app, hover);
    assert!(
        text.contains(super::workspace_files::DROP_TITLE)
            && text.contains("Collection folders open in place."),
        "{text}"
    );
    let mut drop = screen();
    drop.dropped_files.push(egui::DroppedFile {
        path: Some(ws.clone()),
        ..Default::default()
    });
    draw(&mut app, drop);
    // B15c: dropped folders go through the folder search first.
    let start = std::time::Instant::now();
    while app.workspace_ui.pages.search.is_some() {
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(10)),
            "search timed out"
        );
        draw(&mut app, screen());
        std::thread::sleep(Duration::from_millis(5));
    }
    let text = draw(&mut app, screen());
    assert!(
        text.contains("team is a Bruno workspace, not a collection."),
        "{text}"
    );
    assert!(text.contains("Open workspace"), "{text}");
    assert_eq!(
        app.workspace_ui.open_page,
        super::workspace_ui::OpenPage::ChooseFolder
    );
    let mut drop = screen();
    drop.dropped_files.push(egui::DroppedFile {
        path: Some(api.clone()),
        ..Default::default()
    });
    draw(&mut app, drop);
    let start = std::time::Instant::now();
    while app.workspace_ui.open_modal {
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(10)),
            "search timed out"
        );
        draw(&mut app, screen());
        std::thread::sleep(Duration::from_millis(5));
    }
    pump(&mut app, &ctx, scanned);
    assert!(roots(&app).contains(&api));
    Ok(())
}
