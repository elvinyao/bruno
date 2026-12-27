//! QA for B16 (response examples): .bru and .yml files holding examples
//! next to every other block must keep every byte outside the example
//! that changes when an example is added, renamed, cloned or deleted;
//! tricky example content round-trips or is refused without touching the
//! file.
use bruno_files::*;
use std::path::{Path, PathBuf};
use std::time::Instant;

const FULL_BRU: &str = r#"meta {
  name: Everything
  type: http
  seq: 3
}

post {
  url: https://api.example.com/users/:id?q=1
  body: json
  auth: bearer
}

params:query {
  q: 1
  ~off: 2
}

params:path {
  id: 7
}

headers {
  Content-Type: application/json
  ~X-Off: no
}

auth:bearer {
  token: {{token}}
}

body:json {
  {
    "a": "}}",
    "b": [1, 2]
  }
}

body:text {
  hello
}

body:form-urlencoded {
  a: 1
}

vars:pre-request {
  v: 1
}

vars:post-response {
  w: res.body.id
}

assert {
  res.status: eq 200
}

script:pre-request {
  if (x) {
    bru.setVar("a", 1);
  }
}

script:post-response {
  test("x", () => {});
}

tests {
  test("ok", function () {
    expect(res.status).to.equal(200);
  });
}

docs {
  # Docs
  } not a close
  ~ tilde line
}

settings {
  encodeUrl: true
}
"#;

const EX_A: &str = r#"example {
  name: First
  description: The first one

  request: {
    url: https://api.example.com/users/7
    method: POST
    mode: json
    headers: {
      Content-Type: application/json
    }

    body:json: {
      {
        "a": 1
      }
    }
  }

  response: {
    headers: {
      content-type: application/json
    }

    status: {
      code: 200
      text: OK
    }

    body: {
      type: json
      content: '''
        {
          "id": 7
        }
      '''
    }
  }
}
"#;

const EX_B: &str = r#"example {
  name: Second

  request: {
    url: https://api.example.com/users/8
    method: POST
    mode: none
  }

  response: {
    status: {
      code: 404
      text: Not Found
    }

    body: {
      type: text
      content: '''
        gone
      '''
    }
  }
}
"#;

fn temp(name: &str, text: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, text).unwrap();
    (dir, path)
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// The example blocks of a .bru text, each from its header line through
/// its closing brace's line break.
fn blocks(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut current: Option<String> = None;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end();
        match &mut current {
            None if bare == "example {" => current = Some(line.to_owned()),
            None => {}
            Some(block) => {
                block.push_str(line);
                if bare == "}" {
                    out.push(current.take().unwrap());
                }
            }
        }
    }
    out
}

/// The text without its example blocks and the blank line before each.
fn rest(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end();
        if !inside && bare == "example {" {
            inside = true;
            // Drop the blank line before the block.
            let trimmed = out.trim_end_matches(['\r', '\n']).len();
            let tail = &out[trimmed..];
            let nl = if tail.contains("\r\n") { "\r\n" } else { "\n" };
            if tail.matches('\n').count() >= 2 {
                out.truncate(out.len() - nl.len());
            }
            continue;
        }
        if inside {
            if bare == "}" {
                inside = false;
            }
            continue;
        }
        out.push_str(line);
    }
    out
}

fn simple(name: &str) -> Example {
    Example {
        name: name.into(),
        request: Request {
            url: "https://api.example.com/users/9".into(),
            method: "POST".into(),
            body_type: "none".into(),
            ..Request::default()
        },
        response: Some(ExampleResponse {
            status: Some("200".into()),
            status_text: Some("OK".into()),
            headers: vec![],
            body: Some(ExampleBody {
                kind: "text".into(),
                content: Some(String::new()),
            }),
        }),
        ..Example::default()
    }
}

