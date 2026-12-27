use super::*;

fn collection(name: &str, text: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(name), text).unwrap();
    dir
}

fn saved(dir: &tempfile::TempDir, name: &str) -> String {
    fs::read_to_string(dir.path().join(name)).unwrap()
}

const BRUNO_JSON: &str = r#"{
  "version": "1",
  "name": "API",
  "type": "collection",
  "scripts": {
    "moduleWhitelist": ["crypto"]
  },
  "ignore": ["node_modules", ".git"]
}
"#;

#[test]
fn json_save_keeps_unrelated_keys_order_and_trailing_newline() {
    let dir = collection("bruno.json", BRUNO_JSON);
    let mut file = ConfigFile::open(dir.path()).unwrap();
    assert_eq!(
        file.config,
        Config {
            ignore: vec!["node_modules".into(), ".git".into()],
            ..Config::default()
        }
    );
    file.config.version = "v2.0".into();
    file.config.presets = Presets {
        request_type: "graphql".into(),
        request_url: "https://api.example.org".into(),
        default_environment: "Local".into(),
    };
    file.config.http_version = "http2".into();
    file.save().unwrap();
    let text = saved(&dir, "bruno.json");
    assert!(text.starts_with("{\n  \"version\": \"1\",\n  \"name\": \"API\",\n  \"type\": \"collection\",\n  \"scripts\""));
    assert!(text.ends_with("}\n"));
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["collectionVersion"], "v2.0");
    assert_eq!(value["ignore"], json!(["node_modules", ".git"]));
    assert_eq!(value["scripts"]["moduleWhitelist"], json!(["crypto"]));
    assert_eq!(
        value["presets"],
        json!({"requestType": "graphql", "requestUrl": "https://api.example.org", "defaultEnvironment": "Local"})
    );
    assert_eq!(
        value["requestSettings"],
        json!({"http": {"httpVersion": "http2"}})
    );
    assert_eq!(read(dir.path()).unwrap(), file.config);
    assert!(!file.is_dirty());
}

#[test]
fn inherit_and_none_remove_their_keys() {
    let dir = collection(
        "bruno.json",
        r#"{"version":"1","collectionVersion":"3","presets":{"requestType":"http","requestUrl":"","defaultEnvironment":"Prod"},"requestSettings":{"http":{"httpVersion":"auto"},"graphql":{"httpVersion":"http1"}}}"#,
    );
    let mut file = ConfigFile::open(dir.path()).unwrap();
    assert_eq!(file.config.version, "3");
    assert_eq!(file.config.graphql_version, "http1");
    file.config.version.clear();
    file.config.presets.default_environment.clear();
    file.config.http_version.clear();
    file.save().unwrap();
    let value: Value = serde_json::from_str(&saved(&dir, "bruno.json")).unwrap();
    assert!(value.get("collectionVersion").is_none());
    assert!(value["presets"].get("defaultEnvironment").is_none());
    assert_eq!(
        value["requestSettings"],
        json!({"graphql": {"httpVersion": "http1"}})
    );
    file.config.graphql_version.clear();
    file.save().unwrap();
    let value: Value = serde_json::from_str(&saved(&dir, "bruno.json")).unwrap();
    assert!(value.get("requestSettings").is_none());
}

#[test]
fn proxy_is_written_in_brunos_current_shape() {
    let dir = collection(
        "bruno.json",
        r#"{"version":"1","proxy":{"enabled":"global","protocol":"https","hostname":"old","port":8080,"auth":{"enabled":true,"username":"u","password":"p"},"bypassProxy":""}}"#,
    );
    let mut file = ConfigFile::open(dir.path()).unwrap();
    let proxy = &file.config.proxy;
    assert_eq!(proxy.mode, ProxyMode::Inherit);
    assert_eq!(
        (proxy.protocol.as_str(), proxy.port.as_str()),
        ("https", "8080")
    );
    assert!(proxy.auth_enabled);
    file.config.proxy.mode = ProxyMode::Off;
    file.config.proxy.auth_enabled = false;
    file.config.proxy.hostname = "proxy.local".into();
    file.config.proxy.port = "3128".into();
    file.save().unwrap();
    let value: Value = serde_json::from_str(&saved(&dir, "bruno.json")).unwrap();
    assert_eq!(
        value["proxy"],
        json!({"inherit": false, "config": {"protocol": "https", "hostname": "proxy.local", "port": 3128,
            "auth": {"username": "u", "password": "p", "disabled": true}, "bypassProxy": ""}, "disabled": true})
    );
    // The engine's reader understands the result.
    let back = ConfigFile::open(dir.path()).unwrap().config.proxy;
    assert_eq!(back, file.config.proxy);
    file.config.proxy.mode = ProxyMode::Custom;
    file.config.proxy.auth_enabled = true;
    file.config.proxy.port.clear();
    file.save().unwrap();
    let value: Value = serde_json::from_str(&saved(&dir, "bruno.json")).unwrap();
    assert!(value["proxy"].get("disabled").is_none());
    assert_eq!(value["proxy"]["config"]["port"], "");
    assert!(value["proxy"]["config"]["auth"].get("disabled").is_none());
}

