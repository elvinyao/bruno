//! Where sync settings and synced specs are kept, byte for byte as Bruno
//! writes them.
use super::store::*;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::Path;

fn collection(dir: &Path, bruno_json: &str) -> std::path::PathBuf {
    let root = dir.join("api");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("bruno.json"), bruno_json).unwrap();
    root
}

fn config(pairs: Value) -> Map<String, Value> {
    pairs.as_object().unwrap().clone()
}

#[test]
fn connecting_writes_the_entry_as_javascript_does() {
    let tmp = tempfile::tempdir().unwrap();
    let root = collection(
        tmp.path(),
        "{\n  \"version\": \"1\",\n  \"name\": \"api\",\n  \"type\": \"collection\"\n}",
    );
    update_config(
        &root,
        &config(json!({"sourceUrl": "https://example.com/openapi.json", "groupBy": "tags", "authPlacement": "request", "requestNameSource": "summary", "autoCheck": true, "autoCheckInterval": 5})),
    )
    .unwrap();
    // JSON.stringify(brunoConfig, null, 2) with the entry appended.
    assert_eq!(
        fs::read_to_string(root.join("bruno.json")).unwrap(),
        "{\n  \"version\": \"1\",\n  \"name\": \"api\",\n  \"type\": \"collection\",\n  \"openapi\": [\n    {\n      \"sourceUrl\": \"https://example.com/openapi.json\",\n      \"groupBy\": \"tags\",\n      \"authPlacement\": \"request\",\n      \"requestNameSource\": \"summary\",\n      \"autoCheck\": true,\n      \"autoCheckInterval\": 5\n    }\n  ]\n}"
    );
    // Settings merge into the entry; keys keep their places.
    update_config(&root, &config(json!({"sourceUrl": "https://example.com/openapi.json", "autoCheck": false, "autoCheckInterval": 30}))).unwrap();
    let text = fs::read_to_string(root.join("bruno.json")).unwrap();
    assert!(
        text.contains("\"autoCheck\": false,\n      \"autoCheckInterval\": 30\n"),
        "{text}"
    );
    let sync = Config::load(&root).unwrap().sync().unwrap();
    assert_eq!(
        (
            sync.auto_check,
            sync.auto_check_interval,
            sync.group_by.as_str()
        ),
        (false, 30, "tags")
    );
}

#[test]
fn a_new_entry_gets_auto_check_every_five_minutes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = collection(tmp.path(), "{\"version\":\"1\"}\n");
    update_config(
        &root,
        &config(json!({"sourceUrl": "https://x.test/a.yaml"})),
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(root.join("bruno.json")).unwrap(),
        "{\n  \"version\": \"1\",\n  \"openapi\": [\n    {\n      \"sourceUrl\": \"https://x.test/a.yaml\",\n      \"autoCheck\": true,\n      \"autoCheckInterval\": 5\n    }\n  ]\n}\n"
    );
}

#[test]
fn a_local_spec_is_stored_relative_with_forward_slashes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = collection(tmp.path(), "{\"version\":\"1\"}");
    let specs = tmp.path().join("specs");
    fs::create_dir_all(&specs).unwrap();
    let file = specs.join("pets.yaml");
    fs::write(&file, "openapi: 3.0.0").unwrap();
    update_config(&root, &config(json!({"sourceUrl": file.to_string_lossy()}))).unwrap();
    let text = fs::read_to_string(root.join("bruno.json")).unwrap();
    assert!(
        text.contains("\"sourceUrl\": \"../specs/pets.yaml\""),
        "{text}"
    );
    // Read back as an absolute path.
    let sync = Config::load(&root).unwrap().sync().unwrap();
    assert!(
        bruno_files::paths::same(Path::new(&sync.source_url), &file),
        "{}",
        sync.source_url
    );
    // A relative path given by hand resolves against the collection.
    update_config(&root, &config(json!({"sourceUrl": "../specs/pets.yaml"}))).unwrap();
    assert!(fs::read_to_string(root.join("bruno.json"))
        .unwrap()
        .contains("\"sourceUrl\": \"../specs/pets.yaml\""));
}

