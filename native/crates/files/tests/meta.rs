use bruno_files::{set_meta, Document, Request};
use std::path::Path;

#[test]
fn bru_meta_updates_name_and_sequence_in_place() {
    let text =
        "meta {\n  name: Old\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://example.com\n}\n";
    let out = set_meta(Path::new("a.bru"), text, Some("New name"), Some(7)).unwrap();
    assert_eq!(
        out,
        "meta {\n  name: New name\n  type: http\n  seq: 7\n}\n\nget {\n  url: https://example.com\n}\n"
    );
    let only_seq = set_meta(Path::new("a.bru"), text, None, Some(3)).unwrap();
    assert!(only_seq.contains("name: Old") && only_seq.contains("seq: 3"));
}

#[test]
fn bru_meta_is_added_when_missing() {
    let folder = "auth {\n  mode: inherit\n}\n";
    let out = set_meta(Path::new("folder.bru"), folder, Some("Users"), Some(2)).unwrap();
    assert_eq!(
        out,
        "meta {\n  name: Users\n  seq: 2\n}\n\nauth {\n  mode: inherit\n}\n"
    );
    let empty = set_meta(Path::new("folder.bru"), "", Some("X"), None).unwrap();
    assert_eq!(empty, "meta {\n  name: X\n}\n");
    let crlf = "meta {\r\n  name: A\r\n}\r\n";
    assert_eq!(
        set_meta(Path::new("a.bru"), crlf, Some("B"), Some(1)).unwrap(),
        "meta {\r\n  name: B\r\n  seq: 1\r\n}\r\n"
    );
}

#[test]
fn yaml_meta_preserves_comments_and_quotes_names() {
    let text =
        "# keep\ninfo:\n  name: Old\n  type: http\n  seq: 1\n\nhttp:\n  method: GET\n  url: ''\n";
    let out = set_meta(Path::new("a.yml"), text, Some("Users: create"), Some(4)).unwrap();
    assert!(out.starts_with("# keep\n"), "{out}");
    let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&out).unwrap();
    assert_eq!(value["info"]["name"].as_str(), Some("Users: create"));
    assert_eq!(value["info"]["seq"].as_u64(), Some(4));
    assert_eq!(value["http"]["method"].as_str(), Some("GET"));
    let folder = "info:\n  name: F\n  type: folder\n";
    let out = set_meta(Path::new("folder.yml"), folder, None, Some(2)).unwrap();
    let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&out).unwrap();
    assert_eq!(value["info"]["seq"].as_u64(), Some(2));
    assert_eq!(value["info"]["name"].as_str(), Some("F"));
}

#[test]
fn multiline_names_are_rejected() {
    assert!(set_meta(Path::new("a.bru"), "meta {\n}\n", Some("a\nb"), None).is_err());
}

#[test]
fn create_in_sequence_and_trace_connect_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    for (file, method) in [
        ("t.bru", "TRACE"),
        ("c.yml", "CONNECT"),
        ("p.bru", "CONNECT"),
    ] {
        let path = dir.path().join(file);
        let request = Request {
            name: "Probe".into(),
            method: method.into(),
            url: "https://example.com".into(),
            ..Default::default()
        };
        Document::create_in_sequence(&path, request, 5).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("seq: 5"), "{text}");
        let doc = Document::open(&path).unwrap();
        assert_eq!(doc.request.method, method);
        assert_eq!(doc.request.name, "Probe");
        assert!(Document::create(&path, Request::default()).is_err());
    }
}
