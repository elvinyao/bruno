//! B12 QA: what an import writes to disk. Windows device names, trailing
//! dots and spaces, very long and multi-byte names, names that clash with
//! the collection's own files, environment names, deep nesting, big and
//! hostile input, export → re-import round trips and secrets.
use super::detect::{self, ImportOptions};
use super::write::{self, FileFormat};
use super::{export, postman_export};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn import(data: &Value, location: &Path, format: FileFormat) -> anyhow::Result<write::Written> {
    let source = detect::read_text(&data.to_string())?;
    write::import(
        &source,
        &ImportOptions {
            format,
            ..Default::default()
        },
        location,
    )
}

fn files(dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            out.push(p.clone());
            if p.is_dir() {
                walk(&p, out);
            }
        }
    }
    let mut out = vec![];
    walk(dir, &mut out);
    out.sort();
    out
}

/// (depth, type, name, url) of every item.
fn outline(items: &Value, depth: usize, out: &mut Vec<(usize, String, String, String)>) {
    for item in items.as_array().into_iter().flatten() {
        out.push((
            depth,
            item["type"].as_str().unwrap_or("").into(),
            item["name"].as_str().unwrap_or("").into(),
            item["request"]["url"].as_str().unwrap_or("").into(),
        ));
        outline(&item["items"], depth + 1, out);
    }
}

fn outline_of(root: &Path) -> Vec<(usize, String, String, String)> {
    let c = export::read_collection(root).unwrap().collection;
    let mut out = vec![];
    outline(&c["items"], 0, &mut out);
    out
}

fn req(name: &str, url: &str) -> Value {
    json!({"type": "http-request", "name": name, "request": {"url": url, "method": "GET"}})
}

fn urls(root: &Path) -> Vec<String> {
    let mut u: Vec<String> = outline_of(root)
        .into_iter()
        .filter(|o| o.1 == "http-request")
        .map(|o| o.3)
        .collect();
    u.sort();
    u
}

const FORMATS: [FileFormat; 2] = [FileFormat::Yml, FileFormat::Bru];

#[test]
fn windows_device_names_and_trailing_dots_never_become_file_names() {
    let names = [
        "CON",
        "con",
        "NUL",
        "Aux",
        "PRN",
        "COM1",
        "lpt9",
        "NUL.",
        "name...",
        "trailing. . .",
    ];
    let mut items = vec![];
    for (i, n) in names.iter().enumerate() {
        items.push(req(n, &format!("https://h/r{i}")));
        items.push(
            json!({"type": "folder", "name": n, "items": [req("in", &format!("https://h/f{i}"))]}),
        );
    }
    for format in FORMATS {
        let dir = tmp();
        let w = import(
            &json!({"version": "1", "name": "CON", "items": items}),
            dir.path(),
            format,
        )
        .unwrap();
        for p in files(&w.root) {
            let leaf = p.file_name().unwrap().to_str().unwrap();
            let stem = leaf.split('.').next().unwrap().trim().to_ascii_uppercase();
            assert!(
                !matches!(
                    stem.as_str(),
                    "CON" | "NUL" | "AUX" | "PRN" | "COM1" | "LPT9"
                ),
                "{format:?}: {p:?}"
            );
            assert!(!leaf.ends_with('.') && !leaf.ends_with(' '), "{p:?}");
        }
        assert_ne!(w.root.file_name().unwrap(), "CON");
        assert_eq!(
            urls(&w.root).len(),
            names.len() * 2,
            "{format:?} {:?}",
            w.issues
        );
        // The display names stay as written.
        let shown: Vec<String> = outline_of(&w.root).into_iter().map(|o| o.2).collect();
        for n in names {
            assert!(shown.iter().any(|s| s == n), "{format:?} {n:?} {shown:?}");
        }
    }
}

