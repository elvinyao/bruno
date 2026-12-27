//! QA B13: gRPC method search, sample messages and grpcurl text checked
//! against Bruno's JS (`MethodDropdown` fast-fuzzy search,
//! `grpcMessageGenerator.js`, `GrpcClient.generateGrpcurlCommand`).
use super::sample::{grpcurl, message, Curl, Rng};
use super::*;
use std::time::Instant;

fn pool(source: &str) -> prost_reflect::DescriptorPool {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("qa.proto"), source).unwrap();
    protox::Compiler::new([dir.path()])
        .unwrap()
        .include_imports(true)
        .open_files(["qa.proto"])
        .unwrap()
        .descriptor_pool()
}

fn greeter_methods() -> Vec<Method> {
    let pool = pool(
        r#"syntax = "proto3";
package helloworld;
message M { string text = 1; }
service Greeter { rpc SayHello(M) returns (M); rpc SayGoodbye(M) returns (M); }
service Admin { rpc ListUsers(M) returns (stream M); rpc Hello(M) returns (M); }
"#,
    );
    pool.services()
        .flat_map(|s| s.methods().collect::<Vec<_>>())
        .map(Method::new)
        .collect()
}

fn paths(found: &[&Method]) -> Vec<String> {
    found.iter().map(|m| m.path.clone()).collect()
}

#[test]
fn qa_method_search_basic_matches() {
    let methods = greeter_methods();
    // Any case; the exact match ranks first. (B13 rework: fast-fuzzy's
    // Sellers score is `1 - edits / query length`, so the other methods,
    // whose paths hold `hello` three edits away, also pass its 0.6
    // threshold and follow, shortest path first.)
    let found = pickers::filter(&methods, "sayhello");
    assert_eq!(
        paths(&found),
        [
            "/helloworld.Greeter/SayHello",
            "/helloworld.Admin/Hello",
            "/helloworld.Admin/ListUsers",
            "/helloworld.Greeter/SayGoodbye"
        ]
    );
    // Every method whose path holds "hello" (package name included).
    assert_eq!(pickers::filter(&methods, "HELLO").len(), 4);
    assert_eq!(pickers::filter(&methods, "   ").len(), 4);
    assert!(pickers::filter(&methods, "zzzz").is_empty());
    // Garbage and non-ASCII queries do not panic.
    for query in ["界", "\u{0}", "İ", "/////", "ß", "\u{1F600}"] {
        let _ = pickers::filter(&methods, query);
    }
    let found = pickers::filter(&methods, "Greeter/SayHello");
    assert_eq!(paths(&found)[0], "/helloworld.Greeter/SayHello");
    let groups = pickers::group(&found);
    assert_eq!(groups[0].0, "helloworld.Greeter");
    assert_eq!(
        pickers::short_name("/helloworld.Greeter/SayHello"),
        "Greeter/SayHello"
    );
}

#[test]
fn qa_method_search_ignores_symbols_like_fast_fuzzy() {
    let methods = greeter_methods();
    // fast-fuzzy strips symbols and whitespace from query and path before
    // matching, so a dotted service.method query finds the method.
    // (B13 rework: SayGoodbye is 5 edits from the 15-letter query, score
    // 0.67, so fast-fuzzy lists it too, after the exact match.)
    let found = pickers::filter(&methods, "Greeter.SayHello");
    assert_eq!(
        paths(&found),
        [
            "/helloworld.Greeter/SayHello",
            "/helloworld.Greeter/SayGoodbye"
        ]
    );
}

#[test]
fn qa_method_search_ignores_spaces_like_fast_fuzzy() {
    let methods = greeter_methods();
    let found = pickers::filter(&methods, "say hello");
    assert_eq!(paths(&found)[0], "/helloworld.Greeter/SayHello");
}

#[test]
fn qa_method_search_tolerates_typos_like_fast_fuzzy() {
    let methods = greeter_methods();
    let found = pickers::filter(&methods, "SayHelol");
    assert_eq!(paths(&found)[0], "/helloworld.Greeter/SayHello");
}

