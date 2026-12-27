//! B13: the Query Builder's generated queries, the tree read back from a
//! query, and the panel drawn headless.
use super::builder::{self, ArgValue, SyncError, Tree};
use super::builder_ui::Builder;
use super::Schema;
use bruno_files::Graphql;

pub const SDL: &str = r#"
type Query {
  user(id: ID!, verbose: Boolean): User
  item(id: ID): Post
  users(ids: [ID!], role: Role, filter: UserFilter): [User!]!
  search(term: String!): [SearchResult]
  node(input: [UserFilter]): User
}
type Mutation {
  createUser(input: CreateUserInput!): User
}
"A person"
type User {
  id: ID!
  "The display name"
  name: String
  role: Role
  friends(first: Int): [User]
  posts: [Post]
}
type Post {
  title: String!
  score: Float
}
union SearchResult = User | Post
enum Role {
  ADMIN
  USER
}
input UserFilter {
  name: String
  age: Int
  nested: Range
}
input Range {
  min: Int
  max: Int
}
input CreateUserInput {
  name: String!
  role: Role
}
"#;

pub fn schema() -> Schema {
    Schema::from_sdl(SDL).expect("sample schema")
}

fn field<'a>(schema: &'a Schema, ty: &str, name: &str) -> &'a super::schema::Field {
    schema
        .get(ty)
        .and_then(|t| t.fields.iter().find(|f| f.name == name))
        .expect("field")
}

fn gen(schema: &Schema, tree: &Tree) -> (String, String) {
    let out = builder::output(schema, tree, "", "", &Default::default());
    (out.query, out.variables.unwrap_or_default())
}

#[test]
fn ticking_a_field_with_a_required_argument() {
    let s = schema();
    let mut tree = Tree::default();
    tree.toggle_field(&s, "Query.user", Some(field(&s, "Query", "user")));
    assert!(tree.enabled.contains("Query.user.id"));
    assert!(tree.expanded.contains("Query.user"));
    let (query, vars) = gen(&s, &tree);
    assert_eq!(query, "query User($id: ID!) {\n  user(id: $id) {\n  }\n}");
    assert_eq!(vars, "");
    tree.toggle_field(&s, "Query.user.name", Some(field(&s, "User", "name")));
    tree.set_value("Query.user.id", ArgValue::One("5".into()));
    let (query, vars) = gen(&s, &tree);
    assert_eq!(
        query,
        "query User($id: ID!) {\n  user(id: $id) {\n    name\n  }\n}"
    );
    assert_eq!(vars, "{\n  \"id\": \"5\"\n}");
    // Unticking the field drops everything under it.
    tree.toggle_field(&s, "Query.user", None);
    assert!(tree.selections.is_empty() && tree.enabled.is_empty() && tree.values.is_empty());
    assert_eq!(gen(&s, &tree).0, "");
}

#[test]
fn nested_recursive_types_and_coercion() {
    let s = schema();
    let mut tree = Tree::default();
    // Ticking a nested field ticks its parents.
    tree.toggle_field(
        &s,
        "Query.user.friends.name",
        Some(field(&s, "User", "name")),
    );
    assert!(
        tree.selections.contains("Query.user") && tree.selections.contains("Query.user.friends")
    );
    tree.toggle_arg("Query.user.friends", "first");
    tree.set_value("Query.user.friends.first", ArgValue::One("3x".into()));
    tree.toggle_arg("Query.user", "verbose");
    tree.set_value("Query.user.verbose", ArgValue::One("true".into()));
    let (query, vars) = gen(&s, &tree);
    // Bruno drops a type already seen higher up; the ticked path decides
    // here, so `friends` keeps its fields.
    assert_eq!(
        query,
        "query User($verbose: Boolean, $first: Int) {\n  user(verbose: $verbose) {\n    friends(first: $first) {\n      name\n    }\n  }\n}"
    );
    assert_eq!(vars, "{\n  \"verbose\": true,\n  \"first\": 3\n}");
}

