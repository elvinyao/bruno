//! B16: response examples. The fixtures are bruno-lang's own
//! (tests/examples/fixtures): each .bru reads as its .json under
//! `bruToJson`, and `jsonToBru` writes the .json as the .bru.
use bruno_files::*;
use serde_json::Value;
use std::path::{Path, PathBuf};

fn fixture(kind: &str, name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/examples")
        .join(kind)
        .join(name)
}

fn json(name: &str) -> Value {
    serde_json::from_str(
        &std::fs::read_to_string(fixture("json", &format!("{name}.json"))).unwrap(),
    )
    .unwrap()
}

fn bru(name: &str) -> String {
    std::fs::read_to_string(fixture("bru", &format!("{name}.bru"))).unwrap()
}

fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn opt(v: &Value) -> Option<String> {
    (!v.is_null()).then(|| text(v))
}

fn fields(v: &Value) -> Vec<Field> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|row| Field {
            name: text(&row["name"]),
            value: text(&row["value"]),
            enabled: row["enabled"] != false,
            ..Field::default()
        })
        .collect()
}

/// A bruno-lang example object as the Rust model.
fn from_json(e: &Value) -> Example {
    let req = &e["request"];
    let body = &req["body"];
    let mode = body["mode"].as_str().unwrap_or_default().to_owned();
    let mut request = Request {
        url: text(&req["url"]),
        method: text(&req["method"]),
        headers: fields(&req["headers"]),
        body_type: mode.clone(),
        ..Request::default()
    };
    for p in req["params"].as_array().into_iter().flatten() {
        let f = fields(&Value::Array(vec![p.clone()])).remove(0);
        if p["type"] == "path" {
            request.path_params.push(f);
        } else {
            request.params.push(f);
        }
    }
    for kind in ["json", "text", "xml", "sparql"] {
        if let Some(t) = body[kind].as_str() {
            if mode == kind {
                request.body = t.into();
            } else {
                request.inactive_bodies.insert(kind.into(), t.into());
            }
        }
    }
    request.graphql.query = text(&body["graphql"]["query"]);
    request.graphql.variables = text(&body["graphql"]["variables"]);
    request.form = fields(&body["formUrlEncoded"]);
    for part in body["multipartForm"].as_array().into_iter().flatten() {
        request.multipart.push(MultipartField {
            name: text(&part["name"]),
            value: if part["type"] == "file" {
                MultipartValue::Files(part["value"].as_array().unwrap().iter().map(text).collect())
            } else {
                MultipartValue::Text(text(&part["value"]))
            },
            content_type: text(&part["contentType"]),
            enabled: part["enabled"] != false,
        });
    }
    for file in body["file"].as_array().into_iter().flatten() {
        request.binary.push(BinaryFile {
            file_path: text(&file["filePath"]),
            content_type: text(&file["contentType"]),
            selected: file["selected"] != false,
        });
    }
    let res = &e["response"];
    let response = (!res.is_null()).then(|| ExampleResponse {
        status: opt(&res["status"]),
        status_text: opt(&res["statusText"]),
        headers: fields(&res["headers"]),
        body: (!res["body"].is_null()).then(|| ExampleBody {
            kind: text(&res["body"]["type"]),
            content: opt(&res["body"]["content"]),
        }),
    });
    Example {
        name: text(&e["name"]),
        description: text(&e["description"]),
        request,
        response,
        error: None,
        source: None,
    }
}

fn expected(name: &str) -> Vec<Example> {
    json(name)["examples"]
        .as_array()
        .into_iter()
        .flatten()
        .map(from_json)
        .collect()
}

fn parsed(name: &str) -> Vec<Example> {
    parse_examples(Path::new("x.bru"), &bru(name)).unwrap()
}

/// The fixtures whose .bru `bruToJson` reads as exactly the .json.
const READ_FIXTURES: &[&str] = &[
    "examples-simple",
    "bruToJson-single-example",
    "bruToJson-multiple-examples",
    "bruToJson-response-example",
    "bruToJson-json-body",
    "bruToJson-xml-body",
    "bruToJson-text-body",
    "bruToJson-no-examples",
    "bruToJson-swapped-status",
    "complex-with-auth",
    "form-data-complex",
    "multiple-examples-variations",
    "oauth2-examples",
    "examples-multiline-description",
    "examples-multiline-contenttype",
];

