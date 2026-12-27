//! B18: OpenAPI sync in the app: the menu entries, Connect, the overview,
//! the review and Confirm Sync, Collection Changes with its confirmations,
//! Connection Settings, Disconnect, the API Spec tab, the header icon and
//! the polling. Specs are served on 127.0.0.1 port 0.
use super::*;
use crate::openapi_sync::store::{self, Specs};
use crate::openapi_sync::ui::{
    self as sync_ui, ActionKind, Decision, Modal, SourceMode, View, WorkspaceSpec,
};
use crate::sidebar::Command;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::{fs, time::Duration};

fn spec_v1() -> Value {
    json!({
        "openapi": "3.0.3",
        "info": {"title": "Pets", "version": "1.0.0"},
        "servers": [{"url": "https://pets.test"}],
        "paths": {
            "/pets": {
                "get": {"tags": ["pets"], "summary": "List pets", "parameters": [{"name": "limit", "in": "query", "schema": {"type": "integer"}}]},
                "post": {"tags": ["pets"], "summary": "Create pet"}
            },
            "/pets/{id}": {
                "get": {"tags": ["pets"], "summary": "Get pet", "parameters": [{"name": "id", "in": "path", "required": true, "schema": {"type": "string"}}]}
            }
        }
    })
}

fn spec_v2() -> Value {
    let mut s = spec_v1();
    s["info"]["version"] = "1.1.0".into();
    s["paths"]["/pets"]["get"]["parameters"][0]["name"] = "max".into();
    s["paths"]["/owners"] = json!({"get": {"tags": ["owners"], "summary": "List owners"}});
    s
}

/// A server that answers every request with the current body.
fn serve(body: Value) -> (String, Arc<Mutex<String>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let current = Arc::new(Mutex::new(serde_json::to_string_pretty(&body).unwrap()));
    let shared = current.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let body = shared.lock().unwrap().clone();
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (format!("http://{addr}/openapi.json"), current)
}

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

/// The collection bar, the tab strip and the page.
fn frame(app: &mut App, ctx: &egui::Context) -> String {
    let mut text = String::new();
    for _ in 0..2 {
        let output = ctx.run(screen(), |ctx| {
            app.openapi_frame(ctx);
            TopBottomPanel::top("bar").show(ctx, |ui| app.collection_bar(ui));
            TopBottomPanel::top("strip").show(ctx, |ui| app.strip(ui));
            CentralPanel::default().show(ctx, |ui| match app.c.page {
                Page::OpenApiSync => app.openapi_page(ui),
                Page::ApiSpec => app.api_spec_page(ui),
                _ => {}
            });
        });
        text = painted(&output);
    }
    text
}

fn tab(app: &mut App) -> &mut sync_ui::SyncTab {
    app.c.openapi.as_mut().expect("the OpenAPI tab is open")
}

/// Frames until the tab's work and the polling are done.
fn settle(app: &mut App, ctx: &egui::Context) -> String {
    let start = std::time::Instant::now();
    loop {
        let text = frame(app, ctx);
        app.receive(ctx);
        let idle = app.c.openapi.as_ref().is_none_or(|t| {
            !t.busy() && !t.loading && !t.drift_loading && !t.syncing && t.config_loaded
        }) && !app.openapi.poller.inflight()
            && app.c.api_spec.as_ref().is_none_or(|s| !s.loading)
            && app.c.scan.is_none();
        if idle {
            return frame(app, ctx);
        }
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(15)),
            "timed out:\n{text}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn posted(ctx: &egui::Context) -> Vec<String> {
    crate::toast::posted(ctx)
        .into_iter()
        .map(|(_, t)| t)
        .collect()
}

struct Fixture {
    _dir: tempfile::TempDir,
    base: PathBuf,
    root: PathBuf,
    app: App,
    ctx: egui::Context,
}

