//! B15d: Bulk Import (`BulkImportCollectionLocation`, type `multiple`).
use super::bulk::{self, Bulk, Status};
use super::detect::Kind;
use super::ui::{Event, Transfer};
use super::write::FileFormat;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn postman(name: &str) -> Value {
    json!({
        "info": {"name": name, "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},
        "item": [{"name": "r", "request": {"method": "GET", "url": "http://example.test/r"}}]
    })
}

fn openapi3(title: &str) -> Value {
    json!({"openapi": "3.0.0", "info": {"title": title, "version": "1"},
        "paths": {"/pets": {"get": {"summary": "List pets", "tags": ["pets"]}}}})
}

fn swagger2(title: &str) -> Value {
    json!({"swagger": "2.0", "info": {"title": title, "version": "1"},
        "paths": {"/a": {"get": {"summary": "A"}}}})
}

fn write(dir: &Path, name: &str, v: &Value) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, serde_json::to_string_pretty(v).unwrap()).unwrap();
    p
}

fn bulk_of(dir: &Path, files: &[(&str, Value)]) -> Bulk {
    let paths: Vec<PathBuf> = files.iter().map(|(n, v)| write(dir, n, v)).collect();
    let (sources, skipped) = bulk::read_several(&paths).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    Bulk::new(sources, "")
}

fn run(
    b: &Bulk,
    open: &[&str],
    location: &Path,
) -> Vec<(usize, Result<PathBuf, String>, Option<String>)> {
    let mut out = vec![];
    let open: Vec<String> = open.iter().map(|s| s.to_string()).collect();
    bulk::run(&b.plan(), &open, location, |row, r, renamed| {
        out.push((
            row,
            r.map(|w| w.root).map_err(|e| format!("{e:#}")),
            renamed,
        ))
    });
    out
}

#[test]
fn several_files_skip_the_unreadable_and_name_them() {
    let dir = tempfile::tempdir().unwrap();
    let a = write(dir.path(), "a.json", &postman("Alpha"));
    let b = write(dir.path(), "spec.json", &openapi3("Pets"));
    let bad = dir.path().join("notes.json");
    fs::write(&bad, "{ not json").unwrap();
    let other = write(dir.path(), "x.json", &json!({"hello": 1}));
    let (sources, skipped) = bulk::read_several(&[a, bad, b, other]).unwrap();
    assert_eq!(
        sources.iter().map(|s| s.kind).collect::<Vec<_>>(),
        vec![Kind::Postman, Kind::OpenApi]
    );
    assert_eq!(skipped, vec!["notes.json", "x.json"]);
    assert_eq!(
        bulk::skipped_toast(&skipped).unwrap(),
        "notes.json, x.json aren’t valid collections, so they were skipped."
    );
    assert_eq!(
        bulk::skipped_toast(&skipped[..1]).unwrap(),
        "notes.json isn’t a valid collection, so it was skipped."
    );
    assert!(bulk::skipped_toast(&[]).is_none());
}

#[test]
fn no_valid_file_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.json");
    fs::write(&a, "[]").unwrap();
    let b = write(
        dir.path(),
        "ws.yml",
        &json!({"opencollection": "1.0.0", "info": {"name": "W", "type": "workspace"}}),
    );
    let e = bulk::read_several(&[a, b]).unwrap_err();
    assert_eq!(e.to_string(), bulk::NO_VALID);
}

#[test]
fn rows_start_selected_and_list_selected_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut b = bulk_of(
        dir.path(),
        &[
            ("one.json", postman("One")),
            ("two.json", postman("Two")),
            ("three.json", postman("Three")),
        ],
    );
    assert_eq!(b.selected_count(), 3);
    assert_eq!(b.rows[0].name, "One");
    assert_eq!(b.rows[0].file_name, "one.json");
    b.toggle(0);
    assert_eq!(b.sorted(), vec![1, 2, 0]);
    assert_eq!(b.selected_count(), 2);
    assert_eq!(b.select_all_state(), (false, true));
    b.toggle(0);
    assert_eq!(b.select_all_state(), (true, false));
}

#[test]
fn search_is_fuzzy_on_title_and_file_and_select_all_covers_what_it_shows() {
    let dir = tempfile::tempdir().unwrap();
    let mut b = bulk_of(
        dir.path(),
        &[
            ("users.json", postman("Users API")),
            ("billing.json", postman("Billing")),
            ("misc.json", postman("Other")),
        ],
    );
    b.search = "billng".into();
    assert_eq!(b.filtered(), vec![1]);
    b.search = "misc".into();
    assert_eq!(b.filtered(), vec![2], "the file name is searched too");
    b.select_all(false);
    assert!(!b.rows[2].selected);
    assert!(b.rows[0].selected && b.rows[1].selected);
    b.search = "zzzzzz".into();
    assert!(b.filtered().is_empty());
    assert_eq!(b.select_all_state(), (false, false));
    b.search.clear();
    b.select_all(true);
    assert_eq!(b.selected_count(), 3);
}

