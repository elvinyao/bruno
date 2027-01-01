//! B24: the Save Request modal (SaveTransientRequest: New Folder, New
//! collection), driven through the real frame.
use super::smoke_tests::{opened, Harness, LinkedDir};
use super::*;
use std::fs;

/// An untitled request with an edit in the active collection (or in none).
fn untitled(h: &mut Harness, url: &str) -> u64 {
    h.app.new_tab();
    let tab = &mut h.app.c.tabs[h.app.c.active];
    tab.request.url = url.into();
    tab.dirty = true;
    let id = tab.id;
    h.frames(2);
    id
}

/// Click the last `text` painted: the modal's, drawn over the page.
fn click_last(h: &mut Harness, text: &str) {
    h.wait_for(text);
    let at = h
        .painted
        .iter()
        .rev()
        .find(|(t, _)| t == text)
        .map(|(_, r)| *r)
        .unwrap();
    h.click_at(at.center());
}

fn tab(h: &Harness, id: u64) -> Option<&Tab> {
    h.app.c.tabs.iter().find(|t| t.id == id)
}

/// The request files right inside `dir`.
fn requests_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".bru") || n.ends_with(".yml"))
                .filter(|n| {
                    !matches!(
                        n.as_str(),
                        "folder.bru" | "folder.yml" | "opencollection.yml"
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn smoke_save_a_transient_request_into_a_collection_created_in_save_request() -> Result<()> {
    let place = LinkedDir::new()?;
    let mut h = Harness::new()?;
    h.app.prefs.app.general.default_location = place.path().to_string_lossy().into_owned();
    let ctx = h.ctx.clone();
    assert!(h.app.c.root.is_none());
    let id = untitled(&mut h, "https://fresh.test/users");
    h.app.save(&ctx)?;
    h.wait_for("Select Collection");
    assert!(h.app.modal_open());
    h.wait_for("No Collections Yet");
    assert!(!h.shows("Save Request"));
    // The empty state's New collection opens the inline form.
    click_last(&mut h, "New collection");
    h.wait_for("Collection name");
    assert!(h.shows("Select location") || h.shows(&place.path().to_string_lossy()));
    assert!(h.shows("OpenCollection (YAML)"));
    h.type_text("Shop API");
    h.frames(2);
    click_last(&mut h, "Create");
    // The collection is made off the UI thread and opens in the workspace;
    // the untitled tab is still there, unsaved.
    h.until("the collection to open", |h| {
        h.app.c.root.is_some() && h.app.c.scan.is_none()
    });
    h.wait_for("Shop API");
    let root = h.app.c.root.clone().unwrap();
    assert!(crate::fsops::Format::of(&root).extension() == "yml");
    assert!(tab(&h, id).is_some_and(|t| t.dirty && t.file.is_none()));
    assert!(h.app.untitled.is_some());
    // Picking it shows its folders (none) and the Save button.
    let row = super::smoke_tests::find_in(&h, "Shop API", |r| {
        r.top() > 120. && !super::smoke_tests::in_sidebar(r)
    })
    .expect("the collection row");
    h.click_at(row.center());
    h.wait_for("Save Request");
    h.wait_for("No folders available");
    assert!(h.shows("Collections"));
    click_last(&mut h, "Save");
    h.until("the save", |h| h.app.untitled.is_none());
    h.frames(2);
    let saved = root.join("Untitled.yml");
    assert!(saved.is_file(), "{:?}", requests_in(&root));
    let text = fs::read_to_string(&saved)?;
    assert!(text.contains("https://fresh.test/users"), "{text}");
    assert!(
        tab(&h, id).is_some_and(|t| !t.dirty && t.file.as_ref().is_some_and(|(p, _)| *p == saved))
    );
    assert!(!h.app.modal_open());
    Ok(())
}

#[test]
fn smoke_save_request_new_folder_goes_into_it_and_saves_there() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let users = crate::fsops::create_folder(&root, &root, "Users", "users")?;
    let ctx = h.ctx.clone();
    let r = root.clone();
    h.app.scan(&ctx, r);
    h.until("the rescan", |h| h.app.c.scan.is_none());
    let id = untitled(&mut h, "https://x.test/me");
    h.key(Key::S, super::smoke_tests::primary());
    h.wait_for("Save Request");
    assert!(h.shows("Save to Collections"));
    // Typed over the selected name.
    h.type_text("Who am I");
    h.frames(2);
    // The folder list shows Users; going in empties it.
    let users_row = super::smoke_tests::find_in(&h, "Users", |r| {
        r.top() > 150. && !super::smoke_tests::in_sidebar(r)
    })
    .expect("Users");
    h.click_at(users_row.center());
    h.wait_for("No folders available");
    // New Folder, named and created with the check button.
    click_last(&mut h, "New Folder");
    h.wait_for("New Folder name");
    h.type_text("V2 beta");
    h.frames(2);
    click_last(&mut h, "Show filesystem name");
    h.wait_for("V2 beta");
    h.wait_for("Hide filesystem name");
    let check = h
        .find(&super::smoke_tests::glyph(Icon::Check))
        .expect("Create folder");
    h.click_at(check.center());
    h.until("the folder", |h| {
        h.app
            .untitled
            .as_ref()
            .and_then(|f| f.form.as_ref())
            .is_some_and(|f| f.crumbs.len() == 2)
    });
    let v2 = users.join("V2 beta");
    assert!(v2.join("folder.bru").is_file());
    h.wait_for("V2 beta");
    click_last(&mut h, "Save");
    h.until("the save", |h| h.app.untitled.is_none());
    let saved = v2.join("Who am I.bru");
    assert!(saved.is_file(), "{:?}", requests_in(&v2));
    assert!(tab(&h, id).is_some_and(|t| !t.dirty && t.request.name == "Who am I"));
    Ok(())
}

#[test]
fn smoke_save_request_cancel_keeps_the_tab_and_writes_nothing() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let id = untitled(&mut h, "https://x.test/");
    let ctx = h.ctx.clone();
    h.app.save(&ctx)?;
    h.wait_for("Save Request");
    // Shortcuts hold back while it is up.
    h.key(Key::Comma, super::smoke_tests::primary());
    assert!(h.app.c.page != Page::Preferences);
    click_last(&mut h, "Cancel");
    h.until("the modal to close", |h| h.app.untitled.is_none());
    assert!(tab(&h, id).is_some_and(|t| t.dirty && t.file.is_none()));
    assert_eq!(requests_in(&root), vec!["ping.bru".to_owned()]);
    Ok(())
}

#[test]
fn save_request_rejects_a_bad_name_and_numbers_a_taken_one() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    fs::write(
        root.join("Untitled.bru"),
        "meta {\n  name: Untitled\n  type: http\n  seq: 2\n}\n",
    )?;
    let id = untitled(&mut h, "https://x.test/");
    let ctx = h.ctx.clone();
    h.app.save(&ctx)?;
    h.wait_for("Save Request");
    // An empty name and an illegal one are refused with Bruno's toasts.
    let form = |h: &mut Harness| {
        h.app.untitled.as_mut().unwrap().form.as_mut().unwrap().name = String::new()
    };
    form(&mut h);
    click_last(&mut h, "Save");
    h.until("the name error", |h| {
        h.app.toasts.contains("Request name is required")
    });
    h.app.untitled.as_mut().unwrap().form.as_mut().unwrap().name = "a/b".into();
    click_last(&mut h, "Save");
    h.until("the name error", |h| {
        h.app
            .toasts
            .texts()
            .iter()
            .any(|t| t.contains("Invalid character '/'"))
    });
    assert!(h.app.untitled.as_ref().unwrap().form.is_some());
    // A taken file name is numbered, not replaced (writeFileUnique).
    h.app.untitled.as_mut().unwrap().form.as_mut().unwrap().name = "Untitled".into();
    click_last(&mut h, "Save");
    h.until("the save", |h| h.app.untitled.is_none());
    assert!(
        root.join("Untitled 1.bru").is_file(),
        "{:?}",
        requests_in(&root)
    );
    assert!(fs::read_to_string(root.join("Untitled.bru"))?.contains("seq: 2"));
    assert!(tab(&h, id).is_some_and(|t| !t.dirty));
    Ok(())
}