#[test]
fn bad_settings_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let root = collection(tmp.path(), "{}");
    for (cfg, error) in [
        (
            json!({"groupBy": "tags"}),
            "sourceUrl is required to update openapi sync config",
        ),
        (
            json!({"sourceUrl": "ftp://x/a.json"}),
            "Invalid URL: only http and https URLs are allowed",
        ),
        (
            json!({"sourceUrl": "https://x/a.json", "authPlacement": "folder"}),
            "authPlacement must be one of: request, collection",
        ),
        (
            json!({"sourceUrl": "https://x/a.json", "requestNameSource": "title"}),
            "requestNameSource must be one of: summary, operationId, description, path",
        ),
    ] {
        assert_eq!(
            update_config(&root, &config(cfg)).unwrap_err().to_string(),
            error
        );
    }
    assert_eq!(fs::read_to_string(root.join("bruno.json")).unwrap(), "{}");
}

#[test]
fn opencollection_keeps_its_layout_and_normalizes_the_entry() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("oc");
    fs::create_dir_all(&root).unwrap();
    let original = "opencollection: 1.0.0\n# kept comment\ninfo:\n  name: oc\nbundled: false\n";
    fs::write(root.join("opencollection.yml"), original).unwrap();
    update_config(&root, &config(json!({"sourceUrl": "https://x.test/spec.json", "groupBy": "path", "authPlacement": "collection", "extra": 1}))).unwrap();
    let text = fs::read_to_string(root.join("opencollection.yml")).unwrap();
    assert!(
        text.starts_with("opencollection: 1.0.0\n# kept comment\ninfo:\n  name: oc\n"),
        "{text}"
    );
    let doc: Value = serde_yaml_ng::from_str(&text).unwrap();
    assert_eq!(
        doc["extensions"]["bruno"]["openapi"],
        json!([{"sourceUrl": "https://x.test/spec.json", "groupBy": "path", "authPlacement": "collection", "autoCheck": true, "autoCheckInterval": 5}])
    );
    // Disconnecting takes the entry and the then empty extensions away.
    let specs = Specs::new(tmp.path().join("app-specs"));
    super::engine::disconnect(&specs, &root, true).unwrap();
    let text = fs::read_to_string(root.join("opencollection.yml")).unwrap();
    assert!(
        !text.contains("openapi") && !text.contains("extensions"),
        "{text}"
    );
    assert!(text.contains("# kept comment"));
}

#[test]
fn normalize_matches_common() {
    assert_eq!(
        normalize_entries(&json!([
            {"sourceUrl": ""},
            null,
            {"sourceUrl": "a.json", "groupBy": "x", "authPlacement": "request", "requestNameSource": "path", "lastSyncDate": "", "specHash": "h", "autoCheck": null, "autoCheckInterval": 0, "other": 1}
        ])),
        vec![
            json!({"sourceUrl": "a.json", "authPlacement": "request", "requestNameSource": "path", "specHash": "h", "autoCheck": true, "autoCheckInterval": 5})
        ]
    );
}

#[test]
fn specs_folder_metadata_matches_javascript() {
    let tmp = tempfile::tempdir().unwrap();
    let root = collection(tmp.path(), "{}");
    let specs = Specs::new(tmp.path().join("specs"));
    specs
        .save(&root, "{\"openapi\":\"3.0.0\"}", "https://x.test/a.json")
        .unwrap();
    let name = specs.entry(&root).unwrap();
    assert!(name.ends_with(".json") && name.len() == 41, "{name}");
    let meta = fs::read_to_string(specs.dir.join("metadata.json")).unwrap();
    let key = serde_json::to_string(&key(&root)).unwrap();
    assert_eq!(
        meta,
        format!("{{\n  {key}: [\n    {{\n      \"filename\": \"{name}\",\n      \"sourceUrl\": \"https://x.test/a.json\"\n    }}\n  ]\n}}")
    );
    assert_eq!(specs.read(&root).unwrap(), "{\"openapi\":\"3.0.0\"}");
    // The next save keeps the file name, whatever the format.
    specs
        .save(&root, "openapi: 3.1.0\n", "https://x.test/a.json")
        .unwrap();
    assert_eq!(specs.entry(&root).as_deref(), Some(name.as_str()));
    specs.remove(&root, true).unwrap();
    assert!(specs.entry(&root).is_none());
    assert!(!specs.dir.join(&name).exists());
    assert_eq!(
        fs::read_to_string(specs.dir.join("metadata.json")).unwrap(),
        "{}"
    );
}

