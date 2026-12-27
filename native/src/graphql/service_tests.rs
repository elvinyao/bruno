//! B13: GraphQL completion, information card, lint and editor helpers on
//! the sample schema.
use super::builder_tests::schema;
use super::docs::Nav;
use super::service::{complete, info, lint, nav_of, place_at, GraphqlService, Place};
use crate::codeedit::Service;

/// The labels offered with the caret at `|`.
fn labels(src: &str) -> Vec<String> {
    let at = src.find('|').expect("caret");
    let text = src.replacen('|', "", 1);
    complete(&schema(), &text, at)
        .map(|c| c.hints.into_iter().map(|h| h.label).collect())
        .unwrap_or_default()
}

#[test]
fn completes_fields_arguments_values_and_types() {
    assert_eq!(
        labels("{ |"),
        ["user", "item", "users", "search", "node", "__typename"]
    );
    assert_eq!(labels("query { us|"), ["user", "users"]);
    assert_eq!(labels("{ user(id: 1) { na| } }"), ["name", "__typename"]);
    assert_eq!(
        labels("{ user(id: 1) { friends { |"),
        ["id", "name", "role", "friends", "posts", "__typename"]
    );
    assert_eq!(labels("{ user(|"), ["id", "verbose"]);
    assert_eq!(labels("{ user(id: 1, v|"), ["verbose"]);
    assert_eq!(labels("{ users(role: |"), ["ADMIN", "USER"]);
    assert_eq!(labels("{ user(verbose: |"), ["true", "false"]);
    assert_eq!(labels("{ users(filter: { |"), ["name", "age", "nested"]);
    assert_eq!(labels("{ users(filter: { nested: { m|"), ["min", "max"]);
    assert_eq!(labels("mutation { |"), ["createUser", "__typename"]);
    assert_eq!(labels("{ search(term: \"x\") { ... on |"), ["User", "Post"]);
    assert_eq!(
        labels("{ search(term: \"x\") { ...|"),
        ["on", "User", "Post"]
    );
    assert_eq!(
        labels("|"),
        ["query", "mutation", "subscription", "fragment", "{"]
    );
    assert!(labels("query Op($id: |").contains(&"ID".to_owned()));
    // Aliases: the field after the alias.
    assert_eq!(labels("{ me: us|"), ["user", "users"]);
    // Nothing inside strings or comments, or after a variable sign.
    assert!(labels("{ user(id: \"us|").is_empty());
    assert!(labels("{ # us|").is_empty());
    assert!(labels("{ user(id: $|").is_empty());
    // A name that is already whole offers nothing more.
    assert!(labels("{ me: user(id: 1) { role|").is_empty());
    // The replaced range is the name being typed.
    let c = complete(&schema(), "{ us }", 4).unwrap();
    assert_eq!(c.replace, 2..4);
    assert_eq!(c.hints[0].detail, "User");
    assert_eq!(c.hints[1].detail, "[User!]!");
    assert_eq!(
        place_at(&schema(), "{ user(id: 1) { friends(first: ", 31).0,
        Place::Value(Some("Int".into()))
    );
}

#[test]
fn information_and_jumps() {
    let s = schema();
    let text = "{ user(id: 1) { name friends { role } } users(role: ADMIN) { id } }";
    let at = |word: &str| text.find(word).unwrap() + 1;
    let card = info(&s, text, at("name")).unwrap();
    assert_eq!(card.title, "User.name: String");
    assert_eq!(card.doc, "The display name");
    assert_eq!(
        nav_of(card.jump.as_deref().unwrap()),
        Nav::Field("User".into(), "name".into())
    );
    let card = info(&s, text, at("user")).unwrap();
    assert_eq!(card.title, "Query.user: User");
    let card = info(&s, text, at("id:")).unwrap();
    assert_eq!(card.title, "Query.user(id: ID!)");
    let card = info(&s, text, at("ADMIN")).unwrap();
    assert_eq!(card.title, "Role.ADMIN");
    assert_eq!(
        nav_of(card.jump.as_deref().unwrap()),
        Nav::Type("Role".into())
    );
    let card = info(&s, text, at("role }")).unwrap();
    assert_eq!(card.title, "User.role: Role");
    assert!(info(&s, text, 0).is_none());
    assert!(info(&s, "{ nope }", 3).is_none());
    assert_eq!(nav_of(""), Nav::Root);
}