#[test]
fn certificates_keep_unknown_keys_of_unchanged_rows() {
    let dir = collection(
        "bruno.json",
        r#"{"version":"1","clientCertificates":{"enabled":true,"certs":[{"domain":"a.example","type":"cert","certFilePath":"certs/a.pem","keyFilePath":"certs/a.key","passphrase":"","note":"keep"}]}}"#,
    );
    let mut file = ConfigFile::open(dir.path()).unwrap();
    assert_eq!(file.config.certs.len(), 1);
    file.config.certs.push(Cert {
        domain: "b.example".into(),
        pfx: true,
        pfx_file: "certs/b.pfx".into(),
        passphrase: "{{process.env.PHRASE}}".into(),
        ..Default::default()
    });
    file.save().unwrap();
    let value: Value = serde_json::from_str(&saved(&dir, "bruno.json")).unwrap();
    let certs = &value["clientCertificates"]["certs"];
    assert_eq!(certs[0]["note"], "keep");
    assert_eq!(
        certs[1],
        json!({"domain": "b.example", "type": "pfx", "pfxFilePath": "certs/b.pfx", "passphrase": "{{process.env.PHRASE}}"})
    );
    file.config.certs[0].enabled = false;
    file.save().unwrap();
    let value: Value = serde_json::from_str(&saved(&dir, "bruno.json")).unwrap();
    assert_eq!(value["clientCertificates"]["certs"][0]["disabled"], true);
    assert!(value["clientCertificates"]["certs"][0]
        .get("note")
        .is_none());
}

#[test]
fn missing_bruno_json_is_created_on_first_save() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = ConfigFile::open(dir.path()).unwrap();
    file.save().unwrap();
    assert!(!dir.path().join("bruno.json").exists());
    file.config.presets.request_url = "https://x".into();
    file.save().unwrap();
    let value: Value = serde_json::from_str(&saved(&dir, "bruno.json")).unwrap();
    assert_eq!(value["version"], "1");
    assert_eq!(value["presets"]["requestUrl"], "https://x");
}

#[test]
fn stale_file_is_not_overwritten() {
    let dir = collection("bruno.json", BRUNO_JSON);
    let mut file = ConfigFile::open(dir.path()).unwrap();
    fs::write(dir.path().join("bruno.json"), "{\"version\":\"1\"}\n").unwrap();
    file.config.version = "2".into();
    assert!(file.save().is_err());
    assert_eq!(saved(&dir, "bruno.json"), "{\"version\":\"1\"}\n");
}

const YAML: &str = "opencollection: 1.0.0
# The collection
info:
  name: Shop
config:
  proxy:
    inherit: true
    config:
      protocol: http
      hostname: ''
      port: ''
      auth:
        username: ''
        password: ''
      bypassProxy: ''
request:
  headers:
    - name: x-app
      value: shop
docs: |
  # Notes
";

#[test]
fn yaml_edits_keep_comments_and_other_nodes() {
    let dir = collection("opencollection.yml", YAML);
    let mut file = ConfigFile::open(dir.path()).unwrap();
    assert_eq!(file.file_name(), "opencollection.yml");
    assert_eq!(file.version_key(), "info.version");
    file.config.version = "1.2.0".into();
    file.config.presets.request_type = "ws".into();
    file.config.presets.default_environment = "Dev".into();
    file.config.graphql_version = "http2".into();
    file.config.certs.push(Cert {
        domain: "*.shop.test".into(),
        cert_file: "c.pem".into(),
        key_file: "c.key".into(),
        ..Default::default()
    });
    file.config.proxy.mode = ProxyMode::Custom;
    file.config.proxy.hostname = "10.0.0.1".into();
    file.config.proxy.port = "8080".into();
    file.save().unwrap();
    let text = saved(&dir, "opencollection.yml");
    assert!(text.contains("# The collection\n"), "{text}");
    assert!(text.contains("docs: |\n  # Notes\n"), "{text}");
    let doc: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).unwrap();
    assert_eq!(doc["info"]["version"], "1.2.0");
    assert_eq!(doc["request"]["headers"][0]["value"], "shop");
    assert_eq!(
        doc["request"]["settings"]["graphql"]["httpVersion"],
        "http2"
    );
    assert_eq!(
        doc["extensions"]["bruno"]["presets"]["request"]["type"],
        "ws"
    );
    assert_eq!(
        doc["extensions"]["bruno"]["presets"]["defaultEnvironment"],
        "Dev"
    );
    assert_eq!(doc["config"]["clientCertificates"][0]["type"], "pem");
    assert_eq!(
        doc["config"]["clientCertificates"][0]["privateKeyFilePath"],
        "c.key"
    );
    assert_eq!(doc["config"]["proxy"]["inherit"], false);
    assert_eq!(doc["config"]["proxy"]["config"]["port"], 8080);
    assert_eq!(read(dir.path()).unwrap(), file.config);
    file.config.graphql_version.clear();
    file.config.certs.clear();
    file.save().unwrap();
    let doc: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(&saved(&dir, "opencollection.yml")).unwrap();
    assert!(doc["request"].get("settings").is_none());
    assert!(doc["config"].get("clientCertificates").is_none());
}