/// Add, rename, clone and delete on `source`: after each step every byte
/// outside the example blocks is unchanged, the untouched blocks keep
/// their bytes, and the request reads as before.
fn exercise(name: &str, source: &str) {
    let (_dir, path) = temp(name, source);
    let request = Document::open(&path).unwrap().request;
    let base_rest = rest(source);
    let check = |label: &str| {
        let text = read(&path);
        assert_eq!(rest(&text), base_rest, "{name} {label}:\n{text}");
        assert_eq!(
            Document::open(&path).unwrap().request,
            request,
            "{name} {label}"
        );
        if source.contains("\r\n") {
            assert!(
                !text.replace("\r\n", "").contains('\n'),
                "{name} {label}: lone LF in {text:?}"
            );
        }
        text
    };
    let before = blocks(source);
    let original = read_examples(&path).unwrap();
    assert_eq!(original.len(), before.len());

    // Add.
    add_example(&path, simple("Added")).unwrap();
    let text = check("add");
    let after = blocks(&text);
    assert_eq!(&after[..before.len()], &before[..], "{name} add");
    assert_eq!(after.len(), before.len() + 1);

    // Rename the first.
    let mut examples = read_examples(&path).unwrap();
    examples[0].name = "Renamed".into();
    save_examples(&path, &examples).unwrap();
    let text = check("rename");
    let renamed = blocks(&text);
    assert_eq!(&renamed[1..], &after[1..], "{name} rename");
    assert_ne!(renamed[0], after[0]);
    assert_eq!(read_examples(&path).unwrap()[0].name, "Renamed");

    // Clone the first: a copy at the end.
    let mut examples = read_examples(&path).unwrap();
    let mut copy = examples[0].clone();
    copy.name = "Renamed copy".into();
    examples.push(copy);
    save_examples(&path, &examples).unwrap();
    let text = check("clone");
    let cloned = blocks(&text);
    assert_eq!(&cloned[..renamed.len()], &renamed[..], "{name} clone");

    // Delete the first, then all.
    let mut examples = read_examples(&path).unwrap();
    examples.remove(0);
    save_examples(&path, &examples).unwrap();
    let text = check("delete");
    assert_eq!(blocks(&text), cloned[1..].to_vec(), "{name} delete");
    save_examples(&path, &[]).unwrap();
    let text = check("delete all");
    assert!(blocks(&text).is_empty());
}

#[test]
fn qa_every_block_kind_survives_example_edits_with_examples_at_the_end() {
    let source = format!("{FULL_BRU}\n{EX_A}\n{EX_B}");
    let examples = parse_examples(Path::new("a.bru"), &source).unwrap();
    assert_eq!(examples.len(), 2);
    assert!(examples.iter().all(|e| e.error.is_none()), "{examples:?}");
    exercise("a.bru", &source);
}

#[test]
fn qa_examples_between_other_blocks_keep_their_place() {
    // A hand-ordered file: examples between the body and the scripts.
    let at = FULL_BRU.find("body:text {").unwrap();
    let source = format!("{}{EX_A}\n{EX_B}\n{}", &FULL_BRU[..at], &FULL_BRU[at..]);
    exercise("a.bru", &source);
    // The added block goes after the last example, before body:text.
    let (_dir, path) = temp("b.bru", &source);
    add_example(&path, simple("Added")).unwrap();
    let text = read(&path);
    let added = text.find("name: Added").unwrap();
    assert!(added < text.find("body:text {").unwrap(), "{text}");
    assert!(added > text.find("name: Second").unwrap(), "{text}");
}

#[test]
fn qa_crlf_files_with_every_block_stay_crlf() {
    let source = format!("{FULL_BRU}\n{EX_A}\n{EX_B}").replace('\n', "\r\n");
    exercise("a.bru", &source);
}