#[test]
fn lint_errors() {
    let s = schema();
    assert_eq!(lint(Some(&s), ""), None);
    assert_eq!(lint(Some(&s), "{ user(id: 1) { name } }"), None);
    let e = lint(Some(&s), "{\n  user(id: 1) {\n    nope\n  }\n}").unwrap();
    assert_eq!(
        (e.line, e.message.as_str()),
        (
            2,
            // graphql-js suggestionList: both within distance 2 of "nope".
            "Cannot query field \"nope\" on type \"User\". Did you mean \"name\" or \"role\"?"
        )
    );
    let e = lint(Some(&s), "{\n user { name } }").unwrap();
    assert_eq!(
        e.message,
        "Field \"user\" argument \"id\" of type \"ID!\" is required, but it was not provided."
    );
    let e = lint(Some(&s), "{ user(id: 1, x: 2) { name } }").unwrap();
    assert_eq!(e.message, "Unknown argument \"x\" on field \"Query.user\".");
    let e = lint(Some(&s), "{ user(id: 1) }").unwrap();
    assert!(e
        .message
        .starts_with("Field \"user\" of type \"User\" must have a selection of subfields."));
    let e = lint(Some(&s), "{ user(id: 1) { name { x } } }").unwrap();
    assert!(e.message.contains("must not have a selection"));
    let e = lint(Some(&s), "{ search(term: \"\") { ... on Nope { id } } }").unwrap();
    assert_eq!(e.message, "Unknown type \"Nope\".");
    let e = lint(Some(&s), "query {\n  user(\n").unwrap();
    assert!(e.message.starts_with("Syntax Error"));
    assert!(e.line <= 2);
    // Without a schema only syntax is checked.
    assert_eq!(lint(None, "{ anything }"), None);
    assert!(lint(None, "{ a").is_some());
    let service = GraphqlService {
        schema: Some(&s),
        generation: 3,
    };
    assert_eq!(service.stamp(), 3);
    assert!(service.opens_on("a") && service.opens_on("(") && service.opens_on("@"));
    assert!(!service.opens_on(" ") && !service.opens_on("ab") && !service.opens_on("{"));
}

#[test]
fn completion_cost_on_a_large_query() {
    let s = schema();
    let mut text = String::from("{\n");
    for _ in 0..5000 {
        text.push_str("  user(id: 1) { name friends { id } }\n");
    }
    let at = text.len();
    text.push_str("}\n");
    let start = std::time::Instant::now();
    let c = complete(&s, &text, at);
    let _ = lint(Some(&s), &text);
    assert!(c.is_some());
    assert!(start.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs_f64(1.5)));
}

#[test]
fn schema_cache_restores_by_url() {
    use super::cache;
    use super::Panel;
    use bruno_files::Request;
    let dir = tempfile::tempdir().unwrap();
    // The file is keyed by URL, stable between runs.
    assert_eq!(
        cache::file(dir.path(), "https://e.com/graphql"),
        cache::file(dir.path(), " https://e.com/graphql ")
    );
    assert_ne!(
        cache::file(dir.path(), "https://e.com/graphql"),
        cache::file(dir.path(), "https://e.com/other")
    );
    cache::save(dir.path(), "", "x").unwrap();
    assert_eq!(cache::load(dir.path(), ""), None);
    cache::save(dir.path(), "https://e.com/bad", "not a schema {").unwrap();
    assert!(cache::load(dir.path(), "https://e.com/bad").is_some());

    cache::set_dir(Some(dir.path().to_owned()));
    let ctx = eframe::egui::Context::default();
    crate::theme::install(&ctx);
    let mut req = Request {
        url: "https://e.com/graphql".into(),
        body_type: "graphql".into(),
        ..Default::default()
    };
    let frame = |panel: &mut Panel, req: &mut Request| {
        let _ = ctx.run(Default::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                ui.horizontal(|ui| panel.toolbar(ui, req, false));
            });
        });
    };
    // Loading a schema file keeps it for the URL.
    let file = dir.path().join("schema.graphql");
    std::fs::write(&file, super::builder_tests::SDL).unwrap();
    let mut first = Panel::default();
    frame(&mut first, &mut req);
    first.load_path_for_test(&ctx, file);
    let wait = |f: &mut dyn FnMut() -> bool| {
        for _ in 0..200 {
            if f() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        false
    };
    assert!(wait(&mut || !first.poll_file_for_test()));
    assert!(first.schema().is_some());
    assert!(wait(&mut || cache::load(dir.path(), &req.url).is_some()));
    // A new panel on the same URL has it again, without a toast.
    let mut second = Panel::default();
    assert!(wait(&mut || {
        frame(&mut second, &mut req);
        second.schema().is_some()
    }));
    assert!(second.take_toasts().is_empty());
    // A cached schema that no longer reads is dropped.
    req.url = "https://e.com/bad".into();
    let mut third = Panel::default();
    assert!(wait(&mut || {
        frame(&mut third, &mut req);
        cache::load(dir.path(), "https://e.com/bad").is_none()
    }));
    assert!(third.schema().is_none());
    cache::set_dir(None);
}

/// graphql-js `didYouMean` wording and its type suggestions on a union.
#[test]
fn lint_suggestions_follow_graphql_js() {
    use super::Schema;
    let s = Schema::from_file(
        "type Query { search: [R] node: N }\nunion R = A | B\ninterface N { id: ID }\ntype A implements N { id: ID title: String }\ntype B { title: String size1: Int size2: Int size10: Int size3: Int size4: Int }",
    )
    .unwrap();
    let e = lint(Some(&s), "{ search { title } }").unwrap();
    assert_eq!(
        e.message,
        "Cannot query field \"title\" on type \"R\". Did you mean to use an inline fragment on \"A\" or \"B\"?"
    );
    let e = lint(Some(&s), "{ search { ... on B { size } } }").unwrap();
    assert_eq!(
        e.message,
        "Cannot query field \"size\" on type \"B\". Did you mean \"size1\", \"size2\", \"size3\", \"size4\", or \"size10\"?"
    );
    let e = lint(Some(&s), "{ search { ... on A { xyzzy } } }").unwrap();
    assert_eq!(e.message, "Cannot query field \"xyzzy\" on type \"A\".");
}