fn fixture() -> Fixture {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let dir = tempfile::tempdir().unwrap();
    let base = bruno_files::paths::canonical(dir.path()).unwrap();
    let root = base.join("api");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("bruno.json"),
        "{\n  \"version\": \"1\",\n  \"name\": \"api\",\n  \"type\": \"collection\"\n}",
    )
    .unwrap();
    let mut app = App::new(&ctx).unwrap();
    app.openapi.specs_dir = Some(base.join("specs"));
    app.request_open(&ctx, root.clone());
    let start = std::time::Instant::now();
    while app.c.scan.is_some() || app.c.root.is_none() {
        assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(10)));
        app.receive(&ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    Fixture {
        _dir: dir,
        base,
        root,
        app,
        ctx,
    }
}

fn specs_in(base: &Path) -> Specs {
    Specs::new(base.join("specs"))
}

fn config_of(root: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(root.join("bruno.json")).unwrap()).unwrap()
}

impl Fixture {
    /// Connect through the form with a URL, then take the review's every
    /// change: the collection is in sync with `spec`.
    fn connect_and_sync(&mut self, url: &str) {
        let (app, ctx) = (&mut self.app, &self.ctx);
        app.root_command(ctx, Command::OpenApiSync);
        settle(app, ctx);
        tab(app).connect_mode = SourceMode::Url;
        tab(app).source = url.into();
        let rt = &app.runtime;
        app.c.openapi.as_mut().unwrap().connect(rt);
        settle(app, ctx);
        tab(app).apply_review();
        settle(app, ctx);
    }
}

