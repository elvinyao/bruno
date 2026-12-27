//! B13: schema from SDL and files, the Docs explorer, Prettify.
use super::docs::{search, Hit, Nav, Status};
use super::schema::Kind;
use super::*;
use eframe::egui;

const SDL: &str = r#"
"""The **root**"""
type Query {
  "Find people"
  people(id: ID, first: Int = 10, old: String @deprecated(reason: "gone")): [Person!]! @cost(weight: 2)
  node(id: ID!): Node
  legacy: String @deprecated
}
type Mutation { rename(input: RenameInput!): Person }
interface Node { id: ID! }
type Person implements Node { id: ID! name: String role: Role }
type Robot implements Node { id: ID! }
union Thing = Person | Robot
enum Role { ADMIN USER OLD @deprecated(reason: "use USER") }
input RenameInput { id: ID! name: String = "界" }
type Empty
extend type Person { email: String }
"#;

#[test]
fn sdl_schema_matches_build_schema() {
    let schema = Schema::from_sdl(SDL).unwrap();
    assert_eq!(schema.query.as_deref(), Some("Query"));
    assert_eq!(schema.mutation.as_deref(), Some("Mutation"));
    assert_eq!(schema.subscription, None);
    let query = schema.get("Query").unwrap();
    assert_eq!(query.description, "The **root**");
    let people = &query.fields[0];
    assert_eq!(people.ty.as_ref().unwrap().text, "[Person!]!");
    assert_eq!(people.args[1].default.as_deref(), Some("10"));
    assert_eq!(people.args[2].deprecation.as_deref(), Some("gone"));
    assert_eq!(people.directives, ["@cost(weight: 2)"]);
    assert_eq!(
        query.fields[2].deprecation.as_deref(),
        Some("No longer supported")
    );
    assert_eq!(schema.get("Node").unwrap().possible, ["Person", "Robot"]);
    assert_eq!(schema.get("Thing").unwrap().kind, Kind::Union);
    let role = schema.get("Role").unwrap();
    assert_eq!(role.values[2].deprecation.as_deref(), Some("use USER"));
    let input = schema.get("RenameInput").unwrap();
    assert_eq!(input.fields[1].default.as_deref(), Some("\"界\""));
    // The extension adds a field; built-in scalars are present.
    assert!(schema
        .get("Person")
        .unwrap()
        .fields
        .iter()
        .any(|f| f.name == "email"));
    assert!(schema.get("Boolean").is_some());
    assert_eq!(
        schema.warnings,
        ["Type Empty must define one or more fields."]
    );
    assert!(Schema::from_sdl("type {").is_err());
    let explicit = Schema::from_sdl("schema { query: Root } type Root { a: Int }").unwrap();
    assert_eq!(explicit.query.as_deref(), Some("Root"));
    let rootless = Schema::from_sdl("type A { a: Int }").unwrap();
    assert_eq!(rootless.warnings, ["Query root type must be provided."]);
}

#[test]
fn schema_files_accept_introspection_shapes_and_sdl() {
    let inner = serde_json::json!({
        "queryType": {"name": "Q"},
        "types": [{"kind": "OBJECT", "name": "Q", "fields": [{"name": "a", "args": [], "type": {"kind": "SCALAR", "name": "Int"}}], "interfaces": []}]
    });
    for text in [
        serde_json::json!({"data": {"__schema": inner}}).to_string(),
        serde_json::json!({"__schema": inner}).to_string(),
        format!("\u{feff}{}", inner),
    ] {
        let schema = Schema::from_file(&text).unwrap();
        assert_eq!(schema.get("Q").unwrap().fields[0].name, "a");
    }
    assert!(Schema::from_file(SDL).is_ok());
    assert!(Schema::from_file("{\"nope\": 1}").is_err());
    assert!(Schema::parse(500, b"{\"data\":{}}").is_err());
    assert!(Schema::parse(200, b"{\"data\":null}").is_err());
}

/// A large schema, like GitHub's or Shopify's: thousands of types.
fn big_sdl(types: usize) -> String {
    let mut sdl = String::from("type Query {\n");
    for i in 0..types {
        sdl.push_str(&format!("  t{i}(id: ID, after: String): T{i}\n"));
    }
    sdl.push_str("}\n");
    for i in 0..types {
        sdl.push_str(&format!("\"\"\"Type {i} 界\"\"\"\ntype T{i} {{\n"));
        for f in 0..20 {
            sdl.push_str(&format!(
                "  field{f}(arg{f}: Int = {f}): [T{}!]\n",
                (i + f) % types
            ));
        }
        sdl.push_str("}\n");
    }
    sdl
}

