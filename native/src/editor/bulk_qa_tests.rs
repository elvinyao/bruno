//! QA B5: Bulk Edit text (bulkKeyValueUtils + BulkEditor preserveMetadata),
//! header and variable row checks (headerNameRegex, headerValueRegex,
//! variableNameRegex) and folder tag hints, compared with Bruno's JS.
use super::*;
use crate::editor::logic::{header_error, tag_hints, variable_error, Cell};

fn row(name: &str, value: &str, enabled: bool) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        enabled,
        ..Default::default()
    }
}

type Row = (String, String, bool);

fn parsed(text: &str) -> Vec<Row> {
    parse(text, &[])
        .into_iter()
        .map(|f| (f.name, f.value, f.enabled))
        .collect()
}

fn t(name: &str, value: &str, enabled: bool) -> Row {
    (name.into(), value.into(), enabled)
}

/// Expected values computed with parseBulkKeyValue.
#[test]
fn parse_matches_parse_bulk_key_value() {
    let cases: [(&str, Vec<Row>); 11] = [
        ("a:1", vec![t("a", "1", true)]),
        ("//a:1", vec![t("a", "1", false)]),
        ("//   a : 1 ", vec![t("a", "1", false)]),
        ("url:https://x//y", vec![t("url", "https://x//y", true)]),
        (
            "a: b // not a comment",
            vec![t("a", "b // not a comment", true)],
        ),
        (
            "Authorization: Bearer a:b:c",
            vec![t("Authorization", "Bearer a:b:c", true)],
        ),
        (":only value", vec![t("", "only value", true)]),
        ("//", vec![]),
        ("no colon here\n\n   \n", vec![]),
        (
            "a:1\r\nb:2\r\n//c:3",
            vec![t("a", "1", true), t("b", "2", true), t("c", "3", false)],
        ),
        ("// //x:y", vec![t("//x", "y", false)]),
    ];
    for (text, expected) in cases {
        assert_eq!(parsed(text), expected, "{text:?}");
    }
}

/// parseBulkKeyValue strips `//` only at the very start of the line
/// (`/^\/\/\s*/`), so "  //a:1" is a disabled row named "//a".
#[test]
fn indented_disabled_line_keeps_slashes_like_js() {
    assert_eq!(parsed("  //a:1"), vec![t("//a", "1", false)]);
}

/// serializeBulkKeyValue: `//` before disabled rows, no spaces, `\n`.
#[test]
fn serialize_matches_serialize_bulk_key_value() {
    let rows = vec![
        row("Accept", "application/json", true),
        row("X-Off", "a: b", false),
        row("", "", true),
    ];
    assert_eq!(serialize(&rows), "Accept:application/json\n//X-Off:a: b\n:");
    assert_eq!(serialize(&[]), "");
}

/// preserveMetadata: by name and distance, first candidate wins ties,
/// consumed candidates are not reused, unknown names lose descriptions.
#[test]
fn preserve_metadata_matches_bruno() {
    let mut original = vec![
        row("A", "1", true),
        row("B", "2", true),
        row("A", "3", true),
    ];
    original[0].description = "a0".into();
    original[1].description = "b".into();
    original[2].description = "a2".into();
    // Parsed index 1 is equally far from A@0 and A@2: the first wins.
    let out = parse("X:0\nA:9\nA:8\nA:7", &original);
    let descriptions: Vec<_> = out.iter().map(|f| f.description.as_str()).collect();
    assert_eq!(descriptions, ["", "a0", "a2", ""]);
}

#[test]
fn round_trip_keeps_values_with_colons_and_disabled_rows() {
    let rows = vec![
        row("Authorization", "Bearer {{token}}", true),
        row("X-Time", "12:30:00", false),
        row("url", "https://example.org:8443/a", true),
    ];
    assert_eq!(parse(&serialize(&rows), &rows), rows);
}

/// headerNameRegex `/^[^\s\r\n]*$/` and headerValueRegex `/^[^\r\n]*$/`.
#[test]
fn header_checks_match_brunos_regexes() {
    let name = |n: &str| header_error(&row(n, "", true), Cell::Name);
    let value = |v: &str| header_error(&row("", v, true), Cell::Value);
    let bad_name = Some("Header name cannot contain spaces or newlines");
    let bad_value = Some("Header value cannot contain newlines");
    assert_eq!(name("X-Token"), None);
    assert_eq!(name(""), None);
    assert_eq!(name("X Token"), bad_name);
    assert_eq!(name("X\nA"), bad_name);
    assert_eq!(name("X\rA"), bad_name);
    assert_eq!(name("X\u{a0}A"), bad_name);
    assert_eq!(name("{{var}}:x"), None);
    assert_eq!(value("a b\tc"), None);
    assert_eq!(value("a\rb"), bad_value);
    assert_eq!(value("a\nb"), bad_value);
    // Values go in the value cell only; the name check ignores them.
    assert_eq!(header_error(&row("A", "x\ny", true), Cell::Name), None);
}

/// JS `\s` also matches U+FEFF (BOM), which Rust's is_whitespace does not.
#[test]
fn header_name_with_bom_is_rejected_like_js() {
    assert!(header_error(&row("X\u{feff}A", "", true), Cell::Name).is_some());
}

/// variableNameRegex `/^[\w-.]*$/` has no `u` flag, so `\w` is ASCII only.
#[test]
fn variable_name_checks_match_ascii_cases() {
    let check = |n: &str| variable_error(&row(n, "", true), Cell::Name);
    let bad = Some(
        "Variable contains invalid characters. Must only contain alphanumeric characters, \"-\", \"_\", \".\"",
    );
    for ok in ["", "  ", "a", "api.key-1_x", "A9", "-", "..."] {
        assert_eq!(check(ok), None, "{ok:?}");
    }
    for no in ["a b", "a{b", "a/b", "a$b", "{{x}}", "a\tb", " a"] {
        assert_eq!(check(no), bad, "{no:?}");
    }
}

#[test]
fn non_ascii_variable_names_are_rejected_like_js() {
    let bad = |n: &str| variable_error(&row(n, "", true), Cell::Name).is_some();
    assert!(bad("café"));
    assert!(bad("名前"));
    // The environment editor already applies the ASCII rule.
    assert!(crate::envmodel::variable_name_error("café").is_some());
}

/// Tags Hint list: every collection tag that is neither assigned nor
/// inherited (Folder Settings > Tags).
#[test]
fn folder_tag_hints_skip_assigned_and_inherited() {
    let all: Vec<String> = ["smoke", "regression", "v2", "slow"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let own = vec!["v2".to_string()];
    let inherited = vec![("slow".to_string(), "Users".to_string())];
    assert_eq!(
        tag_hints(&all, &own, &inherited, ""),
        ["smoke", "regression"]
    );
    assert_eq!(tag_hints(&all, &own, &inherited, " REG "), ["regression"]);
    assert!(tag_hints(&all, &own, &inherited, "zzz").is_empty());
}
