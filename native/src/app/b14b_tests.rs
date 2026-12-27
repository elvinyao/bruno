//! B14b: workspaces on top of the open collections, the start page, the
//! Open collection modal with Recents, ghost rows and Open in Terminal.
use super::workspace_ui::{CreateForm, Home, OpenPage, WsDialog};
use super::*;
use crate::workspaces as wsm;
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

/// A workspace as Bruno writes it, listing `names` under collections/,
/// each made on disk, and `ghost` with a remote only.
fn js_workspace(
    parent: &Path,
    folder: &str,
    title: &str,
    names: &[&str],
    ghost: bool,
) -> Result<PathBuf> {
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
    if ghost {
        config.collections.push(wsm::Entry {
            name: Some("remote-only".into()),
            path: Some("collections/remote-only".into()),
            remote: Some("https://github.com/acme/remote-only".into()),
        });
    }
    fs::write(ws.join(wsm::FILE), config.generate())?;
    Ok(bruno_files::paths::canonical(&ws)?)
}

fn roots(app: &App) -> Vec<PathBuf> {
    app.collections.iter().map(|o| o.root.clone()).collect()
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

/// One frame of the window's main parts, headless.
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
fn a_js_workspace_opens_with_its_collections_and_ghost_rows() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = js_workspace(dir.path(), "team", "Team 团队", &["api", "auth"], true)?;
    let before = fs::read_to_string(ws.join(wsm::FILE))?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    assert_eq!(app.workspace, ws);
    assert_eq!(
        roots(&app),
        [ws.join("collections/api"), ws.join("collections/auth")]
    );
    assert_eq!(app.ghosts.len(), 1);
    assert_eq!(app.ghosts[0].name, "remote-only");
    // Nothing changed, so Bruno's file is left as it was.
    app.store();
    assert_eq!(fs::read_to_string(ws.join(wsm::FILE))?, before);
    assert!(app.prefs.workspaces.last_opened_workspaces.contains(&ws));
    assert_eq!(
        app.prefs.workspaces.active_workspace_path.as_ref(),
        Some(&ws)
    );
    // The switcher shows its name, the sidebar the ghost row.
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Team 团队"), "{text}");
    assert!(text.contains("remote-only"), "{text}");
    Ok(())
}

#[test]
fn opening_and_removing_collections_updates_the_active_workspace_file() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = js_workspace(dir.path(), "team", "Team", &["api"], true)?;
    let outside = collection(dir.path(), "outside")?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    app.open_collection(&ctx, outside.clone(), None);
    pump(&mut app, &ctx, scanned);
    let config = wsm::read(&ws)?;
    let paths: Vec<_> = config
        .collections
        .iter()
        .map(|e| e.path.clone().unwrap())
        .collect();
    // The new one is stored relative to the workspace, added at the end
    // as Bruno's add-collection-to-workspace does; the ghost stays.
    assert_eq!(
        paths,
        ["collections/api", "collections/remote-only", "../outside"]
    );
    assert_eq!(config.collections[2].name.as_deref(), Some("outside"));
    let default = app.default_workspace.clone();
    assert!(
        wsm::members(&default, &wsm::read(&default)?).is_empty(),
        "the default one is untouched"
    );
    app.request_remove(vec![ws.join("collections/api")]);
    app.removal_choice(&ctx, slots::RemovalChoice::Remove);
    let paths: Vec<_> = wsm::read(&ws)?
        .collections
        .iter()
        .map(|e| e.path.clone().unwrap())
        .collect();
    assert_eq!(paths, ["collections/remote-only", "../outside"]);
    // Closing put it on Recents, opening put the other one there.
    let recents: Vec<_> = app
        .prefs
        .recent_collections
        .iter()
        .map(|r| r.path.clone())
        .collect();
    assert_eq!(recents[0], ws.join("collections/api"));
    assert!(recents.contains(&outside));
    Ok(())
}