#[test]
fn indicators_follow_brunos_rules() {
    let mut config = Config::default();
    assert!(!config.indicators().any());
    config.presets.request_type = "http".into();
    assert!(!config.indicators().presets);
    config.presets.request_url = "x".into();
    assert!(config.indicators().presets);
    config.proxy.mode = ProxyMode::Custom;
    assert!(!config.indicators().proxy);
    config.proxy.hostname = "h".into();
    assert!(config.indicators().proxy);
    config.graphql_version = "auto".into();
    let flags = config.indicators();
    assert!(flags.graphql && !flags.http && !flags.certs);
    assert_eq!(config.version_for(true), bruno_http::HttpVersion::Auto);
    config.http_version = "http1".into();
    assert_eq!(config.version_for(false), bruno_http::HttpVersion::Http1);
}

#[test]
fn proxy_field_checks() {
    assert_eq!(proxy_port_error(""), None);
    assert_eq!(proxy_port_error("8080"), None);
    assert_eq!(proxy_port_error("80a"), Some("Port must be a valid number"));
    assert_eq!(
        proxy_port_error("0"),
        Some("Port must be between 1 and 65535")
    );
    assert_eq!(
        proxy_port_error("65536"),
        Some("Port must be between 1 and 65535")
    );
    assert!(proxy_length_error("Hostname", &"h".repeat(1024)).is_none());
    assert_eq!(
        proxy_length_error("Hostname", &"h".repeat(1025)).as_deref(),
        Some("Hostname must be less than 1024 characters")
    );
}

#[test]
fn certificate_form_and_paths() {
    let mut cert = Cert::default();
    let fields: Vec<_> = cert_errors(&cert).into_iter().map(|(f, _)| f).collect();
    assert_eq!(fields, ["domain", "certFilePath", "keyFilePath"]);
    cert.pfx = true;
    cert.domain = " ".into();
    let fields: Vec<_> = cert_errors(&cert).into_iter().map(|(f, _)| f).collect();
    assert_eq!(fields, ["domain", "pfxFilePath"]);
    cert.domain = "example.org".into();
    cert.pfx_file = "id.pfx".into();
    assert!(cert_errors(&cert).is_empty());
    let root = Path::new("/work/api");
    assert_eq!(
        relative_path(root, Path::new("/work/api/certs/c.pem")),
        "certs/c.pem"
    );
    assert_eq!(
        relative_path(root, Path::new("/work/keys/c.key")),
        "../keys/c.key"
    );
    assert_eq!(base_name("../keys/c.key"), "c.key");
    assert_eq!(base_name("certs\\c.pem"), "c.pem");
}

#[test]
fn default_environment_matches_file_names() {
    let dir = collection(
        "bruno.json",
        r#"{"version":"1","presets":{"requestType":"http","requestUrl":"","defaultEnvironment":"Staging"}}"#,
    );
    let files = ["Local.bru".to_owned(), "Staging.bru".to_owned()];
    assert_eq!(
        default_environment(dir.path(), &files).as_deref(),
        Some("Staging.bru")
    );
    assert_eq!(default_environment(dir.path(), &files[..1]), None);
}

#[test]
fn settings_sidebar_keys_wrap_across_groups() {
    use SettingsSection::*;
    assert_eq!(ClientCert.step(Nav::Down), Http);
    assert_eq!(Graphql.step(Nav::Down), Presets);
    assert_eq!(Presets.step(Nav::Up), Graphql);
    assert_eq!(Http.step(Nav::Home), Presets);
    assert_eq!(Proxy.step(Nav::End), Graphql);
    let flat: Vec<_> = SETTINGS_GROUPS
        .iter()
        .flat_map(|(_, items)| items.iter().map(|(s, _)| *s))
        .collect();
    assert_eq!(flat, SettingsSection::ALL);
}