#[test]
fn yaml_specs_get_a_yaml_file_and_unsafe_names_are_not_followed() {
    let tmp = tempfile::tempdir().unwrap();
    let root = collection(tmp.path(), "{}");
    let specs = Specs::new(tmp.path().join("specs"));
    specs
        .save(&root, "openapi: 3.0.0\npaths: {}\n", "a.yaml")
        .unwrap();
    assert!(specs.entry(&root).unwrap().ends_with(".yaml"));
    let mut meta = Map::new();
    meta.insert(key(&root), json!([{"filename": "../outside.json"}]));
    specs.save_metadata(&meta).unwrap();
    assert!(specs.stored_path(&root).is_none());
}

#[test]
fn spec_hash_is_md5_of_json_stringify() {
    let spec = json!({"openapi": "3.0.0", "info": {"title": "T", "version": "1"}, "paths": {"/a": {"get": {"x": 1}}}});
    assert_eq!(spec_hash(&spec), "2bda822080f4223e5d9b091cea8b5732");
    // YAML and JSON with `1.0` read the same as JavaScript.
    let yaml = parse_spec("openapi: 3.0.0\ninfo:\n  title: T\n  version: '1'\npaths:\n  /a:\n    get:\n      x: 1.0\n").unwrap();
    assert_eq!(spec_hash(&yaml), "2bda822080f4223e5d9b091cea8b5732");
    let float = parse_spec("{\"openapi\":\"3.0.0\",\"info\":{\"title\":\"T\",\"version\":\"1\"},\"paths\":{\"/a\":{\"get\":{\"x\":1.0}}}}").unwrap();
    assert_eq!(spec_hash(&float), "2bda822080f4223e5d9b091cea8b5732");
    let unicode = json!({"openapi": "3.0.0", "info": {"title": "Ü", "version": "1"}, "paths": {}});
    assert_eq!(spec_hash(&unicode), "fef7140f1690ba1af4d0c76059b48f94");
}

#[test]
fn spec_checks_and_errors() {
    assert!(is_valid_spec(&json!({"openapi": "3.1.0", "paths": {}})));
    assert!(!is_valid_spec(&json!({"openapi": "3.1.0"})));
    assert!(!is_valid_spec(&json!({"swagger": "2.0", "paths": {}})));
    assert!(!is_valid_spec(&json!({"openapi": "2.0", "paths": {}})));
    assert_eq!(
        invalid_spec_error(Some(&json!({"swagger": "2.0"}))),
        "Swagger 2.0 is not supported. Please convert your spec to OpenAPI 3.x."
    );
    assert_eq!(
        invalid_spec_error(None),
        "The source does not contain a valid OpenAPI 3.x specification"
    );
    assert!(is_yaml_content("openapi: 3.0.0\n"));
    assert!(!is_yaml_content("{\"a\": 1}"));
    assert!(!is_yaml_content("just text"));
}

#[test]
fn dates_read_and_show_as_moment_does() {
    let ms = parse_iso("2026-12-26T09:17:09.123Z").unwrap();
    assert_eq!(
        crate::envio::iso8601(std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms as u64)),
        "2026-12-26T09:17:09.123Z"
    );
    assert_eq!(parse_iso("1970-01-01T00:00:01Z"), Some(1000));
    assert_eq!(parse_iso("1970-01-01T01:00:00+01:00"), Some(0));
    let now = ms;
    for (ago, text) in [
        (10_000, "a few seconds ago"),
        (50_000, "a minute ago"),
        (5 * 60_000, "5 minutes ago"),
        (50 * 60_000, "an hour ago"),
        (3 * 3_600_000, "3 hours ago"),
        (30 * 3_600_000, "a day ago"),
        (4 * 86_400_000, "4 days ago"),
        (40 * 86_400_000_i64, "a month ago"),
        (100 * 86_400_000_i64, "3 months ago"),
        (400 * 86_400_000_i64, "a year ago"),
        (800 * 86_400_000_i64, "2 years ago"),
    ] {
        assert_eq!(from_now(now - ago, now), text, "{ago}");
    }
    let long = long_date(ms);
    assert!(
        long.contains(", 2026 at ") && (long.ends_with(" AM") || long.ends_with(" PM")),
        "{long}"
    );
}
