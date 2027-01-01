//! B17: mock servers in the app: the sidebar section, Create / Settings,
//! the dashboard and its tabs, the mock response page, Try, the dialogs
//! and the quit flow. Servers bind 127.0.0.1 port 0 and are stopped.
use super::*;
use crate::mock::pages::{DashTab, Page as MockPage, RequestTab};
use crate::mock::store::{InstanceInput, SourceType};
use crate::mock::ui::{Dialog, Host, ServerForm, SideCommand};
use std::{fs, time::Duration};

fn screen() -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1300., 820.))),
        ..Default::default()
    }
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

/// The sidebar's mock section, the mock page and the dialogs.
fn frame(app: &mut App, ctx: &egui::Context) -> String {
    let mut text = String::new();
    for _ in 0..3 {
        let output = ctx.run(screen(), |ctx| {
            app.mock_frame(ctx);
            SidePanel::left("files").show(ctx, |ui| app.mock_section(ui));
            CentralPanel::default().show(ctx, |ui| {
                if app.mock_page_shown() {
                    app.mock_page(ui);
                }
            });
            app.mock_dialogs(ctx);
        });
        text = painted(&output);
    }
    text
}

fn app_in(ctx: &egui::Context, workspace: &Path) -> App {
    crate::theme::install(ctx);
    let mut app = App::new(ctx).unwrap();
    app.workspace = workspace.to_owned();
    app.mocks.servers.ephemeral = true;
    // The sidebar's Mock Servers section starts folded (Bruno's accordion).
    app.mocks.collapsed = false;
    app
}

fn with_host<R>(app: &mut App, f: impl FnOnce(&mut crate::mock::ui::Mocks, &Host<'_>) -> R) -> R {
    let refs = app.mock_collections();
    let host = Host {
        workspace: &app.workspace,
        runtime: &app.runtime,
        collections: &refs,
        specs: &[],
    };
    f(&mut app.mocks, &host)
}

fn create(app: &mut App, name: &str) -> String {
    with_host(app, |mocks, host| {
        mocks
            .save_instance(
                host,
                &InstanceInput {
                    name: name.into(),
                    port: 4100,
                    source_type: SourceType::Manual,
                    ..Default::default()
                },
            )
            .unwrap()
            .uid
    })
}

fn toasts(app: &App) -> Vec<String> {
    app.toasts.texts().into_iter().map(str::to_owned).collect()
}

#[test]
fn the_section_shows_its_empty_state_and_the_plus_opens_create() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(&ctx, dir.path());
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Mock Servers"), "{text}");
    assert!(text.contains("No mock servers yet."), "{text}");
    assert!(text.contains("Use the + button to create one."), "{text}");
    with_host(&mut app, |mocks, host| {
        mocks.side_command(host, SideCommand::Create)
    });
    let text = frame(&mut app, &ctx);
    for label in [
        "Create Mock Server",
        "Name",
        "Source",
        "Collection",
        "API Spec",
        "Standalone",
        "Advanced settings",
        "Bruno will pick the next available port automatically.",
        "Create",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // No collection is open: the form starts on Standalone.
    let Some(Dialog::Server(form)) = &app.mocks.dialog else {
        panic!("no form")
    };
    assert_eq!(form.source, SourceType::Manual);
    assert!(
        text.contains("A standalone mock server has no source."),
        "{text}"
    );
}

#[test]
fn create_writes_the_file_and_opens_the_dashboard() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(&ctx, dir.path());
    frame(&mut app, &ctx);
    let mut form = ServerForm {
        name: "Pets".into(),
        source: SourceType::Manual,
        port: "4200".into(),
        delay: "0".into(),
        advanced: true,
        ..Default::default()
    };
    assert!(with_host(&mut app, |mocks, host| mocks.submit_server(host, &mut form)));
    let file = dir.path().join("mocks").join("Pets.yml");
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("  name: Pets\n"), "{text}");
    assert_eq!(app.mocks.instances.len(), 1);
    assert!(app.mock_page_shown());
    let page = frame(&mut app, &ctx);
    assert!(toasts(&app).iter().any(|t| t == "Mock server created"));
    for label in [
        "Source: Standalone",
        "Stopped",
        "Delay (ms)",
        "Start Server",
        "Responses",
        "Routes",
        "Request Log",
        "New Mock Response",
        "No mock responses yet",
    ] {
        assert!(page.contains(label), "{label}: {page}");
    }
    // A second server of the same name is refused.
    let mut again = ServerForm {
        name: " pets ".into(),
        source: SourceType::Manual,
        port: "4201".into(),
        delay: "0".into(),
        advanced: true,
        ..Default::default()
    };
    assert!(!with_host(&mut app, |mocks, host| mocks
        .submit_server(host, &mut again)));
    assert_eq!(
        again.name_error.as_deref(),
        Some("A mock server with this name already exists")
    );
    // A port out of range.
    let mut bad = ServerForm {
        name: "Other".into(),
        source: SourceType::Manual,
        port: "70000".into(),
        advanced: true,
        ..Default::default()
    };
    assert!(!with_host(&mut app, |mocks, host| mocks.submit_server(host, &mut bad)));
    assert_eq!(
        bad.port_error.as_deref(),
        Some("Port must be 65535 or less")
    );
}