#[test]
fn switching_workspaces_swaps_collections_and_global_environments() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let one = js_workspace(dir.path(), "one", "One", &["a1", "a2"], false)?;
    let two = js_workspace(dir.path(), "two", "Two", &["b1"], false)?;
    fs::create_dir_all(one.join("environments"))?;
    fs::write(
        one.join("environments/prod.yml"),
        "name: prod\nvariables:\n  - name: host\n    value: one.example\n",
    )?;
    let mut app = app(&ctx)?;
    let default = app.default_workspace.clone();
    // The default workspace with a collection of its own.
    let solo = collection(dir.path(), "solo")?;
    app.open_collection(&ctx, solo.clone(), None);
    pump(&mut app, &ctx, scanned);
    assert_eq!(wsm::members(&default, &wsm::read(&default)?).len(), 1);
    app.open_workspace(&ctx, &one)?;
    pump(&mut app, &ctx, scanned);
    app.sync_global(&ctx);
    assert_eq!(
        roots(&app),
        [one.join("collections/a1"), one.join("collections/a2")]
    );
    assert_eq!(app.global.root.as_ref(), Some(&one));
    assert!(app.global.has_workspace());
    app.global.rescan();
    app.sync_global(&ctx);
    assert_eq!(app.global.files, ["prod.yml"]);
    app.set_global_active(Some("prod.yml".into()));
    // Work in one: the second collection active, a tab with changes.
    app.activate(1);
    app.new_tab();
    app.c.tabs[app.c.active].dirty = true;
    app.open_workspace(&ctx, &two)?;
    pump(&mut app, &ctx, scanned);
    app.sync_global(&ctx);
    assert_eq!(roots(&app), [two.join("collections/b1")]);
    assert_eq!(app.global.root.as_ref(), Some(&two));
    assert!(app.global.files.is_empty());
    assert_eq!(
        app.c.selection.global, None,
        "two has no active global environment"
    );
    assert!(app.any_drafts(), "one's unsaved tab still counts");
    // Back to one: as it was left.
    app.switch_workspace(&ctx, one.clone());
    app.sync_global(&ctx);
    assert_eq!(app.c.root.as_ref(), Some(&one.join("collections/a2")));
    assert!(app.c.tabs.iter().any(|t| t.dirty));
    assert_eq!(
        app.c.selection.global.as_deref(),
        Some(one.join("environments/prod.yml").as_path())
    );
    // The default one too.
    app.switch_workspace(&ctx, default.clone());
    pump(&mut app, &ctx, scanned);
    app.sync_global(&ctx);
    assert_eq!(roots(&app), [solo]);
    assert!(!app.global.has_workspace());
    assert_eq!(app.prefs.workspaces.active_workspace_path, None);
    // The order of the switcher: default, then by name.
    let names: Vec<String> = app
        .known_workspaces()
        .iter()
        .map(|k| k.display_name().to_owned())
        .collect();
    assert_eq!(names, [wsm::DEFAULT_NAME, "One", "Two"]);
    Ok(())
}

#[test]
fn a_workspace_comes_back_from_its_file_with_its_last_active_collection() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let one = js_workspace(dir.path(), "one", "One", &["a1", "a2", "a3"], false)?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &one)?;
    pump(&mut app, &ctx, scanned);
    app.activate(2);
    app.store();
    let prefs = serde_json::to_string(&app.prefs)?;
    // A new start: the workspace that was active, its active collection.
    let mut next = self::app(&ctx)?;
    next.prefs = serde_json::from_str(&prefs)?;
    next.start_with(&ctx, None);
    pump(&mut next, &ctx, scanned);
    assert_eq!(next.workspace, one);
    assert_eq!(next.c.root.as_ref(), Some(&one.join("collections/a3")));
    // A workspace whose file went bad: the default one comes up.
    fs::write(one.join(wsm::FILE), "info:\n  type: collection\n")?;
    let mut bad = self::app(&ctx)?;
    bad.prefs = serde_json::from_str(&prefs)?;
    bad.start_with(&ctx, None);
    assert_eq!(bad.workspace, bad.default_workspace);
    assert!(bad.collections.is_empty());
    Ok(())
}

