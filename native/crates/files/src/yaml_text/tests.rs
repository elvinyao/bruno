//! Golden output of the `yaml` package (v2, as Bruno's `stringifyYml`
//! calls it: `defaultStringType: 'PLAIN'`, `lineWidth: 0`), worked out
//! from its `stringifyString.ts` step by step, and libyaml read-back.
use super::*;

fn reads_back(yaml: &str, text: &str) {
    let back: String = serde_yaml_ng::from_str(yaml).unwrap_or_else(|e| panic!("{yaml}: {e}"));
    assert_eq!(back, text, "{yaml}");
}

/// `k: <yaml>` read back as the mapping's value.
fn value_reads_back(yaml: &str, text: &str) {
    let doc = format!("k: {yaml}\n");
    let map: std::collections::BTreeMap<String, String> =
        serde_yaml_ng::from_str(&doc).unwrap_or_else(|e| panic!("{doc}: {e}"));
    assert_eq!(map["k"], text, "{doc}");
}

#[test]
fn plain_where_the_package_writes_plain() {
    for text in [
        "Orders API",
        "東京 API",
        "v1.2 beta",
        "a-b",
        "C#",
        "key:value",
        "what?",
        "-x",
        "50%",
        "it's \"x\"",
        "https://example.com/a?b=c#frag",
        "yes",
        "no",
        "on",
        "1.2.3",
        // A document marker is no marker after `key: ` (the package's
        // value indent is never empty).
        "---doc",
        "...more",
    ] {
        assert_eq!(value(text, "  "), text, "{text}");
        assert_eq!(inline(text, false), text, "{text}");
        reads_back(&value(text, "  "), text);
    }
}

#[test]
fn quoted_where_plain_would_read_back_as_something_else() {
    for (text, yaml) in [
        ("", "\"\""),
        ("true", "\"true\""),
        ("False", "\"False\""),
        ("NULL", "\"NULL\""),
        ("~", "\"~\""),
        ("123", "\"123\""),
        ("-1.5", "\"-1.5\""),
        (".5", "\".5\""),
        ("1e3", "\"1e3\""),
        ("0x1F", "\"0x1F\""),
        ("0o17", "\"0o17\""),
        (".inf", "\".inf\""),
        (".NaN", "\".NaN\""),
        ("a: b", "\"a: b\""),
        ("a #b", "\"a #b\""),
        ("trailing ", "\"trailing \""),
        (" leading", "\" leading\""),
        ("ends:", "\"ends:\""),
        ("- item", "\"- item\""),
        ("-", "\"-\""),
        ("?", "\"?\""),
        ("#tag", "\"#tag\""),
        ("@me", "\"@me\""),
        ("`cmd`", "\"`cmd`\""),
        ("&anchor", "\"&anchor\""),
        ("*alias", "\"*alias\""),
        ("!tag", "\"!tag\""),
        ("|pipe", "\"|pipe\""),
        (">gt", "\">gt\""),
        ("%x", "\"%x\""),
        ("[x]", "\"[x]\""),
        ("{{baseUrl}}/users", "\"{{baseUrl}}/users\""),
        ("{x}", "\"{x}\""),
        (",x", "\",x\""),
        ("'quoted'", "\"'quoted'\""),
        // Only `"` to escape: single quotes, as `quotedString` picks.
        ("\"quoted\"", "'\"quoted\"'"),
        ("\"a\": 'b'", "\"\\\"a\\\": 'b'\""),
        ("back\\slash: x", "\"back\\\\slash: x\""),
    ] {
        assert_eq!(value(text, "  "), yaml, "{text:?}");
        assert_eq!(inline(text, false), yaml, "{text:?}");
        reads_back(yaml, text);
    }
}

#[test]
fn control_characters_force_double_quotes() {
    for (text, yaml) in [
        ("a\u{1}b", "\"a\\x01b\""),
        ("a\u{0}b", "\"a\\0b\""),
        ("bell\u{7}", "\"bell\\a\""),
        ("bs\u{8}", "\"bs\\b\""),
        ("ff\u{c}", "\"ff\\f\""),
        ("vt\u{b}", "\"vt\\v\""),
        ("esc\u{1b}", "\"esc\\e\""),
        ("cr\rlf", "\"cr\\rlf\""),
        // libyaml cannot read these raw: escaped.
        ("\u{7f}del", "\"\\x7fdel\""),
        ("\u{85}nel", "\"\\Nnel\""),
        ("a\u{9f}b", "\"a\\x9fb\""),
        ("\u{2028}ls", "\"\\Lls\""),
        ("a\u{2029}b", "\"a\\Pb\""),
        ("it's \u{2028}", "\"it's \\L\""),
        // Not single quotes, though only `"` needs escaping.
        ("\"x\"\u{1}", "\"\\\"x\\\"\\x01\""),
    ] {
        assert_eq!(value(text, "  "), yaml, "{text:?}");
        reads_back(yaml, text);
    }
}