#[test]
fn bru_examples_read_as_bruno_lang_reads_them() {
    for name in READ_FIXTURES {
        let got = parsed(name);
        let want = expected(name);
        assert_eq!(got.len(), want.len(), "{name}");
        for (i, (g, w)) in got.iter().zip(&want).enumerate() {
            assert_eq!(g, w, "{name} example {i}");
        }
    }
}

#[test]
fn an_empty_example_block_is_an_example_with_nothing_set() {
    // bruToJson-empty-example: `example {\n}` gives one example the JS
    // grammar reads as an empty object.
    let got = parsed("bruToJson-empty-example");
    let want = json("bruToJson-empty-example");
    assert_eq!(got.len(), want["examples"].as_array().map_or(0, Vec::len));
}

#[test]
fn examples_complex_reads_three_examples() {
    let got = parsed("examples-complex");
    let names: Vec<_> = got.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        ["JSON API Example", "XML API Example", "Text API Example"]
    );
    assert!(got[0]
        .request
        .raw_body("json")
        .unwrap()
        .contains("\"format\": \"json\""));
    assert!(got[1]
        .request
        .raw_body("xml")
        .unwrap()
        .contains("<format>xml</format>"));
    assert!(got.iter().all(|e| e.error.is_none()));
}

/// The fixtures `jsonToBru` writes as exactly the .bru.
const WRITE_FIXTURES: &[&str] = &[
    "jsonToBru-simple",
    "jsonToBru-multiple",
    "jsonToBru-response",
    "jsonToBru-bodytypes",
    "complex-with-auth",
    "form-data-complex",
    "multiple-examples-variations",
    "oauth2-examples",
    "examples-multiline-description",
];

#[test]
fn example_blocks_are_written_as_json_to_bru_writes_them() {
    for name in WRITE_FIXTURES {
        let source = bru(name);
        let at = source.find("\nexample {").expect(name) + 1;
        let want = &source[at..];
        let written: Vec<String> = expected(name)
            .iter()
            .map(|e| example_block(e, "\n"))
            .collect();
        // jsonToBru separates blocks by a blank line and ends with one break.
        assert_eq!(written.join("\n"), want, "{name}");
    }
}

#[test]
fn written_examples_read_back_unchanged() {
    for name in READ_FIXTURES.iter().chain(WRITE_FIXTURES) {
        for e in expected(name) {
            let text = format!(
                "meta {{\n  name: x\n}}\n\nget {{\n  url: x\n}}\n\n{}",
                example_block(&e, "\n")
            );
            let back = parse_examples(Path::new("x.bru"), &text).unwrap();
            assert_eq!(back, vec![normalized_example(&e)], "{name} {}", e.name);
        }
    }
}

#[test]
fn binary_content_round_trips_byte_for_byte() {
    let bytes: Vec<u8> = (0..=255).collect();
    // The fixture's base64 of 0..=255, as Buffer.toString('base64') writes it.
    let content = base64(&bytes);
    let example = Example {
        name: "PNG Response".into(),
        request: Request {
            url: "https://api.example.com/image".into(),
            method: "get".into(),
            ..Request::default()
        },
        response: Some(ExampleResponse {
            status: Some("200".into()),
            status_text: Some("OK".into()),
            headers: vec![Field {
                name: "content-type".into(),
                value: "image/png".into(),
                ..Field::default()
            }],
            body: Some(ExampleBody {
                kind: "binary".into(),
                content: Some(content.clone()),
            }),
        }),
        ..Example::default()
    };
    let text = format!("get {{\n  url: x\n}}\n\n{}", example_block(&example, "\n"));
    let back = parse_examples(Path::new("x.bru"), &text).unwrap();
    let body = back[0].response.as_ref().unwrap().body.as_ref().unwrap();
    assert_eq!(body.kind, "binary");
    assert_eq!(body.content.as_deref(), Some(content.as_str()));
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn temp_request(name: &str, text: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, text).unwrap();
    (dir, path)
}

