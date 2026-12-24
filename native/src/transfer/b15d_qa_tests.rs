//! QA B15d: Bulk Import against Bruno's `BulkImportCollectionLocation`,
//! `readImportFiles` and `renderer:import-collection`.
use super::bulk::{self, Status};
use super::detect::{self, Kind};
use super::ui::{Event, Transfer};
use super::write::FileFormat;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn postman(name: &str, schema: &str) -> Value {
    json!({
        "info": {"name": name, "schema": schema},
        "item": [{"name": "r", "request": {"method": "GET", "url": "http://example.test/r"}}]
    })
}

const V20: &str = "https://schema.getpostman.com/json/collection/v2.0.0/collection.json";
const V21: &str = "https://schema.getpostman.com/json/collection/v2.1.0/collection.json";

fn insomnia(name: &str) -> Value {
    json!({
        "_type": "export", "__export_format": 4,
        "resources": [
            {"_id": "wrk_1", "_type": "workspace", "name": name},
            {"_id": "req_1", "_type": "request", "parentId": "wrk_1", "name": "ping",
             "method": "GET", "url": "http://example.test/ping", "headers": [], "parameters": []}
        ]
    })
}

/// An Insomnia export Bruno recognizes but cannot convert (no workspace).
fn broken_insomnia() -> Value {
    json!({"_type": "export", "__export_format": 4, "resources": []})
}

fn bruno_json(name: &str) -> Value {
    json!({
        "name": name, "version": "1",
        "items": [{"type": "http", "name": "r", "seq": 1,
            "request": {"method": "GET", "url": "http://example.test/r", "headers": [],
                "params": [], "body": {"mode": "none"}, "auth": {"mode": "none"}}}]
    })
}

const OPENAPI_YAML: &str = "openapi: 3.0.0\ninfo:\n  title: Pets Yaml\n  version: '1'\npaths:\n  /pets:\n    get:\n      summary: List pets\n";

fn put(dir: &Path, name: &str, text: &str) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, text).unwrap();
    p
}

fn put_json(dir: &Path, name: &str, v: &Value) -> PathBuf {
    put(dir, name, &serde_json::to_string_pretty(v).unwrap())
}

type Outcome = (usize, Result<super::write::Written, String>, Option<String>);

fn run_all(b: &bulk::Bulk, open: &[&str], location: &Path) -> Vec<Outcome> {
    let open: Vec<String> = open.iter().map(|s| s.to_string()).collect();
    let mut out = vec![];
    bulk::run(&b.plan(), &open, location, |row, r, renamed| {
        out.push((row, r.map_err(|e| format!("{e:#}")), renamed))
    });
    out
}

fn config_name(root: &Path) -> String {
    if root.join("bruno.json").exists() {
        let v: Value =
            serde_json::from_str(&fs::read_to_string(root.join("bruno.json")).unwrap()).unwrap();
        v["name"].as_str().unwrap().to_owned()
    } else {
        let v: Value =
            serde_yaml_ng::from_str(&fs::read_to_string(root.join("opencollection.yml")).unwrap())
                .unwrap();
        v["info"]["name"].as_str().unwrap().to_owned()
    }
}