/// Postman and Insomnia names often end in a space. Bruno JS writes them
/// (the .bru parser trims the name on reload); the request is kept.
#[test]
fn bru_requests_with_surrounding_spaces_are_imported() {
    let names = ["Login ", "  Padded", "name   ", " . . "];
    let items: Vec<Value> = names
        .iter()
        .enumerate()
        .map(|(i, n)| req(n, &format!("https://h/{i}")))
        .collect();
    let data = json!({"version": "1", "name": "Spaces", "items": items});
    for format in FORMATS {
        let dir = tmp();
        let w = import(&data, dir.path(), format).unwrap();
        assert_eq!(
            urls(&w.root).len(),
            names.len(),
            "{format:?} {:?}",
            w.issues
        );
    }
}

#[test]
fn very_long_ascii_names_import() {
    let long = "a".repeat(1000);
    let data = json!({"version": "1", "name": long, "items": [
        req(&long, "https://h/1"),
        req(&long, "https://h/2"),
        {"type": "folder", "name": long, "items": [req(&long, "https://h/3")]}
    ]});
    for format in FORMATS {
        let dir = tmp();
        let w = import(&data, dir.path(), format).unwrap();
        for p in files(&w.root) {
            assert!(p.file_name().unwrap().len() <= 255, "{p:?}");
        }
        assert_eq!(urls(&w.root), ["https://h/1", "https://h/2", "https://h/3"]);
    }
}

/// 200 CJK characters are 600 bytes in UTF-8: more than a file name may
/// hold on Linux (255 bytes). (Emoji pass: 200 of them exceed 255 UTF-16
/// units, so the name falls back to "Untitled".)
#[test]
fn very_long_multibyte_names_import() {
    for long in ["😀".repeat(300), "接".repeat(300)] {
        let data = json!({"version": "1", "name": "Long", "items": [
            req(&long, "https://h/1"),
            {"type": "folder", "name": long, "items": [req("x", "https://h/2")]}
        ]});
        for format in FORMATS {
            let dir = tmp();
            let w = import(&data, dir.path(), format).unwrap();
            assert!(
                w.issues.iter().all(|i| i.severity != "error"),
                "{:?}",
                w.issues
            );
            assert_eq!(urls(&w.root), ["https://h/1", "https://h/2"]);
        }
        let dir = tmp();
        let named = json!({"version": "1", "name": long, "items": [req("x", "https://h/1")]});
        import(&named, dir.path(), FileFormat::Yml).expect("long collection name");
    }
}