#[test]
fn the_menus_open_one_openapi_tab_with_the_connect_form() {
    let mut f = fixture();
    let (app, ctx) = (&mut f.app, &f.ctx);
    app.root_command(ctx, Command::OpenApiSync);
    assert!(app.c.page == Page::OpenApiSync);
    let text = settle(app, ctx);
    for label in [
        "OpenAPI",
        "Connect to OpenAPI Spec",
        "Keep your collection synchronized with an OpenAPI specification.",
        "Workspace",
        "URL",
        "File",
        "No API specs in this workspace",
        "Select the spec from the active workspace",
        "Connect",
        "Detect new, modified, and removed endpoints",
        "Your tests, assertions, and scripts are preserved during sync",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // The header's settings menu has OpenAPI until the collection syncs.
    assert!(!app.openapi_configured());
    // A second open keeps the one tab.
    tab(app).source = "kept".into();
    app.open_openapi_sync();
    assert_eq!(tab(app).source, "kept");
    tab(app).connect_mode = SourceMode::Url;
    tab(app).source = "https://".into();
    assert!(!sync_ui::source_ready(SourceMode::Url, "ftp://x", &[]));
    assert!(sync_ui::source_ready(
        SourceMode::Url,
        "https://x.test/a.json",
        &[]
    ));
    let text = frame(app, ctx);
    assert!(
        text.contains("Supports OpenAPI 3.x specifications in JSON or YAML format"),
        "{text}"
    );
    app.close_openapi_sync();
    assert!(app.c.openapi.is_none() && app.c.page != Page::OpenApiSync);
}

#[test]
fn connect_reviews_the_first_sync_and_creates_every_request() {
    let mut f = fixture();
    let (url, _) = serve(spec_v1());
    let (app, ctx) = (&mut f.app, &f.ctx);
    app.root_command(ctx, Command::OpenApiSync);
    settle(app, ctx);
    tab(app).connect_mode = SourceMode::Url;
    tab(app).source = url.clone();
    let rt = &app.runtime;
    app.c.openapi.as_mut().unwrap().connect(rt);
    let text = settle(app, ctx);
    assert!(posted(ctx).contains(&"OpenAPI sync connected".to_owned()));
    let config = config_of(&f.root);
    assert_eq!(config["openapi"][0]["sourceUrl"], url.as_str());
    assert_eq!(config["openapi"][0]["groupBy"], "tags");
    assert_eq!(config["openapi"][0]["autoCheck"], true);
    for label in [
        "Pets",
        "Check for updates",
        "View spec",
        "Source URL:",
        "Linked Collection:",
        "Overview",
        "Collection Changes",
        "Spec Updates",
        "Initial sync required — your collection differs from the spec",
        "Review and Sync Collection",
        "Endpoint Summary",
        "Total in Collection",
        "Spec Updates Pending",
        "Last Synced Spec Details",
        "Folder Grouping",
        "Tags",
        "Auth Placement",
        "Auto-check every 5 min",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // The header now has the OpenAPI icon and the menu entry is gone; with
    // no spec stored yet the check counts as updates, as in Bruno.
    assert!(app.openapi_configured());
    assert_eq!(
        app.openapi.poller.indicator(&f.root).map(|i| i.0),
        Some("OpenAPI Updates Available")
    );

    // The review: three new endpoints, all accepted.
    tab(app).view = View::SpecUpdates;
    let text = frame(app, ctx);
    for label in [
        "Review Changes",
        "New in Spec",
        "Accept All",
        "Skip All",
        "Preserve values",
        "Sync Collection →",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    let c = tab(app).categories();
    assert_eq!(c.added.len(), 3);
    let groups = tab(app).confirm_groups(&c);
    assert_eq!(groups.len(), 1);
    assert_eq!(
        (groups[0].label, groups[0].endpoints.len()),
        ("New endpoints to add", 3)
    );
    // Skipping one moves it to its own group.
    let first = c.added[0].id.clone();
    tab(app).decisions.insert(first.clone(), Decision::KeepMine);
    let groups = tab(app).confirm_groups(&c);
    assert_eq!(
        groups.iter().map(|g| g.label).collect::<Vec<_>>(),
        vec!["New endpoints to add", "Skipped new endpoints"]
    );
    tab(app).decisions.remove(&first);
    tab(app).modal = Some(Modal::ConfirmSync(tab(app).confirm_groups(&c)));
    let text = frame(app, ctx);
    assert!(
        text.contains("Confirm Sync") && text.contains("Confirm & Sync Collection"),
        "{text}"
    );
    tab(app).apply_review();
    let text = settle(app, ctx);
    assert!(posted(ctx).contains(&"Collection synced successfully".to_owned()));
    for name in ["List pets.bru", "Create pet.bru", "Get pet.bru"] {
        assert!(f.root.join("pets").join(name).is_file(), "{name}");
    }
    let config = config_of(&f.root);
    assert_eq!(
        config["openapi"][0]["specHash"],
        store::spec_hash(&spec_v1())
    );
    assert!(specs_in(&f.base).read(&f.root).is_ok());
    assert!(text.contains("No updates from the spec"), "{text}");
    assert_eq!(tab(app).sync_status(), Some(true));
    assert_eq!(tab(app).collection_changes(), 0);
    assert_eq!(
        app.openapi.poller.indicator(&f.root).map(|i| i.0),
        Some("OpenAPI")
    );
}

#[test]
fn collection_changes_list_local_edits_and_reset_them_after_a_confirmation() {
    let mut f = fixture();
    let (url, _) = serve(spec_v1());
    f.connect_and_sync(&url);
    let list = f.root.join("pets").join("List pets.bru");
    let mut doc = bruno_files::Document::open(&list).unwrap();
    doc.request.headers.push(bruno_files::Field {
        name: "X-Mine".into(),
        value: "1".into(),
        enabled: true,
        ..Default::default()
    });
    doc.request.tests = "test('kept', () => {});".into();
    doc.save().unwrap();
    fs::remove_file(f.root.join("pets").join("Get pet.bru")).unwrap();
    let (app, ctx) = (&mut f.app, &f.ctx);
    let rt = &app.runtime;
    app.c.openapi.as_mut().unwrap().check(rt, None);
    settle(app, ctx);
    assert_eq!(tab(app).collection_changes(), 2);
    tab(app).view = View::CollectionChanges;
    let text = frame(app, ctx);
    for label in [
        "Collection has changes since last sync",
        "1 modified",
        "1 deleted",
        "Revert All to Spec",
        "Modified in Collection",
        "Deleted from Collection",
        "Reset All",
        "Restore All",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    // A row opens and shows its diff.
    tab(app).expanded_sections.insert("drift-modified", true);
    let drift = tab(app).collection_drift.clone().unwrap();
    let modified = drift.modified[0].clone();
    let key = sync_ui::row_key(&modified, true);
    tab(app).toggle_row(&key, &modified, true);
    let text = settle(app, ctx);
    assert!(text.contains("GET") && text.contains("/pets"), "{text}");
    assert!(
        text.contains("Last Synced Spec") && text.contains("Headers") && text.contains("X-Mine: 1"),
        "{text}"
    );

    tab(app).ask(ActionKind::Reset(modified));
    let text = frame(app, ctx);
    assert!(text.contains("Reset Endpoint"), "{text}");
    assert!(
        text.contains("Reset \"GET /pets\" to the spec? Fields you added are removed"),
        "{text}"
    );
    tab(app).confirm_action();
    settle(app, ctx);
    assert!(posted(ctx).contains(&"Reset GET /pets to spec".to_owned()));
    let text = fs::read_to_string(&list).unwrap();
    assert!(
        !text.contains("X-Mine") && text.contains("test('kept', () => {});"),
        "{text}"
    );

    tab(app).ask(ActionKind::RestoreAll);
    let text = frame(app, ctx);
    assert!(text.contains("Restore All Missing"), "{text}");
    assert!(
        text.contains("Are you sure you want to restore 1 missing endpoint(s) to your collection?"),
        "{text}"
    );
    tab(app).confirm_action();
    settle(app, ctx);
    assert!(f.root.join("pets").join("Get pet.bru").is_file());
    assert_eq!(tab(&mut f.app).collection_changes(), 0);
}

#[test]
fn spec_updates_mark_the_header_and_sync_on_review() {
    let mut f = fixture();
    let (url, body) = serve(spec_v1());
    f.connect_and_sync(&url);
    *body.lock().unwrap() = serde_json::to_string_pretty(&spec_v2()).unwrap();
    let (app, ctx) = (&mut f.app, &f.ctx);
    // The polling finds the changed hash.
    app.openapi.poller.force_due();
    if let Some(s) = app.openapi.poller.states.get_mut(&f.root) {
        s.last_checked = None;
    }
    let text = settle(app, ctx);
    assert_eq!(
        app.openapi.poller.indicator(&f.root).map(|i| i.0),
        Some("OpenAPI Updates Available"),
        "{text}"
    );
    let rt = &app.runtime;
    app.c.openapi.as_mut().unwrap().check(rt, None);
    tab(app).view = View::Overview;
    let text = settle(app, ctx);
    assert!(
        text.contains("OpenAPI spec has new updates (v1.0.0 → v1.1.0)"),
        "{text}"
    );
    tab(app).view = View::SpecUpdates;
    let text = frame(app, ctx);
    for label in [
        "OpenAPI spec has been updated (v1.0.0 → v1.1.0)",
        "1 endpoint updated",
        "1 endpoint added",
        "Updated in Spec",
        "New in Spec",
        "View Spec Diff",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    tab(app).modal = Some(Modal::SpecDiff { current: 0 });
    let text = frame(app, ctx);
    assert!(
        text.contains("Spec Diff")
            && text.contains("Current Spec")
            && text.contains("Updated Spec"),
        "{text}"
    );
    assert!(text.contains("of") && text.contains("changes"), "{text}");
    tab(app).modal = None;
    let c = tab(app).categories();
    assert_eq!(tab(app).sync_label(&c), "Sync Collection");
    tab(app).apply_review();
    settle(app, ctx);
    assert!(f.root.join("owners").join("List owners.bru").is_file());
    let list = fs::read_to_string(f.root.join("pets").join("List pets.bru")).unwrap();
    assert!(list.contains("max"), "{list}");
    assert_eq!(
        config_of(&f.root)["openapi"][0]["specHash"],
        store::spec_hash(&spec_v2())
    );
    assert_eq!(
        f.app.openapi.poller.indicator(&f.root).map(|i| i.0),
        Some("OpenAPI")
    );
}

#[test]
fn settings_save_the_interval_and_disconnect_forgets_the_spec() {
    let mut f = fixture();
    let (url, _) = serve(spec_v1());
    f.connect_and_sync(&url);
    let (app, ctx) = (&mut f.app, &f.ctx);
    tab(app).open_settings(&[]);
    let Some(Modal::Settings(s)) = tab(app).modal.clone() else {
        panic!("settings")
    };
    assert_eq!(s.mode, SourceMode::Url);
    assert_eq!(s.sources[1], url);
    assert!(s.auto_check && s.interval == 5);
    let text = frame(app, ctx);
    for label in [
        "Connection Settings",
        "Spec Source",
        "Auto-check for updates",
        "Check interval",
        "15 min",
        "Disconnect sync",
        "Save",
    ] {
        assert!(text.contains(label), "{label}: {text}");
    }
    let rt = &app.runtime;
    app.c
        .openapi
        .as_mut()
        .unwrap()
        .save_settings(rt, url.clone(), true, 15);
    settle(app, ctx);
    assert!(posted(ctx).contains(&"Settings saved".to_owned()));
    assert_eq!(config_of(&f.root)["openapi"][0]["autoCheckInterval"], 15);
    assert!(tab(&mut f.app).modal.is_none());

    // The spec tab shows the stored spec.
    let (app, ctx) = (&mut f.app, &f.ctx);
    app.open_api_spec();
    let text = settle(app, ctx);
    assert!(app.c.page == Page::ApiSpec);
    assert!(text.contains("API Spec"), "{text}");
    assert!(app
        .c
        .api_spec
        .as_ref()
        .unwrap()
        .content
        .as_deref()
        .is_some_and(|c| c.contains("\"title\": \"Pets\"")));

    tab(app).modal = Some(Modal::Disconnect);
    app.c.page = Page::OpenApiSync;
    let text = frame(app, ctx);
    assert!(
        text.contains("Are you sure you want to disconnect OpenAPI sync?"),
        "{text}"
    );
    assert!(
        text.contains(
            "This will only disconnect the sync configuration. Your collection will remain intact."
        ),
        "{text}"
    );
    tab(app).modal = None;
    tab(app).disconnect();
    let text = settle(app, ctx);
    assert!(posted(ctx).contains(&"OpenAPI sync disconnected".to_owned()));
    assert!(config_of(&f.root).get("openapi").is_none());
    assert!(specs_in(&f.base).entry(&f.root).is_none());
    assert!(f.app.c.api_spec.is_none());
    assert!(text.contains("Connect to OpenAPI Spec"), "{text}");
    assert!(!f.app.openapi_configured());
    // Requests stay.
    assert!(f.root.join("pets").join("List pets.bru").is_file());
}

#[test]
fn the_spec_tab_fetches_the_source_when_no_spec_is_stored() {
    let mut f = fixture();
    let (url, _) = serve(spec_v1());
    store::update_config(
        &f.root,
        json!({"sourceUrl": url, "autoCheck": false})
            .as_object()
            .unwrap(),
    )
    .unwrap();
    let (app, ctx) = (&mut f.app, &f.ctx);
    // Not fetched until the source is confirmed on this machine.
    app.open_api_spec();
    let text = settle(app, ctx);
    assert!(text.contains("Spec file not found"), "{text}");
    specs_in(&f.base)
        .confirm(&f.root, &url, store::Consent::Allowed)
        .unwrap();
    app.open_api_spec();
    let text = settle(app, ctx);
    assert!(
        text.contains(&format!("Showing spec file from {url}.")),
        "{text}"
    );
    app.close_api_spec();
    assert!(app.c.api_spec.is_none());
    // Without a source there is nothing to show.
    fs::write(
        f.root.join("bruno.json"),
        "{\"version\":\"1\",\"name\":\"api\",\"type\":\"collection\"}",
    )
    .unwrap();
    let (app, ctx) = (&mut f.app, &f.ctx);
    app.open_api_spec();
    let text = settle(app, ctx);
    assert!(text.contains("Spec file not found"), "{text}");
}

#[test]
fn removing_the_collection_cleans_its_stored_spec() {
    let mut f = fixture();
    let (url, _) = serve(spec_v1());
    f.connect_and_sync(&url);
    let stored = specs_in(&f.base).stored_path(&f.root).unwrap();
    let root = f.root.clone();
    f.app.finish_removal(&[root], false);
    assert!(!stored.exists());
    assert!(specs_in(&f.base).entry(&f.root).is_none());
    assert!(!f.app.openapi.poller.states.contains_key(&f.root));
}

#[test]
fn spec_checks_and_diff_sections_follow_javascript() {
    let invalid = Some("The selected spec is not a valid OpenAPI 3.x specification");
    let info = json!({"title": "T", "version": "1"});
    assert_eq!(
        sync_ui::spec_error(&json!({"openapi": "3.1.0", "paths": {}})),
        invalid
    );
    assert_eq!(
        sync_ui::spec_error(&json!({"swagger": "2.0", "info": info, "paths": {}})),
        Some("Swagger 2.0 is not supported. Please convert your spec to OpenAPI 3.x.")
    );
    assert_eq!(
        sync_ui::spec_error(&json!({"openapi": "2.1", "info": info, "paths": {}})),
        invalid
    );
    assert_eq!(
        sync_ui::spec_error(&json!({"openapi": "3.1.0", "info": info})),
        invalid
    );
    assert_eq!(
        sync_ui::spec_error(&json!({"openapi": "3.1.0", "info": info, "paths": {}})),
        None
    );
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("bad.json");
    fs::write(&bad, "{ not: [json").unwrap();
    assert_eq!(
        sync_ui::file_error(&bad).as_deref(),
        Some("Failed to parse the file – ensure it is valid JSON or YAML")
    );
    let good = dir.path().join("spec.yaml");
    fs::write(
        &good,
        "openapi: 3.0.0\ninfo: {title: T, version: '1'}\npaths: {}\n",
    )
    .unwrap();
    assert_eq!(sync_ui::file_error(&good), None);
    fs::write(
        dir.path().join("workspace.yml"),
        "info:\n  name: W\n  type: workspace\nspecs:\n  - name: Good\n    path: spec.yaml\n  - name: Bad\n    path: bad.json\n",
    )
    .unwrap();
    let specs = sync_ui::workspace_specs(dir.path());
    assert_eq!(
        specs.iter().map(WorkspaceSpec::label).collect::<Vec<_>>(),
        vec!["Good", "Bad"]
    );
    assert!(specs[0].error.is_none() && specs[1].error.is_some());
    let path = specs[0].pathname.to_string_lossy().into_owned();
    assert!(sync_ui::source_ready(SourceMode::Workspace, &path, &specs));
    assert!(!sync_ui::source_ready(SourceMode::Workspace, "", &specs));
    assert!(sync_ui::source_ready(SourceMode::File, "x.json", &specs));

    let old = json!({"name": "List", "request": {"method": "get", "url": "{{baseUrl}}/pets", "params": [{"name": "limit", "value": "", "type": "query", "enabled": true}], "headers": [], "auth": {"mode": "bearer", "bearer": {"token": "a"}}, "body": {"mode": "none"}}});
    let mut new = old.clone();
    new["request"]["params"][0]["name"] = "max".into();
    new["request"]["auth"]["bearer"]["token"] = "b".into();
    assert!(sync_ui::section_changed(
        "Parameters",
        Some(&old),
        Some(&new)
    ));
    assert!(sync_ui::section_changed(
        "Authentication",
        Some(&old),
        Some(&new)
    ));
    assert!(!sync_ui::section_changed("URL", Some(&old), Some(&new)));
    assert!(!sync_ui::section_changed("Body", Some(&old), Some(&new)));
    assert_eq!(
        sync_ui::side_lines(Some(&new), "Parameters"),
        vec!["max:  (query)"]
    );
    assert_eq!(
        sync_ui::side_lines(Some(&new), "URL"),
        vec!["GET {{baseUrl}}/pets"]
    );
    assert_eq!(sync_ui::pretty_spec("{\"a\":1}"), "{\n  \"a\": 1\n}");
    assert_eq!(sync_ui::pretty_spec("a: 1\n"), "a: 1\n");
}

#[test]
fn the_poller_waits_ten_seconds_then_checks_on_each_interval() {
    let mut poller = sync_ui::Poller::default();
    assert_eq!(sync_ui::FIRST_POLL, Duration::from_secs(10));
    assert_eq!(sync_ui::POLL_INTERVAL, Duration::from_secs(300));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_owned();
    poller.set(&root, true, None);
    assert!(
        poller.indicator(&root).is_none(),
        "only a collection that syncs shows the icon"
    );
    poller.states.get_mut(&root).unwrap().configured = true;
    assert_eq!(
        poller.indicator(&root).map(|i| i.0),
        Some("OpenAPI Updates Available")
    );
    poller.set(&root, false, Some("Could not reach x".into()));
    assert_eq!(poller.indicator(&root).map(|i| i.0), Some("OpenAPI Error"));
    poller.set(&root, false, None);
    assert_eq!(poller.indicator(&root), Some(("OpenAPI", None)));
}

/// Fix round 1: like [`serve`], counting the requests.
fn serve_counted(body: Value) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let body = serde_json::to_string_pretty(&body).unwrap();
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (format!("http://{addr}/openapi.json"), hits)
}

#[test]
fn a_collections_own_source_is_fetched_only_after_the_user_allows_it() {
    use std::sync::atomic::Ordering::SeqCst;
    let mut f = fixture();
    let (url, hits) = serve_counted(spec_v1());
    // A cloned collection that names its own source.
    store::update_config(
        &f.root,
        json!({"sourceUrl": url, "autoCheck": true, "autoCheckInterval": 1})
            .as_object()
            .unwrap(),
    )
    .unwrap();
    let bruno = fs::read_to_string(f.root.join("bruno.json")).unwrap();
    let (app, ctx) = (&mut f.app, &f.ctx);
    app.openapi.poller.refresh(&f.root);
    app.root_command(ctx, Command::OpenApiSync);
    let text = settle(app, ctx);
    assert!(
        text.contains("Fetch this collection's OpenAPI spec on this computer?"),
        "{text}"
    );
    assert!(text.contains(&url), "{text}");
    // The polling leaves it alone too.
    app.openapi.poller.force_due();
    if let Some(s) = app.openapi.poller.states.get_mut(&f.root) {
        assert!(s.configured && s.auto_check);
        s.last_checked = None;
    }
    settle(app, ctx);
    std::thread::sleep(Duration::from_millis(50));
    settle(app, ctx);
    assert_eq!(hits.load(SeqCst), 0);
    // Check for updates asks again instead of fetching.
    let rt = &app.runtime;
    app.c.openapi.as_mut().unwrap().check(rt, None);
    settle(app, ctx);
    assert_eq!(hits.load(SeqCst), 0);
    assert!(tab(app).consent.is_some());
    // Allowed once: checked now, and polled from then on.
    let rt = &app.runtime;
    app.c.openapi.as_mut().unwrap().allow_source(rt);
    let text = settle(app, ctx);
    assert!(hits.load(SeqCst) >= 1);
    assert!(
        !text.contains("Fetch this collection's OpenAPI spec on this computer?"),
        "{text}"
    );
    let before = hits.load(SeqCst);
    app.openapi.poller.force_due();
    if let Some(s) = app.openapi.poller.states.get_mut(&f.root) {
        s.last_checked = None;
    }
    settle(app, ctx);
    assert!(hits.load(SeqCst) > before);
    // The go-ahead is kept on this machine, not in the collection.
    assert_eq!(
        fs::read_to_string(f.root.join("bruno.json")).unwrap(),
        bruno
    );
    assert_eq!(
        specs_in(&f.base).consent(&f.root, &url),
        Some(store::Consent::Allowed)
    );
}

#[test]
fn a_collection_file_source_outside_it_is_refused_without_a_prompt() {
    let mut f = fixture();
    let outside = f.base.join("secret.json");
    fs::write(&outside, serde_json::to_string(&spec_v1()).unwrap()).unwrap();
    store::update_config(
        &f.root,
        json!({"sourceUrl": "../secret.json", "autoCheck": true})
            .as_object()
            .unwrap(),
    )
    .unwrap();
    let (app, ctx) = (&mut f.app, &f.ctx);
    app.root_command(ctx, Command::OpenApiSync);
    settle(app, ctx);
    assert!(tab(app).consent.is_none());
    let drift = tab(app).spec_drift.clone().expect("checked");
    assert!(!drift.is_valid && drift.new_spec.is_none());
    assert_eq!(
        drift.error.as_deref(),
        Some(crate::openapi_sync::engine::OUTSIDE_COLLECTION)
    );
    tab(app).view = View::SpecUpdates;
    let text = settle(app, ctx);
    assert!(
        text.contains(crate::openapi_sync::engine::OUTSIDE_COLLECTION),
        "{text}"
    );
}
