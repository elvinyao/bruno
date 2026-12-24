//! B15d: New Request › gRPC and WebSocket create files in the collection.
use crate::fsops::{create_request, RequestKind};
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

#[test]
fn grpc_and_websocket_requests_are_created_as_their_own_files() {
    for yml in [false, true] {
        let (_tmp, root) = collection(yml);
        let ext = if yml { "yml" } else { "bru" };
        let http =
            create_request(&root, &root, "First", "First", RequestKind::Http, "GET", "").unwrap();
        assert!(http.ends_with(format!("First.{ext}")));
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
        let text = fs::read_to_string(&grpc).unwrap();
        if yml {
            assert!(text.contains("type: grpc"), "{text}");
            assert!(text.contains("seq: 2"), "{text}");
        } else {
            assert!(text.contains("type: grpc"), "{text}");
            assert!(text.contains("seq: 2"), "{text}");
            assert!(text.contains("auth: inherit"), "{text}");
        }
        assert!(text.contains("grpc://localhost:50051"), "{text}");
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
        let text = fs::read_to_string(&ws).unwrap();
        assert!(text.contains("ws://localhost:1/live"), "{text}");
        assert!(text.contains("seq: 3"), "{text}");
        // A taken name is numbered, never replaced.
        let again = create_request(
            &root,
            &root,
            "Live",
            "Live",
            RequestKind::WebSocket,
            "GET",
            "",
        )
        .unwrap();
        assert!(
            again.ends_with(format!("Live 1.{ext}")),
            "{}",
            again.display()
        );
        // The scan sees both as requests of their protocol.
        let tree = crate::workspace::Tree::scan(&root).unwrap();
        let methods: Vec<&str> = tree.rows.iter().map(|r| r.method.as_str()).collect();
        assert_eq!(methods, vec!["GET", "GRPC", "WS", "WS"]);
    }
}

#[test]
fn protocol_requests_check_the_name_like_http() {
    let (_tmp, root) = collection(false);
    assert!(create_request(&root, &root, "", "", RequestKind::Grpc, "GET", "").is_err());
    assert!(create_request(&root, &root, "A", "a/b", RequestKind::WebSocket, "GET", "").is_err());
}

/// Names and URLs that YAML would misread are quoted in a new .yml, and an
/// empty URL in .bru falls back to the general writer; all reopen intact.
#[test]
fn new_protocol_files_quote_and_reopen_odd_values() {
    for yml in [false, true] {
        let (_tmp, root) = collection(yml);
        for (i, (name, url)) in [("true", "ws://h:1/a #b"), ("a: b", ""), ("'q'", "{{host}}")]
            .into_iter()
            .enumerate()
        {
            let file = format!("f{i}");
            let grpc =
                create_request(&root, &root, name, &file, RequestKind::Grpc, "GET", url).unwrap();
            let doc = crate::grpc::open_document_for_tests(&grpc);
            assert_eq!((doc.0.as_str(), doc.1.as_str()), (name, url), "yml={yml}");
            let file = format!("w{i}");
            let ws = create_request(
                &root,
                &root,
                name,
                &file,
                RequestKind::WebSocket,
                "GET",
                url,
            )
            .unwrap();
            let doc = crate::ws::open_document_for_tests(&ws);
            assert_eq!((doc.0.as_str(), doc.1.as_str()), (name, url), "yml={yml}");
        }
    }
}

/// `URLSearchParams.set`: the first key keeps its place, repeats go.
#[test]
fn search_params_set_replaces_in_place() {
    let mut url = url::Url::parse("ws://h/x?a=1&k=old&b=2&k=again").unwrap();
    crate::query::search_params_set(&mut url, "k", "new");
    assert_eq!(url.as_str(), "ws://h/x?a=1&k=new&b=2");
    crate::query::search_params_set(&mut url, "z", "t k");
    assert_eq!(url.as_str(), "ws://h/x?a=1&k=new&b=2&z=t+k");
}