#[test]
fn save_request_search_filters_folders_and_breadcrumbs_go_back() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let alpha = crate::fsops::create_folder(&root, &root, "Alpha", "alpha")?;
    crate::fsops::create_folder(&root, &root, "Beta", "beta")?;
    crate::fsops::create_folder(&root, &alpha, "Inner", "inner")?;
    let ctx = h.ctx.clone();
    h.app.scan(&ctx, root.clone());
    h.until("the rescan", |h| h.app.c.scan.is_none());
    untitled(&mut h, "https://x.test/");
    h.app.save(&ctx)?;
    h.wait_for("Search for folder");
    h.app
        .untitled
        .as_mut()
        .unwrap()
        .form
        .as_mut()
        .unwrap()
        .search = "bet".into();
    h.frames(3);
    let in_modal = |r: Rect| r.top() > 150. && !super::smoke_tests::in_sidebar(r);
    assert!(super::smoke_tests::find_in(&h, "Beta", in_modal).is_some());
    assert!(super::smoke_tests::find_in(&h, "Alpha", in_modal).is_none());
    h.app
        .untitled
        .as_mut()
        .unwrap()
        .form
        .as_mut()
        .unwrap()
        .search = "nothing".into();
    h.frames(3);
    h.wait_for("No folders found");
    h.app
        .untitled
        .as_mut()
        .unwrap()
        .form
        .as_mut()
        .unwrap()
        .search
        .clear();
    h.frames(2);
    let modal = |r: Rect| r.top() > 150. && !super::smoke_tests::in_sidebar(r);
    let row = super::smoke_tests::find_in(&h, "Alpha", modal).unwrap();
    h.click_at(row.center());
    h.frames(2);
    let inner = super::smoke_tests::find_in(&h, "Inner", modal).unwrap();
    h.click_at(inner.center());
    h.frames(2);
    let form = h.app.untitled.as_ref().unwrap().form.as_ref().unwrap();
    assert_eq!(form.dir(), Some(alpha.join("inner")));
    // The collection's breadcrumb goes back to its root.
    click_last(&mut h, "api");
    h.frames(2);
    assert_eq!(
        h.app
            .untitled
            .as_ref()
            .unwrap()
            .form
            .as_ref()
            .unwrap()
            .dir(),
        Some(root)
    );
    Ok(())
}