#[test]
fn rows_list_servers_and_their_responses() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(&ctx, dir.path());
    let uid = create(&mut app, "Orders");
    with_host(&mut app, |mocks, host| {
        let mut form = crate::mock::ui::ResponseForm {
            server: uid.clone(),
            name: "List orders".into(),
            status: 200,
            body_type: "json".into(),
            ..Default::default()
        };
        mocks.create_response(host, &form).unwrap();
        form.name = "One order".into();
        mocks.create_response(host, &form).unwrap();
    });
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Orders"), "{text}");
    assert!(text.contains('2'), "count: {text}");
    assert!(!text.contains("List orders"), "collapsed: {text}");
    with_host(&mut app, |mocks, host| {
        mocks.side_command(host, SideCommand::Toggle(uid.clone()))
    });
    let text = frame(&mut app, &ctx);
    assert!(
        text.contains("List orders") && text.contains("One order"),
        "{text}"
    );
    // Clone a response, then rename and delete it.
    let response = app.mocks.routes_of(&uid)[0].uid().to_owned();
    with_host(&mut app, |mocks, host| {
        mocks.side_command(
            host,
            SideCommand::CloneResponse(uid.clone(), response.clone()),
        )
    });
    let names: Vec<String> = app
        .mocks
        .routes_of(&uid)
        .iter()
        .map(|r| r.name().to_owned())
        .collect();
    assert_eq!(names, ["List orders", "One order", "List orders copy"]);
    let copy = app.mocks.routes_of(&uid)[2].uid().to_owned();
    assert!(with_host(&mut app, |mocks, host| mocks
        .rename_response(host, &uid, &copy, "Renamed")));
    assert_eq!(app.mocks.routes_of(&uid)[2].name(), "Renamed");
    with_host(&mut app, |mocks, _| mocks.open_delete_response(&uid, &copy));
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Delete Mock Response"), "{text}");
    assert!(with_host(&mut app, |mocks, host| mocks
        .delete_response(host, &uid, &copy)));
    assert_eq!(app.mocks.routes_of(&uid).len(), 2);
}

