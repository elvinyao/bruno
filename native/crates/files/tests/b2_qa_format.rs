// QA for parity batch B2: request docs, tags, pre-request variable data
// types and the inherited timeout, checked against @usebruno/lang
// (v2/src/bruToJson.js, jsonToBru.js and their specs/fixtures) and
// @usebruno/filestore (formats/yml parseItem/stringifyItem specs).
//
// Tests marked #[ignore = "B2 QA: ..."] document a mismatch with Bruno and
// assert Bruno's behaviour; run them with `cargo test -- --ignored`.
use bruno_files::*;
use std::fs;
use tempfile::{tempdir, TempDir};

const JS_FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../packages/bruno-lang/v2/tests/fixtures"
);

fn open(name: &str, input: &str) -> (TempDir, Document) {
    let dir = tempdir().unwrap();
    let path = dir.path().join(name);
    fs::write(&path, input).unwrap();
    let doc = Document::open(&path).unwrap_or_else(|e| panic!("{name}: {e}\n{input}"));
    (dir, doc)
}

fn try_open(name: &str, input: &str) -> Result<Request> {
    let dir = tempdir().unwrap();
    let path = dir.path().join(name);
    fs::write(&path, input).unwrap();
    Document::open(&path).map(|d| d.request)
}

/// Save, check the reloaded request equals the edited one, return the text.
fn save(doc: &mut Document) -> String {
    let expected = doc.request.clone();
    doc.save().unwrap();
    assert_eq!(Document::open(doc.path()).unwrap().request, expected);
    fs::read_to_string(doc.path()).unwrap()
}