const WELL_KNOWN: &str = r#"syntax = "proto3";
package qa;
import "google/protobuf/timestamp.proto";
import "google/protobuf/duration.proto";
import "google/protobuf/wrappers.proto";
import "google/protobuf/any.proto";
import "google/protobuf/struct.proto";
import "google/protobuf/field_mask.proto";
import "google/protobuf/empty.proto";
message Req {
  google.protobuf.Timestamp at = 1;
  google.protobuf.Duration wait = 2;
  google.protobuf.Int32Value count = 3;
  google.protobuf.StringValue label = 4;
  google.protobuf.Any extra = 5;
  google.protobuf.Struct meta = 6;
  google.protobuf.FieldMask mask = 7;
  google.protobuf.Empty none = 8;
  repeated google.protobuf.Timestamp history = 9;
}
service S { rpc Call(Req) returns (Req); }
"#;

#[test]

fn qa_sample_with_well_known_types_is_sendable() {
    let pool = pool(WELL_KNOWN);
    let req = pool.get_message_by_name("qa.Req").unwrap();
    for seed in 1..20 {
        let text = message(&req, &mut Rng::seeded(seed));
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        // wire.rs sends a message with DynamicMessage::deserialize, so a
        // sample the user sends unchanged must pass it (Bruno's sample
        // passes protobufjs fromObject).
        if let Err(e) = prost_reflect::DynamicMessage::deserialize(req.clone(), &value) {
            panic!("seed {seed}: {e}\n{text}");
        }
    }
}

#[test]
fn qa_sample_nested_repeated_map_oneof_enum() {
    let pool = pool(
        r#"syntax = "proto3";
package qa;
enum Color { COLOR_UNSPECIFIED = 0; RED = 1; }
message Inner { int64 id = 1; repeated Color colors = 2; }
message Req {
  Inner inner = 1;
  repeated Inner items = 2;
  map<int32, Inner> by_id = 3;
  map<bool, string> flags = 4;
  oneof choice { Inner a = 5; string b = 6; }
  sfixed64 big = 7;
  sint32 neg = 8;
  float ratio = 9;
  bytes blob = 10;
  repeated bytes blobs = 11;
  optional string maybe = 12;
}
service S { rpc Call(Req) returns (Req); }
"#,
    );
    let req = pool.get_message_by_name("qa.Req").unwrap();
    for seed in 1..40 {
        let text = message(&req, &mut Rng::seeded(seed));
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        prost_reflect::DynamicMessage::deserialize(req.clone(), &value)
            .unwrap_or_else(|e| panic!("seed {seed}: {e}\n{text}"));
        assert!(value["inner"]["id"].is_u64(), "{text}");
        assert!(value["items"].as_array().is_some_and(|a| !a.is_empty()));
        // Map keys are JSON strings of the key kind.
        let key = value["by_id"].as_object().unwrap().keys().next().unwrap();
        assert!(key.parse::<i64>().is_ok(), "{key}");
        let flag = value["flags"].as_object().unwrap().keys().next().unwrap();
        assert!(flag == "true" || flag == "false", "{flag}");
        // One member per oneof.
        assert!(value.get("a").is_some() != value.get("b").is_some());
        // Two-space JSON, like JSON.stringify(sample, null, 2).
        assert!(text.starts_with("{\n  \""), "{text}");
    }
}

#[test]

fn qa_sample_wide_recursive_message_stays_small() {
    let pool = pool(
        r#"syntax = "proto3";
package qa;
message Node {
  Node a = 1; Node b = 2; Node c = 3; Node d = 4;
  Node e = 5; Node f = 6; Node g = 7; Node h = 8;
}
service S { rpc Call(Node) returns (Node); }
"#,
    );
    let node = pool.get_message_by_name("qa.Node").unwrap();
    let start = Instant::now();
    let text = message(&node, &mut Rng::seeded(7));
    let elapsed = start.elapsed();
    // Generate sample runs on the UI thread; a button press should not
    // freeze it or fill the editor with megabytes.
    assert!(
        elapsed < crate::test_time::scaled(std::time::Duration::from_millis(500))
            && text.len() < 1024 * 1024,
        "{elapsed:?}, {} bytes",
        text.len()
    );
}