#[test]
fn protobuf_json_reads_brunos_shape_and_keeps_unknown_keys() {
    let dir = collection(
        "bruno.json",
        r#"{"version":"1","protobuf":{"protoFiles":[{"path":"protos/a.proto","type":"file","note":"kept"}],"importPaths":[{"path":"protos","enabled":true,"x":1},{"path":"vendor"}]}}"#,
    );
    let mut file = ConfigFile::open(dir.path()).unwrap();
    let protobuf = &file.config.protobuf;
    assert_eq!(protobuf.proto_files, ["protos/a.proto"]);
    // A bruno.json import path without `enabled: true` is off, as in Bruno.
    assert_eq!(
        protobuf.import_paths,
        [
            ImportPath {
                path: "protos".into(),
                enabled: true
            },
            ImportPath {
                path: "vendor".into(),
                enabled: false
            }
        ]
    );
    let protobuf = &mut file.config.protobuf;
    assert!(protobuf.add_proto_file("b.proto".into()));
    assert!(!protobuf.add_proto_file("b.proto".into()));
    assert!(!protobuf.add_import_path("protos".into()));
    assert!(protobuf.add_import_path("../shared".into()));
    protobuf.import_paths[0].enabled = false;
    protobuf.import_paths.remove(1);
    file.save().unwrap();
    let value: Value = serde_json::from_str(&saved(&dir, "bruno.json")).unwrap();
    assert_eq!(
        value["protobuf"],
        json!({
            "protoFiles": [
                {"path": "protos/a.proto", "type": "file", "note": "kept"},
                {"path": "b.proto", "type": "file"}
            ],
            "importPaths": [
                {"path": "protos", "enabled": false, "x": 1},
                {"path": "../shared", "enabled": true}
            ]
        })
    );
    assert_eq!(read(dir.path()).unwrap(), file.config);
    assert_eq!(
        file.config.protobuf.include_dirs(dir.path()),
        [dir.path().join("../shared")]
    );
}

#[test]
fn protobuf_yaml_uses_disabled_and_drops_empty_lists() {
    let dir = collection(
        "opencollection.yml",
        "info:\n  name: API # name\nconfig:\n  protobuf:\n    protoFiles:\n      - type: file\n        path: a.proto\n",
    );
    let mut file = ConfigFile::open(dir.path()).unwrap();
    assert_eq!(file.config.protobuf.proto_files, ["a.proto"]);
    file.config.protobuf.add_import_path("protos".into());
    file.config.protobuf.add_import_path("off".into());
    file.config.protobuf.import_paths[1].enabled = false;
    file.save().unwrap();
    let text = saved(&dir, "opencollection.yml");
    assert!(text.contains("name: API # name"), "{text}");
    let doc: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).unwrap();
    let protobuf = &doc["config"]["protobuf"];
    assert_eq!(protobuf["protoFiles"][0]["path"], "a.proto");
    assert_eq!(protobuf["importPaths"][0]["path"], "protos");
    assert!(protobuf["importPaths"][0].get("disabled").is_none());
    assert_eq!(protobuf["importPaths"][1]["disabled"], true);
    assert_eq!(read(dir.path()).unwrap(), file.config);
    file.config.protobuf = Protobuf::default();
    file.save().unwrap();
    let doc: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(&saved(&dir, "opencollection.yml")).unwrap();
    assert!(doc.get("config").is_none());
}

#[test]
fn protobuf_paths_and_names() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("api");
    fs::create_dir_all(root.join("protos")).unwrap();
    fs::write(root.join("protos/a.proto"), "").unwrap();
    assert_eq!(relative_path(&root, &root), ".");
    assert_eq!(
        relative_path(&root, &root.join("protos/a.proto")),
        "protos/a.proto"
    );
    assert_eq!(
        relative_path(&root, &dir.path().join("x.proto")),
        "../x.proto"
    );
    assert!(proto_file_exists(&root, "protos/a.proto"));
    assert!(!proto_file_exists(&root, "protos"));
    assert!(import_path_exists(&root, "protos"));
    assert!(!import_path_exists(&root, "missing"));
    assert_eq!(resolved_name(&root, "protos/a.proto"), "a.proto");
    assert_eq!(resolved_name(&root, "."), "api");
    assert_eq!(resolved_name(&root, "../x.proto"), "x.proto");
}