/// `indentString` of @usebruno/lang: two spaces before every line.
fn js_indent(text: &str) -> String {
    text.split('\n')
        .map(|line| format!("  {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn bru(meta_extra: &str, blocks: &str) -> String {
    format!(
        "meta {{\n  name: R\n  type: http\n  seq: 1\n{meta_extra}}}\n\nget {{\n  url: https://example.com\n  body: none\n  auth: none\n}}\n{blocks}"
    )
}

// ---------------------------------------------------------------- tags

#[test]
fn tags_parse_like_bruno_lang_list_spec() {
    // list.spec.js "varying indentation inside list" and "mixed properties".
    let (_d, doc) = open(
        "a.bru",
        &bru("  tags: [\n  tag_1\n    tag_2\n      tag_3   \n  ]\n", ""),
    );
    assert_eq!(doc.request.tags, ["tag_1", "tag_2", "tag_3"]);

    let input = "meta {\n  name: request_name\n  tags: [\n    regression\n    smoke_test\n  ]\n  type: http\n}\n\nget {\n  url: https://example.com\n}\n";
    let (_d, doc) = open("a.bru", input);
    assert_eq!(doc.request.name, "request_name");
    assert_eq!(doc.request.tags, ["regression", "smoke_test"]);

    // "alphanumeric, underscore, and hyphen characters" plus Unicode letters,
    // which Ohm's `letter` (lower | upper | unicodeLtmo) accepts.
    let (_d, doc) = open(
        "a.bru",
        &bru(
            "  tags: [\n    tag-with-hyphens\n    tag_with_underscores\n    tag123numbers\n    CamelCaseTag\n    日本語\n    Ünïcödé\n  ]\n",
            "",
        ),
    );
    assert_eq!(
        doc.request.tags,
        [
            "tag-with-hyphens",
            "tag_with_underscores",
            "tag123numbers",
            "CamelCaseTag",
            "日本語",
            "Ünïcödé"
        ]
    );
}

#[test]
fn bracketed_name_strings_are_not_lists() {
    // list.spec.js "should parse inline bracketed strings as regular values".
    let input = "meta {\n  name: [some name]\n  tags: [\n    actual_list_item\n  ]\n}\n\nget {\n  url: https://example.com\n}\n";
    let (_d, doc) = open("a.bru", input);
    assert_eq!(doc.request.name, "[some name]");
    assert_eq!(doc.request.tags, ["actual_list_item"]);
}

#[test]
fn single_line_bracket_tags_are_not_a_tag_list() {
    // bruToJson's `list` needs `[` + newline; `tags: [solo]` is a
    // singlelinevalue, so Bruno has no tag "[solo]".
    let (_d, doc) = open("a.bru", &bru("  tags: [solo]\n", ""));
    assert!(
        !doc.request.tags.iter().any(|t| t == "[solo]"),
        "{:?}",
        doc.request.tags
    );
}

#[test]
fn tags_serialize_like_json_to_bru() {
    // jsonToBru: other meta keys first, then `tags: [` / 4-space items / `  ]`.
    let (_d, mut doc) = open("a.bru", &bru("", ""));
    doc.request.tags = vec!["smoke".into(), "regression".into(), "日本語".into()];
    let out = save(&mut doc);
    assert_eq!(
        out,
        bru(
            "  tags: [\n    smoke\n    regression\n    日本語\n  ]\n",
            ""
        )
    );
    // Removing every tag drops the key; jsonToBru writes nothing for [].
    doc.request.tags.clear();
    assert_eq!(save(&mut doc), bru("", ""));
}

#[test]
fn tags_edit_keeps_other_meta_lines_and_crlf() {
    let input = bru("  tags: [\n    a\n  ]\n", "").replace('\n', "\r\n");
    let (_d, mut doc) = open("a.bru", &input);
    assert_eq!(doc.request.tags, ["a"]);
    doc.request.tags.push("b".into());
    let out = save(&mut doc);
    assert_eq!(
        out,
        bru("  tags: [\n    a\n    b\n  ]\n", "").replace('\n', "\r\n")
    );
}

#[test]
fn bru_tags_that_bru_lang_cannot_parse_are_refused() {
    // listitem = st+ (alnum | "_" | "-")+ st*: spaces, dots, slashes and
    // emoji would make the file unreadable for Bruno.
    for bad in ["two words", "a.b", "a/b", "🚀", "a:b", "#x", ""] {
        let (_d, mut doc) = open("a.bru", &bru("", ""));
        doc.request.tags = vec![bad.into()];
        assert!(
            matches!(doc.save(), Err(Error::Invalid(_))),
            "{bad:?} should be refused"
        );
    }
}

#[test]
fn bru_tags_with_non_ascii_digits_or_marks_are_refused() {
    // U+0663 ARABIC-INDIC DIGIT THREE is \p{Nd} but not Ohm `digit`;
    // U+093F DEVANAGARI VOWEL SIGN I is Mc (Other_Alphabetic), not a letter.
    for bad in ["٣", "हि", "½"] {
        let (_d, mut doc) = open("a.bru", &bru("", ""));
        doc.request.tags = vec![bad.into()];
        assert!(doc.save().is_err(), "{bad:?} was written to a .bru list");
    }
}

#[test]
fn yaml_tags_round_trip_with_spaces() {
    let input = "info:\n  name: R\n  type: http\n  seq: 1\n  tags:\n    - smoke\n    - with space\n    - 日本語\nhttp:\n  method: GET\n  url: https://example.com\n";
    let (_d, mut doc) = open("a.yml", input);
    assert_eq!(doc.request.tags, ["smoke", "with space", "日本語"]);
    assert_eq!(doc.render().unwrap(), input);
    doc.request.tags.remove(0);
    let out = save(&mut doc);
    assert!(!out.contains("smoke"), "{out}");
    doc.request.tags.clear();
    let out = save(&mut doc);
    assert!(!out.contains("tags"), "{out}");
}

// ---------------------------------------------------------------- docs

#[test]
fn docs_read_like_outdent_string() {
    // docs = "docs" st* "{" nl* textblock tagend; outdentString strips
    // exactly two leading spaces per line; `}` closes only at column 0.
    let body = "  # API\n  \n  ```json\n  {\n    \"a\": { \"b\": [1, 2] }\n  }\n  ```\n      four more\n x one space\n  *bold* and **strong** # not heading\n  }\n";
    let (_d, doc) = open("a.bru", &bru("", &format!("\ndocs {{\n{body}}}\n")));
    assert_eq!(
        doc.request.docs,
        "# API\n\n```json\n{\n  \"a\": { \"b\": [1, 2] }\n}\n```\n    four more\n x one space\n*bold* and **strong** # not heading\n}"
    );
}

#[test]
fn docs_with_crlf_read_like_outdent_string() {
    let input = bru("", "\ndocs {\n  a\n  \n  b\n}\n").replace('\n', "\r\n");
    let (_d, doc) = open("a.bru", &input);
    assert_eq!(doc.request.docs, "a\n\nb");
}

#[test]
fn docs_skip_leading_blank_lines_like_bru_lang() {
    let (_d, doc) = open("a.bru", &bru("", "\ndocs {\n\n\n  # Title\n}\n"));
    assert_eq!(doc.request.docs, "# Title");
}

#[test]
fn docs_serialize_like_json_to_bru() {
    // jsonToBru: `docs {\n${indentString(docs)}\n}\n` - blank lines become
    // two spaces and a `}` line is indented so it cannot close the block.
    let docs = "# Title\n\n```js\nif (a) {\n}\n```\n}\n    indented\n\ttab";
    let (_d, mut doc) = open("a.bru", &bru("", ""));
    doc.request.docs = docs.into();
    let out = save(&mut doc);
    assert_eq!(
        out,
        bru("", &format!("\ndocs {{\n{}\n}}\n", js_indent(docs)))
    );
}

#[test]
fn docs_with_surrounding_whitespace_round_trip() {
    for docs in ["abc\n", "\nabc", "  lead", "trail  ", "a\n\n\nb", "   "] {
        let (_d, mut doc) = open("a.bru", &bru("", ""));
        doc.request.docs = docs.into();
        // save() asserts the reloaded request equals the edited one.
        let out = save(&mut doc);
        assert!(
            out.ends_with(&format!("docs {{\n{}\n}}\n", js_indent(docs))),
            "{docs:?}\n{out}"
        );
    }
}

#[test]
fn removing_docs_in_the_middle_or_at_the_end() {
    let tail = "\nsettings {\n  encodeUrl: true\n  timeout: inherit\n}\n";
    let middle = format!("\ndocs {{\n  x\n}}\n{tail}");
    let (_d, mut doc) = open("a.bru", &bru("", &middle));
    doc.request.docs.clear();
    assert_eq!(save(&mut doc), bru("", tail));

    let end = format!("{tail}\ndocs {{\n  x\n}}\n");
    let (_d, mut doc) = open("a.bru", &bru("", &end));
    doc.request.docs.clear();
    assert_eq!(save(&mut doc), bru("", tail));
}

#[test]
fn docs_in_the_js_request_fixture() {
    let input = fs::read_to_string(format!("{JS_FIXTURES}/request.bru")).unwrap();
    let (_d, mut doc) = open("request.bru", &input);
    // request.json: "docs" and "meta.tags".
    assert_eq!(
        doc.request.docs,
        "This request needs auth token to be set in the headers."
    );
    assert_eq!(doc.request.tags, ["foo", "bar"]);
    assert_eq!(doc.render().unwrap(), input);
    doc.request.docs.push_str("\n\n- more");
    doc.request.tags.push("baz".into());
    let out = save(&mut doc);
    let expected = input
        .replace("    bar\n  ]", "    bar\n    baz\n  ]")
        .replace(
            "  This request needs auth token to be set in the headers.\n}",
            "  This request needs auth token to be set in the headers.\n  \n  - more\n}",
        );
    assert_eq!(out, expected);
}

#[test]
fn yaml_docs_literal_and_mapping_forms() {
    let input = "info:\n  name: R\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://example.com\ndocs: |-\n  # Title\n\n  ```\n  {\n  }\n  ```\n";
    let (_d, doc) = open("a.yml", input);
    assert_eq!(doc.request.docs, "# Title\n\n```\n{\n}\n```");
    let input = "info:\n  name: R\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://example.com\ndocs:\n  content: Hello\n  type: text/markdown\n";
    let (_d, mut doc) = open("a.yml", input);
    assert_eq!(doc.request.docs, "Hello");
    doc.request.docs = "Changed *x*".into();
    let out = save(&mut doc);
    assert!(out.contains("type: text/markdown"), "{out}");
}

// ------------------------------------------------------- variable types

#[test]
fn typed_vars_like_bru_to_json_spec() {
    // bruToJson.spec.js "dataType annotations".
    let input = bru(
        "",
        "\nvars:pre-request {\n  apiKey: abc123\n  @number\n  port: 3000\n  @boolean\n  isEnabled: true\n  @object\n  config: '''\n    {\n      \"name\": \"John Doe\",\n      \"age\": 30\n    }\n  '''\n}\n",
    );
    let (_d, doc) = open("a.bru", &input);
    let types: Vec<(&str, &str)> = doc
        .request
        .vars
        .iter()
        .map(|v| (v.name.as_str(), v.data_type.as_str()))
        .collect();
    assert_eq!(
        types,
        [
            ("apiKey", ""),
            ("port", "number"),
            ("isEnabled", "boolean"),
            ("config", "object")
        ]
    );
    assert_eq!(
        doc.request.vars[3].value,
        "{\n  \"name\": \"John Doe\",\n  \"age\": 30\n}"
    );
}

#[test]
fn typed_vars_with_descriptions_prefixes_and_last_type_wins() {
    let input = bru(
        "",
        "\nvars:pre-request {\n  @object\n  @description('''\n    This is a certificate\n    Use this when making request\n  ''')\n  certificate: '''\n    {\"a\": 1}\n  '''\n  @number\n  @description('server port')\n  ~port: 8080\n  @object\n  @number\n  twice: 3000\n  @number\n  @string\n  back: 1\n  @number\n  port2: not-a-number\n}\n",
    );
    let (_d, doc) = open("a.bru", &input);
    let v = &doc.request.vars;
    assert_eq!(
        (v[0].data_type.as_str(), v[0].description.as_str()),
        (
            "object",
            "This is a certificate\nUse this when making request"
        )
    );
    assert_eq!(
        (v[1].name.as_str(), v[1].enabled, v[1].data_type.as_str()),
        ("port", false, "number")
    );
    assert_eq!(v[1].description, "server port");
    // findLast over BRUNO_VARIABLE_DATATYPES.
    assert_eq!(v[2].data_type, "number");
    assert_eq!(v[3].data_type, "");
    // Coercion failure keeps the declared type and the raw value.
    assert_eq!(
        (v[4].value.as_str(), v[4].data_type.as_str()),
        ("not-a-number", "number")
    );
    assert_eq!(doc.render().unwrap(), input);
}

#[test]
fn typed_vars_serialize_like_json_to_bru_spec() {
    // jsonToBru.spec.js "vars:pre-request dataType decorators": the type
    // annotation precedes the description and the ~ / @ prefixes.
    let (_d, mut doc) = open("a.bru", &bru("", ""));
    doc.request.vars = vec![
        Field {
            name: "apiKey".into(),
            value: "abc".into(),
            ..Field::default()
        },
        Field {
            name: "port".into(),
            value: "3000".into(),
            data_type: "number".into(),
            description: "service port".into(),
            ..Field::default()
        },
        Field {
            name: "b".into(),
            value: "2".into(),
            data_type: "number".into(),
            enabled: false,
            ..Field::default()
        },
        Field {
            name: "greeting".into(),
            value: "hi".into(),
            data_type: "string".into(),
            ..Field::default()
        },
    ];
    // `string` is the implicit default; the editor stores it as "".
    doc.request.vars[3].data_type = stored_data_type("string").into();
    let out = save(&mut doc);
    assert_eq!(
        out,
        bru(
            "",
            "\nvars:pre-request {\n  apiKey: abc\n  @number\n  @description(\"service port\")\n  port: 3000\n  @number\n  ~b: 2\n  greeting: hi\n}\n"
        )
    );
    // jsonToBru would write @description('service port'); bru-lang reads
    // the double-quoted form identically (unescapeAnnotationDoubleQuotedArg).
}

#[test]
fn changing_types_replaces_the_annotation_in_place() {
    let input = bru(
        "",
        "\nvars:pre-request {\n  @string\n  a: 1\n  @number\n  @description('d')\n  ~b: 2\n  c: '''\n    x\n    y\n  '''\n}\n",
    );
    let (_d, mut doc) = open("a.bru", &input);
    assert_eq!(doc.request.vars[0].data_type, "");
    doc.request.vars[0].data_type = "number".into();
    doc.request.vars[1].data_type = "boolean".into();
    doc.request.vars[1].value = "true".into();
    doc.request.vars[2].data_type = "object".into();
    let out = save(&mut doc);
    assert_eq!(
        out,
        bru(
            "",
            "\nvars:pre-request {\n  @number\n  a: 1\n  @boolean\n  @description('d')\n  ~b: true\n  @object\n  c: '''\n    x\n    y\n  '''\n}\n"
        )
    );
    // Deleting a typed, described row removes its annotations with it.
    doc.request.vars.remove(1);
    let out = save(&mut doc);
    assert!(
        !out.contains("@boolean") && !out.contains("@description"),
        "{out}"
    );
}

#[test]
fn post_response_vars_never_get_a_data_type() {
    // varsres extracts annotations raw (no dataType): an @number line on a
    // post-response var is not a type.
    let input = bru(
        "",
        "\nvars:post-response {\n  @number\n  token: res.body.count\n}\n",
    );
    let (_d, doc) = open("a.bru", &input);
    assert_eq!(doc.request.post_vars[0].data_type, "");
    assert_eq!(doc.request.post_vars[0].value, "res.body.count");
}

#[test]
fn type_annotations_with_arguments_still_set_the_type() {
    let input = bru("", "\nvars:pre-request {\n  @number()\n  a: 1\n}\n");
    let (_d, doc) = open("a.bru", &input);
    assert_eq!(doc.request.vars[0].data_type, "number");
}

#[test]
fn yaml_typed_vars_like_parse_item_spec() {
    // filestore parseItem.spec.ts "typed runtime.variables".
    let input = "info:\n  name: r\n  type: http\n  seq: 1\nhttp:\n  url: https://example.com\n  method: GET\n\nruntime:\n  variables:\n    - name: count\n      value:\n        type: number\n        data: \"42\"\n    - name: enabled\n      value:\n        type: boolean\n        data: \"true\"\n    - name: config\n      value:\n        type: object\n        data: '{\"a\":1}'\n    - name: greeting\n      value:\n        type: string\n        data: hi\n    - name: plain\n      value: hello\n    - name: bad\n      value:\n        type: number\n        data: 'not-a-number'\n    - name: stringy\n      value:\n        type: string\n        data: 42\n    - name: numeric\n      value:\n        type: number\n        data: 42\n    - name: nullish\n      value:\n        type: number\n        data: null\n    - name: odd\n      value:\n        type: date\n        data: x\n";
    let (_d, doc) = open("a.yml", input);
    let got: Vec<(&str, &str, &str)> = doc
        .request
        .vars
        .iter()
        .map(|v| (v.name.as_str(), v.value.as_str(), v.data_type.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("count", "42", "number"),
            ("enabled", "true", "boolean"),
            ("config", "{\"a\":1}", "object"),
            ("greeting", "hi", ""),
            ("plain", "hello", ""),
            ("bad", "not-a-number", "number"),
            ("stringy", "42", ""),
            ("numeric", "42", "number"),
            ("nullish", "", "number"),
            // isBrunoVariableDataType('date') is false: implicit string.
            ("odd", "x", ""),
        ]
    );
    assert_eq!(doc.render().unwrap(), input);
}

#[test]
fn yaml_type_changes_write_open_collection_typed_values() {
    let input = "info:\n  name: r\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://example.com\nruntime:\n  variables:\n    - name: a\n      value: '1'\n    - name: b\n      value:\n        type: number\n        data: '2'\n";
    let (_d, mut doc) = open("a.yml", input);
    doc.request.vars[0].data_type = "number".into();
    doc.request.vars[1].data_type.clear();
    let out = save(&mut doc);
    // stringifyItem: `type: string` is never written out.
    assert!(
        !out.contains("type: string") && !out.contains("\"string\""),
        "{out}"
    );
    let reparsed = &doc.request.vars;
    assert_eq!(reparsed[0].data_type, "number");
    assert_eq!(reparsed[1].data_type, "");
    assert_eq!(reparsed[1].value, "2");
}

// ---------------------------------------------------------- settings

#[test]
fn timeout_shapes_like_bru_to_json_settings() {
    // No settings block: resolveInheritedSettings treats timeout as
    // inherited. A block without timeout reads 0; `inherit` stays inherited.
    let none = try_open("a.bru", &bru("", "")).unwrap();
    assert_eq!(none.settings.timeout_ms, None);
    let zero = try_open("a.bru", &bru("", "\nsettings {\n  encodeUrl: true\n}\n")).unwrap();
    assert_eq!(zero.settings.timeout_ms, Some(0));
    let inherit = try_open(
        "a.bru",
        &bru(
            "",
            "\nsettings {\n  encodeUrl: true\n  timeout: inherit\n}\n",
        ),
    )
    .unwrap();
    assert_eq!(inherit.settings.timeout_ms, None);
    let ms = try_open("a.bru", &bru("", "\nsettings {\n  timeout: 2500\n}\n")).unwrap();
    assert_eq!(ms.settings.timeout_ms, Some(2500));
    // forwardAuthorizationHeader defaults to true (`?? true` in electron).
    assert!(none.settings.forward_authorization);
    let off = try_open(
        "a.bru",
        &bru("", "\nsettings {\n  forwardAuthorizationHeader: false\n}\n"),
    )
    .unwrap();
    assert!(!off.settings.forward_authorization);
}

#[test]
fn lenient_settings_values_open_like_bru_lang() {
    let cases = [
        ("timeout: abc", Some(0)),
        ("timeout: 500ms", Some(500)),
        ("timeout: -1", Some(0)),
    ];
    for (line, expected) in cases {
        let r = try_open("a.bru", &bru("", &format!("\nsettings {{\n  {line}\n}}\n")))
            .unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(r.settings.timeout_ms, expected, "{line}");
    }
    let r = try_open(
        "a.bru",
        &bru("", "\nsettings {\n  forwardAuthorizationHeader: yes\n}\n"),
    )
    .unwrap();
    assert!(!r.settings.forward_authorization);
}

#[test]
fn yaml_quoted_timeout_reads_as_zero() {
    let input = "info:\n  name: r\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://example.com\nsettings:\n  timeout: '500'\n";
    assert_eq!(
        try_open("a.yml", input).unwrap().settings.timeout_ms,
        Some(0)
    );
}

#[test]
fn yaml_timeout_shapes() {
    let base = "info:\n  name: r\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://example.com\n";
    assert_eq!(try_open("a.yml", base).unwrap().settings.timeout_ms, None);
    let with = |s: &str| format!("{base}settings:\n{s}");
    assert_eq!(
        try_open("a.yml", &with("  encodeUrl: true\n"))
            .unwrap()
            .settings
            .timeout_ms,
        Some(0)
    );
    assert_eq!(
        try_open("a.yml", &with("  timeout: inherit\n"))
            .unwrap()
            .settings
            .timeout_ms,
        None
    );
    assert_eq!(
        try_open("a.yml", &with("  timeout: 750\n"))
            .unwrap()
            .settings
            .timeout_ms,
        Some(750)
    );
}

// ------------------------------------------------ untouched files

#[test]
fn files_without_new_fields_stay_byte_identical_on_unrelated_edits() {
    let inputs = [
        bru("", "\nheaders {\n  a: b\n}\n"),
        bru("", "\nheaders {\n  a: b\n}\n").replace('\n', "\r\n"),
        format!("\u{feff}{}", bru("", "\nvars:pre-request {\n  x: 1\n}\n")),
    ];
    for input in inputs {
        let (_d, mut doc) = open("a.bru", &input);
        assert!(doc.request.docs.is_empty() && doc.request.tags.is_empty());
        assert_eq!(doc.render().unwrap(), input);
        let before = doc.request.clone();
        doc.request.url.push_str("/x");
        let out = doc.render().unwrap();
        assert_eq!(
            out.replace("https://example.com/x", "https://example.com"),
            input,
            "an unrelated edit added docs/tags/settings noise"
        );
        doc.request = before;
        assert_eq!(doc.render().unwrap(), input);
    }
}

#[test]
fn yaml_docs_with_hash_can_be_cleared() {
    // stringifyHttpRequest writes docs only when non-empty; an empty string
    // left behind reads as no docs (`if (ocRequest.docs)`).
    let input = "info:\n  name: r\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://example.com\ndocs: |-\n  # Title\n  text\n";
    let (_d, mut doc) = open("a.yml", input);
    doc.request.docs.clear();
    let out = save(&mut doc);
    assert!(!out.contains("Title"), "{out}");
    assert_eq!(doc.request.docs, "");
}