#[test]
fn creating_renaming_and_removing_workspaces() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let mut app = app(&ctx)?;
    let form = CreateForm {
        name: "  工作区 API ".into(),
        folder: crate::fsops::sanitize_name("工作区 API"),
        location: dir.path().to_string_lossy().into_owned(),
        ..Default::default()
    };
    let made = app.create_workspace(&ctx, &form)?;
    assert_eq!(
        made,
        bruno_files::paths::canonical(dir.path())?.join("工作区 API")
    );
    assert_eq!(app.workspace, made);
    assert_eq!(app.active_workspace().display_name(), "工作区 API");
    assert_eq!(
        app.workspace_ui.home,
        Some(Home::Overview),
        "an empty workspace shows its overview"
    );
    // The same name again: a numbered folder.
    let again = app.create_workspace(&ctx, &form)?;
    assert!(again.ends_with("工作区 API 1"));
    // Illegal characters in the folder name are refused by the form.
    assert!(!wsm::create_errors("a", "a:b", "/tmp").is_empty());
    let odd = CreateForm {
        name: "a<b>".into(),
        folder: crate::fsops::sanitize_name("a<b>"),
        location: dir.path().to_string_lossy().into_owned(),
        ..Default::default()
    };
    let odd = app.create_workspace(&ctx, &odd)?;
    assert!(odd.ends_with("a-b-"), "{odd:?}");
    // Rename: the file changes, the switcher follows.
    app.rename_workspace(&made, "新名前 🚀")?;
    assert_eq!(wsm::read(&made)?.name.as_deref(), Some("新名前 🚀"));
    assert!(app
        .known_workspaces()
        .iter()
        .any(|k| k.display_name() == "新名前 🚀"));
    assert!(super::workspace_ui::rename_error("   ").is_some());
    // Removing the active workspace: the default one comes back, the
    // folder stays.
    assert_eq!(app.workspace, odd);
    app.close_workspace(&ctx, &odd.clone())?;
    assert_eq!(app.workspace, app.default_workspace);
    assert!(odd.join(wsm::FILE).is_file());
    assert!(!app.prefs.workspaces.last_opened_workspaces.contains(&odd));
    assert!(!app.known_workspaces().iter().any(|k| k.path == odd));
    // The default one cannot be removed.
    let default = app.default_workspace.clone();
    assert_eq!(
        app.close_workspace(&ctx, &default).unwrap_err().to_string(),
        "Cannot remove the default workspace"
    );
    // Removing one that is parked drops its set.
    app.switch_workspace(&ctx, made.clone());
    app.switch_workspace(&ctx, default);
    assert!(app.parked_workspaces.iter().any(|(r, _)| *r == made));
    app.close_workspace(&ctx, &made)?;
    assert!(!app.parked_workspaces.iter().any(|(r, _)| *r == made));
    Ok(())
}

#[test]
fn opening_a_folder_that_is_not_a_workspace_fails_like_bruno() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let mut app = app(&ctx)?;
    let error = app.open_workspace(&ctx, dir.path()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "Invalid workspace: workspace.yml not found"
    );
    fs::write(
        dir.path().join(wsm::FILE),
        "info:\n  name: x\n  type: collection\n",
    )?;
    let error = app.open_workspace(&ctx, dir.path()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "Invalid workspace: not a bruno workspace"
    );
    assert_eq!(app.workspace, app.default_workspace);
    Ok(())
}

#[test]
fn events_of_a_parked_workspace_reach_its_collections() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let one = js_workspace(dir.path(), "one", "One", &["a1", "a2"], false)?;
    let two = js_workspace(dir.path(), "two", "Two", &["b1"], false)?;
    let mut app = app(&ctx)?;
    // Switch away before one's collections finish scanning.
    app.open_workspace(&ctx, &one)?;
    app.open_workspace(&ctx, &two)?;
    pump(&mut app, &ctx, |app| {
        let mut done = scanned(app);
        for i in 0..app.parked_workspaces.len() {
            done &= app.with_workspace(i, |app| {
                let mut idle = true;
                app.each_collection(|app| idle &= app.c.scan.is_none());
                idle
            });
        }
        done
    });
    assert_eq!(app.c.root.as_ref(), Some(&two.join("collections/b1")));
    app.switch_workspace(&ctx, one.clone());
    assert_eq!(
        roots(&app),
        [one.join("collections/a1"), one.join("collections/a2")]
    );
    assert!(scanned(&mut app));
    assert_eq!(app.c.sidebar.tree.title, "a1");
    Ok(())
}

