//! QA tests for batch B1: `set_meta` and `Document::create_in_sequence`,
//! plus TRACE / CONNECT round trips through create, open, edit and save.
use bruno_files::{set_meta, Document, Request};
use std::{fs, path::Path};

const METHODS: [&str; 9] = [
    "GET", "POST", "PUT", "DELETE", "PATCH", "OPTIONS", "HEAD", "TRACE", "CONNECT",
];

fn reopen_name(file: &str, text: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(file);
    fs::write(&path, text).unwrap();
    Document::open(&path).unwrap().request.name
}

#[test]
fn every_method_round_trips_in_both_formats() {
    let dir = tempfile::tempdir().unwrap();
    for ext in ["bru", "yml", "yaml"] {
        for (i, method) in METHODS.iter().enumerate() {
            let path = dir.path().join(format!("{method}.{ext}"));
            let request = Request {
                name: format!("{method} probe"),
                method: (*method).into(),
                url: "https://example.com/{{id}}".into(),
                ..Default::default()
            };
            Document::create_in_sequence(&path, request, i + 1).unwrap();
            let doc = Document::open(&path).unwrap();
            assert_eq!(doc.request.method, *method, "{ext}");
            assert_eq!(doc.request.url, "https://example.com/{{id}}");
            let text = fs::read_to_string(&path).unwrap();
            assert!(text.contains(&format!("seq: {}", i + 1)), "{text}");
            if ext == "bru" {
                // Bru stores the method as the lower-case block name.
                assert!(
                    text.contains(&format!("\n{} {{", method.to_lowercase())),
                    "{text}"
                );
            }
        }
    }
}

#[test]
fn switching_to_trace_and_connect_and_back_keeps_the_request() {
    let dir = tempfile::tempdir().unwrap();
    for ext in ["bru", "yml"] {
        let path = dir.path().join(format!("switch.{ext}"));
        let request = Request {
            name: "Switch".into(),
            method: "POST".into(),
            url: "https://example.com".into(),
            body_type: "json".into(),
            body: "{\"a\": 1}".into(),
            ..Default::default()
        };
        Document::create_in_sequence(&path, request, 3).unwrap();
        for method in ["TRACE", "CONNECT", "GET", "TRACE"] {
            let mut doc = Document::open(&path).unwrap();
            doc.request.method = method.into();
            doc.save().unwrap();
            let doc = Document::open(&path).unwrap();
            assert_eq!(doc.request.method, method, "{ext}");
            assert_eq!(doc.request.url, "https://example.com");
            assert_eq!(doc.request.body_type, "json", "{ext} {method}");
            assert_eq!(doc.request.body, "{\"a\": 1}", "{ext} {method}");
            assert!(fs::read_to_string(&path).unwrap().contains("seq: 3"));
        }
    }
}

#[test]
fn lower_case_trace_from_other_writers_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let bru = dir.path().join("t.bru");
    fs::write(
        &bru,
        "meta {\n  name: T\n  type: http\n  seq: 1\n}\n\ntrace {\n  url: https://x\n  body: none\n  auth: none\n}\n",
    )
    .unwrap();
    assert_eq!(Document::open(&bru).unwrap().request.method, "TRACE");
    let yml = dir.path().join("c.yml");
    fs::write(
        &yml,
        "info:\n  name: C\n  type: http\n  seq: 1\nhttp:\n  method: connect\n  url: https://x\n",
    )
    .unwrap();
    assert_eq!(Document::open(&yml).unwrap().request.method, "CONNECT");
}