#[test]
fn unions_lists_input_objects_and_name_clashes() {
    let s = schema();
    let mut tree = Tree::default();
    tree.toggle_field(
        &s,
        "Query.search.__on_User.name",
        Some(field(&s, "User", "name")),
    );
    tree.toggle_arg("Query.search", "term");
    tree.set_value("Query.search.term", ArgValue::One("ann".into()));
    tree.toggle_arg("Query.users", "ids");
    tree.set_value(
        "Query.users.ids",
        ArgValue::List(vec!["1".into(), "".into(), "2".into()]),
    );
    tree.toggle_field(&s, "Query.users.id", Some(field(&s, "User", "id")));
    tree.toggle_input_field("Query.users.filter.nested.min", "Query.users");
    assert!(
        tree.enabled.contains("Query.users.filter")
            && tree.enabled.contains("Query.users.filter.nested")
    );
    tree.set_value("Query.users.filter.nested.min", ArgValue::One("1.5".into()));
    tree.toggle_input_field("Query.users.filter.name", "Query.users");
    tree.toggle_arg("Query.item", "id");
    tree.toggle_field(&s, "Query.item.title", Some(field(&s, "Post", "title")));
    tree.toggle_field(&s, "Query.user", Some(field(&s, "Query", "user")));
    tree.toggle_field(&s, "Query.user.id", Some(field(&s, "User", "id")));
    let (query, vars) = gen(&s, &tree);
    let expected = "query User(
  $id: ID!
  $item_id: ID
  $ids: [ID!]
  $name: String
  $min: Int
  $term: String!
) {
  user(id: $id) {
    id
  }
  item(id: $item_id) {
    title
  }
  users(ids: $ids, filter: { name: $name, nested: { min: $min } }) {
    id
  }
  search(term: $term) {
    ... on User {
      name
    }
  }
}";
    assert_eq!(query, expected);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&vars).unwrap(),
        serde_json::json!({"ids": ["1", "2"], "min": 1, "term": "ann"})
    );
    // Reading the query back gives the same tree.
    let back = builder::read(&query, &s, &vars).unwrap();
    assert_eq!(back.selections, tree.selections);
    assert_eq!(back.enabled, tree.enabled);
    assert_eq!(
        back.values.get("Query.users.ids"),
        Some(&ArgValue::List(vec!["1".into(), "2".into()]))
    );
    assert_eq!(
        back.values.get("Query.search.term"),
        Some(&ArgValue::One("ann".into()))
    );
    assert_eq!(
        back.values.get("Query.users.filter.nested.min"),
        Some(&ArgValue::One("1".into()))
    );
}

#[test]
fn literals_mutations_and_names() {
    let s = schema();
    let tree = builder::read(
        "mutation Make { createUser(input: {name: \"Ann\", role: ADMIN}) { id } }",
        &s,
        "",
    )
    .unwrap();
    assert!(tree.selections.contains("Mutation.createUser.id"));
    assert_eq!(
        tree.values.get("Mutation.createUser.input.role"),
        Some(&ArgValue::One("ADMIN".into()))
    );
    assert_eq!(tree.active_root(), Some("Mutation"));
    let out = builder::output(
        &s,
        &tree,
        "mutation Make { x }",
        "{\"keep\": 1}",
        &Default::default(),
    );
    assert!(out
        .query
        .starts_with("mutation Make($name: String!, $role: Role) {"));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&out.variables.unwrap()).unwrap(),
        serde_json::json!({"keep": 1, "name": "Ann", "role": "ADMIN"})
    );
    // Variables are merged; the names generated before and gone are
    // dropped, others kept.
    let previous = ["old".to_owned()].into_iter().collect();
    let merged =
        builder::merge_variables("{\"old\": 1, \"mine\": 2}", Default::default(), &previous)
            .unwrap();
    assert_eq!(merged, "{\n  \"mine\": 2\n}");
    assert_eq!(
        builder::merge_variables("{bad", Default::default(), &previous),
        None
    );
    let names = builder::existing_names("query A { a }\nmutation  B_2 { b } subscription{ c }");
    assert_eq!(names.get("Query").map(String::as_str), Some("A"));
    assert_eq!(names.get("Mutation").map(String::as_str), Some("B_2"));
    assert_eq!(names.get("Subscription"), None);
}

