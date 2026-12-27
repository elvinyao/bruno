//! QA B13b: Query Builder output against Bruno's `generateQueryString` +
//! `useQueryBuilder` (graphql-js `print`, then prettier 3 with the
//! placeholder lines dropped). The expected texts were worked out from
//! queryBuilder.js on the schema of its spec file; prettier's line
//! breaking was checked with the prettier 3.8 in /opt/node-tools.
use super::builder::{self, ArgValue, Tree};
use super::Schema;
use std::collections::BTreeSet;

/// queryBuilder.spec.js `BASIC_SCHEMA`, plus a few types for lists,
/// floats, interfaces and long input objects.
const SDL: &str = r#"
type Query {
  user(id: ID!): User
  users(limit: Int, offset: Int): [User!]!
  post(id: ID!): Post
  search(query: String!): SearchResult
  node(id: ID): Node
  byIds(ids: [ID!], weights: [Float]): [User]
  score(factor: Float, big: Int, flag: Boolean): Float
}
type Mutation {
  createUser(input: CreateUserInput!): User
  deleteUser(id: ID!): Boolean
  register(registration: RegistrationWithAVeryLongInputTypeName!): User
}
interface Node { id: ID! }
type User implements Node {
  id: ID!
  name: String!
  email: String
  age: Int
  active: Boolean
  role: Role
  posts: [Post!]
  friends: [User!]
}
type Post implements Node {
  id: ID!
  title: String!
  body: String
  author: User!
  comments: [Comment!]
}
type Comment { id: ID! text: String! author: User! }
enum Role { ADMIN USER MODERATOR }
union SearchResult = User | Post
input CreateUserInput {
  name: String!
  email: String!
  age: Int
  address: AddressInput
}
input AddressInput { street: String city: String! zip: String name: String }
input RegistrationWithAVeryLongInputTypeName {
  firstNameOfTheRegisteringPerson: String
  lastNameOfTheRegisteringPerson: String
  emailAddressOfThePerson: String
}
"#;

fn schema() -> Schema {
    Schema::from_sdl(SDL).expect("schema")
}

fn tree(selections: &[&str], enabled: &[&str], values: &[(&str, &str)]) -> Tree {
    Tree {
        selections: selections.iter().map(|s| (*s).to_owned()).collect(),
        enabled: enabled.iter().map(|s| (*s).to_owned()).collect(),
        values: values
            .iter()
            .map(|(k, v)| ((*k).to_owned(), ArgValue::One((*v).to_owned())))
            .collect(),
        ..Default::default()
    }
}

fn gen(t: &Tree) -> (String, String) {
    let out = builder::output(&schema(), t, "", "", &BTreeSet::new());
    (out.query, out.variables.unwrap_or_default())
}

#[test]
fn leaf_fields_in_schema_order() {
    // Ticked post before user, and name before id: the schema decides.
    let t = tree(
        &[
            "Query.post",
            "Query.post.title",
            "Query.user",
            "Query.user.name",
            "Query.user.id",
        ],
        &[],
        &[],
    );
    assert_eq!(
        gen(&t).0,
        "query User {\n  user {\n    id\n    name\n  }\n  post {\n    title\n  }\n}"
    );
}

#[test]
fn clashing_argument_names_take_the_field_name() {
    let t = tree(
        &["Query.user", "Query.user.id", "Query.post", "Query.post.id"],
        &["Query.user.id", "Query.post.id"],
        &[("Query.user.id", "1"), ("Query.post.id", "2")],
    );
    let (query, vars) = gen(&t);
    assert_eq!(
        query,
        "query User($id: ID!, $post_id: ID!) {\n  user(id: $id) {\n    id\n  }\n  post(id: $post_id) {\n    id\n  }\n}"
    );
    assert_eq!(vars, "{\n  \"id\": \"1\",\n  \"post_id\": \"2\"\n}");
}

#[test]
fn input_object_arguments_and_clashing_input_fields() {
    let t = tree(
        &["Mutation.createUser", "Mutation.createUser.name"],
        &[
            "Mutation.createUser.input",
            "Mutation.createUser.input.name",
            "Mutation.createUser.input.address",
            "Mutation.createUser.input.address.city",
            "Mutation.createUser.input.address.name",
        ],
        &[
            ("Mutation.createUser.input.name", "Alice"),
            ("Mutation.createUser.input.address.name", "Home"),
        ],
    );
    let (query, vars) = gen(&t);
    // `name` is taken by the outer input, so the address one becomes
    // `address_name` (Bruno's `${parent}_${field}`).
    assert_eq!(
        query,
        "mutation CreateUser($name: String!, $city: String!, $address_name: String) {\n  createUser(\n    input: { name: $name, address: { city: $city, name: $address_name } }\n  ) {\n    name\n  }\n}"
    );
    assert_eq!(
        vars,
        "{\n  \"name\": \"Alice\",\n  \"address_name\": \"Home\"\n}"
    );
}

