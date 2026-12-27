//! QA B13: GraphQL Prettify checked against prettier's graphql printer
//! (Bruno's `QueryEditor.beautifyRequestBody`), schema loading against
//! graphql-js `buildClientSchema`/`buildSchema` and the Docs explorer.
use super::docs::{search, Hit, Nav};
use super::*;
use eframe::egui;
use std::time::{Duration, Instant};

/// Bruno's Prettify through the panel: the query as it is after the
/// press, and the toast.
fn press(query: &str) -> (String, String) {
    let mut panel = Panel::default();
    let mut body = bruno_files::Graphql {
        query: query.into(),
        variables: String::new(),
        operation_name: String::new(),
    };
    panel.prettify_for_test(&mut body);
    let toast = panel
        .take_toasts()
        .first()
        .map(|t| t.1.clone())
        .unwrap_or_default();
    (body.query, toast)
}

/// Pairs of (query, prettier 3 output with Bruno's empty-brace handling),
/// generated with node + prettier/plugins/graphql. Prettier 2 (Bruno's
/// dependency) lays these out the same.
const SAME_AS_PRETTIER: &[(&str, &str)] = &[
    (
        "query Q($id: ID!, $n: Int = 10) { user(id: $id) { name } }",
        "query Q($id: ID!, $n: Int = 10) {\n  user(id: $id) {\n    name\n  }\n}\n",
    ),
    (
        "mutation M { create(input: {}) { id } }",
        "mutation M {\n  create(input: {}) {\n    id\n  }\n}\n",
    ),
    ("{ a # c1\n # c2\n b }", "{\n  a # c1\n  # c2\n  b\n}\n"),
    (
        "{ a @skip(if: true) @include(if: false) }",
        "{\n  a @skip(if: true) @include(if: false)\n}\n",
    ),
    (
        "fragment F on User @dir(a: 1) { id }\n{ ...F @include(if: true) ... @skip(if: false) { x } }",
        // (B13 rework: prettier 3.8 keeps the source's single line break
        // between definitions; no blank line is added.)
        "fragment F on User @dir(a: 1) {\n  id\n}\n{\n  ...F @include(if: true)\n  ... @skip(if: false) {\n    x\n  }\n}\n",
    ),
    ("subscription S { s { id } }", "subscription S {\n  s {\n    id\n  }\n}\n"),
    (
        "{ a(o: {a: {b: [1, {c: ENUM}]}, d: null, e: true}) }",
        "{\n  a(o: { a: { b: [1, { c: ENUM }] }, d: null, e: true })\n}\n",
    ),
    (
        "query Q($a: In = {x: 1, y: \"s\"}) { a }",
        "query Q($a: In = { x: 1, y: \"s\" }) {\n  a\n}\n",
    ),
    ("{ a(x: -1.5e10, y: 0) }", "{\n  a(x: -1.5e10, y: 0)\n}\n"),
    ("{ a(x: \"\\\"quoted\\\"\") }", "{\n  a(x: \"\\\"quoted\\\"\")\n}\n"),
    (
        "{ alias: field(arg: $v) @d { sub } }",
        "{\n  alias: field(arg: $v) @d {\n    sub\n  }\n}\n",
    ),
    ("{ a(s: \"héllo 界 😀\") }", "{\n  a(s: \"héllo 界 😀\")\n}\n"),
];

#[test]
fn qa_prettify_matches_prettier_on_common_queries() {
    for (src, want) in SAME_AS_PRETTIER {
        let (query, toast) = press(src);
        assert_eq!(toast, "Query prettified", "{src}");
        assert_eq!(&query, want, "{src}");
        // Idempotent.
        assert_eq!(press(&query).0, query, "{src}");
    }
}

#[test]

fn qa_prettify_nested_lists_and_anonymous_operation() {
    let (query, _) = press("query ($v: [[Int!]!] = [[1, 2], [3]]) { a(v: $v) }");
    assert_eq!(
        query,
        "query ($v: [[Int!]!] = [[1, 2], [3]]) {\n  a(v: $v)\n}\n"
    );
}

#[test]
fn qa_prettify_empty_selection_set() {
    let (query, toast) = press("{ user {} }");
    assert_eq!(toast, "Query prettified");
    // prettier + Bruno's placeholder removal.
    assert_eq!(query, "{\n  user {\n  }\n}\n");
}