#[test]
fn validation_and_sanitizing() {
    assert_eq!(builder::validate(""), Ok(()));
    assert_eq!(builder::validate("query { user(id: 1) { } }"), Ok(()));
    assert_eq!(builder::validate("{ user() { id } }"), Ok(()));
    assert_eq!(
        builder::validate("query A { a } query B { b }"),
        Err(Some(SyncError::MultipleOperations))
    );
    assert_eq!(builder::validate("query {"), Err(None));
    assert_eq!(builder::validate("fragment F on User { id }"), Err(None));
    let s = schema();
    let tree = builder::read(
        "{ user(id: 1) { } search(term: \"x\") { ... on Post { title } } }",
        &s,
        "",
    )
    .unwrap();
    assert!(tree.selections.contains("Query.user"));
    assert!(tree.selections.contains("Query.search.__on_Post.title"));
    assert!(tree.expanded.contains("Query.search.__on_Post"));
    assert_eq!(
        tree.values.get("Query.user.id"),
        Some(&ArgValue::One("1".into()))
    );
    assert!(builder::read("query {", &s, "").is_none());
    // Unicode stays whole.
    assert!(builder::read("{ user(id: \"日本\") { name } }", &s, "").is_some());
}

#[test]
fn builder_syncs_both_ways() {
    let s = schema();
    let mut b = Builder::default();
    let mut body = Graphql {
        query: "query Mine { user(id: $id) { name } }".into(),
        variables: "{\"id\": 7}".into(),
        ..Default::default()
    };
    // The first look reads the query into the tree.
    assert!(!b.sync(&s, 1, &mut body));
    assert!(b.tree.selections.contains("Query.user.name"));
    assert_eq!(
        b.tree.values.get("Query.user.id"),
        Some(&ArgValue::One("7".into()))
    );
    // A tick writes the query, keeping its name.
    b.tree
        .toggle_field(&s, "Query.user.role", Some(field(&s, "User", "role")));
    assert!(b.generate(&s, &mut body));
    assert_eq!(
        body.query,
        "query Mine($id: ID!) {\n  user(id: $id) {\n    name\n    role\n  }\n}"
    );
    assert_eq!(body.variables, "{\n  \"id\": \"7\"\n}");
    assert!(!b.sync(&s, 1, &mut body));
    // Two operations put the tree out of sync until there is one again.
    body.query.push_str("\nquery Other { item { title } }");
    b.sync(&s, 1, &mut body);
    assert_eq!(b.sync_error, Some(SyncError::MultipleOperations));
    body.query = "{ item { title } }".into();
    b.sync(&s, 1, &mut body);
    assert_eq!(b.sync_error, None);
    assert!(b.tree.selections.contains("Query.item.title"));
    assert!(!b.tree.selections.contains("Query.user"));
    // Emptying the query drops the variables the tree wrote.
    body.query.clear();
    assert!(b.sync(&s, 1, &mut body));
    assert!(b.tree.selections.is_empty());
    assert_eq!(body.variables, "");
    // A new schema starts over.
    b.tree.toggle_field(&s, "Query.item", None);
    b.sync(&s, 2, &mut body);
    assert!(b.tree.selections.is_empty());
}

fn draw(
    b: &mut Builder,
    schema: Option<(&Schema, u64)>,
    body: &mut Graphql,
    error: Option<&str>,
) -> (bool, Option<super::builder_ui::Request>) {
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    let mut out = (false, None);
    for _ in 0..2 {
        let _ = ctx.run(Default::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                out = b.show(ui, schema, false, error, body);
            });
        });
    }
    out
}