#[test]
fn a_request_with_examples_opens_edits_and_saves_without_touching_them() {
    let source = bru("jsonToBru-response");
    let (_dir, path) = temp_request("r.bru", &source);
    let mut doc = Document::open(&path).unwrap();
    doc.request.url = "https://changed.example.com".into();
    doc.save().unwrap();
    let after = std::fs::read_to_string(&path).unwrap();
    let at = source.find("\nexample {").unwrap();
    assert!(after.ends_with(&source[at..]), "{after}");
    assert_eq!(
        read_examples(&path).unwrap(),
        expected("jsonToBru-response")
    );
}

#[test]
fn adding_renaming_cloning_and_deleting_keep_other_blocks_byte_for_byte() {
    let source = bru("jsonToBru-multiple");
    let (_dir, path) = temp_request("r.bru", &source);
    let original = read_examples(&path).unwrap();
    assert_eq!(original.len(), 2);

    // Add: appended after the last block, separated by a blank line.
    let added = Example {
        name: "example".into(),
        request: Request {
            url: "https://api.example.com/users".into(),
            method: "GET".into(),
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
    };
    assert_eq!(add_example(&path, added.clone()).unwrap(), 2);
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text, format!("{source}\n{}", example_block(&added, "\n")));

    // Rename the first: only its block changes.
    let mut examples = read_examples(&path).unwrap();
    examples[0].name = "Renamed".into();
    save_examples(&path, &examples).unwrap();
    let renamed = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        renamed,
        text.replacen(
            &format!("name: {}\n", original[0].name),
            "name: Renamed\n",
            1
        )
    );

    // Delete the middle one: its block and the blank line before it go.
    let mut examples = read_examples(&path).unwrap();
    let middle = example_block(&examples.remove(1), "\n");
    save_examples(&path, &examples).unwrap();
    let deleted = std::fs::read_to_string(&path).unwrap();
    assert_eq!(deleted, renamed.replacen(&format!("\n{middle}"), "", 1));

    // Delete all: the file is the request alone, as jsonToBru writes it.
    save_examples(&path, &[]).unwrap();
    let request_only = &source[..source.find("\nexample {").unwrap()];
    assert_eq!(std::fs::read_to_string(&path).unwrap(), request_only);
    assert!(read_examples(&path).unwrap().is_empty());
}

#[test]
fn a_file_without_examples_gets_its_first_block_at_the_end() {
    let source = "meta {\n  name: A\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://x\n  body: none\n  auth: none\n}\n";
    let (_dir, path) = temp_request("a.bru", source);
    let e = Example {
        name: "first".into(),
        description: "line one\nline two".into(),
        request: Request {
            url: "https://x".into(),
            method: "GET".into(),
            ..Request::default()
        },
        ..Example::default()
    };
    add_example(&path, e.clone()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        text,
        format!(
            "{source}\nexample {{\n  name: first\n  description: '''\n    line one\n    line two\n  '''\n  \n  request: {{\n    url: https://x\n    method: GET\n    mode: none\n  }}\n}}\n"
        )
    );
    assert_eq!(read_examples(&path).unwrap(), vec![e]);
    // The request itself still reads the same.
    assert_eq!(Document::open(&path).unwrap().request.url, "https://x");
}

#[test]
fn crlf_files_get_crlf_example_blocks() {
    let source = "meta {\r\n  name: A\r\n}\r\n\r\nget {\r\n  url: https://x\r\n}\r\n";
    let (_dir, path) = temp_request("a.bru", source);
    add_example(
        &path,
        Example {
            name: "e".into(),
            request: Request {
                url: "https://x".into(),
                ..Request::default()
            },
            ..Example::default()
        },
    )
    .unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with(source));
    assert!(!text.replace("\r\n", "").contains('\n'), "{text:?}");
    assert_eq!(read_examples(&path).unwrap()[0].name, "e");
}