#[test]
fn qa_prettify_variable_directives() {
    let (query, toast) = press("query Q($a: Int @deprecated) { a }");
    assert_eq!(toast, "Query prettified");
    assert_eq!(query, "query Q($a: Int @deprecated) {\n  a\n}\n");
}

#[test]
fn qa_prettify_keeps_single_blank_lines() {
    assert_eq!(press("{\n  a\n\n  b\n}").0, "{\n  a\n\n  b\n}\n");
    assert_eq!(
        press("# leading\n\n\n# second\nquery A { a }").0,
        "# leading\n\n# second\nquery A {\n  a\n}\n"
    );
    // A comment right after an operation stays right under it.
    assert_eq!(
        press("query Q { a }\n# trailing comment").0,
        "query Q {\n  a\n}\n# trailing comment\n"
    );
}

#[test]
fn qa_prettify_field_named_on() {
    assert_eq!(press("{ on bar }").0, "{\n  on\n  bar\n}\n");
}

#[test]
fn qa_prettify_comment_between_arguments() {
    assert_eq!(
        press("{ a(x: 1 # trailing arg\n y: 2) }").0,
        "{\n  a(\n    x: 1 # trailing arg\n    y: 2\n  )\n}\n"
    );
}

#[test]
fn qa_prettify_block_strings_and_crlf_keep_the_document() {
    // Block strings (with an escaped triple quote) and CRLF text keep the
    // document; prettier re-indents block strings, Rust keeps them as typed.
    for src in [
        "{ a(s: \"\"\"\n  block \\\"\"\" still\n    indented\n\"\"\") }",
        "query Q {\r\n  a # c\r\n  b\r\n}\r\n",
        "\u{feff}{ a }",
        "{ a(s: \"#not a comment {\") }",
    ] {
        let (query, toast) = press(src);
        assert_eq!(toast, "Query prettified", "{src:?}");
        let parse = |t: &str| {
            graphql_parser::parse_query::<String>(t)
                .unwrap()
                .to_string()
        };
        assert_eq!(parse(&query), parse(src.trim_start_matches('\u{feff}')));
    }
}

#[test]
fn qa_prettify_garbage_never_panics() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let alphabet: Vec<char> = "{}()[]:!$@=.|&\"#\n\r\t ,-+0123456789aZ_on界😀\\eE"
        .chars()
        .collect();
    for _ in 0..3000 {
        let len = (seed % 60) as usize;
        let text: String = (0..len)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                alphabet[(seed % alphabet.len() as u64) as usize]
            })
            .collect();
        let _ = format::prettify(&text);
        let _ = press(&text);
        let _ = crate::prettify::json(&text);
    }
    // Huge flat documents stay fast.
    let wide = format!("{{ {} }}", "field(a: 1, b: [1, 2]) ".repeat(50_000));
    let start = Instant::now();
    assert!(format::prettify(&wide).is_some());
    assert!(
        start.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(5)),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn qa_variables_prettify_keeps_text_bruno_would_skip() {
    // Bruno: JSON.stringify(JSON.parse(variables), null, 2), skipped when
    // the variables are not JSON. Rust keeps {{vars}}; invalid text stays.
    let mut panel = Panel::default();
    let mut body = bruno_files::Graphql {
        query: "{ a }".into(),
        variables: "{\"a\":1,\"b\":[true,null],\"c\":{}}".into(),
        operation_name: String::new(),
    };
    panel.prettify_for_test(&mut body);
    assert_eq!(
        body.variables,
        "{\n  \"a\": 1,\n  \"b\": [\n    true,\n    null\n  ],\n  \"c\": {}\n}"
    );
    body.variables = "{oops".into();
    panel.prettify_for_test(&mut body);
    assert_eq!(body.variables, "{oops");
}