#[test]
fn recents_list_opens_and_closes_newest_first() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let a = collection(dir.path(), "alpha")?;
    let b = collection(dir.path(), "beta")?;
    let mut app = app(&ctx)?;
    app.prefs.recent_collections.clear();
    app.open_collection(&ctx, a.clone(), None);
    app.open_collection(&ctx, b.clone(), None);
    pump(&mut app, &ctx, scanned);
    let order: Vec<_> = app
        .prefs
        .recent_collections
        .iter()
        .map(|r| r.path.clone())
        .collect();
    assert_eq!(order, [b.clone(), a.clone()]);
    app.request_remove(vec![a.clone()]);
    app.removal_choice(&ctx, slots::RemovalChoice::Remove);
    assert_eq!(app.prefs.recent_collections[0].path, a);
    // The modal lists them; an open one shows as opened.
    app.open_collection_modal(Some(OpenPage::Recents));
    let text = frame(&mut app, &ctx);
    for label in [
        "Open collection",
        "Recents",
        "Choose folder",
        "Import file or URL",
        "Sources",
        "Git",
        "alpha",
        "beta",
        "Opened",
        "just now",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // Ticking alpha and opening it adds it back.
    app.workspace_ui.recents_selected = vec![a.clone()];
    app.workspace_ui.open_modal = true;
    let picked = std::mem::take(&mut app.workspace_ui.recents_selected);
    app.request_open_several(&ctx, picked);
    pump(&mut app, &ctx, scanned);
    assert_eq!(roots(&app), [b, a]);
    // An empty Recents.
    app.prefs.recent_collections.clear();
    app.open_collection_modal(Some(OpenPage::Recents));
    let text = frame(&mut app, &ctx);
    assert!(text.contains("No Recent collections here.."), "{text}");
    app.open_collection_modal(Some(OpenPage::ChooseFolder));
    let text = frame(&mut app, &ctx);
    // B15c: Bruno's drop zone with its "choose folders" link.
    assert!(
        text.contains("Drop Bruno collection folders here"),
        "{text}"
    );
    // Import hands over to the Import dialog and closes the modal.
    app.open_collection_modal(Some(OpenPage::Import));
    assert!(!app.workspace_ui.open_modal);
    app.workspace_ui.open_page = OpenPage::ChooseFolder;
    app.open_collection_modal(None);
    assert_eq!(
        app.workspace_ui.open_page,
        OpenPage::ChooseFolder,
        "the last page"
    );
    Ok(())
}