#[test]
fn qa_a_bom_file_keeps_its_bom() {
    let source = format!("\u{feff}{FULL_BRU}\n{EX_A}");
    let (_dir, path) = temp("a.bru", &source);
    add_example(&path, simple("Added")).unwrap();
    let text = read(&path);
    assert!(text.starts_with('\u{feff}'));
    assert_eq!(
        text,
        format!("{source}\n{}", example_block(&simple("Added"), "\n"))
    );
    assert_eq!(read_examples(&path).unwrap().len(), 2);
}

#[test]
fn qa_a_file_ending_without_a_newline_gets_one_blank_line_before_the_block() {
    let source = "get {\n  url: https://x\n}";
    let (_dir, path) = temp("a.bru", source);
    add_example(&path, simple("e")).unwrap();
    let text = read(&path);
    assert_eq!(
        text,
        format!("{source}\n\n{}", example_block(&simple("e"), "\n"))
    );
}

#[test]
fn qa_request_saves_keep_example_blocks_in_the_middle() {
    let at = FULL_BRU.find("body:text {").unwrap();
    let source = format!("{}{EX_A}\n{}", &FULL_BRU[..at], &FULL_BRU[at..]);
    let (_dir, path) = temp("a.bru", &source);
    let mut doc = Document::open(&path).unwrap();
    doc.request.url = "https://changed.example.com".into();
    doc.request.docs = "# New docs".into();
    doc.request.headers[0].value = "text/plain".into();
    doc.save().unwrap();
    let text = read(&path);
    assert_eq!(blocks(&text), vec![EX_A.to_owned()], "{text}");
    assert_eq!(read_examples(&path).unwrap()[0].name, "First");
}

/// Example content that looks like Bruno syntax.
fn tricky() -> Example {
    let content = [
        "}",
        "}}",
        "{{var}}",
        "~tilde",
        "  }",
        "example {",
        "'' two quotes",
        "日本語 😀 é",
        "\ttab",
        "end",
    ]
    .join("\n");
    Example {
        name: "Tricky \"quoted\" : name ~ 日本 }".into(),
        description: "line one\n}\n~two\n  indented".into(),
        request: Request {
            url: "https://api.example.com/{{path}}?a={{b}}".into(),
            method: "PUT".into(),
            headers: vec![Field {
                name: "X-Brace".into(),
                value: "}} {{x}} ~".into(),
                ..Field::default()
            }],
            params: vec![Field {
                name: "q".into(),
                value: "}".into(),
                ..Field::default()
            }],
            body_type: "json".into(),
            body: "{\n  \"a\": \"}\"\n}\n}".into(),
            ..Request::default()
        },
        response: Some(ExampleResponse {
            status: Some("418".into()),
            status_text: Some("I'm a teapot".into()),
            headers: vec![Field {
                name: "x-unicode".into(),
                value: "ü 😀".into(),
                ..Field::default()
            }],
            body: Some(ExampleBody {
                kind: "text".into(),
                content: Some(content),
            }),
        }),
        error: None,
        source: None,
    }
}

#[test]
fn qa_tricky_example_content_round_trips_in_bru() {
    for nl in ["\n", "\r\n"] {
        let source = format!("{FULL_BRU}\n{EX_B}").replace('\n', nl);
        let (_dir, path) = temp("a.bru", &source);
        add_example(&path, tricky()).unwrap();
        let text = read(&path);
        assert_eq!(rest(&text), rest(&source));
        let back = read_examples(&path).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[1], normalized_example(&tricky()), "{nl:?}\n{text}");
        // The request still reads as before.
        assert_eq!(
            Document::open(&path).unwrap().request,
            parse_request(&path, &source).unwrap()
        );
    }
}

#[test]
fn qa_tricky_example_content_round_trips_in_yml() {
    let (_dir, path) = temp("a.yml", FULL_YML);
    add_example(&path, tricky()).unwrap();
    let back = read_examples(&path).unwrap();
    assert_eq!(back.len(), 2);
    assert_eq!(back[1].name, tricky().name);
    assert_eq!(back[1].description, tricky().description);
    assert_eq!(back[1].request.url, tricky().request.url);
    assert_eq!(back[1].request.body, tricky().request.body);
    assert_eq!(back[1].response, tricky().response);
}