#[test]
fn new_folder_dirname_follows_the_name_until_edited() {
    let mut new = super::save_request::NewFolder::default();
    new.set_name("My: folder");
    assert_eq!(new.dirname, "My- folder");
    new.editing_filename = true;
    new.set_name("Other");
    assert_eq!(new.dirname, "My- folder");
}

#[test]
fn write_into_numbers_a_taken_name_and_uses_the_collection_format() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("c");
    fs::create_dir_all(&root)?;
    fs::write(
        root.join("opencollection.yml"),
        "opencollection: 1.0.0\ninfo:\n  name: c\n",
    )?;
    let root = bruno_files::paths::canonical(&root)?;
    let request = Request {
        url: "https://a.test".into(),
        method: "GET".into(),
        ..Default::default()
    };
    let first = super::save_request::write_into(&root, &root, "Users", request.clone());
    let second = super::save_request::write_into(&root, &root, "Users", request);
    for outcome in [first, second] {
        match outcome {
            super::untitled_save::Outcome::Saved(Ok(doc)) => assert_eq!(doc.request.name, "Users"),
            _ => panic!("not saved"),
        }
    }
    assert!(root.join("Users.yml").is_file());
    assert!(root.join("Users 1.yml").is_file());
    Ok(())
}

const SHOP: &str = "openapi: 3.0.0\ninfo:\n  title: Shop\n  version: 1.0.0\ncomponents:\n  schemas:\n    Item:\n      type: object\n      properties:\n        id: {type: integer, example: 7}\n        name: {type: string}\npaths:\n  /items/{id}:\n    get:\n      summary: Get item\n      responses:\n        '200':\n          description: ok\n          content:\n            application/json:\n              schema: {$ref: '#/components/schemas/Item'}\n        '404':\n          description: missing\n";

