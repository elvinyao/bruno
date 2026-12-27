//! QA B5: collection settings files (bruno.json / opencollection.yml)
//! compared with Bruno's JS writers and readers.
use super::*;

fn collection(name: &str, text: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(name), text).unwrap();
    dir
}

fn saved(dir: &tempfile::TempDir, name: &str) -> String {
    fs::read_to_string(dir.path().join(name)).unwrap()
}

fn yaml(text: &str) -> serde_yaml_ng::Value {
    serde_yaml_ng::from_str(text).unwrap()
}

/// A bruno.json as Bruno writes it (`JSON.stringify(config, null, 2)`, no
/// trailing newline). After a presets edit, the output is byte for byte
/// what Bruno writes for the same change.
#[test]
fn json_presets_edit_is_byte_compatible_with_json_stringify() {
    let input = "{\n  \"version\": \"1\",\n  \"name\": \"Café API\",\n  \"type\": \"collection\",\n  \"ignore\": [\n    \"node_modules\",\n    \".git\"\n  ],\n  \"scripts\": {},\n  \"size\": 0.5,\n  \"url\": \"https://a/b\"\n}";
    let dir = collection("bruno.json", input);
    let mut file = ConfigFile::open(dir.path()).unwrap();
    file.config.presets.request_type = "graphql".into();
    file.config.presets.request_url = "https://api.example.org/graphql".into();
    file.save().unwrap();
    let expected = "{\n  \"version\": \"1\",\n  \"name\": \"Café API\",\n  \"type\": \"collection\",\n  \"ignore\": [\n    \"node_modules\",\n    \".git\"\n  ],\n  \"scripts\": {},\n  \"size\": 0.5,\n  \"url\": \"https://a/b\",\n  \"presets\": {\n    \"requestType\": \"graphql\",\n    \"requestUrl\": \"https://api.example.org/graphql\"\n  }\n}";
    assert_eq!(saved(&dir, "bruno.json"), expected);
}

/// Bruno writes a new certificate as {domain, type, certFilePath,
/// keyFilePath, passphrase} or {domain, type, pfxFilePath, passphrase}
/// under {enabled: true, certs}.
#[test]
fn json_new_certificates_follow_brunos_key_order() {
    let dir = collection("bruno.json", "{\n  \"version\": \"1\"\n}");
    let mut file = ConfigFile::open(dir.path()).unwrap();
    file.config.certs.push(Cert {
        domain: "*.example.org".into(),
        cert_file: "certs/client.pem".into(),
        key_file: "../keys/client.key".into(),
        ..Default::default()
    });
    file.config.certs.push(Cert {
        domain: "localhost:8443".into(),
        pfx: true,
        pfx_file: "certs/a.p12".into(),
        passphrase: "{{process.env.P}}".into(),
        enabled: false,
        ..Default::default()
    });
    file.save().unwrap();
    let expected = r#"{
  "version": "1",
  "clientCertificates": {
    "enabled": true,
    "certs": [
      {
        "domain": "*.example.org",
        "type": "cert",
        "certFilePath": "certs/client.pem",
        "keyFilePath": "../keys/client.key",
        "passphrase": ""
      },
      {
        "domain": "localhost:8443",
        "type": "pfx",
        "pfxFilePath": "certs/a.p12",
        "passphrase": "{{process.env.P}}",
        "disabled": true
      }
    ]
  }
}"#;
    assert_eq!(saved(&dir, "bruno.json"), expected);
    assert_eq!(read(dir.path()).unwrap().certs, file.config.certs);
}