#[test]
fn the_start_page_and_the_workspace_tabs_draw_bruno_labels() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    let text = frame(&mut app, &ctx);
    for label in [
        "Bruno",
        "The open source local-first, git-native, lightweight API client.",
        "Collections stored as files",
        "Collaborate through Git",
        "Private by design",
        "Start",
        "Workspace overview",
        "Open or Import collection",
        "Clone a collection from Git",
        "Help",
        "Documentation",
        "Ask the community on Discord",
        "Suggest a feature or report an issue",
        "Or create new",
        "My Workspace",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    app.workspace_ui.home = Some(Home::Overview);
    let text = frame(&mut app, &ctx);
    for label in [
        "Overview",
        "Environments",
        "Collections",
        "Quick Actions",
        "Open Collection",
        "Import Collection",
        "No collections yet",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    app.workspace_ui.home = Some(Home::Environments);
    frame(&mut app, &ctx);
    app.workspace_ui.home = None;
    app.workspace_ui.manage = true;
    let text = frame(&mut app, &ctx);
    for label in [
        "Manage Workspace",
        "+ Create Workspace",
        "My Workspace",
        "Default",
        "Open",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    Ok(())
}

#[test]
fn the_overview_lists_cards_with_their_state() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = js_workspace(dir.path(), "team", "Team", &["api"], true)?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    app.missing.push(dir.path().join("lost"));
    app.workspace_ui.home = Some(Home::Overview);
    let text = frame(&mut app, &ctx);
    for label in [
        "api",
        "remote-only",
        "Not cloned",
        "lost",
        "Failed to open",
        "https://github.com/acme/remote-only",
        "2",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    assert_eq!(
        super::workspace_ui::test_card_menu("open", false, false),
        [
            "Rename",
            "Share",
            crate::fsops::reveal_label(),
            "Connect to Git",
            "Remove",
            "Delete"
        ]
    );
    assert_eq!(
        super::workspace_ui::test_card_menu("open", true, false),
        [
            "Rename",
            "Share",
            crate::fsops::reveal_label(),
            "Copy Git URL",
            "Update Git Remote",
            "Remove Git Remote",
            "Remove",
            "Delete"
        ]
    );
    assert_eq!(
        super::workspace_ui::test_card_menu("ghost", true, false),
        [
            "Clone from Git",
            "Copy Git URL",
            "Remove Git Remote",
            "Remove"
        ]
    );
    assert_eq!(
        super::workspace_ui::test_card_menu("failed", false, false),
        ["Remove"]
    );
    assert!(!super::workspace_ui::test_card_menu("open", true, true).contains(&"Copy Git URL"));
    Ok(())
}

#[test]
fn ghost_rows_clone_copy_and_lose_their_remote() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = js_workspace(dir.path(), "team", "Team", &["api"], true)?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    let ghost = app.ghosts[0].clone();
    app.ghost_command(&ctx, &ghost, crate::sidebar::GhostCommand::Clone);
    assert_eq!(
        app.git_clone
            .as_ref()
            .map(|d| d.url().to_owned())
            .as_deref(),
        Some("https://github.com/acme/remote-only")
    );
    app.git_clone = None;
    app.ghost_command(&ctx, &ghost, crate::sidebar::GhostCommand::RemoveRemote);
    assert!(matches!(
        app.workspace_ui.dialog,
        Some(WsDialog::RemoveRemote(_))
    ));
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Remove Git Remote"), "{text}");
    assert!(text.contains("from its Git remote?"), "{text}");
    // Confirming takes the remote off workspace.yml: no ghost row then.
    wsm::clear_remote(&ws, &ghost.path)?;
    app.reload_ghosts();
    assert!(app.ghosts.is_empty());
    // Connecting a remote to an open collection writes it and .gitignore.
    let api = ws.join("collections/api");
    wsm::set_remote(&ws, &api, "https://github.com/acme/api")?;
    assert!(fs::read_to_string(ws.join(".gitignore"))?.contains("collections/api/"));
    Ok(())
}

#[test]
fn the_workspace_dialogs_draw_bruno_labels() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.open_create_workspace();
    if let Some(WsDialog::Create(form)) = &mut app.workspace_ui.dialog {
        form.name = "Team".into();
        form.folder = "Team".into();
    }
    let text = frame(&mut app, &ctx);
    for label in [
        "Create Workspace",
        "Give your new workspace a name and choose its type to get started.",
        "Name",
        "Folder Name",
        "Location",
        "Browse",
        "Cancel",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    app.workspace_ui.dialog = Some(WsDialog::Rename {
        path: "/w".into(),
        old: "Old".into(),
        name: "Old".into(),
        touched: false,
    });
    let text = frame(&mut app, &ctx);
    assert!(
        text.contains("Rename Workspace") && text.contains("Workspace Name"),
        "{text}"
    );
    app.workspace_ui.dialog = Some(WsDialog::Remove(wsm::Known {
        path: "/w/team".into(),
        name: Some("Team".into()),
        default: false,
    }));
    let text = frame(&mut app, &ctx);
    for label in [
        "Remove Workspace",
        "Are you sure you want to remove workspace ",
        "The workspace will still be available in the file system and can be re-opened later.",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    app.workspace_ui.dialog = Some(WsDialog::ConnectRemote {
        collection: "/w/c".into(),
        name: "api".into(),
        initial: None,
        url: String::new(),
        touched: true,
    });
    let text = frame(&mut app, &ctx);
    for label in [
        "Connect to Git",
        "to a remote Git repository.",
        "Git Remote URL",
        "Git remote URL is required",
        "Connect",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    Ok(())
}

#[test]
fn the_workspace_menu_lists_workspaces_and_bruno_entries() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = js_workspace(dir.path(), "team", "Team", &[], false)?;
    let mut app = app(&ctx)?;
    app.prefs.workspaces.add(&ws);
    app.workspace_ui.known = None;
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600., 600.))),
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |ui| app.workspace_menu(ui));
    });
    let text = painted(&output);
    for label in [
        "My Workspace",
        "Team",
        "Pin",
        "Workspaces",
        "Create workspace",
        "Open workspace",
        "Manage workspaces",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    let sidebar = frame(&mut app, &ctx);
    assert!(sidebar.contains("Collections"), "{sidebar}");
    Ok(())
}

