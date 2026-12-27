//! B12 rework: regression tests for the review's findings.
use super::openapi;
use serde_json::{json, Map, Value};

fn requests(collection: &Value) -> Vec<String> {
    fn walk(items: &Value, out: &mut Vec<String>) {
        for item in items.as_array().into_iter().flatten() {
            if item["type"] == "folder" {
                walk(&item["items"], out);
            } else {
                out.push(item["name"].as_str().unwrap_or("").to_owned());
            }
        }
    }
    let mut out = vec![];
    walk(&collection["items"], &mut out);
    out
}

fn post(summary: &str, schema: Value) -> Value {
    json!({"post": {"summary": summary,
        "requestBody": {"content": {"application/json": {"schema": schema}}},
        "responses": {"200": {"description": "ok"}}}})
}

fn spec(schemas: Map<String, Value>, paths: Value) -> Value {
    json!({"openapi": "3.0.3", "info": {"title": "T", "version": "1"},
        "components": {"schemas": schemas}, "paths": paths})
}

fn body(collection: &Value, name: &str) -> Value {
    fn find<'a>(items: &'a Value, name: &str) -> Option<&'a Value> {
        items.as_array()?.iter().find_map(|i| {
            if i["name"] == name {
                Some(i)
            } else {
                find(&i["items"], name)
            }
        })
    }
    let item = find(&collection["items"], name).expect("request");
    serde_json::from_str(item["request"]["body"]["json"].as_str().unwrap_or("null")).unwrap()
}

/// A schema graph whose full copy doubles at every level (2^40 nodes) runs
/// the inlining budget out: the affected schema is stubbed with a warning,
/// and every request is still imported.
#[test]
fn exhausted_ref_budget_keeps_every_request_and_warns() {
    let mut schemas = Map::new();
    for i in 0..40 {
        let next = format!("#/components/schemas/D{}", i + 1);
        schemas.insert(
            format!("D{i}"),
            json!({"type": "object", "properties": {"x": {"$ref": next}, "y": {"$ref": next}}}),
        );
    }
    schemas.insert("D40".into(), json!({"type": "string"}));
    schemas.insert(
        "Small".into(),
        json!({"type": "object", "properties": {"id": {"type": "integer"}}}),
    );
    let paths = json!({
        "/a": post("Big", json!({"$ref": "#/components/schemas/D0"})),
        "/b": post("Small", json!({"$ref": "#/components/schemas/Small"})),
    });
    let started = std::time::Instant::now();
    let (collection, issues) =
        openapi::to_bruno_with_issues(&spec(schemas, paths), &openapi::Options::default()).unwrap();
    assert!(started.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(30)));
    let mut names = requests(&collection);
    names.sort();
    assert_eq!(names, ["Big", "Small"]);
    assert_eq!(body(&collection, "Small"), json!({"id": 0}));
    assert!(!issues.is_empty(), "a stubbed schema is reported");
    assert!(issues
        .iter()
        .all(|i| i.severity == "warning" && i.message.contains("too large")));
    assert!(issues.len() <= 21, "warnings are capped: {}", issues.len());
}

/// allOf chains that share branches (Bruno's own "Composition" spec) stay
/// small: no warning, and the request's body holds the merged properties.
#[test]
fn shared_all_of_branches_import_without_running_out() {
    let mut schemas = Map::new();
    for i in 0..60 {
        schemas.insert(
            format!("D{i}"),
            json!({"allOf": [
                {"$ref": format!("#/components/schemas/D{}", i + 1)},
                {"$ref": format!("#/components/schemas/D{}", i + 2)}
            ]}),
        );
    }
    schemas.insert(
        "D60".into(),
        json!({"type": "object", "properties": {"a": {"type": "string"}}}),
    );
    schemas.insert(
        "D61".into(),
        json!({"type": "object", "properties": {"b": {"type": "string"}}}),
    );
    let paths = json!({"/t": post("Target", json!({"$ref": "#/components/schemas/D0"}))});
    let (collection, issues) =
        openapi::to_bruno_with_issues(&spec(schemas, paths), &openapi::Options::default()).unwrap();
    assert_eq!(requests(&collection), ["Target"]);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(body(&collection, "Target"), json!({"a": "", "b": ""}));
}