#[test]
fn union_members_and_an_empty_member() {
    let t = tree(
        &[
            "Query.search",
            "Query.search.__on_User",
            "Query.search.__on_Post",
            "Query.search.__on_Post.title",
        ],
        &["Query.search.query"],
        &[("Query.search.query", "test")],
    );
    let (query, vars) = gen(&t);
    assert_eq!(
        query,
        "query Search($query: String!) {\n  search(query: $query) {\n    ... on User {\n    }\n    ... on Post {\n      title\n    }\n  }\n}"
    );
    assert_eq!(vars, "{\n  \"query\": \"test\"\n}");
}

#[test]
fn interface_fields() {
    let t = tree(&["Query.node", "Query.node.id"], &[], &[]);
    assert_eq!(gen(&t).0, "query Node {\n  node {\n    id\n  }\n}");
}

#[test]
fn coercion_like_parse_int_and_booleans() {
    let t = tree(
        &["Query.users", "Query.users.id"],
        &["Query.users.limit", "Query.users.offset"],
        &[("Query.users.limit", " 12abc"), ("Query.users.offset", "x")],
    );
    // parseInt(" 12abc") = 12; parseInt("x") is NaN, so the text stays.
    assert_eq!(gen(&t).1, "{\n  \"limit\": 12,\n  \"offset\": \"x\"\n}");
    for (text, want) in [("true", "true"), ("True", "false"), ("1", "false")] {
        let t = tree(
            &["Query.score"],
            &["Query.score.flag"],
            &[("Query.score.flag", text)],
        );
        assert_eq!(gen(&t).1, format!("{{\n  \"flag\": {want}\n}}"), "{text}");
    }
    // parseFloat: leading number only.
    let t = tree(
        &["Query.score"],
        &["Query.score.factor"],
        &[("Query.score.factor", "1.25e1kg")],
    );
    assert_eq!(gen(&t).1, "{\n  \"factor\": 12.5\n}");
}

#[test]
fn list_arguments_drop_empty_items() {
    let mut t = tree(
        &["Query.byIds", "Query.byIds.id"],
        &["Query.byIds.ids"],
        &[],
    );
    t.set_value(
        "Query.byIds.ids",
        ArgValue::List(vec!["1".into(), String::new(), "2".into()]),
    );
    let (query, vars) = gen(&t);
    assert_eq!(
        query,
        "query ByIds($ids: [ID!]) {\n  byIds(ids: $ids) {\n    id\n  }\n}"
    );
    assert_eq!(vars, "{\n  \"ids\": [\n    \"1\",\n    \"2\"\n  ]\n}");
    // Only empty items: the variable is declared but gets no value.
    t.set_value("Query.byIds.ids", ArgValue::List(vec![String::new()]));
    assert_eq!(gen(&t).1, "");
}

/// parseFloat("2") is the number 2, which JSON.stringify writes as `2`;
/// serde_json writes an f64 2.0 as `2.0`.
#[test]
fn whole_floats_print_without_a_fraction() {
    let t = tree(
        &["Query.score"],
        &["Query.score.factor"],
        &[("Query.score.factor", "2")],
    );
    assert_eq!(gen(&t).1, "{\n  \"factor\": 2\n}");
}

/// parseInt keeps going past i64 (a float); the port leaves the text.
#[test]
fn huge_ints_are_numbers() {
    let t = tree(
        &["Query.score"],
        &["Query.score.big"],
        &[("Query.score.big", "12345678901234567890")],
    );
    assert_eq!(gen(&t).1, "{\n  \"big\": 12345678901234567000\n}");
}

/// prettier breaks an input object that is still too long once the
/// arguments are on their own lines.
#[test]
fn long_input_objects_break_like_prettier() {
    let t = tree(
        &["Mutation.register", "Mutation.register.id"],
        &[
            "Mutation.register.registration",
            "Mutation.register.registration.firstNameOfTheRegisteringPerson",
            "Mutation.register.registration.lastNameOfTheRegisteringPerson",
        ],
        &[],
    );
    // prettier 3.8 output for the same operation.
    assert_eq!(
        gen(&t).0,
        "mutation Register(\n  $firstNameOfTheRegisteringPerson: String\n  $lastNameOfTheRegisteringPerson: String\n) {\n  register(\n    registration: {\n      firstNameOfTheRegisteringPerson: $firstNameOfTheRegisteringPerson\n      lastNameOfTheRegisteringPerson: $lastNameOfTheRegisteringPerson\n    }\n  ) {\n    id\n  }\n}"
    );
}

#[test]
fn existing_operation_names_are_kept_per_root() {
    let t = tree(&["Query.user", "Query.user.id"], &[], &[]);
    let out = builder::output(
        &schema(),
        &t,
        "mutation Keep { deleteUser(id: 1) }\nquery MyCustom { user { id } }",
        "",
        &BTreeSet::new(),
    );
    assert_eq!(out.query, "query MyCustom {\n  user {\n    id\n  }\n}");
    // An anonymous operation has no name to keep.
    let out = builder::output(&schema(), &t, "query { user { id } }", "", &BTreeSet::new());
    assert!(out.query.starts_with("query User {"), "{}", out.query);
}