#[test]
fn open_in_terminal_targets_the_workspace_collection_or_folder() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let a = collection(dir.path(), "alpha")?;
    let mut app = app(&ctx)?;
    app.open_collection(&ctx, a.clone(), None);
    pump(&mut app, &ctx, scanned);
    // The launches never carry the folder through a shell; here only the
    // folder chosen is checked.
    let launches = wsm::terminal_launches(&a, wsm::Platform::current(), None)?;
    assert!(launches.iter().all(|l| l.cwd == a));
    // A folder that is gone gives a toast, not a crash.
    app.open_in_terminal(&dir.path().join("gone"));
    Ok(())
}

#[test]
fn the_workspace_git_entry_opens_the_git_page_at_the_workspace() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = js_workspace(dir.path(), "team", "Team", &["api"], false)?;
    let mut app = app(&ctx)?;
    // Not in the default workspace.
    app.show_workspace_git();
    assert!(app.c.git.is_none());
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    app.show_workspace_git();
    assert!(app.c.page == Page::Git);
    assert_eq!(
        app.c.git.as_ref().map(|g| g.root().to_owned()),
        Some(ws.clone())
    );
    assert_eq!(
        app.c.other_git.as_ref().map(|g| g.root().to_owned()),
        Some(ws.join("collections/api"))
    );
    Ok(())
}

#[test]
fn the_workspace_tab_gives_way_to_a_collection_page() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.follow_view();
    app.workspace_ui.home = Some(Home::Overview);
    app.follow_view();
    assert_eq!(
        app.workspace_ui.home,
        Some(Home::Overview),
        "nothing else changed"
    );
    app.new_tab();
    app.follow_view();
    assert_eq!(app.workspace_ui.home, None);
    // With a second tab the request editor replaces the start page.
    let text = frame(&mut app, &ctx);
    assert!(!text.contains("Or create new"), "{text}");
    Ok(())
}

fn listed(ws: &Path) -> Vec<String> {
    wsm::read(ws)
        .unwrap()
        .collections
        .iter()
        .filter_map(|e| e.path.clone())
        .collect()
}

#[test]
fn entries_added_to_the_file_elsewhere_survive_the_apps_changes() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = js_workspace(dir.path(), "team", "Team", &["api", "web"], false)?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    app.store();
    // A git pull adds a collection to workspace.yml while the app runs.
    let mut config = wsm::read(&ws)?;
    config.collections.push(wsm::Entry {
        name: Some("pulled".into()),
        path: Some("collections/pulled".into()),
        remote: None,
    });
    wsm::write(&ws, &config)?;
    let outside = collection(dir.path(), "outside")?;
    app.open_collection(&ctx, outside, None);
    pump(&mut app, &ctx, scanned);
    app.store();
    assert_eq!(
        listed(&ws),
        [
            "collections/api",
            "collections/web",
            "collections/pulled",
            "../outside"
        ]
    );
    app.request_remove(vec![ws.join("collections/api")]);
    app.removal_choice(&ctx, slots::RemovalChoice::Remove);
    app.store();
    assert_eq!(
        listed(&ws),
        ["collections/web", "collections/pulled", "../outside"],
        "only the closed one is taken off"
    );
    // The Overview reads the change on disk without a sync.
    let mut config = wsm::read(&ws)?;
    config.collections[0].remote = Some("https://h/web".into());
    wsm::write(&ws, &config)?;
    let frame = |app: &mut App| {
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.workspace_overview(ui));
        });
    };
    frame(&mut app);
    let key = wsm::path_key(&ws.join("collections/web"));
    assert_eq!(
        app.workspace_ui
            .overview
            .as_ref()
            .and_then(|c| c.remote_of(&key)),
        Some("https://h/web")
    );
    Ok(())
}