#[test]
fn large_schemas_parse_and_search_in_bounded_time() {
    let sdl = big_sdl(2000);
    let start = std::time::Instant::now();
    let schema = Schema::from_sdl(&sdl).unwrap();
    assert_eq!(schema.types.len(), 2001 + 5);
    let hits = search(&schema, None, "field1");
    // Review B13: the cap holds for every hit (Bruno checks it only before
    // each type, so a type could run past it).
    assert_eq!(hits.len(), super::docs::MAX_HITS);
    // One type with thousands of matching fields still lists 100.
    let wide = Schema::from_sdl(&big_sdl(3000)).unwrap();
    assert_eq!(search(&wide, Some("Query"), "t").len(), 100);
    let within = search(&schema, Some("T7"), "arg3");
    assert!(
        matches!(&within[0], Hit::Within(t, f, args) if t == "T7" && f == "field3" && args == &["arg3"])
    );
    assert!(search(&schema, None, "zzz-none").is_empty());
    // The same schema as introspection JSON.
    let types: Vec<serde_json::Value> = schema
        .types
        .iter()
        .map(|t| {
            serde_json::json!({
                "kind": if t.kind == Kind::Object { "OBJECT" } else { "SCALAR" },
                "name": t.name,
                "description": t.description,
                "fields": t.fields.iter().map(|f| serde_json::json!({
                    "name": f.name,
                    "args": [{"name": "a", "type": {"kind": "SCALAR", "name": "Int"}, "defaultValue": "1"}],
                    "type": {"kind": "LIST", "ofType": {"kind": "NON_NULL", "ofType": {"kind": "OBJECT", "name": f.ty.as_ref().unwrap().named}}},
                    "isDeprecated": false
                })).collect::<Vec<_>>(),
                "interfaces": []
            })
        })
        .collect();
    let json =
        serde_json::json!({"data": {"__schema": {"queryType": {"name": "Query"}, "types": types}}});
    let bytes = serde_json::to_vec(&json).unwrap();
    let parsed = Schema::parse(200, &bytes).unwrap();
    assert_eq!(parsed.types.len(), schema.types.len());
    assert!(
        start.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(20)),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn hostile_schemas_do_not_panic() {
    let deep = format!(
        "type Query {{ a: {}Int{} }}",
        "[".repeat(5000),
        "]".repeat(5000)
    );
    let _ = Schema::from_sdl(&deep);
    let _ = Schema::from_file(&"{".repeat(100_000));
    let _ = Schema::from_sdl("type Query { a: 界 }");
    // A type cycle through ofType nesting deeper than the query fetches.
    let json = serde_json::json!({"__schema": {"types": [{"kind": "OBJECT", "name": "Q",
        "fields": [{"name": "f", "type": {"kind": "LIST", "ofType": {"kind": "LIST"}}}]}]}});
    let schema = Schema::from_introspection(&json).unwrap();
    assert!(schema.get("Q").unwrap().fields[0].ty.is_none());
}

#[test]
fn explorer_navigates_searches_and_draws() {
    let schema = Schema::from_sdl(SDL).unwrap();
    let mut panel = Panel::default();
    panel.loaded(Ok(schema));
    let toasts = panel.take_toasts();
    assert_eq!(
        toasts[0].1,
        "Schema validation issues: Type Empty must define one or more fields."
    );
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut req = bruno_files::Request {
        body_type: "graphql".into(),
        ..Default::default()
    };
    let mut draw = |panel: &mut Panel| {
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                panel.show(ui, &mut req);
            });
        });
        assert!(!output.shapes.is_empty());
    };
    let pages = [
        Nav::Root,
        Nav::Type("Query".into()),
        Nav::Type("Node".into()),
        Nav::Type("Thing".into()),
        Nav::Type("Role".into()),
        Nav::Type("RenameInput".into()),
        Nav::Field("Query".into(), "people".into()),
        Nav::Type("Missing".into()),
    ];
    for nav in pages.iter().skip(1) {
        panel.open_docs().open(nav.clone());
        draw(&mut panel);
    }
    let explorer = panel.open_docs();
    assert_eq!(explorer.nav(), &Nav::Type("Missing".into()));
    explorer.back();
    assert_eq!(explorer.nav(), &Nav::Field("Query".into(), "people".into()));
    // Opening the same page twice keeps one entry.
    explorer.open(Nav::Field("Query".into(), "people".into()));
    explorer.back();
    assert_eq!(explorer.nav(), &Nav::Type("RenameInput".into()));
    explorer.open(Nav::Type("Query".into()));
    explorer.set_search("ID");
    draw(&mut panel);
    panel.open_docs().set_search("界");
    draw(&mut panel);
    let hits = search(panel.schema().unwrap(), Some("Query"), "id");
    assert!(
        matches!(&hits[0], Hit::Within(t, f, a) if t == "Query" && f == "people" && a == &["id"])
    );
    assert!(hits
        .iter()
        .any(|h| matches!(h, Hit::Field(t, f, _) if t == "Person" && f == "id")));
    for _ in 0..20 {
        panel.open_docs().back();
    }
    assert_eq!(panel.open_docs().nav(), &Nav::Root);
    draw(&mut panel);
    // The states with no schema.
    let mut empty = Panel::default();
    empty.open_docs();
    draw(&mut empty);
    empty.loaded(Err(anyhow::anyhow!("boom")));
    assert_eq!(
        empty.take_toasts()[0].1,
        "Error occurred while loading GraphQL Schema: boom"
    );
    draw(&mut empty);
    let _ = Status::Loading;
}