#[test]
fn a_tab_stays_raw() {
    assert_eq!(value("a\tb", "  "), "a\tb");
    assert_eq!(value("a\t", "  "), "\"a\\t\"");
}

#[test]
fn multi_line_values_are_literal_blocks() {
    for (text, indent, yaml) in [
        ("a\nb", "  ", "|-\n  a\n  b"),
        // The line feed after the last line is the document's own.
        ("a\nb\n", "  ", "|\n  a\n  b"),
        ("a\nb\n\n", "  ", "|+\n  a\n  b\n"),
        ("a\n\nb", "    ", "|-\n    a\n\n    b"),
        ("  indented\nnext", "  ", "|2-\n    indented\n  next"),
        ("x: 1\ny", "  ", "|-\n  x: 1\n  y"),
        ("# h\nbody", "  ", "|-\n  # h\n  body"),
    ] {
        assert_eq!(value(text, indent), yaml, "{text:?}");
        value_reads_back(yaml, text);
    }
}

#[test]
fn multi_line_values_that_cannot_be_blocks_are_double_quoted() {
    // Ends in a line of spaces, or holds only whitespace.
    assert_eq!(value("a\n  ", "  "), "\"a\\n  \"");
    assert_eq!(value("\n", "  "), "\"\\n\"");
    // A control character: shorter than 40 characters as JSON, `\n`.
    assert_eq!(value("a\u{1}\nb", "  "), "\"a\\x01\\nb\"");
    // 40 or more: the line feed is a line break inside the quotes.
    let long = format!("{}\u{1}\nnext", "x".repeat(40));
    let yaml = value(&long, "  ");
    assert_eq!(yaml, format!("\"{}\\x01\n\n  next\"", "x".repeat(40)));
    value_reads_back(&yaml, &long);
    let spaced = format!("{} \nb\u{1}", "y".repeat(40));
    let yaml = value(&spaced, "  ");
    assert_eq!(yaml, format!("\"{}\\ \n\n  b\\x01\"", "y".repeat(40)));
    value_reads_back(&yaml, &spaced);
}

#[test]
fn one_line_places_keep_line_feeds_escaped() {
    assert_eq!(inline("a\nb", false), "\"a\\nb\"");
    assert_eq!(
        inline("say \"hi\"\nthere", false),
        "\"say \\\"hi\\\"\\nthere\""
    );
    let long = format!("{}\u{1}\nnext", "x".repeat(40));
    assert_eq!(
        inline(&long, false),
        format!("\"{}\\x01\\nnext\"", "x".repeat(40))
    );
}

#[test]
fn flow_places_quote_flow_indicators() {
    assert_eq!(inline("a,b", true), "\"a,b\"");
    assert_eq!(inline("[x", true), "\"[x\"");
    assert_eq!(inline("a{b}", true), "\"a{b}\"");
    assert_eq!(inline("a,b", false), "a,b");
    assert_eq!(inline("plain", true), "plain");
}

#[test]
fn keys_never_become_blocks() {
    assert_eq!(key("name"), "name");
    assert_eq!(key("a\nb"), "\"a\\nb\"");
    assert_eq!(key("x: y"), "\"x: y\"");
    assert_eq!(key("---doc"), "\"---doc\"");
    assert_eq!(key("200"), "\"200\"");
}

#[test]
fn workspace_values_are_always_double_quoted() {
    assert_eq!(always_quoted(""), "\"\"");
    assert_eq!(always_quoted("a\tb\nc\rd"), "\"a\\tb\\nc\\rd\"");
    assert_eq!(
        always_quoted("x\u{1}y\u{7f}z\u{85}"),
        "\"x\\x01y\\x7fz\\x85\""
    );
    assert_eq!(always_quoted("日本語 ワーク"), "\"日本語 ワーク\"");
    assert_eq!(
        always_quoted("Pet \"store\" C:\\x"),
        "\"Pet \\\"store\\\" C:\\\\x\""
    );
}