#[test]
fn smoke_create_a_mock_server_from_an_api_spec_and_sync_with_it() -> Result<()> {
    let mut h = Harness::new()?;
    h.app.mocks.servers.ephemeral = true;
    // The sidebar's API Specs and Mock Servers sections start folded.
    h.app.api_specs.collapsed = false;
    h.app.mocks.collapsed = false;
    let dir = LinkedDir::new()?;
    let ws = crate::workspaces::canonical(dir.path()).join("ws");
    fs::create_dir_all(&ws)?;
    crate::workspaces::write(&ws, &crate::workspaces::Config::new("Specs"))?;
    h.app.workspace = ws.clone();
    let location = crate::apispec::default_location(&ws, false, "")?;
    let spec = crate::apispec::create(&ws, "shop.yaml", &location, SHOP)?;
    let ctx = h.ctx.clone();
    h.app.api_specs.refresh(&ctx, &ws);
    h.until("the list", |h| h.app.api_specs.jobs == 0);
    // The spec row's menu: Create Mock Server with the spec chosen.
    let row = h.wait_for("Shop");
    h.click_with(row.center(), egui::PointerButton::Secondary);
    h.click("Create Mock Server");
    h.wait_for("Sync mock responses with API spec");
    let form = |h: &Harness| match &h.app.mocks.dialog {
        Some(crate::mock::ui::Dialog::Server(form)) => Some(form.clone()),
        _ => None,
    };
    let chosen = form(&h).unwrap();
    assert_eq!(chosen.source, crate::mock::store::SourceType::Spec);
    assert_eq!(chosen.spec.as_deref(), Some(spec.as_path()));
    assert!(h.shows("Browse"));
    // Name it; Create reads the spec off the UI thread first.
    if let Some(crate::mock::ui::Dialog::Server(form)) = &mut h.app.mocks.dialog {
        form.name = "Shop mock".into();
    }
    h.frames(2);
    click_last(&mut h, "Create");
    // A slow runner can still be laying the new window out when the first
    // click lands; click Create again while the form is still there (it
    // is disabled while the spec is read, so another click is harmless).
    let mut clicks = 1;
    h.until("the mock server", |h| {
        let done = h.app.mocks.dialog.is_none() && !h.app.mocks.instances.is_empty();
        if !done && clicks < 5 {
            h.frames(10);
            if form(h).is_some() && h.app.mocks.instances.is_empty() {
                click_last(h, "Create");
                clicks += 1;
            }
        }
        done
    });
    let instance = h.app.mocks.instances[0].clone();
    assert_eq!(instance.source_type, crate::mock::store::SourceType::Spec);
    assert_eq!(
        instance.spec_path.as_deref(),
        Some(spec.to_string_lossy().as_ref())
    );
    let routes = h.app.mocks.routes_of(&instance.uid).to_vec();
    let names: Vec<String> = routes
        .iter()
        .filter_map(|r| r.http())
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(names, ["Get item (200 ok)", "Get item (404 missing)"]);
    let first = routes[0].http().unwrap();
    assert_eq!(first.request.url, "/items/:id");
    let body: serde_json::Value = serde_json::from_str(&first.response.content)?;
    assert_eq!(body, serde_json::json!({"id": 7, "name": "string"}));
    // The dashboard's Sync with Spec asks first, then updates the bodies,
    // keeps the names and adds new endpoints.
    fs::write(
        &spec,
        SHOP.replace("example: 7", "example: 8")
            .replace("summary: Get item", "summary: Fetch item")
            + "  /health:\n    get:\n      responses:\n        '200': {description: up}\n",
    )?;
    h.click("Sync with Spec");
    h.wait_for("Sync with API Spec");
    assert!(h.shows("Shop"));
    click_last(&mut h, "Sync");
    h.until("the sync", |h| h.app.mocks.dialog.is_none());
    h.until("the toast", |h| {
        h.app.toasts.contains("Synced 3 mock response(s) with spec")
    });
    let routes = h.app.mocks.routes_of(&instance.uid).to_vec();
    let names: Vec<String> = routes
        .iter()
        .filter_map(|r| r.http())
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(
        names,
        ["Get item (200 ok)", "Get item (404 missing)", "GET /health"]
    );
    let body: serde_json::Value =
        serde_json::from_str(&routes[0].http().unwrap().response.content)?;
    assert_eq!(body["id"], 8);
    Ok(())
}