#[test]
fn names_that_clash_with_collection_files_keep_every_request() {
    // `collection`, `folder`, `opencollection` and `bruno` are the names of
    // the collection's and folders' own settings files.
    let names = [
        "collection",
        "Collection",
        "folder",
        "opencollection",
        "bruno",
        "environments",
    ];
    let mut lost = vec![];
    for format in FORMATS {
        for with_settings in [false, true] {
            let mut items: Vec<Value> = names
                .iter()
                .enumerate()
                .map(|(i, n)| req(n, &format!("https://h/root{i}")))
                .collect();
            items.push(json!({"type": "folder", "name": "F", "root": {"request": {"headers": [{"name": "FH", "value": "1", "enabled": true}]}, "meta": {"name": "F"}},
                "items": names.iter().enumerate().map(|(i, n)| req(n, &format!("https://h/f{i}"))).collect::<Vec<_>>()}));
            let mut data = json!({"version": "1", "name": "Clash", "items": items});
            if with_settings {
                data["root"] = json!({"request": {"headers": [{"name": "CH", "value": "1", "enabled": true}]}});
            }
            let dir = tmp();
            let w = import(&data, dir.path(), format).unwrap();
            let got = urls(&w.root);
            for (i, name) in names.iter().enumerate() {
                for (place, url) in [
                    ("root", format!("https://h/root{i}")),
                    ("folder F", format!("https://h/f{i}")),
                ] {
                    if !got.contains(&url) {
                        lost.push(format!(
                            "{format:?} settings={with_settings} {place}: {name:?}"
                        ));
                    }
                }
            }
            let c = export::read_collection(&w.root).unwrap().collection;
            let folder = c["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|i| i["type"] == "folder")
                .unwrap();
            assert_eq!(
                folder["root"]["request"]["headers"][0]["name"], "FH",
                "{format:?}"
            );
        }
    }
    assert!(
        lost.is_empty(),
        "requests hidden after import:\n{}",
        lost.join("\n")
    );
}

#[test]
fn a_folder_named_environments_keeps_its_requests() {
    let data = json!({"version": "1", "name": "Envs", "items": [
        {"type": "folder", "name": "environments", "items": [req("in env folder", "https://h/e")]},
        req("top", "https://h/t")
    ], "environments": [{"name": "Local", "variables": [{"name": "a", "value": "1", "enabled": true}]}]});
    for format in FORMATS {
        let dir = tmp();
        let w = import(&data, dir.path(), format).unwrap();
        assert_eq!(urls(&w.root), ["https://h/e", "https://h/t"], "{format:?}");
    }
}

#[test]
fn hostile_environment_names_stay_in_the_environments_folder() {
    let long = "x".repeat(400);
    let names = [
        "../../evil",
        "/abs",
        "CON",
        "",
        "a/b",
        "..",
        long.as_str(),
        "Same",
        "same",
    ];
    let envs: Vec<Value> = names
        .iter()
        .map(|n| json!({"name": n, "variables": [{"name": "v", "value": "1", "enabled": true}]}))
        .collect();
    let data = json!({"version": "1", "name": "E", "items": [], "environments": envs});
    for format in FORMATS {
        let sandbox = tmp();
        let location = sandbox.path().join("loc");
        std::fs::create_dir(&location).unwrap();
        let w = import(&data, &location, format).unwrap();
        assert_eq!(std::fs::read_dir(sandbox.path()).unwrap().count(), 1);
        let envs: Vec<PathBuf> = files(&w.root.join("environments"));
        assert_eq!(
            envs.len(),
            names.len(),
            "{format:?} {envs:?} {:?}",
            w.issues
        );
        for p in envs {
            assert_eq!(p.parent().unwrap(), w.root.join("environments"));
        }
    }
}

#[test]
fn deep_json_and_yaml_nesting_never_panics() {
    // 10 000 levels: serde's recursion limit refuses it, nothing is written.
    let mut text = String::new();
    text.push_str(r#"{"info":{"name":"Deep","schema":"https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},"item":["#);
    for _ in 0..10_000 {
        text.push_str(r#"{"name":"f","item":["#);
    }
    for _ in 0..10_000 {
        text.push_str("]}");
    }
    text.push_str("]}");
    let started = std::time::Instant::now();
    let r = std::panic::catch_unwind(|| detect::read_text(&text).map(|_| ()));
    assert!(r.is_ok(), "panicked on deep JSON");
    let mut yaml = String::from("openapi: 3.0.0\ninfo: {title: t}\npaths: ");
    yaml.push_str(&"[".repeat(10_000));
    yaml.push_str(&"]".repeat(10_000));
    let r = std::panic::catch_unwind(|| detect::read_text(&yaml).map(|_| ()));
    assert!(r.is_ok(), "panicked on deep YAML");
    let mut block = String::from("openapi: 3.0.0\ninfo: {title: t}\npaths:\n");
    for i in 0..3_000 {
        block.push_str(&" ".repeat(i + 2));
        block.push_str("a:\n");
    }
    let r = std::panic::catch_unwind(|| detect::read_text(&block).map(|_| ()));
    assert!(r.is_ok(), "panicked on deep block YAML");
    assert!(started.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(30)));
}

#[test]
fn deepest_json_postman_folders_import_or_fail_cleanly() {
    // The deepest nesting serde_json accepts, with names long enough that
    // the paths pass the OS path limit: an error or issues, never a panic
    // and never a half-written collection.
    let mut item = json!({"name": "leaf", "request": {"method": "GET", "url": "https://h/leaf"}});
    for i in 0..60 {
        item = json!({"name": format!("{i:03}{}", "d".repeat(120)), "item": [item]});
    }
    let data = json!({"info": {"name": "Deep", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"}, "item": [item]});
    for format in FORMATS {
        let sandbox = tmp();
        let r = std::panic::catch_unwind(|| import(&data, sandbox.path(), format));
        let r = r.expect("no panic");
        match r {
            Ok(w) => assert!(w.root.exists()),
            Err(_) => assert_eq!(std::fs::read_dir(sandbox.path()).unwrap().count(), 0),
        }
    }
}

#[test]
fn fifty_megabyte_files_are_read_in_bounded_time() {
    let dir = tmp();
    // A 50 MB valid Postman collection: 25 requests with 2 MB bodies.
    let body = "y".repeat(2 * 1024 * 1024);
    let items: Vec<Value> = (0..25)
        .map(|i| json!({"name": format!("R{i}"), "request": {"method": "POST", "url": "https://h", "body": {"mode": "raw", "raw": body}}}))
        .collect();
    let data = json!({"info": {"name": "Big", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"}, "item": items});
    let file = dir.path().join("big.json");
    std::fs::write(&file, data.to_string()).unwrap();
    assert!(std::fs::metadata(&file).unwrap().len() > 50_000_000);
    let started = std::time::Instant::now();
    let source = detect::read_file(&file).unwrap();
    let out = dir.path().join("out");
    std::fs::create_dir(&out).unwrap();
    let w = write::import(&source, &ImportOptions::default(), &out).unwrap();
    assert_eq!(urls(&w.root).len(), 25);
    assert!(
        started.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(120)),
        "{:?}",
        started.elapsed()
    );
    // 50 MB of junk and of one unterminated string are refused quickly.
    for junk in [
        "x".repeat(50 * 1024 * 1024),
        format!("{{\"a\":\"{}", "z".repeat(50 * 1024 * 1024)),
        "- ".repeat(25 * 1024 * 1024),
    ] {
        let f = dir.path().join("junk.json");
        std::fs::write(&f, junk).unwrap();
        let started = std::time::Instant::now();
        assert!(detect::read_file(&f).is_err());
        assert!(
            started.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(60)),
            "{:?}",
            started.elapsed()
        );
    }
}

#[test]
fn yaml_alias_bombs_are_refused() {
    let mut bomb =
        String::from("openapi: 3.0.0\ninfo: {title: t}\na0: &a0 [x, x, x, x, x, x, x, x, x, x]\n");
    for i in 1..9 {
        let prev = i - 1;
        bomb.push_str(&format!(
            "a{i}: &a{i} [*a{prev}, *a{prev}, *a{prev}, *a{prev}, *a{prev}, *a{prev}, *a{prev}, *a{prev}, *a{prev}, *a{prev}]\n"
        ));
    }
    bomb.push_str("paths: {}\n");
    let started = std::time::Instant::now();
    let r = std::panic::catch_unwind(|| detect::read_text(&bomb).map(|_| ()));
    assert!(r.is_ok());
    assert!(
        started.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(20)),
        "{:?}",
        started.elapsed()
    );
}

fn rich_postman() -> Value {
    json!({"info": {"name": "Round", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json", "description": "Collection docs"},
    "auth": {"type": "bearer", "bearer": [{"key": "token", "value": "{{tok}}"}]},
    "event": [{"listen": "prerequest", "script": {"exec": ["console.log('c')"]}}],
    "item": [
      {"name": "Folder", "auth": {"type": "basic", "basic": [{"key": "username", "value": "u"}, {"key": "password", "value": "p"}]},
       "item": [
        {"name": "Json", "request": {"method": "POST", "url": {"raw": "https://h/j?a=1&b=2", "host": ["h"], "path": ["j"], "query": [{"key": "a", "value": "1"}, {"key": "b", "value": "2", "disabled": true}]},
           "header": [{"key": "X", "value": "1"}, {"key": "Y", "value": "2", "disabled": true}],
           "body": {"mode": "raw", "raw": "{\"a\":1}", "options": {"raw": {"language": "json"}}}},
         "event": [{"listen": "test", "script": {"exec": ["pm.test('t', function () { pm.response.to.have.status(200); });"]}}]},
        {"name": "Form", "request": {"method": "POST", "url": "https://h/f", "body": {"mode": "urlencoded", "urlencoded": [{"key": "k", "value": "v"}]}}},
        {"name": "Multi", "request": {"method": "POST", "url": "https://h/m", "body": {"mode": "formdata", "formdata": [{"key": "t", "value": "v", "type": "text"}]}}}
       ]},
      {"name": "Api key", "request": {"method": "GET", "url": "https://h/k", "auth": {"type": "apikey", "apikey": [{"key": "key", "value": "K"}, {"key": "value", "value": "V"}, {"key": "in", "value": "header"}]}}},
      {"name": "Xml", "request": {"method": "PUT", "url": "https://h/x", "body": {"mode": "raw", "raw": "<a/>", "options": {"raw": {"language": "xml"}}}}},
      {"name": "Gql", "request": {"method": "POST", "url": "https://h/g", "body": {"mode": "graphql", "graphql": {"query": "{ a }", "variables": "{}"}}}}
    ]})
}

/// Requests as read back from disk, without the fields an export rewrites.
fn comparable(root: &Path) -> Value {
    let c = export::read_collection(root).unwrap().collection;
    fn clean(v: &Value) -> Value {
        match v {
            Value::Object(m) => Value::Object(
                m.iter()
                    .filter(|(k, _)| !matches!(k.as_str(), "uid" | "seq" | "filename" | "pathname"))
                    .map(|(k, x)| (k.clone(), clean(x)))
                    .collect(),
            ),
            Value::Array(a) => Value::Array(a.iter().map(clean).collect()),
            o => o.clone(),
        }
    }
    clean(&json!({"items": c["items"], "root": c["root"]}))
}

/// Bruno's own Postman export drops these (`transformUrl` keeps no
/// `disabled` on query params), so a round trip cannot keep them in either app.
fn without_js_postman_losses(v: &Value) -> Value {
    let mut v = v.clone();
    fn walk(v: &mut Value) {
        match v {
            Value::Object(m) => {
                if let Some(Value::Array(params)) = m.get_mut("params") {
                    for p in params {
                        if p["type"] == "query" {
                            p["enabled"] = true.into();
                        }
                    }
                }
                m.values_mut().for_each(walk);
            }
            Value::Array(a) => a.iter_mut().for_each(walk),
            _ => {}
        }
    }
    walk(&mut v);
    // brunoToPostman lists every `{{var}}` used as an empty collection
    // variable, which the re-import keeps.
    if let Some(vars) = v
        .pointer_mut("/root/request/vars/req")
        .and_then(Value::as_array_mut)
    {
        vars.retain(|x| x["value"] != "");
    }
    v
}

#[test]
fn postman_export_reimports_to_the_same_collection() {
    for format in FORMATS {
        let dir = tmp();
        let first = import(&rich_postman(), dir.path(), format).unwrap();
        let collection = export::read_collection(&first.root).unwrap().collection;
        let exported = postman_export::to_postman(&collection, true).unwrap();
        let second = import(&exported, dir.path(), format).unwrap();
        let (a, b) = (
            without_js_postman_losses(&comparable(&first.root)),
            without_js_postman_losses(&comparable(&second.root)),
        );
        assert_eq!(
            super::parity_qa_tests::first_diff(&a, &b, "$"),
            None,
            "{format:?}"
        );
    }
}

#[test]
fn opencollection_export_reimports_to_the_same_collection() {
    for format in FORMATS {
        let dir = tmp();
        let first = import(&rich_postman(), dir.path(), format).unwrap();
        let bundle = export::opencollection(&first.root, &|_| true, None).unwrap();
        let text = serde_yaml_ng::to_string(&bundle).unwrap();
        let source = detect::read_text(&text).unwrap();
        let out = tmp();
        for again_format in FORMATS {
            let second = write::import(
                &source,
                &ImportOptions {
                    format: again_format,
                    ..Default::default()
                },
                out.path(),
            )
            .unwrap();
            let (a, b) = (comparable(&first.root), comparable(&second.root));
            assert_eq!(
                super::parity_qa_tests::first_diff(&a, &b, "$"),
                None,
                "{format:?} -> {again_format:?}"
            );
        }
    }
}

/// D10: secret values live only in `.env` or the system environment, so no
/// export carries them (Bruno JS also exports secrets without values).
#[test]
fn exports_never_carry_secret_values() {
    let data = json!({"version": "1", "name": "Secrets", "items": [req("r", "https://h/{{tok}}")],
    "environments": [{"name": "Prod", "variables": [
        {"name": "tok", "value": "IMPORTED-SECRET", "enabled": true, "secret": true},
        {"name": "plain", "value": "visible", "enabled": true, "secret": false}
    ]}]});
    for format in FORMATS {
        let dir = tmp();
        let w = import(&data, dir.path(), format).unwrap();
        // The imported secret value is not written anywhere, with a warning.
        for p in files(&w.root) {
            if p.is_file() {
                let text = std::fs::read_to_string(&p).unwrap_or_default();
                assert!(!text.contains("IMPORTED-SECRET"), "{p:?}");
            }
        }
        assert!(w
            .issues
            .iter()
            .any(|i| i.message.contains("secret values were not imported")));
        std::fs::write(w.root.join(".env"), "tok=DOTENV-SECRET\n").unwrap();
        let c = export::read_collection(&w.root).unwrap().collection;
        let text = c.to_string();
        assert!(!text.contains("DOTENV-SECRET"));
        let env = &c["environments"][0];
        let tok = env["variables"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == "tok")
            .expect("secret listed");
        assert_eq!(tok["secret"], true);
        assert_eq!(tok["value"], "");
        let yaml =
            serde_yaml_ng::to_string(&export::opencollection(&w.root, &|_| true, None).unwrap())
                .unwrap();
        assert!(
            !yaml.contains("DOTENV-SECRET") && yaml.contains("visible"),
            "{yaml}"
        );
        let postman = postman_export::to_postman(&c, false).unwrap().to_string();
        assert!(!postman.contains("DOTENV-SECRET"));
    }
}

/// D13: cookies stay in memory, so an Insomnia cookie jar is not written.
#[test]
fn insomnia_cookie_jars_are_not_written() {
    let data = json!({"_type": "export", "__export_format": 4, "resources": [
        {"_id": "wrk_1", "_type": "workspace", "name": "Jar", "parentId": null},
        {"_id": "jar_1", "_type": "cookie_jar", "parentId": "wrk_1", "cookies": [{"key": "sid", "value": "COOKIE-VALUE", "domain": "h.test"}]},
        {"_id": "req_1", "_type": "request", "parentId": "wrk_1", "name": "R", "method": "GET", "url": "https://h.test"}
    ]});
    for format in FORMATS {
        let dir = tmp();
        let w = import(&data, dir.path(), format).unwrap();
        for p in files(&w.root) {
            if p.is_file() {
                assert!(!std::fs::read_to_string(&p)
                    .unwrap_or_default()
                    .contains("COOKIE-VALUE"));
            }
        }
    }
}

/// Bruno JS archives every level of the collection folder.
#[test]
fn zip_export_keeps_deep_folders() {
    let dir = tmp();
    let root = dir.path().join("Deep");
    let mut p = root.clone();
    for i in 0..70 {
        p = p.join(format!("d{i}"));
    }
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"Deep","type":"collection"}"#,
    )
    .unwrap();
    std::fs::write(
        p.join("leaf.bru"),
        "meta {\n  name: leaf\n  type: http\n  seq: 1\n}\n",
    )
    .unwrap();
    let bytes = super::zip::archive_dir(&root, &|n| n == ".git").unwrap();
    let names: Vec<PathBuf> = super::zip::read(&bytes)
        .unwrap()
        .into_iter()
        .map(|f| f.path)
        .collect();
    assert!(names.iter().any(|n| n.ends_with("leaf.bru")), "{names:?}");
}

#[test]
fn zip_import_with_duplicate_or_conflicting_entries_leaves_nothing() {
    for (a, b) in [("c/x.bru", "c/x.bru"), ("c/x", "c/x/y.bru")] {
        let mut w = super::zip::Writer::default();
        w.add("c/bruno.json", br#"{"version":"1","name":"Z"}"#)
            .unwrap();
        w.add(a, b"one").unwrap();
        w.add(b, b"two").unwrap();
        let bytes = w.finish();
        let sandbox = tmp();
        let r = write::write_zip(&bytes, "z", sandbox.path());
        assert!(r.is_err(), "{a} {b}");
        assert_eq!(std::fs::read_dir(sandbox.path()).unwrap().count(), 0);
    }
}
