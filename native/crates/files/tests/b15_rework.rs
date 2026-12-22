// B15 rework: assertion descriptions and unary operators in .yml
// (bruno-filestore yml/common/assertions.ts), each raw body mode's own text,
// custom methods and trailing spaces after an operator.
use bruno_files::*;
use std::fs;
use tempfile::{tempdir, TempDir};

const BRU_HEAD: &str = "meta {\n  name: r\n  type: http\n  seq: 1\n}\n\n";
const YAML_HEAD: &str =
    "info:\n  name: r\n  type: http\n  seq: 1\n\nhttp:\n  method: GET\n  url: http://x\n";

fn doc(name: &str, input: &str) -> (TempDir, Document) {
    let dir = tempdir().unwrap();
    let path = dir.path().join(name);
    fs::write(&path, input).unwrap();
    (dir, Document::open(&path).unwrap())
}

fn assertion(name: &str, value: &str, description: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        enabled: true,
        description: description.into(),
        ..Default::default()
    }
}

#[test]
fn yaml_assertion_descriptions_read_and_write_like_assertions_ts() {
    let text = format!(
        "{YAML_HEAD}\nruntime:\n  assertions:\n    - expression: res.status\n      operator: eq\n      value: \"200\"\n      description: status ok\n    - expression: res.body\n      operator: isJson\n      description:\n        content: 日本語の説明\n        type: text/markdown\n    - expression: res.x\n      operator: eq\n      value: \"1\"\n      description: \"  \"\n"
    );
    let (_dir, mut d) = doc("r.yml", &text);
    let read: Vec<_> = d
        .request
        .assertions
        .iter()
        .map(|f| (f.value.as_str(), f.description.as_str()))
        .collect();
    // A blank description reads as none, a rich one as its content.
    assert_eq!(
        read,
        [
            ("eq 200", "status ok"),
            ("isJson", "日本語の説明"),
            ("eq 1", "")
        ]
    );
    d.request.assertions[0].description = "changed".into();
    d.request.assertions[1].description = "rich edited".into();
    d.request
        .assertions
        .push(assertion("res.y", "isNull", "new one"));
    d.request.assertions.push(assertion("res.z", "gt 1", ""));
    d.save().unwrap();
    let saved = fs::read_to_string(d.path()).unwrap();
    assert!(saved.contains("description: \"changed\""), "{saved}");
    // The rich description keeps its shape.
    assert!(saved.contains("content: \"rich edited\""), "{saved}");
    assert!(saved.contains("type: text/markdown"), "{saved}");
    assert!(saved.contains("description: new one"), "{saved}");
    let again = Document::open(d.path()).unwrap();
    assert_eq!(again.request.assertions, d.request.assertions);
    // A unary operator is written without a value, as Bruno does.
    let y = &saved[saved.find("expression: res.y").unwrap()..];
    let y = &y[..y.find("expression: res.z").unwrap()];
    assert!(!y.contains("value"), "{y}");
    // Clearing a description removes the key.
    let mut d = again;
    d.request.assertions[0].description.clear();
    d.save().unwrap();
    let saved = fs::read_to_string(d.path()).unwrap();
    assert!(!saved.contains("changed"), "{saved}");
    assert_eq!(
        Document::open(d.path()).unwrap().request.assertions,
        d.request.assertions
    );
}

#[test]
fn deleting_a_described_yaml_assertion_saves() {
    let text = format!(
        "{YAML_HEAD}\nruntime:\n  assertions:\n    - expression: res.status\n      operator: eq\n      value: \"200\"\n      description: status ok\n"
    );
    let (_dir, mut d) = doc("r.yml", &text);
    d.request.assertions.clear();
    d.save().unwrap();
    assert!(Document::open(d.path())
        .unwrap()
        .request
        .assertions
        .is_empty());
}

#[test]
fn an_operator_with_no_value_yet_saves() {
    // Picking `eq` over `isJson` leaves `eq ` (Bruno's `${op} ${value}`).
    for (name, text) in [
        (
            "r.bru",
            format!("{BRU_HEAD}get {{\n  url: http://x\n  body: none\n  auth: none\n}}\n\nassert {{\n  res.body: isJson\n}}\n"),
        ),
        (
            "r.yml",
            format!("{YAML_HEAD}\nruntime:\n  assertions:\n    - expression: res.body\n      operator: isJson\n"),
        ),
    ] {
        let (_dir, mut d) = doc(name, &text);
        d.request.assertions[0].value = "eq ".into();
        d.save().unwrap();
        assert_eq!(
            Document::open(d.path()).unwrap().request.assertions[0].value,
            "eq"
        );
    }
}