#[test]
fn qa_a_json_body_ending_with_a_newline_saves() {
    // Editors often leave a final line break in a body.
    let mut e = simple("nl");
    e.request.body_type = "json".into();
    e.request.body = "{\n  \"a\": 1\n}\n".into();
    let (_dir, path) = temp("a.bru", "get {\n  url: x\n}\n");
    let saved = add_example(&path, e.clone());
    let back = read_examples(&path).unwrap_or_default();
    assert!(saved.is_ok(), "{saved:?}");
    assert_eq!(back[0].request.body.trim_end(), "{\n  \"a\": 1\n}");
}

#[test]
fn qa_names_that_break_the_line_are_refused_and_the_file_kept() {
    let source = format!("{FULL_BRU}\n{EX_A}");
    let (_dir, path) = temp("a.bru", &source);
    for name in ["two\nlines", "cr\rname"] {
        let mut examples = read_examples(&path).unwrap();
        examples[0].name = name.into();
        assert!(save_examples(&path, &examples).is_err(), "{name:?}");
        assert!(add_example(&path, simple(name)).is_err(), "{name:?}");
        assert_eq!(read(&path), source);
    }
    // Quotes, colons, a leading tilde and braces are fine.
    for name in ["say \"hi\"", "a: b", "~tilde", "{ open", "}", "日本語"] {
        let mut examples = read_examples(&path).unwrap();
        examples[0].name = name.into();
        save_examples(&path, &examples).unwrap();
        assert_eq!(read_examples(&path).unwrap()[0].name, name);
        assert_eq!(example_names(&path), [name]);
    }
}

#[test]
fn qa_duplicate_names_edit_the_right_block() {
    let mut second = simple("Same");
    second.request.url = "https://two".into();
    let first = simple("Same");
    let (_dir, path) = temp("a.bru", "get {\n  url: x\n}\n");
    add_example(&path, first.clone()).unwrap();
    add_example(&path, second.clone()).unwrap();
    let before = blocks(&read(&path));
    // Rename the second: only its block changes.
    let mut examples = read_examples(&path).unwrap();
    examples[1].name = "Other".into();
    save_examples(&path, &examples).unwrap();
    let after = blocks(&read(&path));
    assert_eq!(after[0], before[0]);
    assert!(after[1].contains("name: Other"));
    // Delete the first of the two "Same"s with different content.
    let mut examples = read_examples(&path).unwrap();
    examples[1].name = "Same".into();
    save_examples(&path, &examples).unwrap();
    examples.remove(0);
    save_examples(&path, &examples).unwrap();
    let left = read_examples(&path).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].request.url, "https://two");
    // Two identical examples: deleting one leaves the other.
    add_example(&path, left[0].clone()).unwrap();
    let mut examples = read_examples(&path).unwrap();
    assert_eq!(examples[0], examples[1]);
    examples.remove(0);
    save_examples(&path, &examples).unwrap();
    assert_eq!(read_examples(&path).unwrap().len(), 1);
    assert_eq!(read(&path).matches("example {").count(), 1);
}

#[test]
fn qa_empty_body_and_empty_response_round_trip() {
    let (_dir, path) = temp("a.bru", "get {\n  url: x\n}\n");
    let mut e = simple("empty");
    add_example(&path, e.clone()).unwrap();
    assert_eq!(read_examples(&path).unwrap()[0], normalized_example(&e));
    // No response at all.
    e.name = "none".into();
    e.response = None;
    add_example(&path, e.clone()).unwrap();
    assert_eq!(read_examples(&path).unwrap()[1], normalized_example(&e));
    // Same in yml.
    let (_dir, yml) = temp("a.yml", FULL_YML);
    add_example(&yml, simple("empty")).unwrap();
    let back = read_examples(&yml).unwrap();
    assert_eq!(back[1].name, "empty");
    assert_eq!(
        back[1].response.as_ref().unwrap().body,
        Some(ExampleBody {
            kind: "text".into(),
            content: Some(String::new())
        })
    );
}

