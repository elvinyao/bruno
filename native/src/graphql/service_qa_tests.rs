//! QA B13b: the GraphQL editor's completion, card and lint on text with
//! CJK characters, several lines and broken syntax: byte offsets stay on
//! character boundaries and nothing panics.
use super::builder_tests::schema;
use super::service::{complete, info, lint, place_at};

fn boundaries(text: &str) -> Vec<usize> {
    (0..=text.len())
        .filter(|i| text.is_char_boundary(*i))
        .collect()
}

const TEXTS: &[&str] = &[
    "# 日本語のコメント\nquery 検索($id: ID!) {\n  user(id: \"ユーザー😀\") {\n    name\n    friends { na }\n  }\n}",
    "{ users(filter: { name: \"東京\", nested: { min: 1 } }) { id } }",
    "query {\n  search(term: \"\"\"\n多行\n\"\"\") {\n    ... on User { 名前 }\n  }\n}",
    "{ user(id: \"unterminated 日本",
    "{ user(id: 1) { ... on }",
    "{{{{((((\"\"\"",
    "query ($: ) { user(id: $) { } }",
    "fragment F on User { name }\n{ user(id: 1) { ...F } }",
    "\u{feff}{ user(id: 1) { name } }",
    "{ users(role: ) }",
    "mutation { createUser(input: { name: \"é\", role: ADMIN }) { id } }",
    "",
    "   \n\t",
];

#[test]
fn every_position_is_safe() {
    let s = schema();
    for text in TEXTS {
        for at in boundaries(text) {
            let result = std::panic::catch_unwind(|| {
                let (_, word) = place_at(&s, text, at);
                assert!(text.is_char_boundary(word.start) && text.is_char_boundary(word.end));
                assert!(word.start <= word.end && word.end <= text.len());
                if let Some(list) = complete(&s, text, at) {
                    assert!(text.is_char_boundary(list.replace.start));
                    assert!(text.is_char_boundary(list.replace.end));
                    assert!(list.replace.end <= text.len());
                }
                if let Some(card) = info(&s, text, at) {
                    assert!(text.is_char_boundary(card.range.start));
                    assert!(text.is_char_boundary(card.range.end));
                }
            });
            assert!(result.is_ok(), "panic at {at} in {text:?}");
        }
        let _ = lint(Some(&s), text);
        let _ = lint(None, text);
    }
}

#[test]
fn completion_after_cjk_text() {
    let s = schema();
    let text = "# 日本語\n{ user(id: \"東京\") { na";
    let list = complete(&s, text, text.len()).expect("hints");
    assert_eq!(&text[list.replace.clone()], "na");
    let labels: Vec<_> = list.hints.iter().map(|h| h.label.as_str()).collect();
    assert_eq!(labels, ["name", "__typename"]);
    // In the middle of a CJK string: no hints.
    let at = text.find("京").unwrap();
    assert!(complete(&s, text, at).is_none_or(|l| l.hints.is_empty()));
}

#[test]
fn card_after_cjk_lines() {
    let s = schema();
    let text = "# コメント\n# もう一行 😀\n{\n  user(id: \"東\") {\n    name\n  }\n}";
    let at = text.find("name").unwrap() + 2;
    let card = info(&s, text, at).expect("card");
    assert_eq!(card.title, "User.name: String");
    assert_eq!(&text[card.range.clone()], "name");
}

#[test]
fn lint_lines_count_lines_not_bytes() {
    let s = schema();
    let text = "# 日本語\n# 中文\n{\n  user(id: 1) {\n    nmae\n  }\n}";
    let error = lint(Some(&s), text).expect("error");
    assert_eq!(error.line, 4);
    assert!(error
        .message
        .starts_with("Cannot query field \"nmae\" on type \"User\"."));
    // A syntax error after CJK text is on its own line.
    let error = lint(Some(&s), "# 日本語\n{\n  user(id: 1) {\n    name(\n}").expect("syntax");
    assert!(
        error.message.starts_with("Syntax Error"),
        "{}",
        error.message
    );
    assert!(error.line >= 3, "{}", error.line);
    // A valid query has no error.
    assert!(lint(Some(&s), "# 日本語\n{ user(id: \"東\") { name } }").is_none());
}

/// graphql-js adds suggestions to an unknown field
/// (`Did you mean "name"?`), which Bruno's lint shows.
#[test]
fn unknown_field_suggests_names() {
    let error = lint(Some(&schema()), "{ user(id: 1) { nam } }").expect("error");
    assert_eq!(
        error.message,
        "Cannot query field \"nam\" on type \"User\". Did you mean \"name\"?"
    );
}

/// graphql_parser stops at 50 nested brackets; graphql-js parses deeper
/// queries, so the editor marks a valid deep query as a syntax error.
#[test]
fn deep_queries_are_not_syntax_errors() {
    let mut text = String::from("{ user(id: 1) ");
    for _ in 0..60 {
        text.push_str("{ friends ");
    }
    text.push_str("{ name }");
    for _ in 0..60 {
        text.push_str(" }");
    }
    text.push_str(" }");
    assert_eq!(lint(Some(&schema()), &text), None);
}
