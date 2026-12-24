//! QA B15d: new gRPC / WebSocket files against bruno-filestore's output,
//! table reorder persistence, and Ctrl/Cmd+click links (`setupLinkAware`).
use crate::fsops::{create_request, RequestKind};
use bruno_files::{Document, Field};
use std::fs;
use std::path::PathBuf;

fn collection(yml: bool) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    if yml {
        fs::write(
            tmp.path().join("opencollection.yml"),
            "opencollection: 1.0.0\ninfo:\n  name: API\n",
        )
        .unwrap();
    } else {
        fs::write(
            tmp.path().join("bruno.json"),
            r#"{"version":"1","name":"API","type":"collection"}"#,
        )
        .unwrap();
    }
    let root = tmp.path().canonicalize().unwrap();
    (tmp, root)
}

/// An HTTP request first, so the new gRPC request is seq 2 and the
/// WebSocket request seq 3, as in Bruno (`items.length + 1`).
fn created(yml: bool) -> (tempfile::TempDir, String, String) {
    let (tmp, root) = collection(yml);
    create_request(&root, &root, "First", "First", RequestKind::Http, "GET", "").unwrap();
    let grpc = create_request(
        &root,
        &root,
        "Greeter",
        "Greeter",
        RequestKind::Grpc,
        "GET",
        "grpc://localhost:50051",
    )
    .unwrap();
    let ws = create_request(
        &root,
        &root,
        "Live",
        "Live",
        RequestKind::WebSocket,
        "GET",
        "ws://localhost:1/live",
    )
    .unwrap();
    (
        tmp,
        fs::read_to_string(grpc).unwrap(),
        fs::read_to_string(ws).unwrap(),
    )
}

// bruno-lang `jsonToBru` of the item `newGrpcRequest` builds, run with node.
const JS_GRPC_BRU: &str = "meta {\n  name: Greeter\n  type: grpc\n  seq: 2\n}\n\ngrpc {\n  url: grpc://localhost:50051\n  body: grpc\n  auth: inherit\n}\n\nbody:grpc {\n  name: message 1\n  content: '''\n    {}\n  '''\n}\n";
// bruno-lang `jsonToBru` of the item `newWsRequest` builds, run with node.
const JS_WS_BRU: &str = "meta {\n  name: Live\n  type: ws\n  seq: 3\n}\n\nws {\n  url: ws://localhost:1/live\n  body: ws\n  auth: inherit\n}\n\nbody:ws {\n  name: message 1\n  type: json\n  content: '''\n  \n  '''\n}\n";
// `stringifyGrpcRequest` + `stringifyYml` (yaml, indent 2, PLAIN strings).
const JS_GRPC_YML: &str = "info:\n  name: Greeter\n  type: grpc\n  seq: 2\n\ngrpc:\n  url: grpc://localhost:50051\n  method: \"\"\n  message:\n    - title: message 1\n      message: \"{}\"\n  auth: inherit\n";
// `stringifyWebsocketRequest` + `stringifyYml`; the item has no settings.
const JS_WS_YML: &str = "info:\n  name: Live\n  type: websocket\n  seq: 3\n\nwebsocket:\n  url: ws://localhost:1/live\n  message:\n    - title: message 1\n      selected: false\n      message:\n        type: json\n        data: \"\"\n  auth: inherit\n";

/// What matters of the new files in both formats: they reopen with the
/// name, URL, inherited auth and one message.
#[test]
fn new_protocol_files_reopen_with_brunos_fields() {
    for yml in [false, true] {
        let (_tmp, root) = collection(yml);
        let ext = if yml { "yml" } else { "bru" };
        let grpc = create_request(
            &root,
            &root,
            "Greeter",
            "Greeter",
            RequestKind::Grpc,
            "GET",
            "grpc://h:1",
        )
        .unwrap();
        let ws = create_request(
            &root,
            &root,
            "Live",
            "Live",
            RequestKind::WebSocket,
            "GET",
            "ws://h:1/live",
        )
        .unwrap();
        assert!(grpc.ends_with(format!("Greeter.{ext}")));
        let g = fs::read_to_string(&grpc).unwrap();
        let w = fs::read_to_string(&ws).unwrap();
        assert!(g.contains("auth: inherit"), "{g}");
        assert!(w.contains("auth: inherit"), "{w}");
        if yml {
            let g: serde_yaml_ng::Value = serde_yaml_ng::from_str(&g).unwrap();
            assert_eq!(g["info"]["name"].as_str(), Some("Greeter"));
            assert_eq!(g["info"]["seq"].as_u64(), Some(1));
            let w: serde_yaml_ng::Value = serde_yaml_ng::from_str(&w).unwrap();
            assert_eq!(w["info"]["type"].as_str(), Some("websocket"));
            assert_eq!(
                w["websocket"]["message"][0]["message"]["type"].as_str(),
                Some("json")
            );
        } else {
            assert!(g.contains("seq: 1\n"), "{g}");
            assert!(w.contains("seq: 2\n"), "{w}");
            assert!(g.contains("body:grpc {\n  name: message 1\n"), "{g}");
            assert!(
                w.contains("body:ws {\n  name: message 1\n  type: json\n"),
                "{w}"
            );
        }
    }
}

#[test]
fn new_grpc_bru_matches_bruno_bytes() {
    let (_tmp, grpc, _) = created(false);
    assert_eq!(grpc, JS_GRPC_BRU);
}