fn base64ish(len: usize) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    (0..len).map(|i| A[(i * 7 + i / 64) % 64] as char).collect()
}

#[test]
fn qa_large_binary_and_text_bodies_round_trip_quickly() {
    // 1 MB of base64 on one line and ~4 MB of text over many lines.
    let mut bin = simple("bin");
    bin.response.as_mut().unwrap().body = Some(ExampleBody {
        kind: "binary".into(),
        content: Some(format!("{}==", base64ish(1 << 20))),
    });
    let mut text = simple("text");
    let line = "{\"k\": \"}} value ~\"},";
    text.response.as_mut().unwrap().body = Some(ExampleBody {
        kind: "json".into(),
        content: Some(vec![line; 200_000].join("\n")),
    });
    for name in ["a.bru", "a.yml"] {
        // A yml body past ~32.7k lines cannot be patched: see
        // qa_yml_examples_stay_editable_after_a_long_response_example.
        if name.ends_with(".yml") {
            text.response
                .as_mut()
                .unwrap()
                .body
                .as_mut()
                .unwrap()
                .content = Some(vec![line; 20_000].join("\n"));
        }
        let source = if name.ends_with(".yml") {
            FULL_YML.to_owned()
        } else {
            format!("{FULL_BRU}\n{EX_A}")
        };
        let (_dir, path) = temp(name, &source);
        let start = Instant::now();
        add_example(&path, bin.clone()).unwrap();
        add_example(&path, text.clone()).unwrap();
        let back = read_examples(&path).unwrap();
        assert_eq!(back[1].response, bin.response, "{name}");
        assert_eq!(back[2].response, text.response, "{name}");
        // Rename the small one: the big blocks stay.
        let mut examples = back;
        examples[0].name = "Small".into();
        save_examples(&path, &examples).unwrap();
        assert_eq!(read_examples(&path).unwrap()[2].response, text.response);
        assert!(
            start.elapsed() < scaled(std::time::Duration::from_secs(30)),
            "{name}: {:?}",
            start.elapsed()
        );
    }
}

#[test]
fn qa_hand_written_example_with_a_column_zero_brace_in_content() {
    // A content line with a brace at column 0 ends the block for Bruno's
    // grammar (`tagend = nl "}"`) and Rust's block scanner alike: the file
    // still opens and the request reads.
    let source = "get {\n  url: x\n}\n\nexample {\n  name: Broken\n  \n  request: {\n    url: x\n    method: GET\n  }\n}\n";
    let (_dir, path) = temp("a.bru", source);
    assert_eq!(read_examples(&path).unwrap()[0].name, "Broken");
    assert_eq!(Document::open(&path).unwrap().request.url, "x");
}

// ---------------------------------------------------------------------
// OpenCollection YAML.

const FULL_YML: &str = r#"info:
  name: Everything
  type: http
  seq: 3
  tags:
    - smoke
http:
  method: POST
  url: https://api.example.com/users/:id
  headers:
    - name: Content-Type
      value: application/json
    - name: X-Off
      value: "no"
      disabled: true
  params:
    - name: q
      value: "1"
      type: query
    - name: id
      value: "7"
      type: path
  body:
    type: json
    data: |-
      {
        "a": "}}"
      }
  auth:
    type: bearer
    token: "{{token}}"
runtime:
  variables:
    - name: v
      value: "1"
  scripts:
    - type: before-request
      code: |-
        if (x) {
          bru.setVar("a", 1);
        }
    - type: tests
      code: test('ok', () => {});
  assertions:
    - expression: res.status
      operator: eq
      value: "200"