#[test]
fn panel_draws_headless() {
    let s = schema();
    let mut body = Graphql::default();
    let mut b = Builder::default();
    assert_eq!(draw(&mut b, None, &mut body, None), (false, None));
    assert_eq!(draw(&mut b, None, &mut body, Some("boom")), (false, None));
    // A tree with everything open draws without panicking.
    body.query = "{ user(id: 1) { name friends(first: 2) { name } } users(ids: [1, 2], filter: {nested: {min: 1}}) { id } search(term: \"ü\") { ... on User { id } } }".into();
    draw(&mut b, Some((&s, 1)), &mut body, None);
    assert!(b.tree.selections.contains("Query.users.id"));
    // A drawing failure shows Bruno's error boundary instead.
    b.panic_next = true;
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    draw(&mut b, Some((&s, 1)), &mut body, None);
    std::panic::set_hook(hook);
    draw(&mut b, Some((&s, 1)), &mut body, None);
}

#[test]
fn large_schema_generation_cost() {
    // A schema with many root fields generates quickly.
    let mut sdl = String::from("type Query {\n");
    for i in 0..3000 {
        sdl.push_str(&format!("  f{i}(a: Int): T\n"));
    }
    sdl.push_str("}\ntype T { x: Int y: Int }\n");
    let s = Schema::from_sdl(&sdl).unwrap();
    let mut tree = Tree::default();
    for i in (0..3000).step_by(10) {
        tree.toggle_field(&s, &format!("Query.f{i}.x"), None);
    }
    let start = std::time::Instant::now();
    let (query, _) = gen(&s, &tree);
    let back = builder::read(&query, &s, "").unwrap();
    assert_eq!(back.selections.len(), tree.selections.len());
    assert!(start.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs_f64(1.0)));
}

#[test]
fn long_argument_lists_break_like_prettier() {
    let s = schema();
    let mut tree = Tree::default();
    tree.toggle_field(&s, "Query.users.name", None);
    tree.toggle_arg("Query.users", "ids");
    tree.toggle_arg("Query.users", "role");
    for f in ["name", "age", "nested.min", "nested.max"] {
        tree.toggle_input_field(&format!("Query.users.filter.{f}"), "Query.users");
    }
    let (query, _) = gen(&s, &tree);
    assert_eq!(
        query,
        "query Users(\n  $ids: [ID!]\n  $role: Role\n  $name: String\n  $age: Int\n  $min: Int\n  $max: Int\n) {\n  users(\n    ids: $ids\n    role: $role\n    filter: { name: $name, age: $age, nested: { min: $min, max: $max } }\n  ) {\n    name\n  }\n}"
    );
}

/// Numbers in the Variables JSON are written as JavaScript writes them.
#[test]
fn numbers_print_as_javascript_does() {
    use super::builder::{js_json_pretty, js_number};
    for (x, text) in [
        (2.0, "2"),
        (0.1, "0.1"),
        (-0.5, "-0.5"),
        (1e21, "1e+21"),
        (1.5e-7, "1.5e-7"),
        (1e-6, "0.000001"),
        (123.456, "123.456"),
        (12_345_678_901_234_567_890.0, "12345678901234567000"),
        (2f64.powi(53), "9007199254740992"),
        (1.25e30, "1.25e+30"),
        (-0.0, "0"),
    ] {
        assert_eq!(js_number(x), text, "{x}");
    }
    let value: serde_json::Value =
        serde_json::from_str(r#"{"a": 1.0, "b": [], "c": {}, "d": [1, "x\n"], "e": {"f": null}}"#)
            .unwrap();
    assert_eq!(
        js_json_pretty(&value),
        "{\n  \"a\": 1,\n  \"b\": [],\n  \"c\": {},\n  \"d\": [\n    1,\n    \"x\\n\"\n  ],\n  \"e\": {\n    \"f\": null\n  }\n}"
    );
}
