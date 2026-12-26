//! B17: mock server files against bruno-filestore's
//! parseMockServer/stringifyMockServer (their spec's fixtures, written
//! out as the `yaml` package prints them).
use super::file::*;

fn http_route(name: &str) -> HttpRoute {
    HttpRoute {
        name: name.into(),
        ..Default::default()
    }
}

/// stringifyMockServer.spec.ts's `fullMockServer`.
fn full() -> MockServer {
    let mut origin = serde_yaml_ng::Mapping::new();
    origin.insert("type".into(), "opencollection".into());
    origin.insert("request".into(), "get-user.yml".into());
    origin.insert("example".into(), "Success".into());
    let mut extensions = serde_yaml_ng::Mapping::new();
    extensions.insert("x-team".into(), "dogs".into());
    let mut param = Pair::new("id", "1");
    param.kind = Some("path".into());
    MockServer {
        name: "Dog API Mock".into(),
        summary: Some("Dogs".into()),
        version: Some("1.2.0".into()),
        port: Some(4001),
        delay: 500,
        source: Some(Source::Collection("/Users/x/collections/dog-api".into())),
        routes: vec![Route::Http(HttpRoute {
            uid: String::new(),
            name: "Get user 200".into(),
            description: "Returns a user".into(),
            docs: Some("Used by the profile page".into()),
            request: MockRequest {
                url: "/users/:id".into(),
                method: "GET".into(),
                headers: vec![Pair::new("X-Client", "bruno")],
                params: vec![param],
                body: MockBody {
                    mode: "json".into(),
                    data: "{\"filter\": true}".into(),
                    entries: vec![],
                },
            },
            response: MockResponse {
                status: 200,
                status_text: "OK".into(),
                headers: vec![Pair::new("Content-Type", "application/json")],
                body_type: "json".into(),
                content: "{\"id\": 1}".into(),
            },
            rules: Rules {
                any: true,
                conditions: vec![
                    Condition {
                        target: "header".into(),
                        key: "Authorization".into(),
                        operator: "equals".into(),
                        value: "token".into(),
                    },
                    Condition {
                        target: "body".into(),
                        key: "$.name".into(),
                        operator: "isNotEmpty".into(),
                        value: String::new(),
                    },
                ],
            },
            origin: Some(origin),
        })],
        extensions: Some(extensions),
        ..Default::default()
    }
}

const FULL: &str = r#"mockserver: 2.0.0

info:
  name: Dog API Mock
  summary: Dogs
  version: 1.2.0
  type: mock
config:
  port: 4001
  delay: 500
  source:
    type: opencollection
    path: /Users/x/collections/dog-api

routes:
  - info:
      name: Get user 200
      description: Returns a user
      type: http
    http:
      request:
        method: GET
        url: /users/:id
        headers:
          - name: X-Client
            value: bruno
        params:
          - name: id
            value: "1"
            type: path
        body:
          type: json
          data: '{"filter": true}'
      response:
        status: 200
        statusText: OK
        headers:
          - name: Content-Type
            value: application/json
        body:
          type: json
          data: '{"id": 1}'
    match:
      operation: any
      conditions:
        - source: header
          key: Authorization
          operator: equals
          value: token
        - source: body
          key: $.name
          operator: isNotEmpty
    origin:
      type: opencollection
      request: get-user.yml
      example: Success
    docs: Used by the profile page
extensions:
  x-team: dogs
"#;

#[test]
fn a_full_server_is_written_as_filestore_writes_it() {
    assert_eq!(stringify(&full()), FULL);
}

#[test]
fn the_written_file_reads_back_the_same() {
    let read = parse(FULL).unwrap();
    assert_eq!(read, full());
    assert_eq!(stringify(&read), FULL);
}

#[test]
fn a_bare_server_has_only_its_port_and_no_match() {
    let server = MockServer {
        name: "Bare".into(),
        port: Some(4000),
        routes: vec![Route::Http(HttpRoute {
            rules: Rules {
                any: false,
                conditions: vec![Condition {
                    target: String::new(),
                    key: "x".into(),
                    operator: "eq".into(),
                    value: "y".into(),
                }],
            },
            ..http_route("Route")
        })],
        ..Default::default()
    };
    assert_eq!(
        stringify(&server),
        "mockserver: 2.0.0\n\ninfo:\n  name: Bare\n  type: mock\nconfig:\n  port: 4000\n\nroutes:\n  - info:\n      name: Route\n      type: http\n    http:\n      request:\n        method: GET\n        url: /\n      response:\n        status: 200\n        body:\n          type: json\n          data: \"\"\n"
    );
    // No port is 4000; an empty name is "Mock Server"; no routes, no key.
    let empty = MockServer::default();
    assert_eq!(
        stringify(&empty),
        "mockserver: 2.0.0\n\ninfo:\n  name: Mock Server\n  type: mock\nconfig:\n  port: 4000\n"
    );
}