settings:
  encodeUrl: true
examples:
  - name: First
    description: The first one
    request:
      url: https://api.example.com/users/7
      method: POST
      body:
        type: json
        data: |-
          {
            "a": 1
          }
    response:
      status: 200
      statusText: OK
      headers:
        - name: content-type
          value: application/json
      body:
        type: json
        data: |-
          {
            "id": 7
          }
docs: |-
  # Docs

  More text
"#;

/// The yml text without its `examples` list.
fn yml_rest(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for line in text.split_inclusive('\n') {
        if line.starts_with("examples:") {
            inside = true;
            continue;
        }
        if inside && (line.starts_with(' ') || line.starts_with('-') || line.trim().is_empty()) {
            continue;
        }
        inside = false;
        out.push_str(line);
    }
    out
}

#[test]
fn qa_yml_with_every_section_keeps_everything_outside_examples() {
    let (_dir, path) = temp("a.yml", FULL_YML);
    let request = Document::open(&path).unwrap().request;
    let base = yml_rest(FULL_YML);
    let original = read_examples(&path).unwrap();
    assert_eq!(original.len(), 1);
    assert_eq!(original[0].name, "First");
    let check = |label: &str| {
        let text = read(&path);
        assert_eq!(yml_rest(&text), base, "{label}:\n{text}");
        assert_eq!(Document::open(&path).unwrap().request, request, "{label}");
        text
    };
    add_example(&path, simple("Added")).unwrap();
    check("add");
    let mut examples = read_examples(&path).unwrap();
    assert_eq!(examples[0], original[0]);
    examples[0].name = "Renamed".into();
    save_examples(&path, &examples).unwrap();
    let text = check("rename");
    // The rename changes one line.
    let before = FULL_YML.lines().count();
    assert!(text.lines().count() > before);
    assert!(text.contains("name: \"Renamed\"") || text.contains("name: Renamed"));
    let mut examples = read_examples(&path).unwrap();
    let mut copy = examples[0].clone();
    copy.name = "Renamed copy".into();
    examples.push(copy);
    save_examples(&path, &examples).unwrap();
    check("clone");
    let mut examples = read_examples(&path).unwrap();
    assert_eq!(examples.len(), 3);
    examples.remove(1);
    save_examples(&path, &examples).unwrap();
    check("delete");
    let names: Vec<_> = read_examples(&path)
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["Renamed", "Renamed copy"]);
    save_examples(&path, &[]).unwrap();
    let text = check("delete all");
    assert!(!text.contains("examples:"));
}

#[test]
fn qa_yml_rename_of_the_middle_example_keeps_docs_after_the_list() {
    let (_dir, path) = temp("a.yml", FULL_YML);
    let mut examples = read_examples(&path).unwrap();
    examples[0].name = "Renamed".into();
    save_examples(&path, &examples).unwrap();
    let text = read(&path);
    // filestore writes examples before docs; an edit keeps that order.
    assert!(
        text.find("examples:").unwrap() < text.find("docs:").unwrap(),
        "{text}"
    );
    assert_eq!(
        text,
        FULL_YML.replacen("  - name: First", "  - name: \"Renamed\"", 1)
    );
}

#[test]
fn qa_yml_crlf_and_unicode_names() {
    let source = FULL_YML.replace('\n', "\r\n");
    let (_dir, path) = temp("a.yml", &source);
    let mut examples = read_examples(&path).unwrap();
    examples[0].name = "日本語 \"q\" : ~".into();
    save_examples(&path, &examples).unwrap();
    let text = read(&path);
    assert!(!text.replace("\r\n", "").contains('\n'), "{text:?}");
    assert_eq!(read_examples(&path).unwrap()[0].name, "日本語 \"q\" : ~");
    add_example(&path, simple("Added")).unwrap();
    let text = read(&path);
    assert!(!text.replace("\r\n", "").contains('\n'), "{text:?}");
    assert_eq!(
        Document::open(&path).unwrap().request,
        parse_request(&path, &source).unwrap()
    );
}