#[test]
fn the_first_start_with_workspaces_keeps_the_global_environments_in_reach() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = js_workspace(dir.path(), "team", "Team", &["api"], false)?;
    fs::create_dir_all(ws.join("environments"))?;
    fs::write(
        ws.join("environments/prod.yml"),
        "name: prod\nvariables:\n  - name: host\n    value: x\n",
    )?;
    let solo = collection(dir.path(), "solo")?;
    let mut app = app(&ctx)?;
    let default = app.default_workspace.clone();
    let _ = fs::remove_file(default.join(wsm::FILE));
    // B4 kept these open; the API one is listed in Team's workspace.yml,
    // whose global environments it used.
    app.prefs.open = vec![ws.join("collections/api"), solo.clone()];
    app.migrate_to_workspaces();
    assert!(app.prefs.workspaces.last_opened_workspaces.contains(&ws));
    assert!(
        app.toasts.contains(
            "Global environments now belong to the active workspace. Switch to \"Team\" to use its global environments."
        ),
        "the user is told where the global environments went"
    );
    assert_eq!(wsm::members(&default, &wsm::read(&default)?).len(), 2);
    // Only once: the default workspace exists now.
    app.prefs.workspaces.remove(&ws);
    app.migrate_to_workspaces();
    assert!(!app.prefs.workspaces.last_opened_workspaces.contains(&ws));
    Ok(())
}

#[test]
fn the_workspace_env_file_of_a_run_follows_the_active_workspace() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let ws = js_workspace(dir.path(), "team", "Team", &["api"], false)?;
    fs::write(ws.join(".env"), "B14B_ONLY_IN_WORKSPACE=yes\n")?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &ws)?;
    pump(&mut app, &ctx, scanned);
    app.sync_global(&ctx);
    assert_eq!(app.c.selection.workspace.as_ref(), Some(&ws));
    let mut state = bruno_script::State::default();
    let root = app.c.root.clone().unwrap();
    app.c.selection.load_environment(&root, &mut state)?;
    assert_eq!(
        state
            .vars
            .get("process.env.B14B_ONLY_IN_WORKSPACE")
            .map(String::as_str),
        Some("yes")
    );
    // The default workspace has no .env of its own.
    let default = app.default_workspace.clone();
    app.switch_workspace(&ctx, default);
    app.sync_global(&ctx);
    assert_eq!(app.c.selection.workspace, None);
    Ok(())
}

#[test]
fn a_clone_or_import_finishing_after_a_switch_opens_where_it_started() -> Result<()> {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let one = js_workspace(dir.path(), "one", "One", &["a1"], false)?;
    let two = js_workspace(dir.path(), "two", "Two", &["b1"], false)?;
    let mut app = app(&ctx)?;
    app.open_workspace(&ctx, &one)?;
    pump(&mut app, &ctx, scanned);
    app.open_collection_import();
    assert_eq!(app.workspace_ui.import_origin.as_ref(), Some(&one));
    app.open_workspace(&ctx, &two)?;
    pump(&mut app, &ctx, scanned);
    let imported = collection(dir.path(), "imported")?;
    let origin = app.workspace_ui.import_origin.take();
    app.open_in_workspace(&ctx, origin, vec![imported.clone()]);
    pump(&mut app, &ctx, scanned);
    assert_eq!(
        roots(&app),
        [two.join("collections/b1")],
        "two is untouched"
    );
    assert_eq!(listed(&one), ["collections/a1", "../imported"]);
    app.switch_workspace(&ctx, one.clone());
    pump(&mut app, &ctx, scanned);
    assert_eq!(roots(&app), [one.join("collections/a1"), imported]);
    // Started in the active workspace: it opens here.
    let here = collection(dir.path(), "here")?;
    app.open_in_workspace(&ctx, Some(one.clone()), vec![here.clone()]);
    pump(&mut app, &ctx, scanned);
    assert!(roots(&app).contains(&here));
    Ok(())
}