#[test]
fn smoke_find_bar_replace_all_in_a_code_editor_and_undo_it() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, request, _) = opened(dir.path(), "/ping")?;
    super::smoke_tests::open_request(&mut h, &request);
    let active = h.app.c.active;
    h.app.c.tabs[active].request.tests = "aaa bbb aaa\nAAA".into();
    h.app.c.tabs[active].section = crate::editor::Section::Tests;
    h.frames(3);
    let text = h.wait_for("aaa bbb aaa\nAAA");
    h.click_at(text.left_top() + vec2(4., 6.));
    // Ctrl+H opens the bar with the replace row.
    h.key(Key::H, Modifiers::CTRL);
    h.wait_for("Replace...");
    h.type_text("aaa");
    h.frames(2);
    h.wait_for("1 / 3");
    let replace = h.wait_for("Replace...");
    h.click_at(replace.center());
    h.type_text("c$1");
    h.frames(2);
    click_last(&mut h, "Replace all");
    h.frames(2);
    // Every match, case-insensitively by default, with literal text.
    assert_eq!(h.app.c.tabs[active].request.tests, "c$1 bbb c$1\nc$1");
    assert!(h.app.c.tabs[active].dirty);
    // Regex: only the lower-case pair, by pattern.
    h.app.c.tabs[active].request.tests = "a1 b2 a3".into();
    h.frames(2);
    let query = h.wait_for("aaa");
    h.click_at(query.center());
    h.key(Key::A, super::smoke_tests::primary());
    h.type_text("a\\d");
    click_last(&mut h, ".*");
    h.frames(2);
    h.wait_for("1 / 2");
    click_last(&mut h, "Replace all");
    h.frames(2);
    assert_eq!(h.app.c.tabs[active].request.tests, "c$1 b2 c$1");
    // The editor's undo takes the replace back.
    let text = h.wait_for("c$1 b2 c$1");
    // Below the bar, which floats over the editor's top right.
    h.click_at(pos2(text.left() + 10., text.bottom() + 90.));
    h.frames(2);
    h.key(Key::Z, super::smoke_tests::primary());
    h.frames(2);
    assert_eq!(h.app.c.tabs[active].request.tests, "a1 b2 a3");
    Ok(())
}

/// A frame of Markdown preview `text` with `events`: what it painted and
/// what it asked the platform to copy.
fn preview(
    ctx: &egui::Context,
    text: &str,
    events: Vec<egui::Event>,
) -> (Vec<(String, Rect)>, Vec<String>) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
        events,
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |ui| crate::markdown::view(ui, text));
    });
    let copied = output
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    (super::b16_qa_tests::texts(&output), copied)
}

#[test]
fn preview_code_blocks_copy_their_code_and_links_show_a_hover_card() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let doc = "See [the docs](https://docs.example.com/a) now.\n\n```js\nconst a = 1;\nconst b = 2;\n```\n";
    preview(&ctx, doc, vec![]);
    let (painted, _) = preview(&ctx, doc, vec![]);
    let code = painted
        .iter()
        .find(|(t, _)| t == "const a = 1;\nconst b = 2;")
        .unwrap()
        .1;
    // The copy button sits at the block's top right: the block spans the
    // panel (800 wide, 8 margin) and its text starts 10 below its top.
    let press = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let target = pos2(792. - 18., code.top() - 10. + 18.);
    preview(&ctx, doc, vec![egui::Event::PointerMoved(target)]);
    preview(&ctx, doc, vec![press(target, true)]);
    let (_, copied) = preview(&ctx, doc, vec![press(target, false)]);
    assert_eq!(copied, ["const a = 1;\nconst b = 2;"]);
    // Hovering the link shows its card with the address.
    let link = painted.iter().find(|(t, _)| t == "the docs").unwrap().1;
    let (painted, _) = preview(&ctx, doc, vec![egui::Event::PointerMoved(link.center())]);
    let (painted, _) = if painted
        .iter()
        .any(|(t, _)| t == "https://docs.example.com/a")
    {
        (painted, vec![])
    } else {
        preview(&ctx, doc, vec![])
    };
    assert!(painted
        .iter()
        .any(|(t, _)| t == "https://docs.example.com/a"));
    // It stays while the pointer moves onto it, and goes once it leaves.
    let card = painted
        .iter()
        .find(|(t, _)| t == "https://docs.example.com/a")
        .unwrap()
        .1;
    preview(&ctx, doc, vec![egui::Event::PointerMoved(card.center())]);
    let (painted, _) = preview(&ctx, doc, vec![]);
    assert!(painted
        .iter()
        .any(|(t, _)| t == "https://docs.example.com/a"));
    preview(&ctx, doc, vec![egui::Event::PointerMoved(pos2(700., 500.))]);
    std::thread::sleep(std::time::Duration::from_millis(250));
    let mut gone = false;
    for _ in 0..30 {
        let (painted, _) = preview(&ctx, doc, vec![]);
        if !painted
            .iter()
            .any(|(t, _)| t == "https://docs.example.com/a")
        {
            gone = true;
            break;
        }
    }
    assert!(gone);
}