/// Bruno's UI reads proxy mode as: disabled wins, then inherit (default
/// true). Its Off writes {disabled: true, inherit: false}.
#[test]
fn json_proxy_modes_read_like_brunos_ui() {
    let cases = [
        (r#"{}"#, ProxyMode::Inherit),
        (r#"{"inherit":true,"config":{}}"#, ProxyMode::Inherit),
        (r#"{"inherit":false,"config":{}}"#, ProxyMode::Custom),
        (
            r#"{"inherit":false,"disabled":true,"config":{}}"#,
            ProxyMode::Off,
        ),
        (
            r#"{"inherit":true,"disabled":true,"config":{}}"#,
            ProxyMode::Off,
        ),
        (r#"{"enabled":true,"hostname":"h"}"#, ProxyMode::Custom),
        (r#"{"enabled":false}"#, ProxyMode::Off),
        (r#"{"enabled":"global"}"#, ProxyMode::Inherit),
    ];
    for (proxy, mode) in cases {
        let config = parse(&format!(r#"{{"proxy":{proxy}}}"#), Format::Json).unwrap();
        assert_eq!(config.proxy.mode, mode, "{proxy}");
    }
}

/// A legacy flat proxy is migrated like transformProxyConfig: auth without
/// `enabled` stays on, `auth.enabled: false` becomes `auth.disabled: true`.
#[test]
fn json_legacy_proxy_is_migrated_like_transform_proxy_config() {
    let dir = collection(
        "bruno.json",
        r#"{"version":"1","proxy":{"enabled":true,"protocol":"socks5","hostname":"p.local","port":1080,"auth":{"username":"u","password":"{{process.env.PW}}"},"bypassProxy":"localhost, *.internal"}}"#,
    );
    let mut file = ConfigFile::open(dir.path()).unwrap();
    assert_eq!(file.config.proxy.mode, ProxyMode::Custom);
    assert!(file.config.proxy.auth_enabled);
    assert_eq!(file.config.proxy.bypass, "localhost, *.internal");
    file.config.proxy.auth_enabled = false;
    file.save().unwrap();
    let value: Value = serde_json::from_str(&saved(&dir, "bruno.json")).unwrap();
    assert_eq!(
        value["proxy"],
        json!({"inherit": false, "config": {"protocol": "socks5", "hostname": "p.local", "port": 1080,
            "auth": {"username": "u", "password": "{{process.env.PW}}", "disabled": true},
            "bypassProxy": "localhost, *.internal"}})
    );
}

/// An edit of another section leaves a legacy proxy (and every other byte
/// of its object) alone.
#[test]
fn json_unrelated_edit_keeps_legacy_proxy_untouched() {
    let proxy = r#""proxy": {
    "enabled": "global",
    "protocol": "http",
    "hostname": "",
    "port": null,
    "auth": {
      "enabled": false,
      "username": "",
      "password": ""
    },
    "bypassProxy": ""
  }"#;
    let input = format!("{{\n  \"version\": \"1\",\n  {proxy}\n}}\n");
    let dir = collection("bruno.json", &input);
    let mut file = ConfigFile::open(dir.path()).unwrap();
    file.config.http_version = "http1".into();
    file.save().unwrap();
    let text = saved(&dir, "bruno.json");
    assert!(text.contains(proxy), "{text}");
    assert!(text.ends_with("\"requestSettings\": {\n    \"http\": {\n      \"httpVersion\": \"http1\"\n    }\n  }\n}\n"));
}

/// Bruno's port input is type="number" and stores `Number(value)`; "1e3"
/// is a valid entry that Bruno saves as 1000. The native writer keeps the
/// raw text, which its network layer then refuses as a port.
#[test]
fn json_port_is_saved_as_the_number_bruno_stores() {
    assert_eq!(proxy_port_error("1e3"), None);
    let dir = collection("bruno.json", "{\"version\":\"1\"}");
    let mut file = ConfigFile::open(dir.path()).unwrap();
    file.config.proxy.mode = ProxyMode::Custom;
    file.config.proxy.hostname = "p".into();
    file.config.proxy.port = "1e3".into();
    file.save().unwrap();
    let value: Value = serde_json::from_str(&saved(&dir, "bruno.json")).unwrap();
    assert_eq!(value["proxy"]["config"]["port"], 1000);
}

#[test]
fn proxy_port_messages_match_brunos_number_checks() {
    let cases = [
        ("", None),
        ("  ", None),
        ("1", None),
        ("65535", None),
        (" 8080 ", None),
        ("abc", Some("Port must be a valid number")),
        ("80a", Some("Port must be a valid number")),
        ("0", Some("Port must be between 1 and 65535")),
        ("65536", Some("Port must be between 1 and 65535")),
        ("-1", Some("Port must be between 1 and 65535")),
    ];
    for (port, error) in cases {
        assert_eq!(proxy_port_error(port), error, "{port:?}");
    }
    assert_eq!(proxy_length_error("Hostname", &"a".repeat(1024)), None);
    assert_eq!(
        proxy_length_error("Bypass proxy", &"a".repeat(1025)).as_deref(),
        Some("Bypass proxy must be less than 1024 characters")
    );
}

#[test]
fn cert_form_errors_match_brunos_schema_fields() {
    let mut cert = Cert {
        domain: "   ".into(),
        ..Default::default()
    };
    assert_eq!(
        cert_errors(&cert),
        [
            ("domain", "Domain is required"),
            ("certFilePath", "certFilePath is a required field"),
            ("keyFilePath", "keyFilePath is a required field"),
        ]
    );
    cert.pfx = true;
    cert.domain = "example.org".into();
    // A PFX certificate needs only its file; cert/key paths are not checked.
    assert_eq!(
        cert_errors(&cert),
        [("pfxFilePath", "pfxFilePath is a required field")]
    );
    cert.pfx_file = "a.pfx".into();
    assert!(cert_errors(&cert).is_empty());
}

/// OpenCollection writer (stringifyCollection): presets under
/// extensions.bruno.presets.request.{type,url}, proxy with a numeric port,
/// pem/pkcs12 certs without an empty passphrase, HTTP versions under
/// request.settings. Comments and unrelated nodes stay.
#[test]
fn yaml_writes_every_section_in_opencollection_shape() {
    let input = "opencollection: 1.0.0\n# top comment\ninfo:\n  name: Shop # keep\nrequest:\n  headers:\n    - name: x-app\n      value: shop\nextensions:\n  bruno:\n    ignore:\n      - node_modules\n";
    let dir = collection("opencollection.yml", input);
    let mut file = ConfigFile::open(dir.path()).unwrap();
    assert_eq!(
        file.config,
        Config {
            ignore: vec!["node_modules".into()],
            ..Config::default()
        }
    );
    file.config.version = "2.1".into();
    file.config.presets = Presets {
        request_type: "graphql".into(),
        request_url: "https://x/graphql".into(),
        default_environment: "Prod".into(),
    };
    file.config.proxy = Proxy {
        mode: ProxyMode::Off,
        hostname: "proxy.local".into(),
        port: "3128".into(),
        bypass: "localhost,*.corp".into(),
        ..Proxy::default()
    };
    file.config.certs = vec![
        Cert {
            domain: "a.example".into(),
            cert_file: "certs/a.pem".into(),
            key_file: "certs/a.key".into(),
            ..Default::default()
        },
        Cert {
            domain: "b.example".into(),
            pfx: true,
            pfx_file: "certs/b.p12".into(),
            passphrase: "{{process.env.B}}".into(),
            enabled: false,
            ..Default::default()
        },
    ];
    file.config.http_version = "http2".into();
    file.config.graphql_version = "http1".into();
    file.save().unwrap();
    let text = saved(&dir, "opencollection.yml");
    assert!(
        text.starts_with("opencollection: 1.0.0\n# top comment\ninfo:\n  name: Shop # keep\n"),
        "{text}"
    );
    let doc = yaml(&text);
    assert_eq!(doc["info"]["version"], "2.1");
    assert_eq!(doc["request"]["headers"][0]["name"], "x-app");
    assert_eq!(doc["request"]["settings"]["http"]["httpVersion"], "http2");
    assert_eq!(
        doc["request"]["settings"]["graphql"]["httpVersion"],
        "http1"
    );
    let presets = &doc["extensions"]["bruno"]["presets"];
    assert_eq!(presets["request"]["type"], "graphql");
    assert_eq!(presets["request"]["url"], "https://x/graphql");
    assert_eq!(presets["defaultEnvironment"], "Prod");
    assert_eq!(doc["extensions"]["bruno"]["ignore"][0], "node_modules");
    let proxy = &doc["config"]["proxy"];
    assert_eq!(proxy["inherit"], false);
    assert_eq!(proxy["disabled"], true);
    assert_eq!(proxy["config"]["port"], 3128);
    assert_eq!(proxy["config"]["bypassProxy"], "localhost,*.corp");
    let certs = &doc["config"]["clientCertificates"];
    assert_eq!(certs[0]["type"], "pem");
    assert_eq!(certs[0]["certificateFilePath"], "certs/a.pem");
    assert_eq!(certs[0]["privateKeyFilePath"], "certs/a.key");
    assert!(certs[0].get("passphrase").is_none());
    assert!(certs[0].get("disabled").is_none());
    assert_eq!(certs[1]["type"], "pkcs12");
    assert_eq!(certs[1]["pkcs12FilePath"], "certs/b.p12");
    assert_eq!(certs[1]["passphrase"], "{{process.env.B}}");
    assert_eq!(certs[1]["disabled"], true);
    assert_eq!(read(dir.path()).unwrap(), file.config);

    // Back to defaults: every node Bruno writes only when set goes away.
    file.config = Config {
        version: "2.1".into(),
        ignore: file.config.ignore.clone(),
        ..Config::default()
    };
    file.save().unwrap();
    let doc = yaml(&saved(&dir, "opencollection.yml"));
    assert!(doc["request"].get("settings").is_none());
    assert!(doc["config"].get("clientCertificates").is_none());
    assert_eq!(doc["request"]["headers"][0]["value"], "shop");
}

/// Bruno writes `extensions.bruno.presets` only when a preset is set; a
/// cleared preset leaves `presets: {}` behind in the native writer.
#[test]
fn yaml_cleared_presets_leave_no_empty_node() {
    let dir = collection(
        "opencollection.yml",
        "info:\n  name: Y\nextensions:\n  bruno:\n    presets:\n      request:\n        type: graphql\n",
    );
    let mut file = ConfigFile::open(dir.path()).unwrap();
    file.config.presets = Presets::default();
    file.save().unwrap();
    let text = saved(&dir, "opencollection.yml");
    assert!(
        yaml(&text)["extensions"]["bruno"].get("presets").is_none(),
        "{text}"
    );
}

/// OpenCollection import paths are on unless `disabled: true`
/// (parseCollection: `enabled: importPath.disabled !== true`).
#[test]
fn yaml_import_paths_default_to_enabled() {
    let dir = collection(
        "opencollection.yml",
        "info:\n  name: G\nconfig:\n  protobuf:\n    importPaths:\n      - path: a\n      - path: b\n        disabled: true\n      - path: c\n        disabled: false\n",
    );
    let config = read(dir.path()).unwrap();
    let enabled: Vec<_> = config
        .protobuf
        .import_paths
        .iter()
        .map(|p| (p.path.as_str(), p.enabled))
        .collect();
    assert_eq!(enabled, [("a", true), ("b", false), ("c", true)]);
    assert_eq!(
        config.protobuf.include_dirs(dir.path()),
        [dir.path().join("a"), dir.path().join("c")]
    );
}

#[test]
fn version_for_picks_http_or_graphql_slot() {
    let config = Config {
        http_version: "http1".into(),
        graphql_version: "http2".into(),
        ..Config::default()
    };
    assert_eq!(config.version_for(false), bruno_http::HttpVersion::Http1);
    assert_eq!(config.version_for(true), bruno_http::HttpVersion::Http2);
    // Inherit resolves like Bruno with its default app preference.
    let inherit = Config::default();
    assert_eq!(inherit.version_for(true), bruno_http::HttpVersion::Http1);
    assert_eq!(inherit.version_for(false), bruno_http::HttpVersion::Http1);
    let auto = Config {
        http_version: "auto".into(),
        ..Config::default()
    };
    assert_eq!(auto.version_for(false), bruno_http::HttpVersion::Auto);
}

#[test]
fn new_request_preset_reads_type_and_url() {
    let dir = collection(
        "bruno.json",
        r#"{"version":"1","presets":{"requestType":"graphql","requestUrl":"{{base}}/gql"}}"#,
    );
    assert_eq!(
        new_request_preset(dir.path()),
        ("graphql".to_owned(), "{{base}}/gql".to_owned())
    );
    let yml = collection(
        "opencollection.yml",
        "info:\n  name: Y\nextensions:\n  bruno:\n    presets:\n      request:\n        type: ws\n        url: wss://x\n",
    );
    assert_eq!(
        new_request_preset(yml.path()),
        ("ws".to_owned(), "wss://x".to_owned())
    );
    let broken = collection("bruno.json", "{not json");
    assert_eq!(new_request_preset(broken.path()), Default::default());
}

#[test]
fn broken_files_are_errors_and_are_never_overwritten() {
    // Not UTF-8.
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("bruno.json"), b"{\"name\":\"\xff\xfe\"}").unwrap();
    assert!(ConfigFile::open(dir.path()).is_err());
    // Not an object.
    let dir = collection("bruno.json", "[1,2]");
    assert!(ConfigFile::open(dir.path()).is_err());
    // Invalid JSON.
    let dir = collection("bruno.json", "{\"version\":");
    assert!(read(dir.path()).is_err());
    // A YAML document that is not a mapping reads as defaults but refuses to save.
    let dir = collection("opencollection.yml", "- a\n- b\n");
    let mut file = ConfigFile::open(dir.path()).unwrap();
    file.config.version = "1".into();
    assert!(file.save().is_err());
    assert_eq!(saved(&dir, "opencollection.yml"), "- a\n- b\n");
    // Wrongly typed nodes are read as defaults, not a panic.
    let dir = collection(
        "bruno.json",
        r#"{"presets":5,"proxy":"x","clientCertificates":{"certs":[1,"a",null,{"domain":3}]},"protobuf":{"protoFiles":[{"path":7},{"path":"ok.proto"}],"importPaths":"x"},"requestSettings":[]}"#,
    );
    let config = read(dir.path()).unwrap();
    assert_eq!(config.presets, Presets::default());
    assert_eq!(config.proxy.mode, ProxyMode::Inherit);
    assert_eq!(config.certs.len(), 1);
    assert_eq!(config.certs[0].domain, "3");
    assert_eq!(config.protobuf.proto_files, ["ok.proto"]);
    assert!(config.protobuf.import_paths.is_empty());
}

#[test]
fn large_bruno_json_round_trips() {
    let ignore: Vec<String> = (0..50_000).map(|i| format!("dir-{i}")).collect();
    let text = serde_json::to_string_pretty(&json!({"version": "1", "ignore": ignore})).unwrap();
    let dir = collection("bruno.json", &text);
    let mut file = ConfigFile::open(dir.path()).unwrap();
    file.config.version = "9".into();
    file.save().unwrap();
    let value: Value = serde_json::from_str(&saved(&dir, "bruno.json")).unwrap();
    assert_eq!(value["ignore"].as_array().unwrap().len(), 50_000);
    assert_eq!(value["collectionVersion"], "9");
}

/// Proto and import paths may leave the collection, as Bruno allows; names
/// and existence checks must not panic on odd paths.
#[test]
fn odd_protobuf_paths_do_not_panic() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("c");
    fs::create_dir_all(&root).unwrap();
    fs::write(dir.path().join("outside.proto"), "").unwrap();
    assert!(proto_file_exists(&root, "../outside.proto"));
    for path in [
        "",
        ".",
        "..",
        "../../../../../../..",
        "/",
        "a/../../..",
        "\\x\\y.proto",
    ] {
        let _ = resolved_name(&root, path);
        let _ = proto_file_exists(&root, path);
        let _ = import_path_exists(&root, path);
    }
    assert_eq!(base_name("certs\\win\\a.pem"), "a.pem");
    assert_eq!(base_name("a.pem"), "a.pem");
    assert_eq!(base_name(""), "");
}

/// A protobuf edit must not drop a file Bruno would keep: an import path
/// listed twice in the file keeps both rows' unknown keys.
#[test]
fn protobuf_duplicate_rows_keep_their_own_objects() {
    let dir = collection(
        "bruno.json",
        r#"{"protobuf":{"protoFiles":[{"path":"a.proto","type":"file","n":1},{"path":"a.proto","type":"file","n":2}],"importPaths":[]}}"#,
    );
    let mut file = ConfigFile::open(dir.path()).unwrap();
    assert_eq!(file.config.protobuf.proto_files, ["a.proto", "a.proto"]);
    file.config.protobuf.add_import_path("p".into());
    file.save().unwrap();
    let value: Value = serde_json::from_str(&saved(&dir, "bruno.json")).unwrap();
    assert_eq!(value["protobuf"]["protoFiles"][0]["n"], 1);
    assert_eq!(value["protobuf"]["protoFiles"][1]["n"], 2);
}

/// Certificate rows of a type the page does not edit survive a save in
/// their places.
#[test]
fn yaml_unknown_certificate_rows_are_kept() {
    let dir = collection(
        "opencollection.yml",
        "info:\n  name: Y\nconfig:\n  clientCertificates:\n    - domain: a.org\n      type: pem\n      certificateFilePath: a.pem\n      privateKeyFilePath: a.key\n    - domain: hsm.org\n      type: pkcs11\n      slot: 3\n",
    );
    let mut file = ConfigFile::open(dir.path()).unwrap();
    assert_eq!(file.config.certs.len(), 1);
    file.config.certs[0].domain = "b.org".into();
    file.save().unwrap();
    let doc = yaml(&saved(&dir, "opencollection.yml"));
    let certs = doc["config"]["clientCertificates"].as_sequence().unwrap();
    assert_eq!(certs.len(), 2);
    assert_eq!(certs[0]["domain"], "b.org");
    assert_eq!(certs[1]["type"], "pkcs11");
    assert_eq!(certs[1]["slot"], 3);
    file.config.certs.clear();
    file.save().unwrap();
    let doc = yaml(&saved(&dir, "opencollection.yml"));
    let certs = doc["config"]["clientCertificates"].as_sequence().unwrap();
    assert_eq!(certs.len(), 1);
    assert_eq!(certs[0]["type"], "pkcs11");
}

/// A file reached through a symlinked collection path is still stored
/// relative to the collection; files outside it are flagged.
#[cfg(unix)]
#[test]
fn relative_paths_resolve_symlinks_and_flag_outside_files() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real");
    std::fs::create_dir_all(real.join("certs")).unwrap();
    std::fs::write(real.join("certs/c.pem"), "").unwrap();
    std::fs::write(dir.path().join("outside.key"), "").unwrap();
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    assert_eq!(
        relative_path(&link, &real.join("certs/c.pem")),
        "certs/c.pem"
    );
    assert!(!outside_collection(&link, "certs/c.pem"));
    assert!(outside_collection(&link, "../outside.key"));
    assert!(outside_collection(&link, "../missing.key"));
    assert!(!outside_collection(&link, "{{process.env.KEY}}"));
    assert!(!outside_collection(&link, ""));
}

/// Debug output of the settings never shows a literal secret.
#[test]
fn debug_output_redacts_secrets() {
    let config = Config {
        proxy: Proxy {
            password: "hunter2".into(),
            ..Proxy::default()
        },
        certs: vec![Cert {
            passphrase: "s3cret".into(),
            ..Cert::default()
        }],
        ..Config::default()
    };
    let text = format!("{config:?}");
    assert!(
        !text.contains("hunter2") && !text.contains("s3cret"),
        "{text}"
    );
    assert!(text.contains("<redacted>"));
}
