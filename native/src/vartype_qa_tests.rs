//! QA for parity batch B2: variable data types against
//! @usebruno/common `parseValueByDataType` / `validateVariableType` and
//! JavaScript `String(number)` / `JSON.stringify` as Bruno's interpolation
//! applies them. Ignored tests assert Bruno's behaviour where native differs.
use super::*;

fn text(value: &str, kind: &str) -> Option<String> {
    runtime_text(value, kind)
}

#[test]
fn number_parses_like_javascript_number() {
    for (input, expected) in [
        ("0", "0"),
        ("+5", "5"),
        ("-12", "-12"),
        ("1.", "1"),
        ("-.5", "-0.5"),
        ("00012", "12"),
        ("1e+5", "100000"),
        ("1E-2", "0.01"),
        ("0X1f", "31"),
        ("0o17", "15"),
        ("0B11", "3"),
        ("\u{a0}12\n", "12"),
        ("0.30000000000000004", "0.30000000000000004"),
        ("9007199254740991", "9007199254740991"),
        ("123.456", "123.456"),
    ] {
        assert_eq!(
            text(input, "number").as_deref(),
            Some(expected),
            "{input:?}"
        );
    }
    // Number() is NaN for these, so the raw string stays.
    for input in [
        "1e", "e5", ".", "+", "-", "1-2", "1e5.5", "+0x1F", "-0x10", "0b2", "0x", "1,000", "1_000",
        "nan", "inf", "{{port}}", "12px", "0x1.8",
    ] {
        assert_eq!(text(input, "number"), None, "{input:?}");
        assert!(validate(input, "number").is_some(), "{input:?}");
    }
}

#[test]
fn large_and_small_numbers_print_like_javascript_string() {
    for (input, expected) in [
        ("1e21", "1e+21"),
        ("1e16", "10000000000000000"),
        ("123456789012345678901", "123456789012345680000"),
        ("0xFFFFFFFFFFFFFFFFF", "295147905179352830000"),
        ("0.000001", "0.000001"),
        ("1e-7", "1e-7"),
    ] {
        assert_eq!(
            text(input, "number").as_deref(),
            Some(expected),
            "{input:?}"
        );
    }
}

#[test]
fn infinity_is_a_valid_number_in_bruno() {
    assert_eq!(text("Infinity", "number").as_deref(), Some("Infinity"));
    assert_eq!(text("-1e999", "number").as_deref(), Some("-Infinity"));
    assert_eq!(validate("Infinity", "number"), None);
}

#[test]
fn booleans_are_exact_strings() {
    assert_eq!(text("true", "boolean").as_deref(), Some("true"));
    assert_eq!(text("false", "boolean").as_deref(), Some("false"));
    // `value === 'true'` - no trimming, no case folding, no 1/0.
    for input in ["true ", " false", "TRUE", "1", "0", "yes", ""] {
        assert_eq!(text(input, "boolean"), None, "{input:?}");
        assert_eq!(
            validate(input, "boolean").as_deref(),
            Some("Value is not a valid boolean")
        );
    }
}

#[test]
fn objects_need_json_containers() {
    assert_eq!(text(" {} ", "object").as_deref(), Some("{}"));
    assert_eq!(text("[]", "object").as_deref(), Some("[]"));
    assert_eq!(
        text(
            "{\n  \"z\": 1,\n  \"a\": {\"b\": [true, null, \"s\"]}\n}",
            "object"
        )
        .as_deref(),
        Some("{\"z\":1,\"a\":{\"b\":[true,null,\"s\"]}}")
    );
    // JSON.parse keeps the last duplicate key at its first position.
    assert_eq!(
        text("{\"a\":1,\"b\":2,\"a\":3}", "object").as_deref(),
        Some("{\"a\":3,\"b\":2}")
    );
    for input in ["null", "1", "\"s\"", "true", "{a:1}", "{'a':1}", "", "   "] {
        assert_eq!(text(input, "object"), None, "{input:?}");
        assert_eq!(
            validate(input, "object").as_deref(),
            Some("Value is not a valid object")
        );
    }
}

#[test]
fn numbers_inside_objects_print_like_json_stringify() {
    assert_eq!(text("{\"a\":1.0}", "object").as_deref(), Some("{\"a\":1}"));
    assert_eq!(
        text("{\"a\":1e2}", "object").as_deref(),
        Some("{\"a\":100}")
    );
    assert_eq!(text("[1.50]", "object").as_deref(), Some("[1.5]"));
}

#[test]
fn strings_and_unknown_types_never_convert_or_warn() {
    for kind in ["", "string", "date", "Number"] {
        assert_eq!(text("42", kind), None, "{kind}");
        assert_eq!(validate("whatever", kind), None, "{kind}");
    }
}