#[test]
fn qa_yml_names_with_newlines_round_trip_or_are_refused() {
    let (_dir, path) = temp("a.yml", FULL_YML);
    let mut examples = read_examples(&path).unwrap();
    examples[0].name = "two\nlines".into();
    match save_examples(&path, &examples) {
        Ok(()) => assert_eq!(read_examples(&path).unwrap()[0].name, "two\nlines"),
        Err(_) => assert_eq!(read(&path), FULL_YML),
    }
}

#[test]
fn qa_rebase_keeps_an_unsaved_draft_over_every_example_change() {
    for (name, source) in [
        ("a.bru", format!("{FULL_BRU}\n{EX_A}")),
        ("a.yml", FULL_YML.to_owned()),
    ] {
        let (_dir, path) = temp(name, &source);
        let mut doc = Document::open(&path).unwrap();
        doc.request.url = "https://draft.example.com".into();
        doc.request.docs = "draft docs".into();
        assert!(doc.is_dirty());
        // Add, rename, delete on disk, each followed by a rebase.
        add_example(&path, simple("Added")).unwrap();
        doc.rebase().unwrap();
        let mut examples = read_examples(&path).unwrap();
        examples[0].name = "Renamed".into();
        save_examples(&path, &examples).unwrap();
        doc.rebase().unwrap();
        examples.remove(1);
        save_examples(&path, &examples).unwrap();
        doc.rebase().unwrap();
        // The draft is still there and still unsaved.
        assert!(doc.is_dirty());
        assert_eq!(doc.request.url, "https://draft.example.com");
        doc.save().unwrap();
        let saved = Document::open(&path).unwrap().request;
        assert_eq!(saved.url, "https://draft.example.com", "{name}");
        assert_eq!(saved.docs, "draft docs", "{name}");
        let names: Vec<_> = read_examples(&path)
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, ["Renamed"], "{name}");
    }
}

/// A yml example whose response body runs past ~32.7k lines (a 1-2 MB
/// pretty-printed JSON response, well under Bruno's 5 MB example limit).
fn long_yml() -> (tempfile::TempDir, PathBuf) {
    let mut text = simple("long");
    text.response.as_mut().unwrap().body = Some(ExampleBody {
        kind: "json".into(),
        content: Some(vec!["  \"k\": 1,"; 40_000].join("\n")),
    });
    let (dir, path) = temp("a.yml", FULL_YML);
    add_example(&path, text).unwrap();
    (dir, path)
}

#[test]

fn qa_yml_examples_stay_editable_after_a_long_response_example() {
    let (_dir, path) = long_yml();
    let before = read(&path);
    let long_body = |examples: &[Example]| {
        examples
            .iter()
            .find(|e| e.name == "long")
            .and_then(|e| e.response.clone()?.body?.content)
    };
    let mut examples = read_examples(&path).unwrap();
    assert_eq!(examples.len(), 2);
    let body = long_body(&examples).unwrap();
    examples[0].name = "Renamed".into();
    save_examples(&path, &examples).unwrap();
    // Only the renamed line changed: the long example keeps its bytes.
    let after = read(&path);
    assert_eq!(after.lines().count(), before.lines().count());
    let changed: Vec<_> = before
        .lines()
        .zip(after.lines())
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(changed.len(), 1, "{changed:?}");
    assert!(changed[0].1.contains("Renamed"), "{changed:?}");
    // Add one after it, then remove the first: nothing else is lost.
    examples.push(simple("Third"));
    save_examples(&path, &examples).unwrap();
    examples.remove(0);
    save_examples(&path, &examples).unwrap();
    let back = read_examples(&path).unwrap();
    let names: Vec<_> = back.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["long", "Third"]);
    assert_eq!(long_body(&back), Some(body));
    assert_eq!(back[1], examples[1]);
    let request = Document::open(&path).unwrap().request;
    assert_eq!(request, parse_request(&path, &before).unwrap());
    // Removing the long one goes back to the ordinary patcher.
    examples.remove(0);
    save_examples(&path, &examples).unwrap();
    assert_eq!(read_examples(&path).unwrap().len(), 1);
}

