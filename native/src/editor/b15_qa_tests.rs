//! QA B15: assertion operators, the body mode menu, the custom method box
//! and the OAuth 1 private key warning, against Bruno's JS.

use super::assert::{is_unary, parse, with_operator, with_value, OPERATORS, UNARY};
use bruno_files::{Document, Field};
use eframe::egui::{self, CentralPanel, RawInput};
use std::fs;

const BRU_HEAD: &str = "meta {\n  name: r\n  type: http\n  seq: 1\n}\n\n";

fn write(dir: &std::path::Path, name: &str, text: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path
}

#[test]
fn parse_matches_parse_assertion_operator_for_every_operator() {
    for op in OPERATORS {
        let stored = format!("{op} 1 2");
        let (got, value) = parse(&stored);
        assert_eq!(got, op);
        // JS: `str.split(' ')`, unary drops the rest, else `rest.join(' ')`.
        assert_eq!(value, if is_unary(op) { "" } else { "1 2" }, "{op}");
    }
    // Only a space splits, as `split(' ')`: a tab keeps the whole text.
    assert_eq!(parse("gt\t5"), ("eq", "gt\t5"));
    // Case matters.
    assert_eq!(parse("EQ 1"), ("eq", "EQ 1"));
    // A leading space means an empty first word: `eq` and the whole text.
    assert_eq!(parse(" eq 1"), ("eq", " eq 1"));
    // Multi-space values keep their spaces.
    assert_eq!(parse("contains  a  b "), ("contains", " a  b "));
    assert_eq!(UNARY.len(), 12);
}

#[test]
fn operator_and_value_edits_compose_like_assertion_row() {
    // `isUnaryAssertionOperator(op) ? op : `${op} ${value}``
    assert_eq!(
        with_operator("contains 日本", "notContains"),
        "notContains 日本"
    );
    assert_eq!(with_operator("isNull", "isArray"), "isArray");
    assert_eq!(with_operator("plain text", "neq"), "neq plain text");
    // `${operator} ${newValue}`
    assert_eq!(with_value("between 1,2", "3, 9"), "between 3, 9");
    assert_eq!(with_value("matches ^a", ""), "matches ");
}

#[test]
fn assertions_round_trip_through_bru() {
    let dir = tempfile::tempdir().unwrap();
    let text = format!(
        "{BRU_HEAD}get {{\n  url: http://x\n  body: none\n  auth: none\n}}\n\nassert {{\n  res.status: eq 200\n  res.body: isJson\n  res.body.名: contains 日本\n  ~res.headers.x: matches ^a b$\n}}\n"
    );
    let path = write(dir.path(), "r.bru", &text);
    let mut doc = Document::open(&path).unwrap();
    let values: Vec<_> = doc
        .request
        .assertions
        .iter()
        .map(|f| (f.name.as_str(), f.value.as_str(), f.enabled))
        .collect();
    assert_eq!(
        values,
        [
            ("res.status", "eq 200", true),
            ("res.body", "isJson", true),
            ("res.body.名", "contains 日本", true),
            ("res.headers.x", "matches ^a b$", false),
        ]
    );
    // Operator edits through the menu, then save and reload.
    let a = &mut doc.request.assertions;
    a[0].value = with_operator(&a[0].value, "gte");
    a[2].value = with_operator(&a[2].value, "isString");
    a[3].value = with_value(&a[3].value, "x{{v}}");
    doc.save().unwrap();
    let again = Document::open(&path).unwrap();
    let values: Vec<_> = again
        .request
        .assertions
        .iter()
        .map(|f| f.value.as_str())
        .collect();
    assert_eq!(values, ["gte 200", "isJson", "isString", "matches x{{v}}"]);
}

#[test]
fn switching_from_a_unary_operator_still_saves() {
    let dir = tempfile::tempdir().unwrap();
    let text = format!(
        "{BRU_HEAD}get {{\n  url: http://x\n  body: none\n  auth: none\n}}\n\nassert {{\n  res.body: isJson\n}}\n"
    );
    let path = write(dir.path(), "r.bru", &text);
    let mut doc = Document::open(&path).unwrap();
    let v = &mut doc.request.assertions[0].value;
    *v = with_operator(v, "eq");
    assert_eq!(*v, "eq ");
    // JS writes `res.body: eq ` and the row reloads as operator eq, value ''.
    doc.save().unwrap();
}

#[test]
fn custom_methods_with_token_punctuation_save() {
    let dir = tempfile::tempdir().unwrap();
    let text = format!("{BRU_HEAD}get {{\n  url: http://x\n  body: none\n  auth: none\n}}\n");
    let path = write(dir.path(), "r.bru", &text);
    let mut doc = Document::open(&path).unwrap();
    let mut method = doc.request.method.clone();
    let custom = super::method::start(&mut method);
    method.push_str("m_search");
    super::method::finish(&mut method, custom, super::method::Close::Enter);
    assert_eq!(method, "M_SEARCH");
    doc.request.method = method;
    doc.save().unwrap();
    assert_eq!(Document::open(&path).unwrap().request.method, "M_SEARCH");
}