#[test]
fn a_running_server_answers_and_logs_in_the_dashboard() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(&ctx, dir.path());
    let uid = create(&mut app, "Live");
    with_host(&mut app, |mocks, host| {
        let form = crate::mock::ui::ResponseForm {
            server: uid.clone(),
            name: "Root".into(),
            status: 201,
            body_type: "text".into(),
            ..Default::default()
        };
        mocks.create_response(host, &form).unwrap();
        mocks.open_dashboard(&uid);
        mocks.start(host, &uid);
    });
    let port = app.mocks.servers.get(&uid).unwrap().port;
    let text = frame(&mut app, &ctx);
    assert!(text.contains(&format!("Running on port {port}")), "{text}");
    assert!(text.contains(&format!("http://localhost:{port}")), "{text}");
    assert!(
        text.contains("1 routes") && text.contains("1 responses"),
        "{text}"
    );
    assert!(text.contains("Stop Server"), "{text}");
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let status = app.runtime.block_on(async {
        client
            .get(format!("http://127.0.0.1:{port}/"))
            .send()
            .await
            .unwrap()
            .status()
            .as_u16()
    });
    assert_eq!(status, 201);
    app.runtime.block_on(async {
        client
            .get(format!("http://127.0.0.1:{port}/missing"))
            .send()
            .await
            .unwrap();
    });
    if let Some(MockPage::Dashboard(dash)) = &mut app.mocks.page {
        dash.tab = DashTab::Log;
    }
    let text = frame(&mut app, &ctx);
    for label in [
        "Match",
        "Status",
        "2 requests",
        "Clear",
        "Time",
        "Mock Response",
        "No Match",
        "Root",
        "/missing",
        // The newest entry's trace is open.
        "No route matched this request",
        "Available routes",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    if let Some(MockPage::Dashboard(dash)) = &mut app.mocks.page {
        dash.tab = DashTab::Routes;
    }
    let text = frame(&mut app, &ctx);
    for label in [
        "Search routes",
        "All Methods",
        "Method",
        "Path",
        "Default",
        "Source",
        "Hits",
        "mock-response",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // Stop, then quit stops anything still running.
    app.mocks.stop(&uid);
    let start = std::time::Instant::now();
    while app.mocks.status(&uid) == crate::mock::server::Status::Stopping {
        assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(crate::mock::server::port_free(port));
    with_host(&mut app, |mocks, host| mocks.start(host, &uid));
    let port = app.mocks.servers.get(&uid).unwrap().port;
    eframe::App::on_exit(&mut app, None);
    assert!(app.mocks.servers.get(&uid).is_none());
    let start = std::time::Instant::now();
    while !crate::mock::server::port_free(port) {
        assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_collection_server_needs_its_collection_open_and_syncs_examples() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("shop");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"Shop","type":"collection"}"#,
    )
    .unwrap();
    fs::write(
        root.join("item.bru"),
        "meta {\n  name: Get item\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{host}}/items/{{id}}\n  body: none\n  auth: none\n}\n\nexample {\n  name: Found\n  description: An item\n  \n  request: {\n    url: {{host}}/items/{{id}}\n    method: GET\n    mode: none\n  }\n\n  response: {\n    status: {\n      code: 200\n      text: OK\n    }\n\n    body: {\n      type: json\n      content: '''\n        {\"id\": 1}\n      '''\n    }\n  }\n}\n",
    )
    .unwrap();
    let root = root.canonicalize().unwrap();
    let ws = dir.path().join("ws");
    fs::create_dir_all(&ws).unwrap();
    let mut app = app_in(&ctx, &ws);
    app.collections.push(slots::Open {
        root: root.clone(),
        parked: None,
    });
    let refs = app.mock_collections();
    assert_eq!(refs[0].name, "Shop");
    let mut form = ServerForm {
        name: "Shop mock".into(),
        source: SourceType::Collection,
        collection: Some(root.clone()),
        port: "4300".into(),
        delay: "0".into(),
        sync: true,
        advanced: true,
        ..Default::default()
    };
    // The examples are read off the UI thread first: Create waits for them.
    assert!(!with_host(&mut app, |mocks, host| mocks.submit_server(host, &mut form)));
    assert!(app.mocks.instances.is_empty());
    let start = std::time::Instant::now();
    while app.mocks.scanned(&root).is_none() {
        assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(with_host(&mut app, |mocks, host| mocks.submit_server(host, &mut form)));
    let uid = app.mocks.instances[0].uid.clone();
    let routes = app.mocks.routes_of(&uid).to_vec();
    assert_eq!(routes.len(), 1);
    let route = routes[0].http().unwrap();
    assert_eq!(route.name, "Found (mock)");
    assert_eq!(route.request.url, "/items/:id");
    assert_eq!(route.response.content, "{\"id\": 1}");
    let text = fs::read_to_string(&app.mocks.instances[0].pathname).unwrap();
    assert!(text.contains("    type: opencollection\n"), "{text}");
    assert!(text.contains("      example: Found\n"), "{text}");
    // The dashboard names the collection; Sync asks first.
    let page = frame(&mut app, &ctx);
    assert!(page.contains("Source: Shop"), "{page}");
    assert!(page.contains("Sync with Examples"), "{page}");
    app.mocks.dialog = Some(Dialog::SyncExamples {
        server: uid.clone(),
    });
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Sync with Collection Examples"), "{text}");
    assert!(with_host(&mut app, |mocks, host| mocks.sync_examples(host, &uid)));
    assert_eq!(app.mocks.routes_of(&uid).len(), 1);
    // Closed collection: Start is refused with Bruno's message.
    app.collections.clear();
    with_host(&mut app, |mocks, host| mocks.start(host, &uid));
    assert!(app.mocks.servers.get(&uid).is_none());
    frame(&mut app, &ctx);
    assert!(toasts(&app)
        .iter()
        .any(|t| t == "Selected collection is not available."));
}

#[test]
fn the_response_page_edits_rules_and_tries_them() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(&ctx, dir.path());
    let uid = create(&mut app, "Rules");
    with_host(&mut app, |mocks, host| {
        let form = crate::mock::ui::ResponseForm {
            server: uid.clone(),
            name: "Admins".into(),
            status: 200,
            body_type: "json".into(),
            ..Default::default()
        };
        mocks.create_response(host, &form).unwrap();
    });
    // Create opened the page.
    let text = frame(&mut app, &ctx);
    for label in [
        "Admins",
        "Edit",
        "Delete",
        "Rules",
        "Demo Request",
        "No rules yet",
        "Add Rule",
        "Learn more",
        "Expected",
        "Headers",
        "Start Server",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    let Some(MockPage::Response(page)) = &mut app.mocks.page else {
        panic!("no page")
    };
    page.editing = true;
    page.draft.request.url = "/users/:id".into();
    page.draft
        .rules
        .conditions
        .push(crate::mock::file::Condition {
            target: "header".into(),
            key: "x-role".into(),
            operator: "eq".into(),
            value: "admin".into(),
        });
    page.draft.response.content = "{\"admin\":true}".into();
    let text = frame(&mut app, &ctx);
    for label in [
        "Target",
        "Key",
        "Operator",
        "Value",
        "All rules (AND)",
        "Save",
        "Cancel",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // Closing with edits asks first.
    assert!(app.mocks.page_dirty());
    with_host(&mut app, |mocks, host| assert!(mocks.save_page(host)));
    assert!(!app.mocks.page_dirty());
    let file = fs::read_to_string(&app.mocks.instances[0].pathname).unwrap();
    assert!(file.contains("        url: /users/:id\n"), "{file}");
    assert!(file.contains("    match:\n      operation: all\n      conditions:\n        - source: header\n          key: x-role\n          operator: eq\n          value: admin\n"), "{file}");
    // The demo request shows what matches.
    if let Some(MockPage::Response(page)) = &mut app.mocks.page {
        page.request_tab = RequestTab::Demo;
    }
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Auto-generated from the rules"), "{text}");
    assert!(text.contains("x-role") && text.contains("admin"), "{text}");
    // Try against the running server: the Try Result tab.
    with_host(&mut app, |mocks, host| {
        mocks.start(host, &uid);
        mocks.try_page(host);
    });
    let start = std::time::Instant::now();
    while !app
        .mocks
        .try_results
        .contains_key(app.mocks.routes_of(&uid)[0].uid())
    {
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(10)),
            "no try result"
        );
        app.mocks.tick(&app.workspace.clone());
        std::thread::sleep(Duration::from_millis(10));
    }
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Try Result"), "{text}");
    assert!(text.contains("{\"admin\":true}"), "{text}");
    assert!(toasts(&app)
        .iter()
        .any(|t| t.starts_with("Mock returned 200")));
    // Open as New Request needs a collection, then makes a tab with the
    // demo request.
    with_host(&mut app, |mocks, host| mocks.open_as_request(host));
    app.mock_frame(&ctx);
    assert!(toasts(&app)
        .iter()
        .any(|t| t == "Open a collection in this workspace to create a request"));
    let root = dir.path().join("c");
    fs::create_dir_all(&root).unwrap();
    app.collections.push(slots::Open { root, parked: None });
    with_host(&mut app, |mocks, host| mocks.open_as_request(host));
    app.mock_frame(&ctx);
    let tab = &app.c.tabs[app.c.active];
    assert!(
        tab.request.url.contains("/users/:id"),
        "{}",
        tab.request.url
    );
    assert_eq!(tab.request.headers[0].name, "x-role");
    assert!(!app.mock_page_shown());
    app.mocks.servers.stop_all();
}

#[test]
fn settings_clone_rename_and_delete() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(&ctx, dir.path());
    let uid = create(&mut app, "Base");
    with_host(&mut app, |mocks, host| {
        mocks
            .create_response(
                host,
                &crate::mock::ui::ResponseForm {
                    server: uid.clone(),
                    name: "R".into(),
                    status: 200,
                    body_type: "json".into(),
                    ..Default::default()
                },
            )
            .unwrap();
    });
    app.mocks.open_settings(&uid);
    let text = frame(&mut app, &ctx);
    for label in [
        "Mock Server Settings",
        "Port",
        "Response delay (ms)",
        "Save",
        "Delete",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    app.mocks.open_clone(&uid);
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Clone Mock Server"), "{text}");
    assert!(
        text.contains("Clones mock responses and server settings."),
        "{text}"
    );
    let Some(Dialog::Clone { name, .. }) = &app.mocks.dialog else {
        panic!()
    };
    assert_eq!(name, "Base copy");
    app.mocks.open_rename(&uid);
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Rename Mock Server"), "{text}");
    app.mocks.open_delete(&uid);
    let text = frame(&mut app, &ctx);
    assert!(text.contains("Delete Mock Server"), "{text}");
    assert!(text.contains("Are you sure you want to delete"), "{text}");
    let path = app.mocks.instances[0].pathname.clone();
    with_host(&mut app, |mocks, host| mocks.delete_server(host, &uid));
    assert!(!path.exists());
    assert!(app.mocks.instances.is_empty());
    assert!(!app.mock_page_shown());
}

#[test]
fn files_changed_on_disk_are_read_again() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(&ctx, dir.path());
    frame(&mut app, &ctx);
    assert!(app.mocks.instances.is_empty());
    let mocks = dir.path().join("mocks");
    fs::create_dir_all(&mocks).unwrap();
    fs::write(
        mocks.join("ext.yml"),
        "mockserver: 2.0.0\ninfo:\n  name: External\n  type: mock\nconfig:\n  port: 4500\n",
    )
    .unwrap();
    let start = std::time::Instant::now();
    while app.mocks.instances.is_empty() {
        assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(50));
        app.mocks.tick(&app.workspace.clone());
    }
    assert_eq!(app.mocks.instances[0].name, "External");
    // Another workspace shows its own servers.
    let other = tempfile::tempdir().unwrap();
    app.workspace = other.path().to_owned();
    frame(&mut app, &ctx);
    assert!(app.mocks.instances.is_empty());
}