#[test]
fn overview_counts_the_first_load_of_the_collection() -> Result<()> {
    let dir = LinkedDir::new()?;
    let mut h = Harness::new()?;
    let (root, _) = super::smoke_tests::collection(dir.path(), "https://x.test")?;
    fs::write(
        root.join("two.bru"),
        "meta {\n  name: Two\n  type: http\n  seq: 2\n}\n",
    )?;
    h.app
        .validity_hold
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root.clone());
    h.until("the scan", |h| {
        h.app.c.scan.is_none() && h.app.c.root.is_some()
    });
    h.app.c.page = Page::Overview;
    h.wait_for("0 out of 2 requests in the collection loaded");
    h.app
        .validity_hold
        .store(false, std::sync::atomic::Ordering::Relaxed);
    h.wait_for("2 requests in collection");
    assert!(h.app.c.loaded && h.app.c.loading.is_none());
    // A later scan (a save, a rescan) does not count again.
    h.app
        .validity_hold
        .store(true, std::sync::atomic::Ordering::Relaxed);
    h.app.scan(&ctx, root);
    h.until("the rescan", |h| {
        h.app.c.scan.is_none() && h.app.c.validity.is_some()
    });
    h.frames(2);
    assert!(h.shows("2 requests in collection"));
    assert!(!h.shows("out of 2 requests"));
    h.app
        .validity_hold
        .store(false, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

#[test]
fn smoke_installed_packages_offer_switch_to_developer_mode() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    assert!(!h.app.c.selection.modules);
    let report = serde_json::json!({"needsInstall": ["left-pad"]});
    let mut dialog = super::install_packages::PackageDialog::for_import(&report, &root).unwrap();
    dialog.result = Some(crate::npminstall::Outcome {
        success: true,
        installed: vec!["left-pad".into()],
        ..Default::default()
    });
    h.app.package_report = Some(dialog);
    h.wait_for("External modules require Developer Mode");
    assert!(h.shows("this collection is currently running in Safe Mode"));
    click_last(&mut h, "Switch to Developer Mode");
    h.until("the switch", |h| h.app.c.selection.modules);
    assert!(h.app.toasts.contains("Developer Mode enabled"));
    h.wait_for(
        "This collection runs in Developer Mode - your scripts can use these packages right away.",
    );
    assert!(!h.shows("External modules require Developer Mode"));
    Ok(())
}

