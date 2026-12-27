//! B12 QA: round trips through disk for every import format, malformed and
//! huge input, unicode and colliding names, path traversal, URL import from a
//! local server, ZIP and docs export.
use super::detect::{self, ImportOptions, Kind};
use super::write::{self, FileFormat};
use super::{export, postman_export, zip};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn import_text(text: &str, location: &Path, format: FileFormat) -> write::Written {
    let source = detect::read_text(text).unwrap();
    let options = ImportOptions {
        format,
        ..Default::default()
    };
    write::import(&source, &options, location).unwrap()
}

/// Every file below `dir`, relative, sorted.
fn files(dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, base: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, base, out);
            } else {
                out.push(p.strip_prefix(base).unwrap().to_owned());
            }
        }
    }
    let mut out = vec![];
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// (depth, type, name) of every item, in order.
fn outline(items: &Value, depth: usize, out: &mut Vec<(usize, String, String)>) {
    for item in items.as_array().into_iter().flatten() {
        out.push((
            depth,
            item["type"].as_str().unwrap_or("").into(),
            item["name"].as_str().unwrap_or("").into(),
        ));
        outline(&item["items"], depth + 1, out);
    }
}

fn outline_of(collection: &Value) -> Vec<(usize, String, String)> {
    let mut out = vec![];
    outline(&collection["items"], 0, &mut out);
    out
}

fn find<'a>(items: &'a Value, name: &str) -> Option<&'a Value> {
    for item in items.as_array().into_iter().flatten() {
        if item["name"] == name {
            return Some(item);
        }
        if let Some(found) = find(&item["items"], name) {
            return Some(found);
        }
    }
    None
}

fn bruno_sample() -> Value {
    json!({
        "version": "1",
        "name": "Sample API",
        "items": [
            {"type": "folder", "name": "Users", "seq": 2, "items": [
                {"type": "http-request", "name": "List users", "seq": 2, "request": {
                    "url": "{{base}}/users?page=1", "method": "GET",
                    "headers": [{"name": "Accept", "value": "application/json", "enabled": true}],
                    "params": [{"name": "page", "value": "1", "type": "query", "enabled": true}],
                    "body": {"mode": "none"},
                    "auth": {"mode": "bearer", "bearer": {"token": "{{token}}"}},
                    "script": {"req": "bru.setVar(\"a\", 1);", "res": ""},
                    "vars": {"req": [{"name": "x", "value": "1", "enabled": true}], "res": []},
                    "assertions": [{"name": "res.status", "value": "eq 200", "enabled": true}],
                    "tests": "test(\"ok\", () => expect(res.status).to.equal(200));",
                    "docs": "Lists users"
                }},
                {"type": "http-request", "name": "Create user", "seq": 1, "request": {
                    "url": "{{base}}/users", "method": "POST", "headers": [], "params": [],
                    "body": {"mode": "json", "json": "{\"name\": \"Ada\"}"},
                    "auth": {"mode": "inherit"}
                }}
            ]},
            {"type": "graphql-request", "name": "Query", "seq": 1, "request": {
                "url": "https://example.com/graphql", "method": "POST", "headers": [], "params": [],
                "body": {"mode": "graphql", "graphql": {"query": "{ me { id } }", "variables": ""}},
                "auth": {"mode": "none"}
            }}
        ],
        "environments": [
            {"name": "Local", "variables": [
                {"name": "base", "value": "http://localhost:3000", "enabled": true, "secret": false, "type": "text"}
            ]}
        ],
        "root": {"request": {"headers": [{"name": "X-Team", "value": "core", "enabled": true}], "auth": {"mode": "none"}}}
    })
}