/// An introspection reply for `types` object types, each with `fields`
/// fields that point at other types, in graphql-js's shape.
fn introspection(types: usize, fields: usize) -> serde_json::Value {
    let type_ref = |name: String| {
        serde_json::json!({"kind": "NON_NULL", "name": null, "ofType": {"kind": "LIST", "name": null,
            "ofType": {"kind": "NON_NULL", "name": null, "ofType": {"kind": "OBJECT", "name": name, "ofType": null}}}})
    };
    let mut list = vec![serde_json::json!({
        "kind": "OBJECT", "name": "Query", "description": "Root 界", "interfaces": [],
        "fields": (0..types).map(|i| serde_json::json!({
            "name": format!("t{i}"), "description": null, "isDeprecated": false, "deprecationReason": null,
            "args": [{"name": "id", "description": null, "type": {"kind": "SCALAR", "name": "ID", "ofType": null}, "defaultValue": null}],
            "type": {"kind": "OBJECT", "name": format!("T{i}"), "ofType": null}
        })).collect::<Vec<_>>()
    })];
    for i in 0..types {
        list.push(serde_json::json!({
            "kind": "OBJECT", "name": format!("T{i}"), "description": format!("Type **{i}** with a longer description to make the reply large"),
            "interfaces": [], "enumValues": null, "inputFields": null, "possibleTypes": null,
            "fields": (0..fields).map(|f| serde_json::json!({
                "name": format!("field{f}"), "description": "A field", "isDeprecated": f % 7 == 0,
                "deprecationReason": if f % 7 == 0 { serde_json::json!("old") } else { serde_json::Value::Null },
                "args": [{"name": format!("arg{f}"), "description": null, "type": {"kind": "SCALAR", "name": "Int", "ofType": null}, "defaultValue": "1"}],
                "type": type_ref(format!("T{}", (i + f) % types))
            })).collect::<Vec<_>>()
        }));
    }
    for scalar in ["ID", "Int", "String", "Boolean"] {
        list.push(serde_json::json!({"kind": "SCALAR", "name": scalar}));
    }
    serde_json::json!({"data": {"__schema": {"queryType": {"name": "Query"}, "mutationType": null,
        "subscriptionType": null, "types": list, "directives": []}}})
}

#[test]
fn qa_introspection_5mb_parses_and_explorer_frames_stay_cheap() {
    let bytes = serde_json::to_vec(&introspection(1200, 12)).unwrap();
    assert!(bytes.len() > 5 * 1024 * 1024, "{} bytes", bytes.len());
    let start = Instant::now();
    let schema = Schema::parse(200, &bytes).unwrap();
    let parse = start.elapsed();
    assert!(
        parse < crate::test_time::scaled(std::time::Duration::from_secs(5)),
        "parse {parse:?}"
    );
    let t = schema.get("T5").unwrap();
    assert_eq!(t.fields[0].ty.as_ref().unwrap().text, "[T5!]!");
    assert_eq!(t.fields[0].deprecation.as_deref(), Some("old"));
    assert!(schema.warnings.is_empty(), "{:?}", schema.warnings);

    let mut panel = Panel::default();
    panel.loaded(Ok(schema));
    assert_eq!(
        panel.take_toasts()[0].1,
        "GraphQL Schema loaded successfully"
    );
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut req = bruno_files::Request {
        body_type: "graphql".into(),
        ..Default::default()
    };
    let mut frame = |panel: &mut Panel| {
        let start = Instant::now();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                panel.show(ui, &mut req);
            });
        });
        start.elapsed()
    };
    let mut worst = Duration::ZERO;
    for (nav, query) in [
        (Nav::Root, ""),
        (Nav::Root, "field"),
        (Nav::Type("Query".into()), "t1"),
        (Nav::Type("T3".into()), "arg"),
        (Nav::Field("T3".into(), "field3".into()), ""),
    ] {
        let explorer = panel.open_docs();
        explorer.open(nav);
        explorer.set_search(query);
        frame(&mut panel);
        for _ in 0..3 {
            worst = worst.max(frame(&mut panel));
        }
    }
    assert!(
        worst < crate::test_time::scaled(std::time::Duration::from_millis(100)),
        "slowest explorer frame {worst:?}"
    );
}

#[test]
fn qa_explorer_type_page_with_many_fields_frame_cost() {
    let bytes = serde_json::to_vec(&introspection(1200, 2)).unwrap();
    let mut panel = Panel::default();
    panel.loaded(Schema::parse(200, &bytes));
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut req = bruno_files::Request {
        body_type: "graphql".into(),
        ..Default::default()
    };
    panel.open_docs().open(Nav::Type("Query".into()));
    let mut frame = || {
        let start = Instant::now();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                panel.show(ui, &mut req);
            });
        });
        start.elapsed()
    };
    frame();
    let worst = (0..3).map(|_| frame()).max().unwrap();
    assert!(
        worst < crate::test_time::scaled(std::time::Duration::from_millis(50)),
        "{worst:?} a frame"
    );
}