#[test]
fn values_the_file_cannot_hold_are_refused_and_trimmed_values_saved() {
    let (_dir, path) = temp_request("a.bru", "get {\n  url: x\n}\n");
    let mut e = Example {
        name: "  padded  ".into(),
        request: Request {
            url: "x".into(),
            headers: vec![Field {
                name: "a".into(),
                value: " b ".into(),
                ..Field::default()
            }],
            ..Request::default()
        },
        ..Example::default()
    };
    add_example(&path, e.clone()).unwrap();
    let back = read_examples(&path).unwrap();
    assert_eq!(back[0].name, "padded");
    assert_eq!(back[0].request.headers[0].value, "b");
    // A header value over two lines would break the block.
    e.request.headers[0].value = "one\ntwo".into();
    let before = std::fs::read_to_string(&path).unwrap();
    assert!(save_examples(&path, &[e.clone()]).is_err());
    // Response content holding the delimiter would end the block early.
    e.request.headers.clear();
    e.response = Some(ExampleResponse {
        body: Some(ExampleBody {
            kind: "text".into(),
            content: Some("a ''' b".into()),
        }),
        ..ExampleResponse::default()
    });
    assert!(save_examples(&path, &[e]).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn an_unreadable_example_is_kept_and_cannot_be_changed() {
    let source = "get {\n  url: x\n}\n\nexample {\n  name: broken\n  what: ever\n}\n\nexample {\n  name: ok\n  \n  request: {\n    url: x\n    method: GET\n  }\n}\n";
    let (_dir, path) = temp_request("a.bru", source);
    let mut examples = read_examples(&path).unwrap();
    assert!(examples[0].error.is_some());
    assert_eq!(examples[1].name, "ok");
    examples[1].name = "fine".into();
    save_examples(&path, &examples).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("  name: broken\n  what: ever\n"));
    assert!(text.contains("name: fine"));
    // Deleting it works; changing it does not.
    examples = read_examples(&path).unwrap();
    examples[0].name = "x".into();
    assert!(save_examples(&path, &examples).is_err());
    examples.remove(0);
    save_examples(&path, &examples).unwrap();
    assert!(!std::fs::read_to_string(&path).unwrap().contains("broken"));
}

#[test]
fn initial_names_follow_get_initial_example_name() {
    let named = |n: &str| Example {
        name: n.into(),
        ..Example::default()
    };
    assert_eq!(initial_example_name(&[]), "example");
    assert_eq!(initial_example_name(&[named("example")]), "example (1)");
    assert_eq!(
        initial_example_name(&[named("example"), named("example (1)")]),
        "example (2)"
    );
    assert_eq!(
        example_names(Path::new("/nonexistent/x.bru")),
        Vec::<String>::new()
    );
}

// ---------------------------------------------------------------------
// OpenCollection YAML.

const YML: &str = "info:\n  name: Get user\n  type: http\n  seq: 1\n\nhttp:\n  method: GET\n  url: https://api.example.com/users/1\n\nsettings:\n  encodeUrl: true\n";

fn yml_example() -> Example {
    Example {
        name: "Found".into(),
        description: "A user".into(),
        request: Request {
            url: "https://api.example.com/users/1".into(),
            method: "POST".into(),
            headers: vec![Field {
                name: "Accept".into(),
                value: "application/json".into(),
                ..Field::default()
            }],
            params: vec![Field {
                name: "q".into(),
                value: "1".into(),
                enabled: false,
                ..Field::default()
            }],
            body_type: "json".into(),
            body: "{\n  \"a\": 1\n}".into(),
            ..Request::default()
        },
        response: Some(ExampleResponse {
            status: Some("201".into()),
            status_text: Some("Created".into()),
            headers: vec![Field {
                name: "content-type".into(),
                value: "application/json".into(),
                ..Field::default()
            }],
            body: Some(ExampleBody {
                kind: "json".into(),
                content: Some("{\n  \"id\": 1\n}".into()),
            }),
        }),
        error: None,
        source: None,
    }
}

#[test]
fn yml_examples_are_written_as_filestore_writes_them_and_read_back() {
    let (_dir, path) = temp_request("r.yml", YML);
    add_example(&path, yml_example()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with(YML), "{text}");
    let tail = &text[YML.len()..];
    let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(tail).unwrap();
    let e = &value["examples"][0];
    assert_eq!(e["name"], "Found");
    assert_eq!(e["description"], "A user");
    assert_eq!(e["request"]["url"], "https://api.example.com/users/1");
    assert_eq!(e["request"]["method"], "POST");
    assert_eq!(e["request"]["headers"][0]["name"], "Accept");
    assert_eq!(e["request"]["params"][0]["disabled"], true);
    assert_eq!(e["request"]["params"][0]["type"], "query");
    assert_eq!(e["request"]["body"]["type"], "json");
    assert_eq!(e["request"]["body"]["data"], "{\n  \"a\": 1\n}");
    assert_eq!(e["response"]["status"], 201);
    assert_eq!(e["response"]["statusText"], "Created");
    assert_eq!(e["response"]["headers"][0]["value"], "application/json");
    assert_eq!(e["response"]["body"]["data"], "{\n  \"id\": 1\n}");
    let keys: Vec<_> = e["request"]
        .as_mapping()
        .unwrap()
        .keys()
        .map(|k| k.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(keys, ["url", "method", "headers", "params", "body"]);
    assert_eq!(read_examples(&path).unwrap(), vec![yml_example()]);
    // The request reads as before.
    assert_eq!(
        Document::open(&path).unwrap().request,
        parse_request(&path, YML).unwrap()
    );
}

#[test]
fn yml_example_edits_patch_only_what_changes() {
    let (_dir, path) = temp_request("r.yml", YML);
    add_example(&path, yml_example()).unwrap();
    let mut second = yml_example();
    second.name = "Other".into();
    add_example(&path, second).unwrap();
    let before = std::fs::read_to_string(&path).unwrap();
    let mut examples = read_examples(&path).unwrap();
    examples[0].name = "Renamed".into();
    save_examples(&path, &examples).unwrap();
    let after = std::fs::read_to_string(&path).unwrap();
    // The patcher writes a changed scalar in JSON quoting.
    assert_eq!(
        after,
        before.replacen("name: Found", "name: \"Renamed\"", 1)
    );
    examples.remove(0);
    save_examples(&path, &examples).unwrap();
    assert_eq!(read_examples(&path).unwrap()[0].name, "Other");
    save_examples(&path, &[]).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("examples"), "{text}");
    assert_eq!(
        parse_request(&path, &text).unwrap(),
        parse_request(&path, YML).unwrap()
    );
}

#[test]
fn yml_examples_read_as_parse_http_request_reads_them() {
    let text = format!(
        "{YML}examples:\n  - request:\n      url: https://x\n    response:\n      status: '404'\n      body:\n        data: gone\n  - name: Described\n    description:\n      content: rich text\n      type: text/markdown\n"
    );
    let got = parse_examples(Path::new("r.yml"), &text).unwrap();
    // A missing name is "Untitled Example", a missing method GET, a body
    // without a type text.
    assert_eq!(got[0].name, "Untitled Example");
    assert_eq!(got[0].request.method, "GET");
    assert_eq!(got[0].request.url, "https://x");
    let res = got[0].response.as_ref().unwrap();
    assert_eq!(res.status.as_deref(), Some("404"));
    assert_eq!(res.status_text, None);
    assert_eq!(
        res.body,
        Some(ExampleBody {
            kind: "text".into(),
            content: Some("gone".into())
        })
    );
    assert_eq!(got[1].description, "rich text");
    assert_eq!(got[1].response, None);
}

/// Goldens written by bruno-lang's own `jsonToExampleBru` (run under Node
/// on the inputs in the file): every row kind, quoted and disabled keys,
/// multiline multipart text with a MIME type, files, status-only and
/// graphql examples, a CRLF description.
#[test]
fn example_text_matches_json_to_example_bru_goldens() {
    let goldens: Value = serde_json::from_str(
        &std::fs::read_to_string(fixture("", "json-to-example-bru.golden.json")).unwrap(),
    )
    .unwrap();
    for case in goldens.as_array().unwrap() {
        let example = from_json(&case["input"]);
        assert_eq!(
            example_text(&example),
            case["output"].as_str().unwrap(),
            "{}",
            example.name
        );
        // And what it writes reads back as the JS reader would.
        let file = format!("get {{\n  url: x\n}}\n\n{}", example_block(&example, "\n"));
        let back = parse_examples(Path::new("x.bru"), &file).unwrap();
        assert_eq!(back, vec![normalized_example(&example)], "{}", example.name);
    }
}

/// D28: blank lines inside bodies read back as written (JS keeps their
/// block indent, so they gain two spaces on every save), and the `mode:`
/// line names the mode even when other bodies' blocks follow it.
#[test]
fn blank_lines_and_the_mode_line_read_back_as_written() {
    let e = Example {
        name: "blank".into(),
        request: Request {
            url: "u".into(),
            method: "POST".into(),
            body_type: "multipartForm".into(),
            inactive_bodies: [("json".to_string(), "{\n\n  \"a\": 1\n}".to_string())].into(),
            multipart: vec![MultipartField {
                name: "p".into(),
                value: MultipartValue::Text("x".into()),
                content_type: String::new(),
                enabled: true,
            }],
            binary: vec![BinaryFile {
                file_path: "f.bin".into(),
                content_type: String::new(),
                selected: true,
            }],
            ..Request::default()
        },
        response: Some(ExampleResponse {
            body: Some(ExampleBody {
                kind: "text".into(),
                content: Some("one\n\n  two\n".into()),
            }),
            ..ExampleResponse::default()
        }),
        ..Example::default()
    };
    let (_dir, path) = temp_request("a.bru", "get {\n  url: u\n}\n");
    add_example(&path, e.clone()).unwrap();
    let back = read_examples(&path).unwrap().remove(0);
    assert_eq!(back.request.body_type, "multipartForm");
    assert_eq!(back.request.raw_body("json"), Some("{\n\n  \"a\": 1\n}"));
    assert_eq!(
        back.response.unwrap().body.unwrap().content.as_deref(),
        Some("one\n\n  two\n")
    );
    assert_eq!(example_names(&path), ["blank"]);
}

#[test]
fn an_open_request_rebases_on_example_changes_and_keeps_its_edits() {
    for name in ["r.bru", "r.yml"] {
        let source = if name.ends_with("yml") {
            YML.to_owned()
        } else {
            "meta {\n  name: A\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://x\n  body: none\n  auth: none\n}\n".to_owned()
        };
        let (_dir, path) = temp_request(name, &source);
        let mut doc = Document::open(&path).unwrap();
        doc.request.url = "https://edited".into();
        add_example(&path, yml_example()).unwrap();
        // Without a rebase the save would find the file changed.
        assert!(matches!(doc.clone().save(), Err(Error::Stale)));
        doc.rebase().unwrap();
        doc.save().unwrap();
        assert_eq!(Document::open(&path).unwrap().request.url, "https://edited");
        assert_eq!(read_examples(&path).unwrap(), vec![yml_example()]);
        // A change to the request itself is not rebased over.
        std::fs::write(&path, source.replace("https://", "http://")).unwrap();
        assert!(matches!(doc.rebase(), Err(Error::Stale)));
    }
}

#[test]
fn example_names_skip_files_without_examples() {
    let (_dir, path) = temp_request("a.bru", "get {\n  url: https://example.com\n}\n");
    assert!(example_names(&path).is_empty());
    let (_dir2, spaced) = temp_request(
        "b.bru",
        "get {\r\n  url: x\r\n}\r\n\r\nexample  {\r\n  name: Spaced\r\n  \r\n  request: {\r\n    url: x\r\n    method: GET\r\n  }\r\n}\r\n",
    );
    assert_eq!(example_names(&spaced), ["Spaced"]);
    let (_dir3, yml) = temp_request("c.yml", &format!("{YML}examples:\n  - name: Y\n"));
    assert_eq!(example_names(&yml), ["Y"]);
}

#[test]
fn unreadable_examples_with_the_same_error_stay_apart_in_bru() {
    // Two malformed blocks fail at the same place with the same message.
    let bad = |n: &str| format!("example {{\n  name: {n}\n  what: ever\n}}\n");
    let ok = "example {\n  name: ok\n  \n  request: {\n    url: x\n    method: GET\n  }\n}\n";
    let source = format!("get {{\n  url: x\n}}\n\n{}\n{ok}\n{}", bad("A"), bad("B"));
    let (_dir, path) = temp_request("a.bru", &source);
    let examples = read_examples(&path).unwrap();
    assert_eq!(examples[0].error, examples[2].error);
    assert_ne!(examples[0], examples[2]);
    // Deleting the first malformed one takes its own bytes.
    let mut left = examples.clone();
    left.remove(0);
    save_examples(&path, &left).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("name: A"), "{text}");
    assert!(text.contains("name: B\n  what: ever\n"), "{text}");
    assert_eq!(read_examples(&path).unwrap(), left);
    // And the last one, from a file where it follows another malformed one.
    std::fs::write(
        &path,
        format!("get {{\n  url: x\n}}\n\n{}\n{}", bad("A"), bad("B")),
    )
    .unwrap();
    let mut two = read_examples(&path).unwrap();
    two.remove(1);
    save_examples(&path, &two).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("name: A") && !text.contains("name: B"),
        "{text}"
    );
}