#[test]
fn bruno_json_round_trips_through_both_file_formats() {
    for format in [FileFormat::Yml, FileFormat::Bru] {
        let dir = tmp();
        let written = import_text(&bruno_sample().to_string(), dir.path(), format);
        assert_eq!(written.name, "Sample API");
        let read = export::read_collection(&written.root).unwrap();
        let c = &read.collection;
        // seq orders folders and requests as in Bruno.
        assert_eq!(
            outline_of(c),
            // Folders first, as in Bruno's sidebar.
            vec![
                (0, "folder".into(), "Users".into()),
                (1, "http-request".into(), "Create user".into()),
                (1, "http-request".into(), "List users".into()),
                (0, "graphql-request".into(), "Query".into()),
            ],
            "{format:?}"
        );
        let list = find(&c["items"], "List users").unwrap();
        assert_eq!(list["request"]["url"], "{{base}}/users?page=1");
        assert_eq!(list["request"]["auth"]["mode"], "bearer");
        assert_eq!(list["request"]["auth"]["bearer"]["token"], "{{token}}");
        assert!(list["request"]["script"]["req"]
            .as_str()
            .unwrap()
            .contains("bru.setVar"));
        assert_eq!(list["request"]["headers"][0]["name"], "Accept");
        assert_eq!(list["request"]["assertions"][0]["value"], "eq 200");
        let create = find(&c["items"], "Create user").unwrap();
        assert_eq!(create["request"]["body"]["mode"], "json");
        assert_eq!(create["request"]["auth"]["mode"], "inherit");
        let query = find(&c["items"], "Query").unwrap();
        assert!(query["request"]["body"]["graphql"]["query"]
            .as_str()
            .unwrap()
            .contains("me"));
        // The environment was written too.
        let envs: Vec<_> = files(&written.root)
            .into_iter()
            .filter(|p| p.starts_with("environments"))
            .collect();
        assert_eq!(envs.len(), 1, "{envs:?}");
        // And the collection exports to Postman without loss of structure.
        let postman = postman_export::to_postman(c, false).unwrap();
        assert_eq!(postman["info"]["schema"], postman_export::SCHEMA);
        assert_eq!(postman["item"].as_array().unwrap().len(), 2);
    }
}

fn postman_sample() -> Value {
    json!({
        "info": {"name": "Shop", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},
        "auth": {"type": "apikey", "apikey": [{"key": "key", "value": "X-Key"}, {"key": "value", "value": "{{apiKey}}"}, {"key": "in", "value": "header"}]},
        "variable": [{"key": "host", "value": "shop.test"}],
        "item": [
            {"name": "Orders", "item": [
                {"name": "Get order", "event": [
                    {"listen": "prerequest", "script": {"exec": ["const id = pm.environment.get('orderId');"]}},
                    {"listen": "test", "script": {"exec": ["pm.test('ok', function () {", "  pm.response.to.have.status(200);", "});"]}}
                ], "request": {
                    "method": "GET", "header": [{"key": "Accept", "value": "application/json"}],
                    "url": {"raw": "https://{{host}}/orders/:id", "protocol": "https", "host": ["{{host}}"], "path": ["orders", ":id"], "variable": [{"key": "id", "value": "7"}]},
                    "auth": {"type": "basic", "basic": [{"key": "username", "value": "u"}, {"key": "password", "value": "p"}]}
                }}
            ]},
            {"name": "Upload", "request": {"method": "POST", "url": "https://shop.test/upload",
                "body": {"mode": "formdata", "formdata": [{"key": "f", "type": "text", "value": "1"}]}}}
        ]
    })
}