/// Create from a spec whose `$ref` chain is too long for Bruno's
/// generator: the server is still made, the error shows as a toast and the
/// app does not crash (the generator runs on the spec reader thread).
#[test]
fn creating_from_a_spec_with_a_huge_ref_chain_shows_the_error() -> Result<()> {
    let mut h = Harness::new()?;
    h.app.mocks.servers.ephemeral = true;
    // The sidebar's API Specs and Mock Servers sections start folded.
    h.app.api_specs.collapsed = false;
    h.app.mocks.collapsed = false;
    let dir = LinkedDir::new()?;
    let ws = crate::workspaces::canonical(dir.path()).join("ws");
    fs::create_dir_all(&ws)?;
    crate::workspaces::write(&ws, &crate::workspaces::Config::new("Specs"))?;
    h.app.workspace = ws.clone();
    let mut schemas = serde_json::Map::new();
    for i in 0..50_000 {
        schemas.insert(
            format!("S{i}"),
            serde_json::json!({"$ref": format!("#/components/schemas/S{}", i + 1)}),
        );
    }
    let text = serde_json::json!({"openapi":"3.0.0","info":{"title":"Chain","version":"1"},
        "components":{"schemas": schemas},
        "paths":{"/a":{"get":{"responses":{"200":{"description":"ok","content":{"application/json":{"schema":{"$ref":"#/components/schemas/S0"}}}}}}}}})
    .to_string();
    let location = crate::apispec::default_location(&ws, false, "")?;
    let path = crate::apispec::create(&ws, "chain.json", &location, &text)?;
    let ctx = h.ctx.clone();
    h.app.api_specs.refresh(&ctx, &ws);
    h.until("the list", |h| h.app.api_specs.jobs == 0);
    let row = h.wait_for("Chain");
    h.click_with(row.center(), egui::PointerButton::Secondary);
    h.click("Create Mock Server");
    h.wait_for("Sync mock responses with API spec");
    if let Some(crate::mock::ui::Dialog::Server(form)) = &mut h.app.mocks.dialog {
        form.name = "Chain mock".into();
    }
    // The spec is read, and its responses generated, off the UI thread.
    h.until("the spec", |h| h.app.mocks.spec_now(&path).is_some());
    h.frames(2);
    click_last(&mut h, "Create");
    h.until("the mock server", |h| {
        h.app.mocks.dialog.is_none() && !h.app.mocks.instances.is_empty()
    });
    h.until("the error", |h| {
        h.app.toasts.contains(crate::mock::spec::TOO_DEEP)
    });
    let uid = h.app.mocks.instances[0].uid.clone();
    assert!(h.app.mocks.routes_of(&uid).is_empty());
    Ok(())
}

/// Leave the active collection open in the list but show the app's own
/// state (no collection open: Bruno's scratch collection).
fn no_collection_shown(h: &mut Harness) -> Result<PathBuf> {
    let root = h.app.c.root.clone().unwrap();
    h.app.adopt_current();
    let i = h.app.current.unwrap();
    let mut empty = Box::new(slots::CollectionState::new(h.app.next())?);
    std::mem::swap(&mut h.app.c, &mut empty);
    h.app.collections[i].parked = Some(empty);
    h.app.current = None;
    h.frames(2);
    assert!(h.app.c.root.is_none());
    Ok(root)
}

/// With no collection open, saving an untitled request into an open
/// collection closes the transient tab and opens the saved request in
/// that collection (Bruno's scratch flow), which comes on screen.
#[test]
fn saving_with_no_collection_open_into_an_open_collection_opens_it_there() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = no_collection_shown(&mut h)?;
    let ctx = h.ctx.clone();
    let id = untitled(&mut h, "https://scratch.test/x");
    h.app.save(&ctx)?;
    h.wait_for("Select Collection");
    let row = super::smoke_tests::find_in(&h, "api", |r| {
        r.top() > 120. && !super::smoke_tests::in_sidebar(r)
    })
    .expect("the collection row");
    h.click_at(row.center());
    h.wait_for("Save Request");
    if let Some(form) = h.app.untitled.as_mut().and_then(|f| f.form.as_mut()) {
        form.name = "Kept".into();
    }
    h.frames(1);
    click_last(&mut h, "Save");
    h.until("the save", |h| h.app.untitled.is_none());
    let saved = root.join("Kept.bru");
    assert!(saved.is_file());
    h.until("the collection on screen", |h| {
        h.app.c.root.as_deref() == Some(root.as_path())
            && h.app.c.scan.is_none()
            && h.app.c.tabs.get(h.app.c.active).and_then(|t| t.path()) == Some(saved.as_path())
    });
    assert!(
        h.app.c.tabs.iter().all(|t| t.id != id),
        "the transient tab closed"
    );
    assert!(
        h.app.c.sidebar.tree.rows.iter().any(|r| r.path == saved),
        "rescanned"
    );
    Ok(())
}