/// A chain of references deeper than the cap stops like a cycle (with a
/// warning) instead of recursing without bound.
#[test]
fn ref_depth_is_capped() {
    let mut schemas = Map::new();
    for i in 0..400 {
        schemas.insert(
            format!("D{i}"),
            json!({"type": "object", "properties": {"n": {"$ref": format!("#/components/schemas/D{}", i + 1)}}}),
        );
    }
    schemas.insert("D400".into(), json!({"type": "string"}));
    let paths = json!({"/t": post("Deep", json!({"$ref": "#/components/schemas/D0"}))});
    let spec = spec(schemas, paths);
    let handle = std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || openapi::to_bruno_with_issues(&spec, &openapi::Options::default()))
        .unwrap();
    let (collection, issues) = handle.join().expect("no stack overflow").unwrap();
    assert_eq!(requests(&collection), ["Deep"]);
    assert!(issues.iter().any(|i| i.message.contains("deeply nested")));
}

/// Many uses of one big schema run the total copy budget out: later uses
/// are stubbed with a warning, and no request is lost.
#[test]
fn total_copy_budget_keeps_every_request() {
    let props: Map<String, Value> = (0..4000)
        .map(|i| (format!("p{i}"), json!({"type": "string"})))
        .collect();
    let mut schemas = Map::new();
    schemas.insert(
        "Wide".into(),
        json!({"type": "object", "properties": props}),
    );
    let mut paths = Map::new();
    for i in 0..150 {
        paths.insert(
            format!("/r{i}"),
            post(
                &format!("R{i}"),
                json!({"$ref": "#/components/schemas/Wide"}),
            ),
        );
    }
    let (collection, issues) = openapi::to_bruno_with_issues(
        &spec(schemas, Value::Object(paths)),
        &openapi::Options::default(),
    )
    .unwrap();
    assert_eq!(requests(&collection).len(), 150);
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].path, "#/components/schemas/Wide");
    assert_eq!(body(&collection, "R0").as_object().unwrap().len(), 4000);
}

/// An Insomnia v4 export whose folders name each other (or themselves) as
/// parent imports without recursing forever.
#[test]
fn insomnia_folder_cycles_end() {
    let data = json!({"_type": "export", "__export_format": 4, "resources": [
        {"_id": "wrk", "_type": "workspace", "name": "W"},
        {"_id": "fld_a", "_type": "request_group", "parentId": "wrk", "name": "A"},
        {"_id": "fld_b", "_type": "request_group", "parentId": "fld_c", "name": "B"},
        {"_id": "fld_c", "_type": "request_group", "parentId": "fld_b", "name": "C"},
        {"_id": "fld_a", "_type": "request_group", "parentId": "fld_a", "name": "Self"},
        {"_id": "req_1", "_type": "request", "parentId": "fld_a", "name": "One",
         "method": "GET", "url": "https://example.com"}
    ]});
    let handle = std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || super::insomnia::to_bruno(&data))
        .unwrap();
    let collection = handle.join().expect("no stack overflow").unwrap();
    assert!(requests(&collection).contains(&"One".to_owned()));
}

/// URL import refuses a body whose declared length is too big before
/// reading it, and stops reading an undeclared body once it passes the cap.
#[test]
fn url_import_reads_in_capped_chunks() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        for i in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf).unwrap();
            let _ = match i {
                // Declares far more than the cap and sends nothing.
                0 => stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 999999999\r\nConnection: close\r\n\r\n",
                ),
                // Chunked, no length: 64 KiB in 4 KiB chunks.
                1 => {
                    let mut out = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n".to_vec();
                    for _ in 0..16 {
                        out.extend_from_slice(b"1000\r\n");
                        out.extend_from_slice(&[b'a'; 4096]);
                        out.extend_from_slice(b"\r\n");
                    }
                    out.extend_from_slice(b"0\r\n\r\n");
                    stream.write_all(&out)
                }
                _ => stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
                ),
            };
        }
    });
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let get = |limit: u64| {
        runtime.block_on(async {
            let response = client
                .get(format!("http://127.0.0.1:{port}/x"))
                .send()
                .await
                .unwrap();
            super::detect::read_capped(response, "127.0.0.1", limit).await
        })
    };
    let declared = get(1024).unwrap_err().to_string();
    assert!(declared.contains("too large"), "{declared}");
    let streamed = get(10_000).unwrap_err().to_string();
    assert!(streamed.contains("too large"), "{streamed}");
    assert_eq!(get(1024).unwrap(), b"hello");
    server.join().unwrap();
}