#[test]
fn custom_methods_take_any_upper_case_text() {
    for (name, text) in [
        (
            "r.bru",
            format!("{BRU_HEAD}get {{\n  url: http://x\n  body: none\n  auth: none\n}}\n"),
        ),
        ("r.yml", YAML_HEAD.to_owned()),
    ] {
        for method in ["M_SEARCH", "X.Y", "LOCK~1", "日本"] {
            let (_dir, mut d) = doc(name, &text);
            d.request.method = method.into();
            d.save().unwrap();
            assert_eq!(Document::open(d.path()).unwrap().request.method, method);
        }
        // Lower case, blank, padded or multi-line text cannot round-trip.
        for method in ["get", "", "  ", " PUT", "A\nB"] {
            let (_dir, mut d) = doc(name, &text);
            d.request.method = method.into();
            assert!(d.save().is_err(), "{method:?}");
        }
    }
}

#[test]
fn each_raw_mode_keeps_its_own_body_in_bru() {
    let text = format!(
        "{BRU_HEAD}post {{\n  url: http://x\n  body: json\n  auth: none\n}}\n\nbody:json {{\n  {{\"a\":1}}\n}}\n\nbody:text {{\n  hello 日本\n}}\n"
    );
    let (_dir, mut d) = doc("r.bru", &text);
    assert_eq!(
        d.request.inactive_bodies.get("text").map(String::as_str),
        Some("hello 日本")
    );
    assert!(d.request.switch_body_mode("text"));
    assert_eq!(d.request.body, "hello 日本");
    d.request.body = "bye".into();
    // No body: both texts are kept, as Bruno keeps body.json and body.text.
    assert!(d.request.switch_body_mode("none"));
    assert_eq!(d.request.body, "");
    d.save().unwrap();
    let saved = fs::read_to_string(d.path()).unwrap();
    assert!(saved.contains("body: none"), "{saved}");
    assert!(
        saved.contains("  bye\n") && saved.contains("{\"a\":1}"),
        "{saved}"
    );
    let mut d = Document::open(d.path()).unwrap();
    assert!(d.request.switch_body_mode("text"));
    assert_eq!(d.request.body, "bye");
    // Switching back and forth with no edit leaves the tab saved.
    d.request.switch_body_mode("none");
    assert!(!d.is_dirty());
    // A legacy `body` block is JSON's.
    let legacy = format!(
        "{BRU_HEAD}post {{\n  url: http://x\n  body: xml\n  auth: none\n}}\n\nbody {{\n  [1]\n}}\n\nbody:xml {{\n  <a/>\n}}\n"
    );
    let (_dir, mut d) = doc("l.bru", &legacy);
    d.request.switch_body_mode("json");
    assert_eq!(d.request.body, "[1]");
    d.request.body = "[2]".into();
    d.save().unwrap();
    let saved = fs::read_to_string(d.path()).unwrap();
    assert!(saved.contains("body {\n  [2]\n}"), "{saved}");
}

#[test]
fn yaml_keeps_only_the_active_body_but_switching_saves() {
    let text = format!(
        "{}  body:\n    type: json\n    data: '{{\"a\":1}}'\n",
        YAML_HEAD
    );
    let (_dir, mut d) = doc("r.yml", &text);
    assert!(d.request.inactive_bodies.is_empty());
    assert!(d.request.switch_body_mode("xml"));
    assert_eq!(d.request.body, "");
    d.request.body = "<a/>".into();
    d.save().unwrap();
    // In the session the JSON is still there, as in Bruno's draft.
    assert!(d.request.switch_body_mode("json"));
    assert_eq!(d.request.body, "{\"a\":1}");
    let again = Document::open(d.path()).unwrap();
    assert_eq!(
        (
            again.request.body_type.as_str(),
            again.request.body.as_str()
        ),
        ("xml", "<a/>")
    );
}