/// The same with another untitled request left without a collection: it
/// is kept on screen, and the saved request opens in the collection in
/// the background.
#[test]
fn saving_with_no_collection_open_keeps_the_other_untitled_requests() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = no_collection_shown(&mut h)?;
    let ctx = h.ctx.clone();
    let other = untitled(&mut h, "https://scratch.test/other");
    let id = untitled(&mut h, "https://scratch.test/saved");
    h.app.save(&ctx)?;
    h.wait_for("Select Collection");
    let row = super::smoke_tests::find_in(&h, "api", |r| {
        r.top() > 120. && !super::smoke_tests::in_sidebar(r)
    })
    .expect("the collection row");
    h.click_at(row.center());
    h.wait_for("Save Request");
    click_last(&mut h, "Save");
    h.until("the save", |h| h.app.untitled.is_none());
    h.frames(3);
    assert!(h.app.c.root.is_none(), "still no collection on screen");
    assert!(h.app.c.tabs.iter().all(|t| t.id != id));
    assert!(h
        .app
        .c
        .tabs
        .iter()
        .any(|t| t.id == other && t.dirty && t.file.is_none()));
    let saved = root.join("Untitled.bru");
    assert!(saved.is_file());
    let open_there = h
        .app
        .in_collection(&root, |app| {
            app.c.tabs.iter().any(|t| t.path() == Some(saved.as_path()))
        })
        .unwrap();
    assert!(open_there);
    Ok(())
}

/// A collection made with no collection open whose first scan fails
/// leaves the app's own state, and its untitled request, as it was; a
/// later open of another collection adopts nothing.
#[test]
fn a_new_collection_whose_first_scan_fails_keeps_the_untitled_request() -> Result<()> {
    let dir = LinkedDir::new()?;
    let mut h = Harness::new()?;
    let ctx = h.ctx.clone();
    let id = untitled(&mut h, "https://kept.test/");
    // Gone before it is read: its scan fails.
    let bad = crate::workspaces::canonical(dir.path()).join("gone-collection");
    h.app.adopt_drafts = Some(bad.clone());
    h.app.open_collection(&ctx, bad.clone(), None);
    h.until("the failed scan", |h| {
        h.app.c.scan.is_none() && h.app.collection_index(&bad).is_none()
    });
    h.app.error = None;
    h.frames(2);
    assert!(h.app.current.is_none());
    assert!(h.app.c.root.is_none());
    assert!(tab(&h, id).is_some_and(|t| t.dirty && t.file.is_none()));
    assert!(h.app.adopt_drafts.is_none());
    Ok(())
}

/// A window close while the Save Request modal is up says why it waits
/// and puts the focus back in the modal.
#[test]
fn closing_the_window_with_the_save_request_modal_up_says_so() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let ctx = h.ctx.clone();
    let id = untitled(&mut h, "https://close.test/");
    h.app.save(&ctx)?;
    h.wait_for("Save Request");
    let commands = h.request_close();
    assert!(commands.contains(&egui::ViewportCommand::CancelClose));
    h.until("the toast", |h| {
        h.app
            .toasts
            .contains("Save or cancel the request in the Save Request dialog first")
    });
    assert!(h.app.untitled.as_ref().is_some_and(|f| f.form.is_some()));
    assert!(tab(&h, id).is_some_and(|t| t.dirty));
    Ok(())
}

/// An install that reports an empty `installed` list shows that list, as
/// Bruno's `installResult.installed || needsInstall` (an empty array is
/// still the list): no package names, and a count of 0.
#[test]
fn an_empty_installed_list_shows_no_names_like_bruno() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let report = serde_json::json!({"needsInstall": ["left-pad"]});
    let mut dialog = super::install_packages::PackageDialog::for_import(&report, &root).unwrap();
    dialog.result = Some(crate::npminstall::Outcome {
        success: true,
        installed: Vec::new(),
        ..Default::default()
    });
    h.app.package_report = Some(dialog);
    h.wait_for("External modules require Developer Mode");
    assert!(h.shows("Installed 0 packages into this collection."));
    assert!(h.shows(
        "Custom npm packages (such as ) are installed, but this collection is currently running in Safe Mode."
    ));
    Ok(())
}