/// Archive paths with a part that is no valid file name on some platform
/// (device names, trailing dots or spaces, reserved characters) are unsafe.
#[test]
fn zip_paths_follow_file_name_rules() {
    use super::zip::safe_relative;
    for bad in [
        "c/CON",
        "c/nul.bru",
        "c/com1.yml",
        "c/x./a.bru",
        "c/x /a.bru",
        "c/a?.bru",
        "c/a:b",
        "c/a\u{1}.bru",
        "../a",
        "/a",
    ] {
        assert!(safe_relative(bad).is_none(), "{bad}");
    }
    for ok in [
        "c/a.bru",
        "c/.env",
        "c/console.bru",
        "c/sub/req.yml",
        "c/ü 请求.bru",
    ] {
        assert!(safe_relative(ok).is_some(), "{ok}");
    }
}

/// Sizes the ZIP format stores in 16 or 32 bits are checked, not wrapped.
#[test]
fn zip_writer_refuses_fields_that_overflow() {
    let mut w = super::zip::Writer::default();
    let long = "a".repeat(70_000);
    assert!(w.add(&long, b"x").is_err());
    let mut w = super::zip::Writer::default();
    for i in 0..65_535 {
        w.add(&format!("f{i}"), b"").unwrap();
    }
    assert!(w.add("one-too-many", b"").is_err());
    assert_eq!(super::zip::read(&w.finish()).unwrap().len(), 65_535);
}

/// A tree deeper than the export's cap is an error, never a partial ZIP.
#[test]
fn zip_export_too_deep_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("C");
    let levels = super::zip::MAX_ARCHIVE_DEPTH + 1;
    std::fs::create_dir(&root).unwrap();
    // Made level by level: on macOS the bottom is past the longest path
    // the system takes (1024 bytes).
    #[cfg(unix)]
    let _chain = crate::test_fs::deep_chain(&root, "d", levels, "leaf.bru", b"x").unwrap();
    #[cfg(not(unix))]
    {
        let p = (0..levels).fold(root.clone(), |p, _| p.join("d"));
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("leaf.bru"), "x").unwrap();
    }
    let err = super::zip::archive_dir(&root, &|_| false)
        .unwrap_err()
        .to_string();
    // Where the path gets too long before the cap (macOS), the export
    // still fails as a whole.
    let too_long = cfg!(target_os = "macos") && err.contains("too long");
    assert!(err.contains("nested") || too_long, "{err}");
}

/// "Replace" holds only for the file the export found: changing the
/// location (or the name) asks again.
#[test]
fn postman_replace_resets_when_the_location_changes() {
    let mut p = super::ui::PostmanExport {
        root: "/c".into(),
        file_name: "Shop".into(),
        location: "/out".into(),
        advanced: false,
        preserve_scripts: false,
        found: None,
        touched: true,
        exporting: false,
    };
    p.found = Some(p.target());
    assert!(p.exists());
    assert_eq!(p.name_error().as_deref(), Some(super::ui::FILE_EXISTS));
    p.location = "/elsewhere".into();
    assert!(!p.exists());
    assert_eq!(p.name_error(), None);
    p.location = "/out".into();
    p.file_name = "Shop 2".into();
    assert!(!p.exists());
}

/// Only a paste event imports at once; typing (even fast, several
/// characters a frame) does not, and a one-character paste does.
#[test]
fn import_box_imports_on_paste_events_only() {
    use super::ui::pasted_into_empty;
    assert!(pasted_into_empty("", "https://h.test/spec.yml", true));
    assert!(pasted_into_empty("", "x", true));
    assert!(!pasted_into_empty("", "abc", false));
    assert!(!pasted_into_empty("https://h", "https://h.test", true));
    assert!(!pasted_into_empty("", "  ", true));
}