#[test]
fn openapi_section_follows_the_selection() {
    let dir = tempfile::tempdir().unwrap();
    let mut b = bulk_of(
        dir.path(),
        &[("p.json", postman("P")), ("spec.json", openapi3("Pets"))],
    );
    assert!(b.show_openapi());
    assert!(b.openapi_enabled());
    assert!(b.can_check_updates());
    b.openapi.group_by = "path".into();
    b.openapi.auth_placement = "collection".into();
    b.check_spec_updates = true;
    b.toggle(1);
    // Turning off the last OpenAPI file resets its settings.
    assert!(b.show_openapi());
    assert!(!b.openapi_enabled());
    assert!(!b.can_check_updates());
    assert!(!b.check_spec_updates);
    assert_eq!(b.openapi.group_by, "tags");
    assert_eq!(b.openapi.auth_placement, "request");

    let none = bulk_of(
        dir.path(),
        &[("a.json", postman("A")), ("b.json", postman("B"))],
    );
    assert!(!none.show_openapi());
}

#[test]
fn swagger2_specs_cannot_sync() {
    let dir = tempfile::tempdir().unwrap();
    let mut b = bulk_of(
        dir.path(),
        &[("old.json", swagger2("Old")), ("p.json", postman("P"))],
    );
    assert!(b.openapi_enabled());
    assert!(!b.can_check_updates());
    assert!(b.swagger2_reason());
    let mut mixed = bulk_of(
        dir.path(),
        &[("old.json", swagger2("Old")), ("new.json", openapi3("New"))],
    );
    assert!(
        !mixed.swagger2_reason(),
        "a syncable spec keeps the usual text"
    );
    mixed.check_spec_updates = true;
    assert!(mixed.swagger2_note());
    mixed.toggle(0);
    assert!(!mixed.swagger2_note());
    b.check_spec_updates = true;
    // Only the selected files count while an OpenAPI one is selected.
    b.toggle(0);
    assert!(
        b.swagger2_reason(),
        "no OpenAPI selected: every file counts"
    );
}

#[test]
fn location_is_required_and_capped() {
    let mut b = Bulk::new(vec![], "");
    assert_eq!(b.location_error(), Some("Location is required"));
    b.location = "x".repeat(501);
    assert_eq!(b.location_error(), Some("must be 500 characters or less"));
    b.location = "/tmp".into();
    assert_eq!(b.location_error(), None);
}