#[test]
fn prettify_formats_query_and_variables() {
    let mut panel = Panel::default();
    let mut body = bruno_files::Graphql {
        query: "query Q($id: ID!) { user(id: $id) { name } }".into(),
        variables: "{\"id\":\"{{id}}\"}".into(),
        operation_name: String::new(),
    };
    assert!(panel.prettify_for_test(&mut body));
    assert_eq!(
        body.query,
        "query Q($id: ID!) {\n  user(id: $id) {\n    name\n  }\n}\n"
    );
    assert_eq!(body.variables, "{\n  \"id\": \"{{id}}\"\n}");
    assert_eq!(panel.take_toasts()[0].1, "Query prettified");
    body.query = "{ broken ".into();
    assert!(!panel.prettify_for_test(&mut body));
    assert_eq!(
        panel.take_toasts()[0].1,
        "Error occurred while prettifying GraphQL query"
    );
}

/// Review B13: Load from File reads and parses on a worker thread, and a
/// failed load keeps the last schema and its source.
#[test]
fn schema_file_loads_off_the_ui_thread() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let good = dir.path().join("s.graphql");
    std::fs::write(&good, "type Query { hello: String }").unwrap();
    let mut panel = Panel::default();
    panel.load_path_for_test(&ctx, good);
    let deadline =
        std::time::Instant::now() + crate::test_time::scaled(std::time::Duration::from_secs(10));
    while panel.poll_file_for_test() {
        assert!(std::time::Instant::now() < deadline, "file load hung");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(panel.schema().is_some() && panel.source_is_file());
    assert_eq!(
        panel.take_toasts()[0].1,
        "GraphQL Schema loaded successfully"
    );
    // An introspection that fails does not take over the file's source.
    panel.loaded(Err(anyhow::anyhow!("offline")));
    assert!(panel.schema().is_some() && panel.source_is_file());
    panel.take_toasts();
    // A missing file is an error toast; the schema stays.
    panel.load_path_for_test(&ctx, dir.path().join("missing.graphql"));
    while panel.poll_file_for_test() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(panel.schema().is_some() && panel.source_is_file());
    assert!(panel.take_toasts()[0]
        .1
        .starts_with("Error occurred while loading GraphQL Schema"));
}

/// The query editor's Shift-Ctrl-P prettifies only while that editor has
/// the focus; elsewhere the keys are left to others.
#[test]
fn shift_ctrl_p_needs_the_query_editor_focus() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut panel = super::Panel::default();
    let mut req = bruno_files::Request {
        body_type: "graphql".into(),
        ..Default::default()
    };
    req.graphql.query = "{a{b}}".into();
    let press = |panel: &mut super::Panel, req: &mut bruno_files::Request| {
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::P,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.horizontal(|ui| panel.toolbar(ui, req, false));
            });
        });
    };
    press(&mut panel, &mut req);
    assert_eq!(req.graphql.query, "{a{b}}");
    panel.set_query_focused_for_test(true);
    press(&mut panel, &mut req);
    assert_ne!(req.graphql.query, "{a{b}}");
}