/// Postman v2.0 and v2.1, Insomnia, Bruno JSON, OpenAPI YAML and JSON in one
/// selection: each is its own collection, in both file formats.
#[test]
fn mixed_formats_each_become_a_collection() {
    for format in [FileFormat::Bru, FileFormat::Yml] {
        let src = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let paths = vec![
            put_json(src.path(), "p20.json", &postman("P20", V20)),
            put_json(src.path(), "p21.json", &postman("P21", V21)),
            put_json(src.path(), "ins.json", &insomnia("Ins")),
            put_json(src.path(), "bru.json", &bruno_json("Bru")),
            put(src.path(), "pets.yaml", OPENAPI_YAML),
            put_json(
                src.path(),
                "pets.json",
                &json!({"openapi": "3.0.0", "info": {"title": "Pets Json", "version": "1"},
                    "paths": {"/a": {"get": {"summary": "A"}}}}),
            ),
        ];
        let (sources, skipped) = bulk::read_several(&paths).unwrap();
        assert!(skipped.is_empty(), "{skipped:?}");
        assert_eq!(
            sources.iter().map(|s| s.kind).collect::<Vec<_>>(),
            vec![
                Kind::Postman,
                Kind::Postman,
                Kind::Insomnia,
                Kind::Bruno,
                Kind::OpenApi,
                Kind::OpenApi
            ]
        );
        let mut b = bulk::Bulk::new(sources, "");
        assert_eq!(
            b.rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            ["P20", "P21", "Ins", "Bru", "Pets Yaml", "Pets Json"]
        );
        b.format = format;
        let results = run_all(&b, &[], out.path());
        assert_eq!(results.len(), 6);
        for (row, r, renamed) in &results {
            let w = r.as_ref().unwrap_or_else(|e| panic!("row {row}: {e}"));
            assert_eq!(*renamed, None);
            assert_eq!(config_name(&w.root), b.rows[*row].name, "{format:?}");
            let ext = if format == FileFormat::Bru {
                "bru"
            } else {
                "yml"
            };
            let has_request = fs::read_dir(&w.root).unwrap().flatten().any(|e| {
                let p = e.path();
                p.is_dir()
                    || p.extension().is_some_and(|x| x == ext)
                        && !p.ends_with(format!("collection.{ext}"))
                        && !p.ends_with("opencollection.yml")
            });
            assert!(has_request, "{} has no request", w.root.display());
        }
    }
}

/// `readImportFiles`: ZIPs never mix with other files and come one at a time.
#[test]
fn zips_in_a_multi_selection_are_refused_like_bruno() {
    let src = tempfile::tempdir().unwrap();
    let a = put_json(src.path(), "a.json", &postman("A", V21));
    let z1 = put(src.path(), "one.zip", "PK");
    let z2 = put(src.path(), "two.ZIP", "PK");
    let e = detect::read_files(&[a.clone(), z1.clone()]).unwrap_err();
    assert_eq!(
        e.to_string(),
        "Cannot mix ZIP files with other file types. Please select either a single ZIP file OR collection files (JSON/YAML)"
    );
    let e = detect::read_files(&[z1, z2]).unwrap_err();
    assert_eq!(
        e.to_string(),
        "Multiple ZIP files selected. Please select only one ZIP file at a time for import."
    );
}

/// A folder already on disk with the collection's name: Bruno's
/// `findUniqueFolderName` gives `{name} - 1`, and bruno.json takes that name.
#[test]
fn a_folder_already_on_disk_is_not_reused() {
    for format in [FileFormat::Bru, FileFormat::Yml] {
        let src = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        fs::create_dir(out.path().join("Alpha")).unwrap();
        fs::write(out.path().join("Alpha").join("keep.txt"), "mine").unwrap();
        let paths = vec![
            put_json(src.path(), "a.json", &postman("Alpha", V21)),
            put_json(src.path(), "b.json", &postman("Beta", V21)),
        ];
        let (sources, _) = bulk::read_several(&paths).unwrap();
        let mut b = bulk::Bulk::new(sources, "");
        b.format = format;
        let results = run_all(&b, &[], out.path());
        let alpha = results[0].1.as_ref().unwrap();
        assert!(
            alpha.root.ends_with("Alpha - 1"),
            "{}",
            alpha.root.display()
        );
        assert_eq!(config_name(&alpha.root), "Alpha - 1");
        assert_eq!(
            fs::read_to_string(out.path().join("Alpha").join("keep.txt")).unwrap(),
            "mine"
        );
        assert_eq!(
            fs::read_dir(out.path().join("Alpha")).unwrap().count(),
            1,
            "the existing folder is untouched"
        );
        // Bruno's summary only shows the renderer's renaming, not the folder's.
        assert_eq!(results[0].2, None);
    }
}