#[test]
fn a_spec_source_is_an_openapi_source() {
    let mut server = full();
    server.source = Some(Source::Spec("specs/users.yaml".into()));
    let text = stringify(&server);
    assert!(
        text.contains("  source:\n    type: openapi\n    path: specs/users.yaml\n"),
        "{text}"
    );
    assert_eq!(parse(&text).unwrap().source, server.source);
    // An openapi source with a url is not modelled: kept as it is.
    let other = "mockserver: 2.0.0\ninfo:\n  name: X\n  type: mock\nconfig:\n  port: 4000\n  source:\n    type: openapi\n    path: a.yml\n    url: https://x\n";
    let read = parse(other).unwrap();
    assert!(matches!(read.source, Some(Source::Unsupported(_))));
    assert!(stringify(&read).contains("    url: https://x\n"));
}

#[test]
fn multi_line_text_is_a_literal_block() {
    let mut route = http_route("Json");
    route.response.content = "{\n  \"id\": 1\n}".into();
    route.description = "line one\nline two\n".into();
    let server = MockServer {
        name: "M".into(),
        port: Some(4000),
        routes: vec![Route::Http(route)],
        ..Default::default()
    };
    let text = stringify(&server);
    assert!(
        text.contains(
            "          data: |-\n            {\n              \"id\": 1\n            }\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("      description: |\n        line one\n        line two\n"),
        "{text}"
    );
    let back = parse(&text).unwrap();
    let r = back.routes[0].http().unwrap();
    assert_eq!(r.response.content, "{\n  \"id\": 1\n}");
    assert_eq!(r.description, "line one\nline two\n");
}

#[test]
fn block_scalars_take_chomping_and_indent_indicators() {
    assert_eq!(scalar("a\nb", "  "), "|-\n  a\n  b");
    assert_eq!(scalar("a\nb\n", "  "), "|\n  a\n  b");
    assert_eq!(scalar("a\nb\n\n", "  "), "|+\n  a\n  b\n");
    assert_eq!(scalar("  a\nb", "  "), "|2-\n    a\n  b");
    assert_eq!(scalar("a\n\nb", "  "), "|-\n  a\n\n  b");
    // A last line of spaces cannot be a block.
    assert_eq!(scalar("a\n  ", "  "), "\"a\\n  \"");
    for text in [
        "a\nb", "a\nb\n", "a\nb\n\n", "  a\nb", "a\n\nb", "a\n  ", "x: y\n#z",
    ] {
        let doc = format!("k: {}\n", scalar(text, "  "));
        let back: serde_yaml_ng::Value = serde_yaml_ng::from_str(&doc).unwrap();
        assert_eq!(back["k"].as_str(), Some(text), "{doc}");
    }
}

#[test]
fn quoted_scalars_follow_the_yaml_package() {
    assert_eq!(scalar("200", ""), "\"200\"");
    assert_eq!(scalar("true", ""), "\"true\"");
    assert_eq!(scalar("", ""), "\"\"");
    assert_eq!(scalar("a: b", ""), "\"a: b\"");
    assert_eq!(scalar("{\"a\":1}", ""), "'{\"a\":1}'");
    assert_eq!(scalar("plain text", ""), "plain text");
}

#[test]
fn routes_of_other_types_and_malformed_http_routes_are_kept() {
    let text = "mockserver: 2.0.0\ninfo:\n  name: X\n  type: mock\nconfig:\n  port: 4000\nroutes:\n  - info:\n      name: Socket\n      type: websocket\n    websocket:\n      url: /ws\n  - info:\n      name: Broken\n      type: http\n    http:\n      request:\n        headers: nope\n";
    let server = parse(text).unwrap();
    assert_eq!(server.routes.len(), 2);
    assert!(server.routes.iter().all(|r| r.http().is_none()));
    assert_eq!(server.routes[0].name(), "Socket");
    assert_eq!(
        server.routes[0].unsupported_label().unwrap(),
        "websocket route · not supported in this version"
    );
    assert_eq!(
        server.routes[1].unsupported_label().unwrap(),
        "Invalid http route · fix the file to edit it"
    );
    let written = stringify(&server);
    let a: serde_yaml_ng::Value = serde_yaml_ng::from_str(text).unwrap();
    let b: serde_yaml_ng::Value = serde_yaml_ng::from_str(&written).unwrap();
    assert_eq!(a["routes"], b["routes"]);
}

#[test]
fn reading_follows_parse_mock_server() {
    // `target` (v1's name) stands in for `source`; values become text.
    let text = "mockserver: 2.0.0\ninfo:\n  name: X\n  type: mock\nconfig:\n  port: '4002'\n  delay: -5\nroutes:\n  - http:\n      request:\n        url: /a\n      response:\n        status: 201\n        statusText: OK\n    match:\n      conditions:\n        - target: query\n          key: page\n          value: 2\n";
    let server = parse(text).unwrap();
    assert_eq!(server.port, Some(4002));
    assert_eq!(server.delay, 0);
    let route = server.routes[0].http().unwrap();
    assert_eq!(route.name, "Untitled Mock Response");
    // A stored "OK" of a status other than 200 is dropped.
    assert_eq!(route.response.status_text, "");
    assert_eq!(route.response.body_type, "json");
    assert_eq!(
        route.rules.conditions[0],
        Condition {
            target: "query".into(),
            key: "page".into(),
            operator: "equals".into(),
            value: "2".into(),
        }
    );
    assert!(parse("").is_err());
    assert!(parse("- a\n").is_err());
}

#[test]
fn formats_other_than_two_are_refused_and_newer_minors_read_only() {
    let err = parse("mockserver: 3.0.0\ninfo:\n  name: X\n").unwrap_err();
    assert_eq!(
        error_message(&err),
        "Mock server file format 3.0.0 was written by a newer version of Bruno"
    );
    let err = parse("mockserver: 1.0.0\ninfo:\n  name: X\n").unwrap_err();
    assert_eq!(error_message(&err), "Unsupported mock server file format");
    let read = parse("mockserver: 2.1.0\ninfo:\n  name: X\n").unwrap();
    assert_eq!(read.newer_format_version.as_deref(), Some("2.1.0"));
}

#[test]
fn a_v1_file_is_migrated() {
    let v1 = "info:\n  name: Legacy\nmock:\n  port: 4100\n  delay: 50\n  source:\n    type: collection\n    path: /c/dogs\nroutes:\n  - name: Get dog\n    description: One dog\n    request:\n      method: GET\n      url: /dogs/:id\n    response:\n      status: 200\n      body:\n        type: json\n        data: '{}'\n    rules:\n      operator: OR\n      conditions:\n        - target: header\n          key: x-mode\n          operator: regex\n          value: ^a\n    copiedFrom:\n      example: Found\n      requestPath: dogs/get.bru\n";
    let server = parse(v1).unwrap();
    assert!(server.legacy_format);
    assert_eq!(server.name, "Legacy");
    assert_eq!(server.port, Some(4100));
    assert_eq!(server.delay, 50);
    assert_eq!(server.source, Some(Source::Collection("/c/dogs".into())));
    let route = server.routes[0].http().unwrap();
    assert_eq!(route.name, "Get dog");
    assert_eq!(route.description, "One dog");
    assert!(route.rules.any);
    assert_eq!(route.rules.conditions[0].operator, "matches");
    assert_eq!(route.rules.conditions[0].target, "header");
    let origin = route.origin.as_ref().unwrap();
    assert_eq!(
        origin.get("request").and_then(|v| v.as_str()),
        Some("dogs/get.bru")
    );
    assert_eq!(
        origin.get("example").and_then(|v| v.as_str()),
        Some("Found")
    );
    assert!(stringify(&server).starts_with("mockserver: 2.0.0\n"));
}

#[test]
fn list_bodies_are_written_with_data() {
    let text = "mockserver: 2.0.0\ninfo:\n  name: X\n  type: mock\nconfig:\n  port: 4000\nroutes:\n  - info:\n      name: Form\n      type: http\n    http:\n      request:\n        method: POST\n        url: /f\n        body:\n          type: form-urlencoded\n      response:\n        status: 200\n";
    let server = parse(text).unwrap();
    let route = server.routes[0].http().unwrap();
    assert_eq!(route.request.body.mode, "formUrlEncoded");
    let written = stringify(&server);
    assert!(
        written.contains("        body:\n          type: form-urlencoded\n          data: []\n"),
        "{written}"
    );
}