#[test]

fn qa_yml_request_still_saves_after_a_long_response_example() {
    let (_dir, path) = long_yml();
    let examples = read_examples(&path).unwrap();
    let before = read(&path);
    let mut doc = Document::open(&path).unwrap();
    doc.request.url = "https://changed.example.com".into();
    doc.request.docs = "new docs".into();
    doc.save().unwrap();
    assert_eq!(read_examples(&path).unwrap(), examples);
    let saved = Document::open(&path).unwrap().request;
    assert_eq!(saved.url, "https://changed.example.com");
    assert_eq!(saved.docs, "new docs");
    // The examples entry is the same text, in the same place.
    let entry = |text: &str| {
        let start = text.find("\nexamples:").unwrap();
        text[start..start + text[start..].find("\ndocs:").unwrap()].to_owned()
    };
    assert_eq!(entry(&read(&path)), entry(&before));
}

#[test]
fn qa_edge_body_contents_and_header_names() {
    // Response body text round-trips as entered (CRLF becomes LF, as
    // indentString writes it); a ''' delimiter is refused (D28).
    for (content, back) in [
        ("x  ", Some("x  ")),
        ("\nabc", Some("\nabc")),
        ("abc\n", Some("abc\n")),
        ("   ", Some("   ")),
        ("\n\n", Some("\n\n")),
        ("a\r\nb", Some("a\nb")),
        ("  lead", Some("  lead")),
        ("''", Some("''")),
        ("a'''", None),
    ] {
        let mut e = simple("c");
        e.response.as_mut().unwrap().body.as_mut().unwrap().content = Some(content.into());
        let (_dir, path) = temp("a.bru", "get {\n  url: x\n}\n");
        let saved = add_example(&path, e).is_ok();
        assert_eq!(saved, back.is_some(), "{content:?}");
        let got = read_examples(&path)
            .unwrap()
            .first()
            .and_then(|b| b.response.clone()?.body?.content);
        assert_eq!(got.as_deref(), back, "{content:?}");
    }
    // Quoted keys round-trip; an enabled "~name" would read back as a
    // disabled row, so it is refused instead of written (D28).
    for (name, ok) in [("x:y", true), ("a b", true), ("\"q\"", true), ("~t", false)] {
        let mut e = simple("h");
        e.request.headers = vec![Field {
            name: name.into(),
            value: "v".into(),
            ..Field::default()
        }];
        e.response.as_mut().unwrap().headers = e.request.headers.clone();
        let (_dir, path) = temp("a.bru", "get {\n  url: x\n}\n");
        assert_eq!(add_example(&path, e.clone()).is_ok(), ok, "{name}");
        if ok {
            let back = read_examples(&path).unwrap().remove(0);
            assert_eq!(back.request.headers, e.request.headers, "{name}");
            assert_eq!(back.response.unwrap().headers, e.request.headers, "{name}");
        } else {
            assert_eq!(read(&path), "get {\n  url: x\n}\n");
        }
    }
}

/// How much slower than a developer machine the test machine may be:
/// `BRUNO_TEST_TIME_SCALE` (default 1). Every upper bound a test puts on
/// elapsed time is multiplied by it, and nothing else; CI sets it for
/// its slower, shared runners.
fn time_scale() -> f64 {
    std::env::var("BRUNO_TEST_TIME_SCALE")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s > 0.)
        .unwrap_or(1.)
}

/// `bound` multiplied by [`time_scale`].
fn scaled(bound: std::time::Duration) -> std::time::Duration {
    bound.mul_f64(time_scale())
}