#[test]
fn run_imports_each_and_renames_duplicates() {
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let b = bulk_of(
        src.path(),
        &[
            ("a.json", postman("Same")),
            ("b.json", postman("Same")),
            ("c.json", postman("Open")),
        ],
    );
    let results = run(&b, &["open"], out.path());
    assert_eq!(results.len(), 3);
    assert!(results.iter().all(|r| r.1.is_ok()), "{results:?}");
    assert_eq!(results[0].2, None);
    assert_eq!(results[1].2.as_deref(), Some("Same 1"));
    assert_eq!(
        results[2].2.as_deref(),
        Some("Open 1"),
        "case-insensitive against open ones"
    );
    let json: Value = serde_json::from_str(
        &fs::read_to_string(results[1].1.as_ref().unwrap().join("opencollection.yml"))
            .map(|y| serde_json::to_string(&serde_yaml_ng::from_str::<Value>(&y).unwrap()).unwrap())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(json["info"]["name"], "Same 1");
}

#[test]
fn run_writes_bru_and_moves_on_after_a_failure() {
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let mut b = bulk_of(
        src.path(),
        &[("a.json", postman("A")), ("b.json", postman("B"))],
    );
    b.format = FileFormat::Bru;
    // A folder that is not there fails every row.
    let missing = out.path().join("nope");
    let failed = run(&b, &[], &missing);
    assert!(failed.iter().all(|r| r.1.is_err()));
    let ok = run(&b, &[], out.path());
    for (_, root, _) in &ok {
        let root = root.as_ref().unwrap();
        let config: Value =
            serde_json::from_str(&fs::read_to_string(root.join("bruno.json")).unwrap()).unwrap();
        assert!(config["name"] == "A" || config["name"] == "B");
        assert!(root.join("r.bru").exists());
    }
}

#[test]
fn statuses_failures_and_issue_text() {
    let src = tempfile::tempdir().unwrap();
    let mut b = bulk_of(
        src.path(),
        &[("a.json", postman("A")), ("b.json", postman("B"))],
    );
    let jobs = b.plan();
    b.start(&jobs);
    assert!(b.rows.iter().all(|r| r.status == Some(Status::Loading)));
    b.finish(0, &Err(anyhow::anyhow!("EACCES: no access")), None);
    assert_eq!(b.rows[0].status, Some(Status::Error));
    assert_eq!(b.rows[0].error, "Error EACCES: no access");
    assert_eq!(b.failed_count(), 1);
    let issues = vec![
        super::Issue::error("Folder > Req", "Unsupported body"),
        super::Issue::warning("Req2", "Script not translated"),
    ];
    assert_eq!(bulk::skipped_label(&issues), "1 item(s) skipped");
    assert_eq!(
        bulk::issues_text(&issues),
        "[ERROR] Folder > Req — Unsupported body\n[WARNING] Req2 — Script not translated"
    );
    assert_eq!(
        bulk::done_message(1, 1),
        "Import completed. 1 collections imported successfully, 1 failed."
    );
}

#[test]
fn check_for_spec_updates_applies_to_syncable_specs_only() {
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let mut b = bulk_of(
        src.path(),
        &[("new.json", openapi3("New")), ("old.json", swagger2("Old"))],
    );
    b.check_spec_updates = true;
    b.format = FileFormat::Bru;
    let plan = b.plan();
    assert!(plan[0].options.check_spec_updates);
    assert!(!plan[1].options.check_spec_updates);
    let results = run(&b, &["New"], out.path());
    let root = results[0].1.as_ref().unwrap();
    let config: Value =
        serde_json::from_str(&fs::read_to_string(root.join("bruno.json")).unwrap()).unwrap();
    assert_eq!(config["name"], "New 1");
    assert_eq!(config["openapi"][0]["groupBy"], "tags");
    assert!(config["openapi"][0]["sourceUrl"]
        .as_str()
        .unwrap()
        .ends_with("new.json"));
    let old = results[1].1.as_ref().unwrap();
    let config: Value =
        serde_json::from_str(&fs::read_to_string(old.join("bruno.json")).unwrap()).unwrap();
    assert!(config.get("openapi").is_none());
}

#[test]
fn opencollection_bundles_take_their_new_name() {
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let bundle = json!({"opencollection": "1.0.0", "info": {"name": "Bundle"}, "items": []});
    let b = bulk_of(
        src.path(),
        &[("one.json", bundle.clone()), ("two.json", bundle)],
    );
    assert_eq!(b.rows[0].source.kind, Kind::OpenCollection);
    let results = run(&b, &[], out.path());
    assert_eq!(results[1].2.as_deref(), Some("Bundle 1"));
    let yml =
        fs::read_to_string(results[1].1.as_ref().unwrap().join("opencollection.yml")).unwrap();
    assert!(yml.contains("name: Bundle 1"), "{yml}");
}

#[test]
fn transfer_opens_bulk_import_for_several_files_and_reports_the_end() {
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let a = write(src.path(), "a.json", &postman("A"));
    let b = write(src.path(), "b.json", &postman("B"));
    let bad = src.path().join("c.json");
    fs::write(&bad, "nope").unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let ctx = eframe::egui::Context::default();
    let mut t = Transfer::default();
    let location = out.path().display().to_string();
    t.import_files(&runtime, &ctx, vec![a, b, bad]);
    let events = t.wait(&location);
    assert!(events
        .iter()
        .any(|e| matches!(e, Event::Info(m) if m.starts_with("c.json isn’t"))));
    assert!(t.wants_open_names());
    t.open_names = vec!["a".into()];
    let dialog = t.bulk().unwrap();
    assert_eq!(dialog.location, location);
    assert_eq!(dialog.rows.len(), 2);
    assert!(t.start_bulk(&runtime, &ctx));
    assert!(!t.wants_open_names());
    let events = t.wait(&location);
    assert!(events.iter().any(|e| matches!(e, Event::Success(m)
        if m == "Import completed. 2 collections imported successfully, 0 failed.")));
    let roots = events
        .iter()
        .find_map(|e| match e {
            Event::ImportedSeveral(r) => Some(r.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(roots.len(), 2);
    let dialog = t.bulk().unwrap();
    assert!(dialog.started && !dialog.running);
    assert_eq!(dialog.rows[0].renamed.as_deref(), Some("A 1"));
    assert!(roots[0].ends_with("A 1"));
    // Import again does nothing once started.
    assert!(!t.start_bulk(&runtime, &ctx));
}

#[test]
fn import_needs_a_selection_and_a_location() {
    let src = tempfile::tempdir().unwrap();
    let a = write(src.path(), "a.json", &postman("A"));
    let b = write(src.path(), "b.json", &postman("B"));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let ctx = eframe::egui::Context::default();
    let mut t = Transfer::default();
    t.import_files(&runtime, &ctx, vec![a, b]);
    t.wait("");
    assert!(!t.start_bulk(&runtime, &ctx), "no location");
    assert!(t.bulk().unwrap().touched);
    let dialog = t.bulk().unwrap();
    dialog.location = src.path().display().to_string();
    dialog.select_all(false);
    assert!(!t.start_bulk(&runtime, &ctx), "nothing selected");
}

#[test]
fn a_single_file_or_a_zip_still_goes_to_the_single_dialog() {
    let src = tempfile::tempdir().unwrap();
    let a = write(src.path(), "a.json", &postman("A"));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let ctx = eframe::egui::Context::default();
    let mut t = Transfer::default();
    t.import_files(&runtime, &ctx, vec![a.clone()]);
    t.wait("");
    assert!(t.bulk().is_none());
    let zip = src.path().join("x.zip");
    fs::write(&zip, b"PK").unwrap();
    let mut t = Transfer::default();
    t.import_files(&runtime, &ctx, vec![a, zip]);
    let events = t.wait("");
    assert!(events
        .iter()
        .any(|e| matches!(e, Event::Error(m) if m.starts_with("Cannot mix ZIP files"))));
}

/// Bulk Import gathers every collection's issues into one toast and logs
/// a summary line per collection, then each issue, to the console
/// (`showImportIssuesToast` + `Import: name — skipped N item(s)…`).
#[test]
fn bulk_import_reports_issues_once_for_all_collections() {
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let mut broken = postman("Broken");
    broken["item"].as_array_mut().unwrap().extend([
        json!(5),
        json!({"name": "NoMethod", "request": {"url": "http://x.test"}}),
    ]);
    let a = write(src.path(), "a.json", &broken);
    let b = write(src.path(), "b.json", &postman("Fine"));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let ctx = eframe::egui::Context::default();
    let mut t = Transfer::default();
    let location = out.path().display().to_string();
    t.import_files(&runtime, &ctx, vec![a, b]);
    t.wait(&location);
    t.open_names = vec![];
    assert!(t.start_bulk(&runtime, &ctx));
    let events = t.wait(&location);
    let toasts: Vec<&String> = events
        .iter()
        .filter_map(|e| match e {
            Event::Info(m) if m.starts_with("Imported with issues") => Some(m),
            _ => None,
        })
        .collect();
    assert_eq!(
        toasts,
        ["Imported with issues: 2 item(s) skipped\nOpen DevTools console to see which items failed and why."]
    );
    let logs: Vec<(crate::devtools::Level, String)> = crate::devtools::store()
        .logs
        .iter()
        .filter(|l| {
            l.text.contains("Broken")
                || l.text.starts_with("[Item 2]")
                || l.text.starts_with("[NoMethod]")
        })
        .map(|l| (l.level, l.text.clone()))
        .collect();
    use crate::devtools::Level;
    assert_eq!(
        logs,
        [
            (Level::Warn, "Import: Broken — skipped 2 item(s)".into()),
            (
                Level::Error,
                "[Item 2] Malformed collection item (not an object)".into()
            ),
            (
                Level::Error,
                "[NoMethod] Missing or invalid request method".into()
            ),
        ]
    );
    let none = bulk::issues_report(&t.bulk().unwrap().rows[1..]);
    assert_eq!(none, None);
}

/// Error Details closes with Escape (or ✕) but not with a click outside
/// (`disableCloseOnOutsideClick`).
#[test]
fn error_details_ignores_clicks_outside() {
    use eframe::egui;
    let src = tempfile::tempdir().unwrap();
    let a = write(src.path(), "a.json", &postman("A"));
    let b = write(src.path(), "b.json", &postman("B"));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let ctx = egui::Context::default();
    crate::theme::set_fonts(&ctx, None);
    let mut t = Transfer::default();
    t.import_files(&runtime, &ctx, vec![a, b]);
    t.wait("");
    t.bulk().unwrap().error_details = Some("Error boom".into());
    let frame = |t: &mut Transfer, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200., 800.),
            )),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            t.show(ctx, &runtime, "");
        });
    };
    let at = egui::pos2(3., 3.);
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(&mut t, vec![egui::Event::PointerMoved(at)]);
    frame(&mut t, vec![]);
    frame(&mut t, vec![button(true)]);
    frame(&mut t, vec![button(false)]);
    frame(&mut t, vec![]);
    assert_eq!(
        t.bulk().unwrap().error_details.as_deref(),
        Some("Error boom")
    );
    frame(
        &mut t,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    assert_eq!(t.bulk().unwrap().error_details, None);
}