#[test]
fn the_collection_menu_creates_a_mock_server_for_it_and_quit_asks_for_edits() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("api");
    fs::create_dir_all(&root).unwrap();
    let mut app = app_in(&ctx, dir.path());
    app.collections.push(slots::Open {
        root: root.clone(),
        parked: None,
    });
    app.create_mock_for(root.clone());
    let Some(Dialog::Server(form)) = &app.mocks.dialog else {
        panic!("no form")
    };
    assert_eq!(form.source, SourceType::Collection);
    assert_eq!(form.collection.as_ref(), Some(&root));
    assert!(form.sync);
    let text = frame(&mut app, &ctx);
    assert!(
        text.contains("Sync mock responses with collection examples"),
        "{text}"
    );
    assert!(text.contains("api"), "{text}");
    app.mocks.dialog = None;
    // An unsaved mock response is a draft the quit flow asks about.
    let uid = create(&mut app, "Q");
    with_host(&mut app, |mocks, host| {
        mocks
            .create_response(
                host,
                &crate::mock::ui::ResponseForm {
                    server: uid.clone(),
                    name: "Edited".into(),
                    status: 200,
                    body_type: "json".into(),
                    ..Default::default()
                },
            )
            .unwrap();
    });
    assert!(!app.any_drafts());
    if let Some(MockPage::Response(page)) = &mut app.mocks.page {
        page.editing = true;
        page.draft.response.content = "changed".into();
    }
    assert!(app.any_drafts());
    // Closing the page with edits asks Save / Don't Save / Cancel.
    app.mocks.dialog = Some(Dialog::CloseResponse);
    let text = frame(&mut app, &ctx);
    for label in [
        "Hold on..",
        "You have unsaved changes in mock response ",
        "Edited",
        "Don't Save",
        "Cancel",
        "Save",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
}

