//! QA tests for batch B4: the .env editor compared with Bruno's JS
//! (`jsonToDotenv`, DotEnvFileEditor `rawToVariables`, and the `dotenv` 16
//! parser the Electron watcher uses through `dotenvToJson`). Expected rows
//! were made with node from the JS source. A test marked
//! `#[ignore = "QA B4: …"]` asserts the JS behaviour the port does not have.
use super::*;

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

#[test]
fn table_rows_match_dotenv_for_well_formed_files() {
    let cases: [(&str, &[(&str, &str)]); 7] = [
        (
            "A=1\nB = two\n# c\nexport C=3\nD=\nE=  spaced  \n",
            &[
                ("A", "1"),
                ("B", "two"),
                ("C", "3"),
                ("D", ""),
                ("E", "spaced"),
            ],
        ),
        (
            "A=x # tail\nB='y # not'\nC=\"z\" # c\n",
            &[("A", "x"), ("B", "y # not"), ("C", "z")],
        ),
        (
            "A=1\r\nB=\"l1\nl2\"\r\nC=3\r",
            &[("A", "1"), ("B", "l1\nl2"), ("C", "3")],
        ),
        ("\u{feff}A=1\nB=2", &[("A", "1"), ("B", "2")]),
        (
            "A=\"a\\nb\\rc\\\"d\"\nB='a\\nb'\nC=`x'y\"z`",
            &[("A", "a\nb\rc\\\"d"), ("B", "a\\nb"), ("C", "x'y\"z")],
        ),
        (
            "A=\"one\ntwo\"\nB=next",
            &[("A", "one\ntwo"), ("B", "next")],
        ),
        ("A=''\nB=\"\"\nC=``", &[("A", ""), ("B", ""), ("C", "")]),
    ];
    for (text, expected) in cases {
        assert_eq!(parse(text), pairs(expected), "{text:?}");
    }
}

#[test]
fn repeated_keys_keep_the_first_position_like_dotenv() {
    assert_eq!(parse("A=1\nB=2\nA=3"), pairs(&[("A", "3"), ("B", "2")]));
}

#[test]
fn colon_without_space_is_not_an_assignment() {
    assert_eq!(parse("A: 1\nB:2\nC=3"), pairs(&[("A", "1"), ("C", "3")]));
}

#[test]
fn unreadable_lines_are_skipped_like_dotenv() {
    assert_eq!(
        parse("garbage line\nA=1\nB C=2\nD=4"),
        pairs(&[("A", "1"), ("D", "4")])
    );
}

#[test]
fn a_bad_line_does_not_break_multiline_values() {
    assert_eq!(
        parse("oops\nA=\"one\ntwo\"\nB=3"),
        pairs(&[("A", "one\ntwo"), ("B", "3")])
    );
}

#[test]
fn runtime_reader_keeps_the_readable_lines() {
    let fields = bruno_files::parse_dotenv("A=\"abc\nB=2\njunk\n").expect("dotenv never fails");
    let got: Vec<_> = fields.into_iter().map(|f| (f.name, f.value)).collect();
    assert_eq!(got, pairs(&[("A", "\"abc"), ("B", "2")]));
}

#[test]
fn trailing_data_after_a_quote_reads_like_dotenv_through_the_fallback() {
    assert_eq!(parse("A='x' y\nB=2"), pairs(&[("A", "'x' y"), ("B", "2")]));
}

#[test]
fn raw_rows_match_raw_to_variables() {
    let cases: [(&str, &[(&str, &str)]); 5] = [
        (
            "A=1\nB = two\n# c\nexport C=3\nD=\nE=  spaced  \n",
            &[
                ("A", "1"),
                ("B", " two"),
                ("export C", "3"),
                ("D", ""),
                ("E", "  spaced"),
            ],
        ),
        (
            "A=x # tail\nB='y # not'\nC=\"z\" # c\n",
            &[("A", "x # tail"), ("B", "y # not"), ("C", "\"z\" # c")],
        ),
        (
            "A=1\r\nB=\"l1\nl2\"\r\nC=3\r",
            &[("A", "1"), ("B", "\"l1"), ("C", "3")],
        ),
        (
            "A=\"a\\nb\\rc\\\"d\"\nB='a\\nb'\nC=`x'y\"z`",
            &[("A", "a\nb\rc\"d"), ("B", "a\\nb"), ("C", "x'y\"z")],
        ),
        ("A=1\nB=2\nA=3", &[("A", "1"), ("B", "2"), ("A", "3")]),
    ];
    for (text, expected) in cases {
        assert_eq!(from_raw(text), pairs(expected), "{text:?}");
    }
    assert!(from_raw("").is_empty());
    assert!(from_raw("  \n\n").is_empty());
}

#[test]
fn a_lone_quote_value_is_emptied_like_js() {
    assert_eq!(
        from_raw("A='\nB=\"\nC=`"),
        pairs(&[("A", ""), ("B", ""), ("C", "")])
    );
}

#[test]
fn raw_view_drops_a_byte_order_mark() {
    assert_eq!(from_raw("\u{feff}A=1"), pairs(&[("A", "1")]));
}