/// A collection name longer than the folder-name cap imports twice into
/// one location: the " - 1" suffix goes after the capped name instead of
/// being cut off (which would loop forever on the same folder name).
#[test]
fn long_collection_names_import_twice() {
    use super::write::{self, FileFormat};
    let dir = tempfile::tempdir().unwrap();
    let data = json!({"version": "1", "name": "接".repeat(300), "items": []});
    let source = super::detect::read_text(&data.to_string()).unwrap();
    let options = super::detect::ImportOptions {
        format: FileFormat::Yml,
        ..Default::default()
    };
    let a = write::import(&source, &options, dir.path()).unwrap();
    let b = write::import(&source, &options, dir.path()).unwrap();
    assert_ne!(a.root, b.root);
    for w in [&a, &b] {
        assert!(w.root.file_name().unwrap().len() <= 255);
    }
}

/// The OpenAPI import's warnings reach the "Imported with issues" note.
#[test]
fn openapi_stub_warnings_reach_the_import_result() {
    use super::write::{self, FileFormat};
    let mut schemas = Map::new();
    for i in 0..40 {
        let next = format!("#/components/schemas/D{}", i + 1);
        schemas.insert(
            format!("D{i}"),
            json!({"type": "object", "properties": {"x": {"$ref": next}, "y": {"$ref": next}}}),
        );
    }
    schemas.insert("D40".into(), json!({"type": "string"}));
    let paths = json!({"/a": post("Big", json!({"$ref": "#/components/schemas/D0"}))});
    let source = super::detect::read_text(&spec(schemas, paths).to_string()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let options = super::detect::ImportOptions {
        format: FileFormat::Yml,
        ..Default::default()
    };
    let w = write::import(&source, &options, dir.path()).unwrap();
    assert!(w
        .issues
        .iter()
        .any(|i| i.severity == "warning" && i.message.contains("too large")));
}

/// Decision D14: the ZIP export leaves every `.env` / `.env.*` file out, at
/// any level, while other dot files and `env/*.bru` stay in.
#[test]
fn zip_export_leaves_dotenv_files_out() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("C");
    let sub = root.join("folder").join("deeper");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::create_dir_all(root.join("environments")).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    for (path, body) in [
        (
            "bruno.json",
            r#"{"version":"1","name":"C","type":"collection"}"#,
        ),
        (".env", "SECRET=1"),
        (".env.local", "SECRET=2"),
        ("folder/.env", "SECRET=3"),
        ("folder/deeper/.env.production", "SECRET=4"),
        ("folder/deeper/req.bru", "meta {\n  name: r\n}\n"),
        ("environments/dev.bru", "vars {\n}\n"),
        (".gitignore", ".env\n"),
        (".envrc", "keep"),
        ("env.txt", "keep"),
        (".git/HEAD", "ref"),
    ] {
        std::fs::write(root.join(path), body).unwrap();
    }
    let bytes = super::zip::archive_collection(&root).unwrap();
    let mut names: Vec<String> = super::zip::read(&bytes)
        .unwrap()
        .into_iter()
        .map(|f| f.path.to_string_lossy().replace('\\', "/"))
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "C/.envrc",
            "C/.gitignore",
            "C/bruno.json",
            "C/env.txt",
            "C/environments/dev.bru",
            "C/folder/deeper/req.bru",
        ]
    );
    assert!(super::zip::is_dotenv_name(".env.example"));
    assert!(!super::zip::is_dotenv_name(".envrc"));
    // Any case: `.ENV` is the same file as `.env` on macOS and Windows.
    assert!(super::zip::is_dotenv_name(".ENV"));
    assert!(super::zip::is_dotenv_name(".Env.Local"));
    assert!(super::zip::export_skips(".ENV", false));
    assert!(!super::zip::is_dotenv_name(".ENVRC"));
    // A folder called `.env` is not a dotenv file: its contents stay.
    assert!(!super::zip::export_skips(".env", true));
}