#[test]
fn a_workspace_switch_parks_an_edited_mock_response_until_it_comes_back() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("one");
    fs::create_dir_all(&first).unwrap();
    let mut app = app_in(&ctx, &first);
    let uid = create(&mut app, "Parked");
    with_host(&mut app, |mocks, host| {
        mocks
            .create_response(
                host,
                &crate::mock::ui::ResponseForm {
                    server: uid.clone(),
                    name: "Draft".into(),
                    status: 200,
                    body_type: "json".into(),
                    ..Default::default()
                },
            )
            .unwrap();
    });
    let response = app.mocks.routes_of(&uid)[0].uid().to_owned();
    if let Some(MockPage::Response(page)) = &mut app.mocks.page {
        page.editing = true;
        page.draft.response.content = "unsaved".into();
    }
    frame(&mut app, &ctx);
    // Away: the page is gone from view, the edits still count for quit.
    let other = dir.path().join("two");
    fs::create_dir_all(&other).unwrap();
    app.workspace = other.clone();
    frame(&mut app, &ctx);
    assert!(app.mocks.page.is_none());
    assert!(!app.mock_page_shown());
    assert!(app.any_drafts());
    // Back: the same draft, shown again from the sidebar.
    app.workspace = first.clone();
    frame(&mut app, &ctx);
    app.mocks.open_response(&uid, &response);
    let Some(MockPage::Response(page)) = &app.mocks.page else {
        panic!("no page");
    };
    assert_eq!(page.draft.response.content, "unsaved");
    assert!(app.mocks.page_dirty());
    assert!(app.mock_page_shown());
}