#[test]
fn postman_collection_imports_with_translated_scripts_and_exports_back() {
    let dir = tmp();
    let written = import_text(&postman_sample().to_string(), dir.path(), FileFormat::Yml);
    let read = export::read_collection(&written.root).unwrap();
    let c = &read.collection;
    let get = find(&c["items"], "Get order").unwrap();
    let pre = get["request"]["script"]["req"].as_str().unwrap();
    assert!(pre.contains("bru.getEnvVar('orderId')"), "{pre}");
    // Like Bruno, Postman's test scripts become post-response scripts.
    let post = get["request"]["script"]["res"].as_str().unwrap();
    assert!(
        post.contains("test(") && post.contains("res.getStatus()"),
        "{post}"
    );
    assert_eq!(get["request"]["auth"]["mode"], "basic");
    assert_eq!(get["request"]["params"][0]["type"], "path");
    let upload = find(&c["items"], "Upload").unwrap();
    assert_eq!(upload["request"]["body"]["mode"], "multipartForm");
    // Export with translation turns bru.* back into pm.*.
    let out = postman_export::to_postman_with(c, false, true).unwrap();
    let text = out.to_string();
    assert!(text.contains("pm.environment.get('orderId')"), "{text}");
    // Preserve scripts keeps Postman's own words.
    let dir2 = tmp();
    let source = detect::read_text(&postman_sample().to_string()).unwrap();
    let options = ImportOptions {
        preserve_scripts: true,
        ..Default::default()
    };
    let w = write::import(&source, &options, dir2.path()).unwrap();
    let c2 = export::read_collection(&w.root).unwrap().collection;
    let pre2 = find(&c2["items"], "Get order").unwrap()["request"]["script"]["req"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(pre2.contains("pm.environment.get"), "{pre2}");
}

#[test]
fn postman_environment_file_is_not_a_collection() {
    let env = json!({"name": "Dev", "values": [{"key": "a", "value": "1", "enabled": true}], "_postman_variable_scope": "environment"});
    assert!(detect::read_text(&env.to_string()).is_err());
}

#[test]
fn insomnia_v4_and_v5_import() {
    let v4 = json!({"_type": "export", "__export_format": 4, "resources": [
        {"_id": "wrk_1", "_type": "workspace", "name": "Insomnia WS"},
        {"_id": "fld_1", "_type": "request_group", "parentId": "wrk_1", "name": "Group"},
        {"_id": "req_1", "_type": "request", "parentId": "fld_1", "name": "Ping", "method": "GET", "url": "{{ _.base }}/ping", "headers": [], "parameters": [], "body": {}},
        {"_id": "env_1", "_type": "environment", "parentId": "wrk_1", "name": "Base", "data": {"base": "http://x"}}
    ]});
    let dir = tmp();
    let w = import_text(&v4.to_string(), dir.path(), FileFormat::Bru);
    let c = export::read_collection(&w.root).unwrap().collection;
    let ping = find(&c["items"], "Ping").unwrap();
    assert_eq!(ping["request"]["url"], "{{base}}/ping");
    assert!(find(&c["items"], "Group").is_some());
    let v5 = "type: collection.insomnia.rest/5.0\nname: Five\ncollection:\n  - name: Hello\n    url: https://h.test/\n    method: POST\n    body:\n      mimeType: application/json\n      text: '{\"a\":1}'\n";
    let dir = tmp();
    let w = import_text(v5, dir.path(), FileFormat::Yml);
    assert_eq!(w.name, "Five");
    let c = export::read_collection(&w.root).unwrap().collection;
    assert_eq!(
        find(&c["items"], "Hello").unwrap()["request"]["body"]["mode"],
        "json"
    );
}

const OPENAPI: &str = r#"openapi: 3.0.0
info:
  title: Pets
  version: 1.0.0
servers:
  - url: https://pets.test/v1
paths:
  /pets:
    get:
      tags: [pets]
      summary: List pets
      parameters:
        - name: limit
          in: query
          schema: { type: integer }
    post:
      tags: [pets]
      summary: Add pet
      requestBody:
        content:
          application/json:
            schema:
              $ref: '#/components/schemas/Pet'
  /pets/{id}:
    get:
      operationId: getPet
      parameters:
        - name: id
          in: path
          required: true
          schema: { type: string }
components:
  schemas:
    Pet:
      type: object
      properties:
        name: { type: string }
        self: { $ref: '#/components/schemas/Pet' }
  securitySchemes:
    bearer: { type: http, scheme: bearer }
security:
  - bearer: []
"#;

#[test]
fn openapi_yaml_imports_grouped_by_tags_or_paths() {
    let dir = tmp();
    let w = import_text(OPENAPI, dir.path(), FileFormat::Yml);
    assert_eq!(w.name, "Pets");
    let c = export::read_collection(&w.root).unwrap().collection;
    let list = find(&c["items"], "List pets").unwrap();
    assert!(list["request"]["url"].as_str().unwrap().contains("/pets"));
    assert_eq!(list["request"]["params"][0]["name"], "limit");
    let add = find(&c["items"], "Add pet").unwrap();
    assert_eq!(add["request"]["body"]["mode"], "json");
    assert!(find(&c["items"], "pets").is_some_and(|f| f["type"] == "folder"));
    // Paths grouping.
    let source = detect::read_text(OPENAPI).unwrap();
    let mut options = ImportOptions::default();
    options.openapi.group_by = "path".into();
    let dir = tmp();
    let w = write::import(&source, &options, dir.path()).unwrap();
    let c = export::read_collection(&w.root).unwrap().collection;
    assert!(find(&c["items"], "getPet").is_some());
}

#[test]
fn swagger2_json_imports() {
    let spec = json!({"swagger": "2.0", "info": {"title": "Old", "version": "1"}, "host": "old.test", "basePath": "/api", "schemes": ["https"],
        "paths": {"/things": {"get": {"summary": "Things", "parameters": [{"name": "q", "in": "query", "type": "string"}]}}}});
    let source = detect::read_text(&spec.to_string()).unwrap();
    assert_eq!(source.kind, Kind::OpenApi);
    assert_eq!(detect::spec_updates(&source), (false, false));
    let mut from_file = source.clone();
    from_file.file_path = Some("spec.json".into());
    // Shown, but switched off: OpenAPI Sync does not take Swagger 2.0.
    assert_eq!(detect::spec_updates(&from_file), (true, true));
    let dir = tmp();
    let w = write::import(&source, &ImportOptions::default(), dir.path()).unwrap();
    let c = export::read_collection(&w.root).unwrap().collection;
    // Like Bruno, the server goes into a baseUrl environment variable.
    assert!(find(&c["items"], "Things").unwrap()["request"]["url"]
        .as_str()
        .unwrap()
        .starts_with("{{baseUrl}}/things"));
    assert!(files(&w.root).iter().any(|p| p.starts_with("environments")));
}

#[test]
fn opencollection_yaml_and_zip_round_trip() {
    let dir = tmp();
    let w = import_text(&bruno_sample().to_string(), dir.path(), FileFormat::Yml);
    let before = outline_of(&export::read_collection(&w.root).unwrap().collection);
    // Single YAML file.
    let bundle = export::opencollection(&w.root, &|_| true, None).unwrap();
    let text = serde_yaml_ng::to_string(&bundle).unwrap();
    let source = detect::read_text(&text).unwrap();
    assert_eq!(source.kind, Kind::OpenCollection);
    for format in [FileFormat::Yml, FileFormat::Bru] {
        let out = tmp();
        let again = write::import(
            &source,
            &ImportOptions {
                format,
                ..Default::default()
            },
            out.path(),
        )
        .unwrap();
        let after = outline_of(&export::read_collection(&again.root).unwrap().collection);
        assert_eq!(before, after, "{format:?}");
    }
    // ZIP of the folder.
    let bytes = zip::archive_dir(&w.root, &|n| n == ".git" || n == "node_modules").unwrap();
    let zipped = tmp();
    let path = zipped.path().join("Sample API.zip");
    std::fs::write(&path, &bytes).unwrap();
    let source = detect::read_files(&[path]).unwrap();
    assert_eq!(source.kind, Kind::BrunoZip);
    let out = tmp();
    let again = write::import(&source, &ImportOptions::default(), out.path()).unwrap();
    assert_eq!(files(&again.root), files(&w.root));
    let after = outline_of(&export::read_collection(&again.root).unwrap().collection);
    assert_eq!(before, after);
}

#[test]
fn malformed_input_never_panics() {
    let samples = [
        bruno_sample().to_string(),
        postman_sample().to_string(),
        OPENAPI.to_owned(),
        r#"{"_type":"export","__export_format":4,"resources":[{"_type":"request","_id":"r","parentId":"nope"}]}"#.to_owned(),
    ];
    let junk = [
        "", " ", "{", "[]", "null", "42", "\"str\"", "{\"info\":{}}", "openapi: 3.0.0", "swagger: '2.0'\npaths: 7",
        "{\"version\":\"1\",\"name\":\"x\",\"items\":[{\"type\":\"folder\",\"items\":7}]}",
        "{\"info\":{\"schema\":\"https://schema.getpostman.com/json/collection/v2.1.0/collection.json\"},\"item\":[{\"request\":5},{\"item\":{\"a\":1}}]}",
        "openapi: 3.1.0\ninfo: {title: t}\npaths:\n  /a:\n    get:\n      parameters: [{$ref: '#/x/y'}]\n      requestBody: {$ref: '#/components/requestBodies/missing'}\n",
        "\u{0}\u{1}binary",
        "<?xml version=\"1.0\"?><definitions/>",
    ];
    let dir = tmp();
    let mut cases: Vec<String> = junk.iter().map(|s| s.to_string()).collect();
    for s in &samples {
        // Every truncation step of each sample.
        let step = (s.len() / 40).max(1);
        let mut i = 0;
        while i < s.len() {
            if s.is_char_boundary(i) {
                cases.push(s[..i].to_owned());
            }
            i += step;
        }
        // Wrong types in every position: swap strings for numbers.
        cases.push(
            s.replace("\"name\"", "\"nam\"")
                .replace(":\"", ":7,\"_\":\""),
        );
    }
    for case in cases {
        if let Ok(source) = detect::read_text(&case) {
            for format in [FileFormat::Yml, FileFormat::Bru] {
                let _ = write::import(
                    &source,
                    &ImportOptions {
                        format,
                        ..Default::default()
                    },
                    dir.path(),
                );
            }
        }
    }
    // Corrupt archives are refused, not unpacked.
    for bytes in [
        vec![],
        b"PK\x03\x04garbage".to_vec(),
        vec![
            0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0,
        ],
    ] {
        assert!(zip::read(&bytes).is_err());
    }
}

#[test]
fn huge_collections_import_in_time() {
    let mut items = vec![];
    for i in 0..3000 {
        items.push(json!({"name": format!("Request {i}"), "request": {"method": "GET", "url": format!("https://h.test/{i}")}}));
    }
    let big_body = "x".repeat(4 * 1024 * 1024);
    items.push(json!({"name": "Big", "request": {"method": "POST", "url": "https://h.test/big", "body": {"mode": "raw", "raw": big_body}}}));
    let data = json!({"info": {"name": "Huge", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"}, "item": items});
    let start = std::time::Instant::now();
    let dir = tmp();
    let w = import_text(&data.to_string(), dir.path(), FileFormat::Yml);
    assert_eq!(
        files(&w.root)
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == "yml"))
            .count(),
        3002
    );
    let c = export::read_collection(&w.root).unwrap().collection;
    assert_eq!(c["items"].as_array().unwrap().len(), 3001);
    assert!(
        start.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(120)),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn unicode_names_survive() {
    let data = json!({"version": "1", "name": "Café ✓ 接口", "items": [
        {"type": "folder", "name": "Ünïcödé 📁", "items": [
            {"type": "http-request", "name": "请求 😀 Ω", "request": {"url": "https://h.test/ü", "method": "GET"}}
        ]}
    ]});
    for format in [FileFormat::Yml, FileFormat::Bru] {
        let dir = tmp();
        let w = import_text(&data.to_string(), dir.path(), format);
        assert_eq!(w.name, "Café ✓ 接口");
        assert!(w.root.ends_with("Café ✓ 接口"));
        let c = export::read_collection(&w.root).unwrap().collection;
        assert_eq!(
            outline_of(&c),
            vec![
                (0, "folder".into(), "Ünïcödé 📁".into()),
                (1, "http-request".into(), "请求 😀 Ω".into())
            ]
        );
        assert!(w.root.join("Ünïcödé 📁").is_dir());
    }
}

#[test]
fn colliding_names_get_unique_files_and_folders() {
    let data = json!({"version": "1", "name": "Twins", "items": [
        {"type": "http-request", "name": "Same", "seq": 1, "request": {"url": "https://a", "method": "GET"}},
        {"type": "http-request", "name": "Same", "seq": 2, "request": {"url": "https://b", "method": "GET"}},
        {"type": "http-request", "name": "same", "seq": 3, "request": {"url": "https://c", "method": "GET"}},
        {"type": "folder", "name": "Same", "items": []},
        {"type": "http-request", "name": "a/b:c", "seq": 4, "request": {"url": "https://d", "method": "GET"}}
    ]});
    let dir = tmp();
    let first = import_text(&data.to_string(), dir.path(), FileFormat::Yml);
    let second = import_text(&data.to_string(), dir.path(), FileFormat::Yml);
    let third = import_text(&data.to_string(), dir.path(), FileFormat::Bru);
    assert!(first.root.ends_with("Twins"));
    assert!(second.root.ends_with("Twins - 1"));
    assert!(third.root.ends_with("Twins - 2"));
    assert_eq!(second.name, "Twins - 1");
    for w in [&first, &third] {
        let c = export::read_collection(&w.root).unwrap().collection;
        let urls: Vec<String> = c["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["request"]["url"].as_str().map(str::to_owned))
            .collect();
        for u in ["https://a", "https://b", "https://c", "https://d"] {
            assert!(urls.contains(&u.to_owned()), "{urls:?}");
        }
    }
}

#[test]
fn item_names_never_escape_the_collection_folder() {
    let evil = [
        "../evil",
        "../../evil",
        "/etc/evil",
        "..\\..\\evil",
        "a/../../evil",
        ".",
        "..",
        "C:\\evil",
        "evil\0x",
        "~/evil",
        "",
        "   ",
    ];
    let mut items = vec![];
    for (i, name) in evil.iter().enumerate() {
        items.push(json!({"type": "folder", "name": name, "items": [
            {"type": "http-request", "name": name, "request": {"url": format!("https://h/{i}"), "method": "GET"}}
        ]}));
        items.push(json!({"type": "http-request", "name": name, "filename": format!("{name}.bru"), "request": {"url": format!("https://r/{i}"), "method": "GET"}}));
    }
    for collection_name in ["../outside", "/abs/outside", "..", "a/../../b"] {
        let data = json!({"version": "1", "name": collection_name, "items": items});
        for format in [FileFormat::Yml, FileFormat::Bru] {
            let sandbox = tmp();
            let location = sandbox.path().join("location");
            std::fs::create_dir(&location).unwrap();
            let w = import_text(&data.to_string(), &location, format);
            // Inside, with or without Windows' verbatim prefix (the import
            // gives the root without it).
            assert!(
                bruno_files::paths::within(&w.root, &location.canonicalize().unwrap()),
                "{:?}",
                w.root
            );
            // Nothing beside the location, one folder inside it.
            assert_eq!(std::fs::read_dir(sandbox.path()).unwrap().count(), 1);
            assert_eq!(std::fs::read_dir(&location).unwrap().count(), 1);
            let c = export::read_collection(&w.root).unwrap().collection;
            let mut out = vec![];
            outline(&c["items"], 0, &mut out);
            assert_eq!(
                out.iter().filter(|o| o.1 == "http-request").count(),
                evil.len() * 2,
                "{format:?} {out:?}"
            );
        }
    }
}

#[test]
fn zip_entries_never_escape() {
    for bad in [
        "../evil.txt",
        "/abs.txt",
        "a/../../evil.txt",
        "..\\evil.txt",
        "C:/evil.txt",
        "a/./../../x",
    ] {
        let mut writer = zip::Writer::default();
        writer
            .add(
                "c/opencollection.yml",
                b"opencollection: 1.0.0\ninfo:\n  name: Z\n",
            )
            .unwrap();
        writer.add(bad, b"pwned").unwrap();
        let bytes = writer.finish();
        assert!(zip::read(&bytes).is_err(), "{bad}");
        let sandbox = tmp();
        let location = sandbox.path().join("loc");
        std::fs::create_dir(&location).unwrap();
        assert!(write::write_zip(&bytes, "z", &location).is_err());
        assert_eq!(files(sandbox.path()), Vec::<PathBuf>::new(), "{bad}");
    }
    // A plain unicode archive round-trips through the writer and reader.
    let mut writer = zip::Writer::default();
    writer.add("ü/请求.yml", "name: 😀".as_bytes()).unwrap();
    writer.add("empty.txt", b"").unwrap();
    let read = zip::read(&writer.finish()).unwrap();
    assert_eq!(read.len(), 2);
    assert_eq!(read[0].path, PathBuf::from("ü/请求.yml"));
    assert_eq!(read[0].contents, "name: 😀".as_bytes());
}

#[test]
fn import_from_url_uses_a_local_server() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let body = postman_sample().to_string();
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap();
            let request = String::from_utf8_lossy(&buf[..n]).to_string();
            let response = if request.starts_with("GET /collection.json") {
                format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body)
            } else {
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .to_owned()
            };
            stream.write_all(response.as_bytes()).unwrap();
        }
    });
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let ok = runtime
        .block_on(detect::fetch_url(
            &client,
            &format!("http://127.0.0.1:{port}/collection.json"),
        ))
        .unwrap();
    assert_eq!(ok.kind, Kind::Postman);
    assert_eq!(detect::collection_name(&ok), "Shop");
    let missing = runtime.block_on(detect::fetch_url(
        &client,
        &format!("http://127.0.0.1:{port}/missing.json"),
    ));
    assert!(missing.is_err());
    server.join().unwrap();
    assert!(detect::is_zip_url("https://h.test/c.zip?x=1"));
    assert!(!detect::is_zip_url("https://h.test/c.json"));
}