#[test]
fn custom_method_box_follows_http_method_selector() {
    use super::method::{finish, start, typed, Close};
    // Typing upper-cases as it goes (handleInputChange).
    let mut m = "GET".to_owned();
    let c = start(&mut m);
    m.push_str("propfind");
    typed(&mut m);
    assert_eq!(m, "PROPFIND");
    finish(&mut m, c, Close::Leave);
    assert_eq!(m, "PROPFIND");
    // A plain custom method saves.
    let dir = tempfile::tempdir().unwrap();
    let text = format!("{BRU_HEAD}get {{\n  url: http://x\n  body: none\n  auth: none\n}}\n");
    let path = write(dir.path(), "r.bru", &text);
    let mut doc = Document::open(&path).unwrap();
    doc.request.method = m;
    doc.save().unwrap();
    assert_eq!(Document::open(&path).unwrap().request.method, "PROPFIND");
}

#[test]
fn whitespace_only_custom_method_is_kept_like_js() {
    use super::method::{finish, start, Close};
    let mut m = "POST".to_owned();
    let c = start(&mut m);
    m.push_str("  ");
    finish(&mut m, c, Close::Enter);
    assert_eq!(m, "  ");
}

#[test]
fn switching_body_mode_shows_that_modes_stored_body() {
    let dir = tempfile::tempdir().unwrap();
    let text = format!(
        "{BRU_HEAD}post {{\n  url: http://x\n  body: json\n  auth: none\n}}\n\nbody:json {{\n  {{\"a\":1}}\n}}\n\nbody:xml {{\n  <a/>\n}}\n"
    );
    let path = write(dir.path(), "r.bru", &text);
    let mut doc = Document::open(&path).unwrap();
    assert_eq!(doc.request.body, "{\"a\":1}");
    // What the mode menu does.
    assert!(doc.request.switch_body_mode("xml"));
    assert_eq!(doc.request.body, "<a/>");
    doc.save().unwrap();
    // Back to JSON: its own body again, and both blocks kept.
    assert!(doc.request.switch_body_mode("json"));
    assert_eq!(doc.request.body, "{\"a\":1}");
    doc.request.body = "{\"a\":2}".into();
    assert!(doc.request.switch_body_mode("xml"));
    doc.save().unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("body: xml"), "{saved}");
    assert!(
        saved.contains("{\"a\":2}") && saved.contains("<a/>"),
        "{saved}"
    );
}

#[test]
fn body_mode_switch_to_a_mode_with_no_stored_body_saves() {
    // With no stored block for the new mode the body starts empty; the old
    // block stays in the file (JS keeps it too).
    let dir = tempfile::tempdir().unwrap();
    let text = format!(
        "{BRU_HEAD}post {{\n  url: http://x\n  body: json\n  auth: none\n}}\n\nbody:json {{\n  {{\"a\":1}}\n}}\n"
    );
    let path = write(dir.path(), "r.bru", &text);
    let mut doc = Document::open(&path).unwrap();
    doc.request.switch_body_mode("text");
    // As in Bruno, a mode with nothing stored starts empty.
    assert_eq!(doc.request.body, "");
    doc.save().unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("body: text"), "{saved}");
    assert!(saved.contains("body:json {"), "{saved}");
    // Back to JSON: its stored block comes back, so it saves.
    let mut doc = Document::open(&path).unwrap();
    doc.request.switch_body_mode("json");
    assert_eq!(doc.request.body, "{\"a\":1}");
    doc.save().unwrap();
}

#[test]
fn prettify_keeps_cjk_and_variables() {
    let mut req = bruno_files::Request {
        body_type: "json".into(),
        body: "{\"名\":\"日本\",\"v\":{{x}}}".into(),
        ..Default::default()
    };
    assert_eq!(super::body::prettify_body(&mut req), Ok(true));
    assert_eq!(req.body, "{\n  \"名\": \"日本\",\n  \"v\": {{x}}\n}");
    // Deep or odd input does not panic.
    let mut deep = bruno_files::Request {
        body_type: "json".into(),
        body: "[".repeat(10_000) + &"]".repeat(10_000),
        ..Default::default()
    };
    let _ = super::body::prettify_body(&mut deep);
    let mut bad = bruno_files::Request {
        body_type: "xml".into(),
        body: "<a>\u{0}</a".into(),
        ..Default::default()
    };
    let _ = super::body::prettify_body(&mut bad);
}

/// The OAuth 1 panel's paint, to see whether the warning icon is drawn.
fn oauth1_shapes(private_key: &str) -> String {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    crate::theme::set_sensitive_hint(crate::sensitive::icon);
    let mut fields = vec![
        Field {
            name: "signatureMethod".into(),
            value: "RSA-SHA256".into(),
            enabled: true,
            ..Default::default()
        },
        Field {
            name: "privateKey".into(),
            value: private_key.into(),
            enabled: true,
            ..Default::default()
        },
    ];
    let mut shapes = String::new();
    for _ in 0..2 {
        let out = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                super::oauth1::panel(ui, &mut fields);
            });
        });
        shapes = format!("{:?}", out.shapes);
    }
    shapes
}

#[test]
fn oauth1_private_key_text_warns() {
    let warn = format!("{:?}", crate::theme::warning());
    assert!(oauth1_shapes("-----BEGIN PRIVATE KEY-----").contains(&warn));
    assert!(!oauth1_shapes("{{process.env.KEY}}").contains(&warn));
}

#[test]
fn oauth1_private_key_file_reference_does_not_warn() {
    let warn = format!("{:?}", crate::theme::warning());
    assert!(!oauth1_shapes("@file(/keys/k.pem)").contains(&warn));
    // Not a whole reference: plain text, which warns.
    assert!(oauth1_shapes("@file(/keys/k.pem").contains(&warn));
}