fn collection_with_example(dir: &Path) -> PathBuf {
    let root = dir.join("shop");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"Shop","type":"collection"}"#,
    )
    .unwrap();
    fs::write(
        root.join("item.bru"),
        "meta {\n  name: Get item\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{host}}/items\n  body: none\n  auth: none\n}\n\nexample {\n  name: Found\n  description: An item\n  \n  request: {\n    url: {{host}}/items\n    method: GET\n    mode: none\n  }\n\n  response: {\n    status: {\n      code: 200\n      text: OK\n    }\n\n    body: {\n      type: json\n      content: '''\n        {\"id\": 1}\n      '''\n    }\n  }\n}\n",
    )
    .unwrap();
    root.canonicalize().unwrap()
}

#[test]
fn collection_examples_are_read_off_the_ui_thread_for_the_dialogs() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let root = collection_with_example(dir.path());
    let ws = dir.path().join("ws");
    fs::create_dir_all(&ws).unwrap();
    let mut app = app_in(&ctx, &ws);
    app.collections.push(slots::Open {
        root: root.clone(),
        parked: None,
    });
    let uid = with_host(&mut app, |mocks, host| {
        mocks
            .save_instance(
                host,
                &InstanceInput {
                    name: "Linked".into(),
                    port: 4100,
                    source_type: SourceType::Collection,
                    collection_path: Some(root.to_string_lossy().into_owned()),
                    ..Default::default()
                },
            )
            .unwrap()
            .uid
    });
    // Create Mock Response opens at once; its examples arrive.
    with_host(&mut app, |mocks, host| {
        mocks.open_create_response(host, &uid)
    });
    let Some(Dialog::CreateResponse(form)) = &app.mocks.dialog else {
        panic!("no dialog")
    };
    assert!(form.examples.is_empty());
    assert_eq!(form.examples_from.as_ref(), Some(&root));
    let start = std::time::Instant::now();
    loop {
        frame(&mut app, &ctx);
        if let Some(Dialog::CreateResponse(form)) = &app.mocks.dialog {
            if form.examples_from.is_none() {
                assert_eq!(form.examples.len(), 1);
                assert_eq!(form.examples[0].example.name, "Found");
                break;
            }
        }
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)),
            "never read"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    // Sync with Examples: the read starts with the dialog and Sync waits
    // for it.
    app.mocks.dialog = None;
    app.mocks.rescan(&root);
    app.mocks.dialog = Some(Dialog::SyncExamples {
        server: uid.clone(),
    });
    let start = std::time::Instant::now();
    while app.mocks.scanned(&root).is_none() {
        assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(with_host(&mut app, |mocks, host| mocks.sync_examples(host, &uid)));
    assert_eq!(app.mocks.routes_of(&uid).len(), 1);
}