#[test]
fn postman_export_file_refuses_to_replace_unless_asked() {
    let dir = tmp();
    let w = import_text(&bruno_sample().to_string(), dir.path(), FileFormat::Yml);
    let out = tmp();
    let target = out.path().join("Sample API.json");
    super::ui::export_postman(&w.root, &target, false, false).unwrap();
    let first = std::fs::read_to_string(&target).unwrap();
    let parsed: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(parsed["info"]["name"], "Sample API");
    assert!(super::ui::export_postman(&w.root, &target, false, false)
        .unwrap_err()
        .to_string()
        .contains("already exists"));
    super::ui::export_postman(&w.root, &target, true, true).unwrap();
    assert!(super::ui::export_postman(
        &w.root,
        &out.path().join("missing").join("x.json"),
        false,
        false
    )
    .is_err());
}

#[test]
fn generated_docs_escape_the_collection() {
    let html = super::docs::html(
        "</title><script>x</script>",
        "name: \"</script><script>alert(1)</script>\"",
        Some("https://user:pw@git.test/repo.git"),
    );
    // Only the template's own two script elements close.
    assert_eq!(html.matches("</script>").count(), 2);
    assert!(!html.contains("</title><script>"));
    assert!(!html.contains("user:pw"));
    assert!(html.contains("https://git.test/repo.git"));
    assert_eq!(
        super::docs::file_name("My Collection"),
        "My Collection-documentation.html"
    );
    let dir = tmp();
    let w = import_text(&bruno_sample().to_string(), dir.path(), FileFormat::Yml);
    let options = super::docs::DocsOptions {
        environments: vec!["Local".into()],
        ..Default::default()
    };
    let page = super::docs::generate(&w.root, &options).unwrap();
    assert!(page.contains("List users") && page.contains("Local"));
}

#[test]
fn import_dialog_hints_follow_bruno() {
    let mut page = super::ui::ImportPage::default();
    assert_eq!(page.hint(), None);
    page.text = "https://h.test/c.zip".into();
    assert!(page.hint().unwrap().contains("not supported yet"));
    assert!(!page.can_load());
    page.text = "{}".into();
    assert_eq!(page.hint(), Some("Enter to import"));
    assert!(page.can_load());
    assert_eq!(super::ui::split_tags(" a, b ,a,,c "), vec!["a", "b", "c"]);
    assert_eq!(
        super::ui::non_exportable_note(&["gRPC".into(), "WebSocket".into()]).unwrap(),
        "Note: gRPC, WebSocket requests in this collection will not be exported"
    );
    let source = detect::read_text(OPENAPI).unwrap();
    let location = super::ui::Location::new(source, "");
    assert_eq!(location.name, "Pets");
    assert_eq!(location.location_error(), Some("Location is required"));
}