#[test]
fn serialisation_matches_json_to_dotenv() {
    let rows = pairs(&[
        ("PLAIN", "a\\b\"c'd"),
        ("EMPTY", ""),
        ("HASH", "a#b"),
        ("HASHQ", "it's #1"),
        ("HASHQB", "it's `#` \"x\""),
        ("LEAD", "  lead"),
        ("LEADQ", " it's"),
        ("LEADQB", " it's `x`"),
        ("NL", "a\r\nb"),
        ("NLQ", "say \"hi\"\nnow"),
        ("  ", "dropped"),
    ]);
    let expected = [
        "PLAIN=a\\b\"c'd",
        "EMPTY=",
        "HASH='a#b'",
        "HASHQ=`it's #1`",
        "HASHQB=\"it's `#` \\\"x\\\"\"",
        "LEAD='  lead'",
        "LEADQ=` it's`",
        "LEADQB=\" it's `x`\"",
        "NL=\"a\\r\\nb\"",
        "NLQ=\"say \"hi\"\\nnow\"",
    ]
    .join("\n");
    assert_eq!(to_raw(&rows), expected);
    assert_eq!(to_raw(&[]), "");
}

#[test]
fn json_to_dotenv_output_reads_back_through_dotenv() {
    // The round trips jsonToDotenv's own tests check with dotenv.
    let rows = pairs(&[
        ("A", "a#b"),
        ("B", "it's #1"),
        ("C", "  pad  "),
        ("D", "line1\nline2"),
        ("E", "back\\slash"),
        ("F", "{\"json\": true}"),
    ]);
    assert_eq!(parse(&to_raw(&rows)), rows);
}

#[test]
fn file_name_rules_match_validate_dot_env_name() {
    let files = vec![".env".to_string(), ".env.local".to_string()];
    assert_eq!(file_name_error("  ", &files), Some("Name is required"));
    assert_eq!(
        file_name_error("x.env", &files),
        Some("File name must start with .env")
    );
    for bad in [".env/../x", ".env x", ".env.ü", ".env\\x"] {
        assert_eq!(
            file_name_error(bad, &files),
            Some("Invalid file name"),
            "{bad}"
        );
    }
    assert_eq!(
        file_name_error(".env.local", &files),
        Some("File already exists")
    );
    // Names differing only by case are different files to JS.
    assert_eq!(file_name_error(".env.LOCAL", &files), None);
    assert_eq!(file_name_error(".env.a-b_c.1", &files), None);
    let mut name = ".en".to_string();
    keep_prefix(&mut name);
    assert_eq!(name, ".env");
    let mut name = ".env.dev".to_string();
    keep_prefix(&mut name);
    assert_eq!(name, ".env.dev");
}

#[test]
fn table_name_rules_match_the_dotenv_editor() {
    assert_eq!(name_error(""), Some("Name cannot be empty"));
    assert_eq!(name_error("A B"), Some(INVALID_NAME));
    assert_eq!(name_error("ÄB"), Some(INVALID_NAME));
    assert_eq!(name_error("A.B-C_1"), None);
}

#[test]
fn doc_dirty_tracking_and_crlf_files() {
    let saved = "A=1\r\nB=\"x\ny\"\r\n".to_string();
    let doc = Doc::new(".env", saved.clone(), false);
    assert!(!doc.dirty());
    assert_eq!(doc.rows.len(), 3);
    assert_eq!(doc.rows[1].value, "x\ny");
    // Raw view with no edits shows the file itself.
    let mut doc = Doc::new(".env", saved.clone(), false);
    doc.set_raw_view(true);
    assert_eq!(doc.raw, saved);
    assert!(!doc.dirty());
    // A multiline value survives table -> raw -> table.
    let mut doc = Doc::new(".env", saved, false);
    doc.rows[0].value = "2".into();
    doc.set_raw_view(true);
    assert_eq!(doc.raw, "A=2\nB=\"x\\ny\"");
    doc.set_raw_view(false);
    assert_eq!(doc.rows[1].value, "x\ny");
    // A row with only a value and no name is ignored on save.
    let mut doc = Doc::new(".env", String::new(), false);
    assert_eq!(doc.rows.len(), 1);
    doc.rows[0].value = "orphan".into();
    assert_eq!(doc.table_text().unwrap(), "");
    // Removing out of range is a no-op.
    doc.remove(99);
    assert_eq!(doc.rows.len(), 1);
}

#[test]
fn huge_and_odd_files_parse_without_panic() {
    let mut text = String::new();
    // parse_dotenv is linear: 50,000 lines read quickly in a debug build.
    for i in 0..50_000 {
        text.push_str(&format!("K{i}=value {i} # c\n"));
    }
    assert_eq!(parse(&text).len(), 50_000);
    // An unterminated quote at the end, lone CRs and non-ASCII values.
    for odd in [
        "A=\"",
        "A='abc",
        "=\n=\n",
        "\r\r\r",
        "A=ü😀\rB=ß",
        "export",
        "export A",
    ] {
        let _ = parse(odd);
        let _ = from_raw(odd);
    }
    assert_eq!(parse("A=ü😀\rB=ß"), pairs(&[("A", "ü😀"), ("B", "ß")]));
}