#[test]
fn unreadable_examples_with_the_same_error_stay_apart_in_yml() {
    let source = format!(
        "{YML}examples:\n  - name: [one]\n  - name: Good\n    request:\n      url: https://x\n      method: GET\n  - name: [two]\n"
    );
    let (_dir, path) = temp_request("a.yml", &source);
    let mut examples = read_examples(&path).unwrap();
    assert!(examples[0].error.is_some() && examples[2].error.is_some());
    assert_eq!(examples[0].error, examples[2].error);
    assert_ne!(examples[0], examples[2]);
    // Editing the readable one keeps both malformed nodes, each once.
    examples[1].name = "Better".into();
    save_examples(&path, &examples).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches("[one]").count(), 1, "{text}");
    assert_eq!(text.matches("[two]").count(), 1, "{text}");
    assert_eq!(read_examples(&path).unwrap(), examples);
    // Deleting the first malformed one leaves the second.
    examples.remove(0);
    save_examples(&path, &examples).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("[one]") && text.contains("[two]"), "{text}");
    assert_eq!(read_examples(&path).unwrap(), examples);
}

#[test]
fn equal_yml_examples_keep_their_own_nodes() {
    // Same example twice; the second carries a key Bruno does not read.
    let source = format!(
        "{YML}examples:\n  - name: Same\n    request:\n      url: https://x\n      method: GET\n  - name: Same\n    x-note: mine\n    request:\n      url: https://x\n      method: GET\n  - name: Last\n"
    );
    let (_dir, path) = temp_request("a.yml", &source);
    let mut examples = read_examples(&path).unwrap();
    assert_eq!(examples[0], examples[1]);
    examples[2].name = "Changed".into();
    save_examples(&path, &examples).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches("x-note: mine").count(), 1, "{text}");
    assert!(text.find("x-note").unwrap() > text.find("name: Same").unwrap());
}

#[test]
fn a_long_yml_example_list_at_column_zero_stays_editable() {
    // Past ~32.7k lines tree-sitter-yaml gives up; the examples entry is
    // then edited as text.
    let (_dir, path) = temp_request("a.yml", YML);
    let mut long = yml_example();
    long.name = "long".into();
    long.response.as_mut().unwrap().body = Some(ExampleBody {
        kind: "json".into(),
        content: Some(vec!["  \"k\": 1,"; 40_000].join("\n")),
    });
    add_example(&path, long).unwrap();
    add_example(&path, yml_example()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\nexamples:\n- name: long\n"));
    let mut examples = read_examples(&path).unwrap();
    examples[1].name = "Renamed".into();
    examples.push(yml_example());
    save_examples(&path, &examples).unwrap();
    assert_eq!(read_examples(&path).unwrap(), examples);
    let mut doc = Document::open(&path).unwrap();
    doc.request.url = "https://changed".into();
    doc.save().unwrap();
    assert_eq!(read_examples(&path).unwrap(), examples);
    save_examples(&path, &[]).unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        YML.replace("https://api.example.com/users/1", "\"https://changed\"")
    );
}