#[test]
fn qa_introspection_replies_and_errors() {
    // Non-JSON, HTML error pages and empty bodies fail without panicking.
    for (status, body) in [
        (200u16, &b"<html>login</html>"[..]),
        (502, b"Bad gateway"),
        (200, b""),
        (200, b"\xff\xfe\x00"),
        (401, br#"{"errors":[{"message":"Unauthorized"}]}"#),
        (200, br#"{"data":{"__schema":{"types":[]}}}"#),
        (200, br#"{"data":{"__schema":{"types":"nope"}}}"#),
        (200, br#"[1,2,3]"#),
    ] {
        assert!(Schema::parse(status, body).is_err(), "{status} {body:?}");
    }
    let err = Schema::parse(401, br#"{"errors":[{"message":"Unauthorized"}]}"#).unwrap_err();
    assert!(err.to_string().contains("Unauthorized"), "{err}");
    // Deep ofType chains and deeply nested JSON: no stack overflow.
    let mut ty = serde_json::json!({"kind": "SCALAR", "name": "Int"});
    for _ in 0..100 {
        ty = serde_json::json!({"kind": "LIST", "ofType": ty});
    }
    let deep = serde_json::json!({"__schema": {"queryType": {"name": "Q"}, "types": [
        {"kind": "OBJECT", "name": "Q", "fields": [{"name": "f", "args": [], "type": ty}]}]}});
    let schema = Schema::from_introspection(&deep).unwrap();
    assert!(schema.get("Q").unwrap().fields[0].ty.is_some());
    let nested = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    assert!(Schema::parse(200, nested.as_bytes()).is_err());
    assert!(Schema::from_file(&nested).is_err());
}

#[test]
fn qa_introspection_with_partial_errors_loads() {
    let mut reply = introspection(2, 2);
    reply["errors"] = serde_json::json!([{"message": "field X is deprecated"}]);
    let bytes = serde_json::to_vec(&reply).unwrap();
    let schema = Schema::parse(200, &bytes).unwrap();
    assert!(schema.get("T1").is_some());
}

#[test]
fn qa_recursive_and_interface_schemas_navigate() {
    let sdl = r#"
schema { query: Root }
type Root { node(id: ID!): Node me: User }
interface Node { id: ID! }
type User implements Node { id: ID! friends(first: Int = 10): [User!]! best: User }
enum E { A B }
input Filter { and: [Filter!] or: Filter e: E = A }
"#;
    let schema = Schema::from_sdl(sdl).unwrap();
    assert_eq!(schema.query.as_deref(), Some("Root"));
    assert_eq!(schema.get("Node").unwrap().possible, ["User"]);
    let filter = schema.get("Filter").unwrap();
    assert_eq!(filter.fields[2].default.as_deref(), Some("A"));
    // A field that is its own type: open and back many times.
    let mut panel = Panel::default();
    panel.loaded(Ok(schema));
    let explorer = panel.open_docs();
    for _ in 0..500 {
        explorer.open(Nav::Type("User".into()));
        explorer.open(Nav::Field("User".into(), "best".into()));
    }
    for _ in 0..2000 {
        explorer.back();
    }
    assert_eq!(explorer.nav(), &Nav::Root);
    // Search for a field within a recursive type.
    let hits = search(panel.schema().unwrap(), Some("User"), "fri");
    assert!(
        matches!(&hits[0], Hit::Within(t, f, a) if t == "User" && f == "friends" && a.is_empty())
    );
    // Searching with regex characters matches literally, as Bruno escapes them.
    assert!(search(panel.schema().unwrap(), None, ".*").is_empty());
    assert!(search(panel.schema().unwrap(), None, "(").is_empty());
}

#[test]
fn qa_sdl_files_with_newer_syntax() {
    // graphql-js 16 buildSchema accepts all of these.
    for sdl in [
        "interface A { id: ID }\ninterface B implements A { id: ID }\ntype Query implements B & A { id: ID }",
        "directive @d repeatable on FIELD_DEFINITION\ntype Query { a: Int @d @d }",
        "type Query { a: Int }\nscalar Date @specifiedBy(url: \"https://example.com\")",
    ] {
        if let Err(e) = Schema::from_sdl(sdl) {
            panic!("{sdl}\n{e:#}");
        }
    }
}

#[test]
fn qa_sdl_schema_extension_and_description() {
    let extended =
        Schema::from_sdl("type Query { a: Int }\nextend schema { mutation: M }\ntype M { b: Int }")
            .unwrap();
    assert_eq!(extended.mutation.as_deref(), Some("M"));
    let described =
        Schema::from_sdl("\"\"\"The schema\"\"\"\nschema { query: Query }\ntype Query { a: Int }")
            .unwrap();
    assert_eq!(described.description, "The schema");
}
