//! Fetch, compare, drift and the writes of a sync against real files in a
//! temporary collection, with a 127.0.0.1 server for URL sources.
use super::engine::*;
use super::store::{self, Specs};
use super::textdiff::{wrap, Kind, TextDiff};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

fn spec_v1() -> Value {
    json!({
        "openapi": "3.0.3",
        "info": {"title": "Pets", "version": "1.0.0"},
        "servers": [{"url": "https://pets.test"}],
        "paths": {
            "/pets": {
                "get": {"tags": ["pets"], "summary": "List pets", "parameters": [{"name": "limit", "in": "query", "schema": {"type": "integer"}}]},
                "post": {"tags": ["pets"], "summary": "Create pet", "requestBody": {"content": {"application/json": {"schema": {"type": "object", "properties": {"name": {"type": "string"}, "age": {"type": "integer"}}}}}}}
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
    s["paths"]["/pets"]["post"]["requestBody"]["content"]["application/json"]["schema"]
        ["properties"]["tag"] = json!({"type": "string"});
    s["paths"]
        .as_object_mut()
        .unwrap()
        .shift_remove("/pets/{id}");
    s["paths"]["/pets/{petId}"] = json!({"delete": {"tags": ["pets"], "summary": "Delete pet", "parameters": [{"name": "petId", "in": "path", "required": true, "schema": {"type": "string"}}]}});
    s
}

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    spec_file: PathBuf,
    specs: Specs,
    rt: tokio::runtime::Runtime,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let base = bruno_files::paths::canonical(tmp.path()).unwrap();
        let root = base.join("api");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("bruno.json"),
            "{\n  \"version\": \"1\",\n  \"name\": \"api\",\n  \"type\": \"collection\"\n}",
        )
        .unwrap();
        let spec_file = base.join("openapi.json");
        fs::write(
            &spec_file,
            serde_json::to_string_pretty(&spec_v1()).unwrap(),
        )
        .unwrap();
        store::update_config(&root, json!({"sourceUrl": spec_file.to_string_lossy(), "groupBy": "tags", "authPlacement": "request", "requestNameSource": "summary", "autoCheck": true, "autoCheckInterval": 5}).as_object().unwrap()).unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let specs = Specs::new(base.join("specs"));
        // The user picked the spec file (outside the collection) in the app.
        specs
            .confirm(&root, &spec_file.to_string_lossy(), store::Consent::Chosen)
            .unwrap();
        Self {
            specs,
            _tmp: tmp,
            root,
            spec_file,
            rt,
        }
    }

    fn source(&self) -> String {
        self.spec_file.to_string_lossy().into_owned()
    }

    fn compare(&self) -> SpecDrift {
        compare(self.rt.handle(), &self.specs, &self.root, &self.source()).unwrap()
    }

    /// What Sync Collection sends after the review with every change accepted.
    fn sync_all(&self) -> Warnings {
        let spec = self.compare();
        let remote = collection_drift(&self.specs, &self.root, spec.new_spec.as_ref()).unwrap();
        let local = collection_drift(&self.specs, &self.root, None).unwrap();
        let c = categorize(&remote, Some(&spec), Some(&local));
        apply(
            &self.specs,
            &self.root,
            &Apply {
                add_new: true,
                added: c.added,
                modified: c.updated,
                local_only_to_remove: c.removed,
                drifted_to_reset: vec![],
                mode: Mode::Sync,
                keep_mine: HashSet::new(),
                preserve: true,
                new_spec: spec.new_spec.clone(),
                new_spec_content: spec.new_spec_content.clone(),
            },
        )
        .unwrap()
    }

    fn file(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }
}

fn ids(list: &[Endpoint]) -> Vec<&str> {
    list.iter().map(|e| e.id.as_str()).collect()
}

#[test]
fn normalizes_urls_as_javascript() {
    for (url, want) in [
        ("{{baseUrl}}/pets/:id", "/pets/:id"),
        ("https://x.test/pets/{id}?a=1", "/pets/:id"),
        ("{{baseUrl}}//pets/", "/pets"),
        ("http://h/a/{b}/{c}", "/a/:b/:c"),
        ("", ""),
    ] {
        assert_eq!(normalize_url_path(url), want, "{url}");
    }
    assert_eq!(
        split_id("GET:/pets/:id"),
        ("GET".into(), "/pets/:id".into())
    );
}

#[test]
fn first_sync_adds_every_endpoint_into_tag_folders() {
    let f = Fixture::new();
    let first = f.compare();
    assert!(first.is_valid && first.stored_spec_missing && first.has_remote_changes);
    assert_eq!(
        ids(&first.added),
        vec!["GET:/pets", "POST:/pets", "GET:/pets/:id"]
    );
    assert_eq!(first.spec_filename, "openapi.json");
    assert!(first.text_diff.as_ref().is_some_and(|d| !d.rows.is_empty()));
    assert!(
        collection_drift(&f.specs, &f.root, None)
            .unwrap()
            .no_stored_spec
    );
    assert!(f.sync_all().is_empty());
    assert_eq!(
        fs::read_to_string(f.file("pets/folder.bru")).unwrap(),
        "meta {\n  name: pets\n}\n\nauth {\n  mode: inherit\n}\n"
    );
    for name in ["List pets.bru", "Create pet.bru", "Get pet.bru"] {
        assert!(f.file("pets").join(name).is_file(), "{name}");
    }
    let drift = collection_drift(&f.specs, &f.root, None).unwrap();
    assert_eq!(drift.in_sync.len(), 3);
    assert!(drift.modified.is_empty() && drift.missing.is_empty() && drift.local_only.is_empty());
    let config = store::Config::load(&f.root).unwrap().sync().unwrap();
    assert_eq!(
        config.spec_hash.as_deref(),
        Some(store::spec_hash(&spec_v1()).as_str())
    );
    assert!(config.last_sync_date.is_some());
    // The stored spec is the source's text as it was fetched.
    assert_eq!(
        f.specs.read(&f.root).unwrap(),
        fs::read_to_string(&f.spec_file).unwrap()
    );
    let again = f.compare();
    assert!(!again.has_remote_changes && !again.has_changes);
    assert!(again.text_diff.as_ref().is_some_and(|d| d.rows.is_empty()));
}

#[test]
fn collection_changes_are_tracked_against_the_last_synced_spec() {
    let f = Fixture::new();
    f.sync_all();
    let list = f.file("pets/List pets.bru");
    let mut doc = bruno_files::Document::open(&list).unwrap();
    doc.request.headers.push(bruno_files::Field {
        name: "X-Mine".into(),
        value: "1".into(),
        enabled: true,
        ..Default::default()
    });
    doc.save().unwrap();
    let create = f.file("pets/Create pet.bru");
    let mut doc = bruno_files::Document::open(&create).unwrap();
    doc.request.body = "{\n  \"name\": \"Rex\",\n  \"age\": 3\n}".into();
    doc.request.tests = "test('ok', () => {});".into();
    doc.save().unwrap();
    fs::remove_file(f.file("pets/Get pet.bru")).unwrap();
    bruno_files::Document::create(
        &f.root.join("Mine.bru"),
        bruno_files::Request {
            name: "Mine".into(),
            url: "{{baseUrl}}/mine".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let drift = collection_drift(&f.specs, &f.root, None).unwrap();
    assert_eq!(ids(&drift.modified), vec!["GET:/pets"]);
    assert_eq!(drift.modified[0].changes, "+1 headers");
    assert_eq!(
        drift.modified[0].file_path.as_deref(),
        Some(Path::new("pets").join("List pets.bru").as_path())
    );
    // Values a sync keeps are no change.
    assert!(ids(&drift.in_sync).contains(&"POST:/pets"));
    assert_eq!(ids(&drift.missing), vec!["GET:/pets/:id"]);
    assert_eq!(drift.missing[0].name, "Get pet");
    assert_eq!(ids(&drift.local_only), vec!["GET:/mine"]);
    assert_eq!(
        (drift.spec_endpoint_count, drift.collection_endpoint_count),
        (3, 3)
    );

    // Reset puts the spec's headers back.
    let (count, warnings) = reset_endpoints(&f.specs, &f.root, &drift.modified, false).unwrap();
    assert_eq!((count, warnings.len()), (1, 0));
    assert!(!fs::read_to_string(&list).unwrap().contains("X-Mine"));
    // Restore brings the deleted endpoint back.
    assert_eq!(add_missing(&f.specs, &f.root, &drift.missing).unwrap(), 1);
    assert!(f.file("pets/Get pet.bru").is_file());
    // Delete removes the local one.
    assert_eq!(delete_endpoints(&f.root, &drift.local_only).unwrap(), 1);
    assert!(!f.root.join("Mine.bru").exists());
    let drift = collection_drift(&f.specs, &f.root, None).unwrap();
    assert_eq!(drift.in_sync.len(), 3);
    // The edited body and the test survived it all.
    let text = fs::read_to_string(&create).unwrap();
    assert!(
        text.contains("\"name\": \"Rex\"") && text.contains("test('ok', () => {});"),
        "{text}"
    );
}

#[test]
fn spec_updates_sync_with_preserved_values_and_untouched_scripts() {
    let f = Fixture::new();
    f.sync_all();
    let create = f.file("pets/Create pet.bru");
    let mut doc = bruno_files::Document::open(&create).unwrap();
    doc.request.body = "{\n  \"name\": \"{{petName}}\",\n  \"age\": 3\n}".into();
    doc.request.post_script = "bru.setVar('id', res.body.id);".into();
    doc.save().unwrap();
    let before = fs::read_to_string(&create).unwrap();
    fs::write(
        &f.spec_file,
        serde_json::to_string_pretty(&spec_v2()).unwrap(),
    )
    .unwrap();

    let spec = f.compare();
    assert_eq!(ids(&spec.added), vec!["DELETE:/pets/:petId"]);
    assert_eq!(ids(&spec.removed), vec!["GET:/pets/:id"]);
    assert_eq!(ids(&spec.modified), vec!["POST:/pets"]);
    assert_eq!(spec.modified[0].changes, "body schema");
    assert!(spec.version_changed && spec.stored_version.as_deref() == Some("1.0.0"));
    let remote = collection_drift(&f.specs, &f.root, spec.new_spec.as_ref()).unwrap();
    let local = collection_drift(&f.specs, &f.root, None).unwrap();
    let c = categorize(&remote, Some(&spec), Some(&local));
    assert_eq!(ids(&c.added), vec!["DELETE:/pets/:petId"]);
    assert_eq!(ids(&c.removed), vec!["GET:/pets/:id"]);
    assert_eq!(ids(&c.updated), vec!["POST:/pets"]);
    assert!(!c.updated[0].conflict);

    // The diff preview shows what the sync will write.
    let diff = endpoint_diff(
        &f.specs,
        &f.root,
        &c.updated[0],
        spec.new_spec.as_ref(),
        true,
        false,
    )
    .unwrap();
    let expected = diff.new.unwrap()["request"]["body"]["json"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        expected.contains("\"name\": \"{{petName}}\"") && expected.contains("\"tag\""),
        "{expected}"
    );

    assert!(f.sync_all().is_empty());
    let after = fs::read_to_string(&create).unwrap();
    assert!(
        after.contains("\"name\": \"{{petName}}\"")
            && after.contains("\"age\": 3")
            && after.contains("\"tag\": \"\""),
        "{after}"
    );
    // Everything outside the body block is byte for byte the same.
    let outside = |t: &str| {
        t.split("body:json").next().unwrap().to_owned()
            + t.split("script:post-response").nth(1).unwrap_or("")
    };
    assert_eq!(outside(&after), outside(&before));
    assert!(after.contains("bru.setVar('id', res.body.id);"));
    assert!(!f.file("pets/Get pet.bru").exists());
    assert!(f.file("pets/Delete pet.bru").is_file());
    let drift = collection_drift(&f.specs, &f.root, None).unwrap();
    assert_eq!(drift.in_sync.len(), 3, "{drift:?}");
}

#[test]
fn keep_mine_leaves_a_modified_endpoint_alone() {
    let f = Fixture::new();
    f.sync_all();
    let create = f.file("pets/Create pet.bru");
    let before = fs::read_to_string(&create).unwrap();
    fs::write(
        &f.spec_file,
        serde_json::to_string_pretty(&spec_v2()).unwrap(),
    )
    .unwrap();
    let spec = f.compare();
    let remote = collection_drift(&f.specs, &f.root, spec.new_spec.as_ref()).unwrap();
    let c = categorize(&remote, Some(&spec), None);
    apply(
        &f.specs,
        &f.root,
        &Apply {
            add_new: false,
            added: vec![],
            modified: c.updated.clone(),
            local_only_to_remove: vec![],
            drifted_to_reset: vec![],
            mode: Mode::Sync,
            keep_mine: c.updated.iter().map(|e| e.id.clone()).collect(),
            preserve: true,
            new_spec: spec.new_spec.clone(),
            new_spec_content: spec.new_spec_content.clone(),
        },
    )
    .unwrap();
    assert_eq!(fs::read_to_string(&create).unwrap(), before);
    assert!(f.file("pets/Get pet.bru").is_file());
    // The spec is stored and its hash recorded all the same.
    assert_eq!(
        store::Config::load(&f.root)
            .unwrap()
            .sync()
            .unwrap()
            .spec_hash,
        Some(store::spec_hash(&spec_v2()))
    );
}

#[test]
fn reset_mode_resets_every_endpoint_and_adds_the_missing() {
    let f = Fixture::new();
    f.sync_all();
    let list = f.file("pets/List pets.bru");
    let mut doc = bruno_files::Document::open(&list).unwrap();
    doc.request.url = "{{baseUrl}}/pets?limit=50".into();
    doc.request.params[0].value = "50".into();
    doc.request.tests = "test('t', () => {});".into();
    doc.save().unwrap();
    fs::remove_file(f.file("pets/Get pet.bru")).unwrap();
    let spec = f.compare();
    apply(
        &f.specs,
        &f.root,
        &Apply {
            add_new: true,
            added: vec![],
            modified: vec![],
            local_only_to_remove: vec![],
            drifted_to_reset: vec![],
            mode: Mode::Reset,
            keep_mine: HashSet::new(),
            preserve: true,
            new_spec: spec.new_spec.clone(),
            new_spec_content: spec.new_spec_content,
        },
    )
    .unwrap();
    let text = fs::read_to_string(&list).unwrap();
    assert!(text.contains("test('t', () => {});"), "{text}");
    assert!(!text.contains("limit=50"), "{text}");
    assert!(f.file("pets/Get pet.bru").is_file());
}

#[test]
fn a_conflict_is_an_endpoint_both_sides_changed() {
    let f = Fixture::new();
    f.sync_all();
    let create = f.file("pets/Create pet.bru");
    let mut doc = bruno_files::Document::open(&create).unwrap();
    doc.request.headers.push(bruno_files::Field {
        name: "X-Mine".into(),
        value: "1".into(),
        enabled: true,
        ..Default::default()
    });
    doc.save().unwrap();
    fs::write(
        &f.spec_file,
        serde_json::to_string_pretty(&spec_v2()).unwrap(),
    )
    .unwrap();
    let spec = f.compare();
    let remote = collection_drift(&f.specs, &f.root, spec.new_spec.as_ref()).unwrap();
    let local = collection_drift(&f.specs, &f.root, None).unwrap();
    let c = categorize(&remote, Some(&spec), Some(&local));
    let post = c.updated.iter().find(|e| e.id == "POST:/pets").unwrap();
    assert!(post.conflict);
    // Without a merge base every modified endpoint counts as a spec update.
    let no_base = Drift {
        no_stored_spec: true,
        ..Default::default()
    };
    assert!(categorize(&remote, Some(&spec), Some(&no_base))
        .updated
        .iter()
        .all(|e| !e.conflict));
}

#[test]
fn spec_only_saves_the_spec_and_disconnect_forgets_it() {
    let f = Fixture::new();
    let spec = f.compare();
    apply(
        &f.specs,
        &f.root,
        &Apply {
            add_new: false,
            added: vec![],
            modified: vec![],
            local_only_to_remove: vec![],
            drifted_to_reset: vec![],
            mode: Mode::SpecOnly,
            keep_mine: HashSet::new(),
            preserve: true,
            new_spec: spec.new_spec,
            new_spec_content: spec.new_spec_content,
        },
    )
    .unwrap();
    assert!(fs::read_dir(&f.root)
        .unwrap()
        .flatten()
        .all(|e| e.file_name() == "bruno.json"));
    assert!(f.specs.stored_path(&f.root).is_some());
    let stored = f.specs.stored_path(&f.root).unwrap();
    disconnect(&f.specs, &f.root, true).unwrap();
    assert!(!stored.exists());
    assert!(!fs::read_to_string(f.root.join("bruno.json"))
        .unwrap()
        .contains("openapi"));
    assert!(store::Config::load(&f.root).unwrap().sync().is_none());
}

#[test]
fn save_spec_records_date_and_hash() {
    let f = Fixture::new();
    let content = fs::read_to_string(&f.spec_file).unwrap();
    let (date, hash) = save_spec(&f.specs, &f.root, &content).unwrap();
    assert!(store::parse_iso(&date).is_some());
    let sync = store::Config::load(&f.root).unwrap().sync().unwrap();
    assert_eq!(
        (sync.last_sync_date, sync.spec_hash),
        (Some(date), Some(hash))
    );
    let bruno = fs::read_to_string(f.root.join("bruno.json")).unwrap();
    assert!(
        bruno.contains("\"autoCheckInterval\": 5,\n      \"lastSyncDate\": "),
        "{bruno}"
    );
}

#[test]
fn local_source_errors_are_javascripts() {
    let f = Fixture::new();
    let missing = compare(f.rt.handle(), &f.specs, &f.root, "nowhere.json").unwrap();
    assert!(!missing.is_valid && missing.file_not_found);
    assert_eq!(
        missing.error.as_deref(),
        Some("Spec file not found at: nowhere.json")
    );
    fs::write(
        &f.spec_file,
        "{\"swagger\": \"2.0\", \"info\": {}, \"paths\": {}}",
    )
    .unwrap();
    let swagger = f.compare();
    assert_eq!(
        swagger.error.as_deref(),
        Some("Swagger 2.0 is not supported. Please convert your spec to OpenAPI 3.x.")
    );
    fs::write(&f.spec_file, "not: [a spec").unwrap();
    assert_eq!(
        f.compare().error.as_deref(),
        Some("The source does not contain a valid OpenAPI 3.x specification")
    );
}

/// Serve `body` with `status` to every request until the test ends; the
/// last request line goes to `seen`.
fn serve(
    status: &'static str,
    body: String,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            log.lock()
                .unwrap()
                .push(String::from_utf8_lossy(&buf[..n]).into_owned());
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (format!("http://{addr}"), seen)
}

#[test]
fn url_sources_are_fetched_without_cache() {
    let f = Fixture::new();
    let (base, seen) = serve("200 OK", serde_json::to_string(&spec_v1()).unwrap());
    let url = format!("{base}/openapi.json");
    let d = compare(f.rt.handle(), &f.specs, &f.root, &url).unwrap();
    assert!(d.is_valid, "{:?}", d.error);
    assert_eq!(ids(&d.added).len(), 3);
    let request = seen.lock().unwrap()[0].to_lowercase();
    assert!(request.starts_with("get /openapi.json?_="), "{request}");
    assert!(
        request.contains("cache-control: no-cache, no-store, must-revalidate")
            && request.contains("pragma: no-cache")
    );
    assert_eq!(
        check_updates(
            f.rt.handle(),
            &f.specs,
            &f.root,
            &url,
            Some(&store::spec_hash(&spec_v1()))
        ),
        Ok(false)
    );
    assert_eq!(
        check_updates(f.rt.handle(), &f.specs, &f.root, &url, None),
        Ok(true)
    );
    assert!(fetch_valid(f.rt.handle(), &f.specs, &f.root, &format!("{url}?a=1")).is_ok());
    assert!(seen
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .starts_with("GET /openapi.json?a=1&_="));
}

#[test]
fn url_errors_name_the_status_or_the_reason() {
    let f = Fixture::new();
    let (base, _) = serve("404 Not Found", "nope".into());
    let d = compare(f.rt.handle(), &f.specs, &f.root, &format!("{base}/x.json")).unwrap();
    assert_eq!(
        d.error.as_deref(),
        Some("Failed to fetch spec: 404 Not Found")
    );
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/x.json", closed.local_addr().unwrap());
    drop(closed);
    let d = compare(f.rt.handle(), &f.specs, &f.root, &url).unwrap();
    assert_eq!(
        d.error,
        Some(format!("Could not reach {url} (ECONNREFUSED)"))
    );
}

#[test]
fn yml_collections_sync_with_yml_files() {
    let tmp = tempfile::tempdir().unwrap();
    let base = bruno_files::paths::canonical(tmp.path()).unwrap();
    let root = base.join("oc");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("opencollection.yml"),
        "opencollection: 1.0.0\ninfo:\n  name: oc\n",
    )
    .unwrap();
    let spec_file = base.join("spec.yaml");
    fs::write(&spec_file, serde_yaml_ng::to_string(&spec_v1()).unwrap()).unwrap();
    store::update_config(
        &root,
        json!({"sourceUrl": spec_file.to_string_lossy(), "groupBy": "path"})
            .as_object()
            .unwrap(),
    )
    .unwrap();
    let specs = Specs::new(base.join("specs"));
    specs
        .confirm(&root, &spec_file.to_string_lossy(), store::Consent::Chosen)
        .unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let spec = compare(rt.handle(), &specs, &root, &spec_file.to_string_lossy()).unwrap();
    assert_eq!(spec.spec_filename, "openapi.yaml");
    let remote = collection_drift(&specs, &root, spec.new_spec.as_ref()).unwrap();
    let c = categorize(&remote, Some(&spec), None);
    apply(
        &specs,
        &root,
        &Apply {
            add_new: true,
            added: c.added,
            modified: vec![],
            local_only_to_remove: vec![],
            drifted_to_reset: vec![],
            mode: Mode::Sync,
            keep_mine: HashSet::new(),
            preserve: true,
            new_spec: spec.new_spec,
            new_spec_content: spec.new_spec_content,
        },
    )
    .unwrap();
    // Path grouping writes the requests in the root.
    assert!(root.join("List pets.yml").is_file() && root.join("Get pet.yml").is_file());
    assert!(specs.entry(&root).unwrap().ends_with(".yaml"));
    assert_eq!(
        collection_drift(&specs, &root, None).unwrap().in_sync.len(),
        3
    );
}

#[test]
fn text_diff_pairs_runs_and_finds_blocks() {
    let d = TextDiff::new("a\nb\nc\nd\n", "a\nB\nc\nd\ne");
    let kinds: Vec<(Kind, Kind)> = d.rows.iter().map(|r| (r.left_kind, r.right_kind)).collect();
    assert_eq!(
        kinds,
        vec![
            (Kind::Hunk, Kind::Hunk),
            (Kind::Ctx, Kind::Ctx),
            (Kind::Del, Kind::Ins),
            (Kind::Ctx, Kind::Ctx),
            (Kind::Ctx, Kind::Ctx),
            (Kind::Empty, Kind::Ins)
        ]
    );
    assert_eq!(d.rows[0].left, "@@ -1,4 +1,5 @@");
    assert_eq!(
        (d.rows[2].left.as_str(), d.rows[2].right.as_str()),
        ("b", "B")
    );
    assert_eq!(d.blocks, vec![(2, 2), (5, 5)]);
    assert_eq!(TextDiff::new("", "x\ny").rows[0].left, "@@ -0,0 +1,2 @@");
    assert!(TextDiff::new("same", "same").rows.is_empty());
    assert_eq!((wrap(-1, 3), wrap(3, 3), wrap(0, 0)), (2, 0, 0));
}

#[test]
fn counts_operations_of_a_spec() {
    assert_eq!(count_endpoints(&spec_v1()), Some(3));
    assert_eq!(
        count_endpoints(&json!({"paths": {"/a": {"GET": {}, "parameters": [], "x-y": 1}}})),
        Some(1)
    );
    assert_eq!(count_endpoints(&json!({})), None);
}

#[test]
fn an_import_with_spec_updates_stores_the_spec_and_a_relative_source() {
    let f = Fixture::new();
    let absolute = f.spec_file.to_string_lossy().replace('\\', "/");
    fs::write(
        f.root.join("bruno.json"),
        serde_json::to_string_pretty(&json!({"version": "1", "name": "api", "type": "collection", "openapi": [{"sourceUrl": absolute, "groupBy": "tags", "authPlacement": "request", "requestNameSource": "summary", "autoCheck": true, "autoCheckInterval": 5}]})).unwrap(),
    )
    .unwrap();
    let content = fs::read_to_string(&f.spec_file).unwrap();
    after_import(Some(&f.specs), &f.root, &content).unwrap();
    let saved: Value =
        serde_json::from_str(&fs::read_to_string(f.root.join("bruno.json")).unwrap()).unwrap();
    let entry = &saved["openapi"][0];
    assert_eq!(entry["sourceUrl"], "../openapi.json");
    assert_eq!(entry["specHash"], store::spec_hash(&spec_v1()));
    assert!(entry["lastSyncDate"]
        .as_str()
        .is_some_and(|d| d.ends_with('Z')));
    assert_eq!(f.specs.read(&f.root).unwrap(), content);
    // Removing the collection forgets every stored file.
    let file = f.specs.stored_path(&f.root).unwrap();
    f.specs.cleanup(&f.root).unwrap();
    assert!(!file.exists() && f.specs.entry(&f.root).is_none());
    assert!(f.specs.metadata().is_empty());
}