fn curl<'a>(url: &'a str, messages: &'a [String], headers: &'a [(String, String)]) -> Curl<'a> {
    Curl {
        url,
        method: "/pkg.Svc/Call",
        client_streaming: false,
        headers,
        messages,
        proto: None,
    }
}

#[test]
fn qa_grpcurl_text_matches_bruno_escaping() {
    // Bruno quotes values as typed, with no shell escaping, and drops
    // newlines and turns tabs into two spaces.
    let messages = vec!["{\n\t\"name\": \"O'Brien\",\n\t\"emoji\": \"界😀\"\n}".to_owned()];
    let headers = vec![
        ("x-quote".to_owned(), "say \"hi\"".to_owned()),
        ("x-unicode".to_owned(), "界".to_owned()),
    ];
    assert_eq!(
        grpcurl(&curl("grpc://localhost:50051", &messages, &headers)),
        "grpcurl -plaintext -H \"x-quote: say \"hi\"\" -H \"x-unicode: 界\" -d '{  \"name\": \"O'Brien\",  \"emoji\": \"界😀\"}' localhost:50051 pkg.Svc/Call"
    );
    // https and grpcs drop -plaintext; a path prefix is kept.
    assert_eq!(
        grpcurl(&curl("https://API.example.com:8443/prefix/", &[], &[])),
        "grpcurl api.example.com:8443 prefix/pkg.Svc/Call"
    );
    // Hosts with a dot and no scheme: Bruno's handler adds http://.
    assert_eq!(
        grpcurl(&curl("api.example.com:50051", &[], &[])),
        "grpcurl -plaintext api.example.com:50051 pkg.Svc/Call"
    );
    // Client streaming: every message on stdin, one line each.
    let stream = vec!["{\"a\":1}".to_owned(), "{\n\"b\":2\n}".to_owned()];
    let streaming = Curl {
        client_streaming: true,
        ..curl("grpc://localhost:1", &stream, &[])
    };
    assert_eq!(
        grpcurl(&streaming),
        "grpcurl -plaintext -d @ localhost:1 pkg.Svc/Call << EOF\n{\"a\":1}\n{\"b\":2}\nEOF"
    );
    // Garbage URLs do not panic.
    for url in [
        "",
        "://",
        "grpc://[::1",
        "unix:",
        "界:1",
        "grpc://host:99999",
        "\u{0}",
    ] {
        let _ = grpcurl(&curl(url, &[], &[]));
    }
}

#[test]
fn qa_grpcurl_dotless_host_uses_tls_like_bruno() {
    // Bruno's protocol regex /^([-+\w]{1,25})(:?\/\/|:)/ matches
    // `grpc-server:`, so no http:// is added; getParsedGrpcUrlObject then
    // picks grpcs:// for a host that is not loopback.
    assert_eq!(
        grpcurl(&curl("grpc-server:50051", &[], &[])),
        "grpcurl grpc-server:50051 pkg.Svc/Call"
    );
}

#[test]
fn qa_grpcurl_unix_abstract_socket() {
    assert_eq!(
        grpcurl(&curl("unix-abstract:my-sock", &[], &[])),
        "grpcurl -plaintext -unix -authority localhost unix-abstract:my-sock pkg.Svc/Call"
    );
}

#[test]
fn qa_response_with_many_messages_draws_quickly() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut response = response::Response::started(true);
    let body = serde_json::to_string_pretty(&serde_json::json!({
        "id": 1, "text": "界 message", "nested": {"list": [1, 2, 3]}
    }))
    .unwrap();
    // wire.rs caps the list at 2000 messages.
    for _ in 0..2000 {
        response.output(wire::Output::Message(1, body.clone()));
    }
    response.finish(Ok(()), Duration::from_millis(5));
    let mut frame = || {
        let start = Instant::now();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                response.show(ui);
            });
        });
        start.elapsed()
    };
    frame();
    let slowest = (0..5).map(|_| frame()).max().unwrap();
    assert!(
        slowest < crate::test_time::scaled(std::time::Duration::from_millis(250)),
        "{slowest:?} a frame"
    );
    assert_eq!(
        response::status_label(response.status.as_ref().unwrap()),
        "0 OK"
    );
}