#[test]
fn variables_merge_into_the_users_json() {
    let t = tree(
        &["Query.user", "Query.user.id"],
        &["Query.user.id"],
        &[("Query.user.id", "7")],
    );
    let prev: BTreeSet<String> = ["limit".to_owned()].into();
    let out = builder::output(
        &schema(),
        &t,
        "",
        "{\"mine\": 1, \"limit\": 5, \"id\": \"old\"}",
        &prev,
    );
    // `limit` was generated before and is gone; `id` keeps its place.
    assert_eq!(
        out.variables.as_deref(),
        Some("{\n  \"mine\": 1,\n  \"id\": \"7\"\n}")
    );
    // Variables that are not JSON are left alone.
    let out = builder::output(&schema(), &t, "", "{\"a\":", &prev);
    assert_eq!(out.variables, None);
    // Unticking everything empties the query and drops the generated
    // variables only.
    let out = builder::output(
        &schema(),
        &Tree::default(),
        "query User { user(id: $id) { id } }",
        "{\"id\": \"7\", \"mine\": 1}",
        &["id".to_owned()].into(),
    );
    assert_eq!(out.query, "");
    assert_eq!(out.variables.as_deref(), Some("{\n  \"mine\": 1\n}"));
}

/// JS `delete existing[name]` keeps the other keys in order; serde_json's
/// `Map::remove` with preserve_order is a swap_remove.
#[test]
fn dropping_a_stale_variable_keeps_key_order() {
    let merged = builder::merge_variables(
        "{\"a\": 1, \"old\": 2, \"b\": 3, \"c\": 4}",
        serde_json::Map::new(),
        &["old".to_owned()].into(),
    );
    assert_eq!(
        merged.as_deref(),
        Some("{\n  \"a\": 1,\n  \"b\": 3,\n  \"c\": 4\n}")
    );
}

#[test]
fn query_read_back_round_trips() {
    let s = schema();
    for (selections, enabled, values) in [
        (
            vec![
                "Query.user",
                "Query.user.id",
                "Query.user.posts",
                "Query.user.posts.title",
            ],
            vec!["Query.user.id"],
            vec![("Query.user.id", "1")],
        ),
        (
            vec![
                "Query.search",
                "Query.search.__on_Post",
                "Query.search.__on_Post.title",
            ],
            vec!["Query.search.query"],
            vec![("Query.search.query", "x")],
        ),
    ] {
        let t = tree(&selections, &enabled, &values);
        let (query, vars) = gen(&t);
        let back = builder::read(&query, &s, &vars).expect("reads");
        assert_eq!(back.selections, t.selections, "{query}");
        assert_eq!(back.enabled, t.enabled, "{query}");
        assert_eq!(back.values, t.values, "{query}");
    }
}

#[test]
fn large_schemas_do_not_blow_up() {
    // A wide, deep schema: 300 types each with 40 fields pointing on.
    let mut sdl = String::from("type Query {\n");
    for i in 0..40 {
        sdl.push_str(&format!("  f{i}(a{i}: Int): T0\n"));
    }
    sdl.push_str("}\n");
    for t in 0..300 {
        sdl.push_str(&format!("type T{t} {{\n"));
        for f in 0..40 {
            sdl.push_str(&format!("  f{f}: T{}\n  s{f}: String\n", (t + 1) % 300));
        }
        sdl.push_str("}\n");
    }
    let s = Schema::from_sdl(&sdl).unwrap();
    // Tick a path 200 levels deep and every root field.
    let mut t = Tree::default();
    let mut path = String::from("Query.f0");
    for _ in 0..200 {
        t.selections.insert(path.clone());
        path.push_str(".f0");
    }
    t.selections.insert(path.clone());
    t.selections.insert(format!("{path}.s1"));
    for i in 0..40 {
        t.selections.insert(format!("Query.f{i}"));
        t.enabled.insert(format!("Query.f{i}.a{i}"));
    }
    let start = std::time::Instant::now();
    let out = builder::output(&s, &t, "", "", &BTreeSet::new());
    assert!(out.query.contains("s1"));
    assert!(start.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(2)));
    // Reading a 200-deep query back must not panic (graphql_parser stops
    // at its recursion limit); a 40-deep one reads.
    let _ = builder::read(&out.query, &s, "");
    let mut t = Tree::default();
    let mut path = String::from("Query.f0");
    for _ in 0..40 {
        t.selections.insert(path.clone());
        path.push_str(".f0");
    }
    let out = builder::output(&s, &t, "", "", &BTreeSet::new());
    assert_eq!(
        builder::read(&out.query, &s, "").map(|b| b.selections),
        Some(t.selections)
    );
}