#[test]
fn the_dashboard_copies_the_request_log_only_when_it_changes() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(&ctx, dir.path());
    let uid = create(&mut app, "Logs");
    with_host(&mut app, |mocks, host| mocks.start(host, &uid));
    let before = app.mocks.servers.log_version(&uid);
    assert_ne!(before, 0);
    assert_eq!(app.mocks.servers.log_version(&uid), before);
    let port = app.mocks.servers.get(&uid).unwrap().port;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    app.runtime.block_on(async {
        client
            .get(format!("http://127.0.0.1:{port}/nothing"))
            .send()
            .await
            .unwrap();
    });
    let after = app.mocks.servers.log_version(&uid);
    assert_ne!(after, before);
    app.mocks.servers.clear_log(&uid);
    assert_ne!(app.mocks.servers.log_version(&uid), after);
    app.mocks.servers.stop_all();
    assert_eq!(app.mocks.servers.log_version(&uid), 0);
}

#[test]
fn the_dashboard_probes_its_port_off_the_ui_thread() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = app_in(&ctx, dir.path());
    let held = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = u32::from(held.local_addr().unwrap().port());
    let uid = with_host(&mut app, |mocks, host| {
        mocks
            .save_instance(
                host,
                &InstanceInput {
                    name: "Held".into(),
                    port,
                    source_type: SourceType::Manual,
                    ..Default::default()
                },
            )
            .unwrap()
            .uid
    });
    app.mocks.open_dashboard(&uid);
    let want = format!("Port {port} is already in use on this system.");
    let start = std::time::Instant::now();
    let error = |app: &App| match &app.mocks.page {
        Some(MockPage::Dashboard(d)) => d.port_error().map(str::to_owned),
        _ => None,
    };
    loop {
        frame(&mut app, &ctx);
        if error(&app).as_deref() == Some(want.as_str()) {
            break;
        }
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)),
            "{:?}",
            error(&app)
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(held);
}