#[test]
fn create_in_sequence_never_replaces_and_writes_seq() {
    let dir = tempfile::tempdir().unwrap();
    for ext in ["bru", "yml"] {
        let path = dir.path().join(format!("s.{ext}"));
        Document::create_in_sequence(&path, Request::default(), 42).unwrap();
        let before = fs::read_to_string(&path).unwrap();
        assert!(before.contains("seq: 42"));
        assert!(Document::create_in_sequence(&path, Request::default(), 1).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        // create() keeps the old default of 1.
        let plain = dir.path().join(format!("p.{ext}"));
        Document::create(&plain, Request::default()).unwrap();
        assert!(fs::read_to_string(&plain).unwrap().contains("seq: 1"));
    }
    assert!(
        Document::create_in_sequence(&dir.path().join("x.json"), Request::default(), 1).is_err()
    );
}

#[test]
fn bru_set_meta_round_trips_special_names() {
    let text = "meta {\n  name: Old\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://x\n}\n";
    for name in [
        "a: b",
        "{braces}",
        "x }",
        "#hash",
        "~tilde",
        "名前：テスト",
        "用户 列表",
        "😀",
        "'''x",
    ] {
        match set_meta(Path::new("a.bru"), text, Some(name), None) {
            Ok(out) => assert_eq!(reopen_name("a.bru", &out), name, "{out}"),
            // Values Bru cannot store are refused, never written wrongly.
            Err(_) => assert!(name.starts_with("'''"), "{name:?} refused"),
        }
    }
    assert!(set_meta(Path::new("a.bru"), text, Some("a\rb"), None).is_err());
}

#[test]
fn bru_set_meta_changes_only_meta_lines() {
    let text = "meta {\n  name: Old\n  type: http\n  seq: 1\n}\n\npost {\n  url: https://x\n  body: json\n  auth: none\n}\n\nbody:json {\n  {\n    \"name\": \"Old\",\n    \"seq\": 1\n  }\n}\n\nscript:pre-request {\n  // name: Old\n}\n";
    let out = set_meta(Path::new("a.bru"), text, Some("New"), Some(9)).unwrap();
    let changed: Vec<_> = text
        .lines()
        .zip(out.lines())
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(
        changed,
        [("  name: Old", "  name: New"), ("  seq: 1", "  seq: 9")]
    );
    assert_eq!(text.lines().count(), out.lines().count());
    // No change at all returns the input unchanged.
    assert_eq!(
        set_meta(Path::new("a.bru"), text, Some("Old"), Some(1)).unwrap(),
        text
    );
    assert_eq!(
        set_meta(Path::new("a.bru"), text, None, None).unwrap(),
        text
    );
}

#[test]
fn bru_set_meta_adds_missing_keys() {
    let no_seq = "meta {\n  name: Old\n  type: http\n}\n\nget {\n  url: https://x\n}\n";
    let out = set_meta(Path::new("a.bru"), no_seq, None, Some(4)).unwrap();
    assert!(out.contains("seq: 4"), "{out}");
    assert!(out.contains("name: Old") && out.contains("type: http"));
    let doc_dir = tempfile::tempdir().unwrap();
    let path = doc_dir.path().join("a.bru");
    fs::write(&path, &out).unwrap();
    assert_eq!(Document::open(&path).unwrap().request.url, "https://x");
    // A file without a trailing newline gets meta on its own line.
    let bare = "auth {\n  mode: inherit\n}";
    let out = set_meta(Path::new("folder.bru"), bare, Some("F"), None).unwrap();
    assert!(out.starts_with("meta {\n  name: F\n}\n"), "{out:?}");
    assert!(out.ends_with("auth {\n  mode: inherit\n}"), "{out:?}");
}

#[test]
fn set_meta_keeps_byte_order_mark() {
    let text = "\u{feff}meta {\n  name: A\n}\n";
    let out = set_meta(Path::new("a.bru"), text, Some("B"), None).unwrap();
    assert_eq!(out, "\u{feff}meta {\n  name: B\n}\n");
    let yaml = "\u{feff}info:\n  name: A\n";
    let out = set_meta(Path::new("a.yml"), yaml, Some("B"), None).unwrap();
    assert!(out.starts_with('\u{feff}'));
    let value: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(out.trim_start_matches('\u{feff}')).unwrap();
    assert_eq!(value["info"]["name"].as_str(), Some("B"));
}

#[test]
fn yaml_set_meta_round_trips_special_names() {
    let text =
        "info:\n  name: Old\n  type: http\n  seq: 1\n\nhttp:\n  method: TRACE\n  url: https://x\n";
    for name in [
        "a: b",
        "#hash",
        "- dash",
        "yes",
        "null",
        "123",
        "'single'",
        "\"double\"",
        "名前：テスト",
        "😀 emoji",
        "[x]",
        "{x}",
        "&anchor",
        "*alias",
        " leading space",
        "trailing space ",
    ] {
        let out = set_meta(Path::new("a.yml"), text, Some(name), None).unwrap();
        assert_eq!(reopen_name("a.yml", &out), name, "{out}");
        let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&out).unwrap();
        assert_eq!(value["http"]["method"].as_str(), Some("TRACE"));
        assert_eq!(value["info"]["seq"].as_u64(), Some(1));
    }
}

#[test]
fn yaml_set_meta_creates_or_rejects_info() {
    let no_info = "http:\n  method: GET\n  url: ''\n";
    let out = set_meta(Path::new("a.yml"), no_info, Some("N"), Some(2)).unwrap();
    let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&out).unwrap();
    assert_eq!(value["info"]["name"].as_str(), Some("N"));
    assert_eq!(value["info"]["seq"].as_u64(), Some(2));
    assert_eq!(value["http"]["method"].as_str(), Some("GET"));
    let null_info = "info:\nhttp:\n  method: GET\n";
    let out = set_meta(Path::new("a.yml"), null_info, Some("N"), None).unwrap();
    let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&out).unwrap();
    assert_eq!(value["info"]["name"].as_str(), Some("N"));
    assert!(set_meta(Path::new("a.yml"), "info: text\n", Some("N"), None).is_err());
    assert!(set_meta(Path::new("a.yml"), "- a\n- b\n", Some("N"), None).is_err());
    assert!(set_meta(Path::new("a.yml"), "", Some("N"), None).is_err());
    assert!(set_meta(Path::new("a.json"), "{}", Some("N"), None).is_err());
}

#[test]
fn yaml_set_meta_preserves_layout_outside_info() {
    let text = "# head\ninfo:\n  name: Old # trailing\n  type: http\n  seq: 1\n  tags:\n    - smoke\n\nhttp:\n  method: GET # verb\n  url: https://x\n  headers:\n    - name: A\n      value: b\n";
    let out = set_meta(Path::new("a.yml"), text, Some("New"), Some(5)).unwrap();
    assert!(out.starts_with("# head\n"), "{out}");
    assert!(out.contains("method: GET # verb"), "{out}");
    assert!(out.contains("    - name: A\n      value: b\n"), "{out}");
    let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&out).unwrap();
    assert_eq!(value["info"]["tags"][0].as_str(), Some("smoke"));
    assert_eq!(value["info"]["name"].as_str(), Some("New"));
    assert_eq!(value["info"]["seq"].as_u64(), Some(5));
    // Unchanged input comes back byte for byte.
    assert_eq!(
        set_meta(Path::new("a.yml"), text, Some("Old"), Some(1)).unwrap(),
        text
    );
    // CRLF files keep CRLF.
    let crlf = "info:\r\n  name: Old\r\n  seq: 1\r\nhttp:\r\n  method: GET\r\n";
    let out = set_meta(Path::new("a.yml"), crlf, Some("New"), None).unwrap();
    assert!(!out.replace("\r\n", "").contains('\n'), "{out:?}");
}