/// Renaming against open collections and the batch ("{name} N"), then the
/// folder check on top ("{name} N - 1"), as the renderer and main do.
#[test]
fn open_names_batch_names_and_disk_folders_stack() {
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    fs::create_dir(out.path().join("Same 1")).unwrap();
    let paths = vec![
        put_json(src.path(), "a.json", &postman("Same", V21)),
        put_json(src.path(), "b.json", &postman("Same", V21)),
        put_json(src.path(), "c.json", &postman("same", V21)),
    ];
    let (sources, _) = bulk::read_several(&paths).unwrap();
    let b = bulk::Bulk::new(sources, "");
    let results = run_all(&b, &["  SAME "], out.path());
    let renamed: Vec<Option<&str>> = results.iter().map(|r| r.2.as_deref()).collect();
    assert_eq!(renamed, [Some("Same 1"), Some("Same 2"), Some("same 3")]);
    let roots: Vec<String> = results
        .iter()
        .map(|r| {
            r.1.as_ref()
                .unwrap()
                .root
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(roots, ["Same 1 - 1", "Same 2", "same 3"]);
}

/// A file that converts with an error in the middle of the batch: the others
/// import, and its name is not taken (Bruno never sends it to main). Rust
/// shows it as a failed row (D27).
#[test]
fn a_failed_conversion_in_the_middle_does_not_stop_the_batch() {
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let paths = vec![
        put_json(src.path(), "a.json", &postman("One", V21)),
        put_json(src.path(), "bad.json", &broken_insomnia()),
        put_json(src.path(), "c.json", &postman("One", V21)),
    ];
    let (sources, skipped) = bulk::read_several(&paths).unwrap();
    assert!(skipped.is_empty());
    let mut b = bulk::Bulk::new(sources, "");
    let jobs = b.plan();
    b.start(&jobs);
    let results = run_all(&b, &[], out.path());
    assert!(results[0].1.is_ok());
    assert!(
        results[1]
            .1
            .as_ref()
            .unwrap_err()
            .contains("Collection not found"),
        "{:?}",
        results[1].1.as_ref().err()
    );
    assert_eq!(results[2].2.as_deref(), Some("One 1"));
    for (row, r, renamed) in results {
        let r = r.map_err(|e| anyhow::anyhow!(e));
        b.finish(row, &r, renamed);
    }
    let statuses: Vec<_> = b.rows.iter().map(|r| r.status).collect();
    assert_eq!(
        statuses,
        [
            Some(Status::Success),
            Some(Status::Error),
            Some(Status::Success)
        ]
    );
    assert!(b.rows[1].error.starts_with("Error "), "{}", b.rows[1].error);
    assert_eq!(b.failed_count(), 1);
    // Nothing of the failed one is left on disk.
    assert_eq!(fs::read_dir(out.path()).unwrap().count(), 2);
}

/// A write failure in the middle (Bruno's `main:collection-import-failed`):
/// the batch goes on, and the failed row keeps the name the renderer gave
/// it, so the next duplicate is `{name} 2`.
#[test]
fn a_failed_write_in_the_middle_still_takes_its_name() {
    let src = tempfile::tempdir().unwrap();
    let parent = tempfile::tempdir().unwrap();
    let out = parent.path().join("out");
    fs::create_dir(&out).unwrap();
    let paths = vec![
        put_json(src.path(), "a.json", &postman("N", V21)),
        put_json(src.path(), "b.json", &postman("N", V21)),
        put_json(src.path(), "c.json", &postman("N", V21)),
    ];
    let (sources, _) = bulk::read_several(&paths).unwrap();
    let b = bulk::Bulk::new(sources, "");
    let mut rows = vec![];
    let moved = parent.path().join("moved");
    bulk::run(&b.plan(), &[], &out, |row, r, renamed| {
        // The location disappears for the second write only.
        if row == 0 {
            fs::rename(&out, &moved).unwrap();
        } else if row == 1 {
            fs::rename(&moved, &out).unwrap();
        }
        rows.push((row, r.map(|w| w.root), renamed));
    });
    assert!(rows[0].1.is_ok());
    assert!(rows[1].1.is_err());
    assert_eq!(rows[1].2.as_deref(), Some("N 1"));
    assert_eq!(rows[2].2.as_deref(), Some("N 2"));
    assert!(rows[2].1.as_ref().unwrap().ends_with("N 2"));
}

fn frame(
    ctx: &eframe::egui::Context,
    t: &mut Transfer,
    rt: &tokio::runtime::Runtime,
    escape: bool,
) {
    use eframe::egui::{Event as E, Key, RawInput};
    let mut input = RawInput::default();
    if escape {
        input.events.push(E::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        });
    }
    let _ = ctx.run(input, |ctx| {
        let _ = t.show(ctx, rt, "");
    });
}

/// D27: the dialog cannot be closed while the import runs; once it is done,
/// Escape closes it and nothing is lost.
#[test]
fn escape_does_not_close_a_running_import() {
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let a = put_json(src.path(), "a.json", &postman("A", V21));
    let b = put_json(src.path(), "b.json", &postman("B", V21));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    let mut t = Transfer::default();
    t.import_files(&rt, &ctx, vec![a, b]);
    t.wait("");
    let d = t.bulk().unwrap();
    d.location = out.path().display().to_string();
    // Before Import, Escape closes (Bruno's Cancel).
    frame(&ctx, &mut t, &rt, false);
    frame(&ctx, &mut t, &rt, true);
    assert!(!t.is_open(), "Escape closes the dialog before Import");

    let a = put_json(src.path(), "a2.json", &postman("A2", V21));
    let b = put_json(src.path(), "b2.json", &postman("B2", V21));
    t.import_files(&rt, &ctx, vec![a, b]);
    t.wait("");
    t.bulk().unwrap().location = out.path().display().to_string();
    // Pretend it is still running: Escape keeps it open.
    t.bulk().unwrap().started = true;
    t.bulk().unwrap().running = true;
    frame(&ctx, &mut t, &rt, false);
    frame(&ctx, &mut t, &rt, true);
    assert!(t.is_open(), "a running import keeps its dialog");
    t.bulk().unwrap().running = false;
    frame(&ctx, &mut t, &rt, false);
    frame(&ctx, &mut t, &rt, true);
    assert!(!t.is_open(), "done: Escape closes it");
}

/// The end toast counts what was selected; unselected rows are not imported.
#[test]
fn unselected_rows_are_left_out_and_counted_out() {
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let a = put_json(src.path(), "a.json", &postman("Keep", V21));
    let b = put_json(src.path(), "b.json", &postman("Skip", V21));
    let c = put_json(src.path(), "c.json", &broken_insomnia());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let ctx = eframe::egui::Context::default();
    let mut t = Transfer::default();
    let location = out.path().display().to_string();
    t.import_files(&rt, &ctx, vec![a, b, c]);
    t.wait(&location);
    t.bulk().unwrap().toggle(1);
    assert!(t.start_bulk(&rt, &ctx));
    let events = t.wait(&location);
    assert!(
        events.iter().any(|e| matches!(e, Event::Success(m)
            if m == "Import completed. 1 collections imported successfully, 1 failed.")),
        "{:?}",
        events
            .iter()
            .map(|e| match e {
                Event::Success(m) | Event::Error(m) | Event::Info(m) => m.clone(),
                _ => String::new(),
            })
            .collect::<Vec<_>>()
    );
    let names: Vec<String> = fs::read_dir(out.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["Keep"]);
    assert_eq!(t.bulk().unwrap().rows[1].status, None);
}