#[test]
fn new_ws_bru_matches_bruno_bytes() {
    let (_tmp, _, ws) = created(false);
    assert_eq!(ws, JS_WS_BRU);
}

#[test]
fn new_grpc_yml_matches_bruno_bytes() {
    let (_tmp, grpc, _) = created(true);
    assert_eq!(grpc, JS_GRPC_YML);
}

#[test]
fn new_ws_yml_matches_bruno_bytes() {
    let (_tmp, _, ws) = created(true);
    assert_eq!(ws, JS_WS_YML);
}

fn row(name: &str, enabled: bool) -> Field {
    Field {
        name: name.into(),
        value: format!("v-{name}"),
        enabled,
        ..Default::default()
    }
}

fn names(rows: &[Field]) -> Vec<&str> {
    rows.iter().map(|r| r.name.as_str()).collect()
}

/// A dragged Query / Headers order is what the file keeps, and the URL
/// follows the Query order (Bruno's `moveQueryParam`).
#[test]
fn reordered_rows_persist_in_both_formats() {
    for yml in [false, true] {
        let (_tmp, root) = collection(yml);
        let path = create_request(
            &root,
            &root,
            "Req",
            "Req",
            RequestKind::Http,
            "GET",
            "https://api.test/x?a=1&b=2&c=3",
        )
        .unwrap();
        let mut doc = Document::open(&path).unwrap();
        doc.request.params = vec![row("a", true), row("b", true), row("c", true)];
        doc.request.headers = vec![row("H1", true), row("H2", true), row("H3", true)];
        crate::query::from_table(&mut doc.request);
        doc.save().unwrap();

        let mut doc = Document::open(&path).unwrap();
        assert!(crate::editor::move_row(&mut doc.request.params, 2, 0));
        assert!(crate::editor::move_row(&mut doc.request.headers, 0, 2));
        crate::query::from_table(&mut doc.request);
        assert_eq!(doc.request.url, "https://api.test/x?c=v-c&a=v-a&b=v-b");
        doc.save().unwrap();

        let doc = Document::open(&path).unwrap();
        assert_eq!(names(&doc.request.params), ["c", "a", "b"], "yml={yml}");
        assert_eq!(names(&doc.request.headers), ["H2", "H3", "H1"], "yml={yml}");
        assert_eq!(doc.request.url, "https://api.test/x?c=v-c&a=v-a&b=v-b");
    }
}

/// A disabled row dragged above enabled ones keeps its place in .bru.
/// (bruno-lang writes enabled headers first, then `~` disabled ones, so in
/// Bruno such a row moves back down on save; Rust keeps the dragged order.)
#[test]
fn disabled_rows_keep_their_dragged_place() {
    let (_tmp, root) = collection(false);
    let path = create_request(&root, &root, "Req", "Req", RequestKind::Http, "GET", "").unwrap();
    let mut doc = Document::open(&path).unwrap();
    doc.request.headers = vec![row("on", true), row("off", false), row("on2", true)];
    assert!(crate::editor::move_row(&mut doc.request.headers, 1, 0));
    doc.save().unwrap();
    let doc = Document::open(&path).unwrap();
    let got: Vec<(&str, bool)> = doc
        .request
        .headers
        .iter()
        .map(|f| (f.name.as_str(), f.enabled))
        .collect();
    assert_eq!(got, [("off", false), ("on", true), ("on2", true)]);
}

fn link(text: &str, needle: &str) -> Option<String> {
    let at = text[..text.find(needle).unwrap()].chars().count();
    crate::codeedit::link_at(text, at)
}

/// Only http(s) links open on Ctrl/Cmd+click.
#[test]
fn ctrl_click_only_opens_http_links() {
    for text in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "ftp://files.test/a",
        "mailto:me@x.test",
        "data:text/html,hi",
        "ws://socket.test/live",
        "grpc://h:1/svc",
        "xhttps://a.test/",
        "http://",
        "https:/one-slash.test",
    ] {
        for i in 0..text.chars().count() {
            assert_eq!(crate::codeedit::link_at(text, i), None, "{text} at {i}");
        }
    }
    assert_eq!(
        link("see HTTPS://Docs.Test/a).", "HTTPS"),
        Some("HTTPS://Docs.Test/a".into())
    );
    assert_eq!(
        link("go (https://w.test/wiki/A_(b)) now", "https"),
        Some("https://w.test/wiki/A_(b)".into())
    );
}

/// A link next to a variable but not over it still opens.
#[test]
fn ctrl_click_links_beside_variables() {
    let text = "{{base}} https://docs.test/x {{next}}";
    assert_eq!(link(text, "https"), Some("https://docs.test/x".into()));
    assert_eq!(link(text, "base"), None);
    assert_eq!(link(text, "next"), None);
}

/// `markUrls` skips every link that overlaps a `{{variable}}`, so a URL
/// with an unresolved variable never opens.
#[test]
fn ctrl_click_never_opens_a_link_with_a_variable_in_its_path() {
    assert_eq!(link("https://api.test/users/{{id}}", "https"), None);
    assert_eq!(link("https://api.test/x?token={{token}}", "https"), None);
}

#[test]
fn ctrl_click_never_opens_a_link_with_a_variable_host() {
    assert_eq!(link("https://{{host}}/x", "https"), None);
}
