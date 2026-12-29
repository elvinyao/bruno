// Repository fixtures from elvinyao/bruno, main (9c3f5242), MIT.
// e2e/tests/mock-server, e2e/tests/environments/environment-inheritance,
// and packages/bruno-tests/yml-collection.
use bruno_files::*;
use std::{fs, path::Path};
use tempfile::{tempdir, TempDir};

const BRU: &str = include_str!("fixtures/create-user.bru");
const YAML: &str = include_str!("fixtures/response-time/delayed-body.yml");
const TYPED: &str = include_str!("fixtures/variable-datatypes/typed-vars.yml");
fn fixtures() -> &'static Path {
    // Cargo runs tests in the package directory even when different source
    // archives reuse a target directory. Avoid baking in a temporary path.
    Path::new("tests/fixtures")
}
fn field(name: &str, value: &str) -> Field {
    Field {
        data_type: String::new(),
        description: String::new(),
        name: name.into(),
        value: value.into(),
        enabled: true,
    }
}
fn doc(name: &str, input: &str) -> (TempDir, Document) {
    let dir = tempdir().unwrap();
    let path = dir.path().join(name);
    fs::write(&path, input).unwrap();
    (dir, Document::open(&path).unwrap())
}
fn save(doc: &mut Document) -> String {
    let expected = doc.request.clone();
    let rendered = doc.render().unwrap();
    doc.save().unwrap();
    assert!(!doc.is_dirty());
    assert_eq!(fs::read_to_string(doc.path()).unwrap(), rendered);
    assert_eq!(Document::open(doc.path()).unwrap().request, expected);
    rendered
}

#[test]
fn edit_http_settings_preserves_other_keys_and_roundtrips() {
    for (name, input) in [("req.bru", BRU), ("req.yml", YAML)] {
        let (_dir, mut d) = doc(name, input);
        d.request.settings = Settings {
            encode_url: d.request.settings.encode_url,
            timeout_ms: Some(1250),
            follow_redirects: false,
            max_redirects: 2,
            forward_authorization: false,
            omit_headers: Vec::new(),
        };
        let updated = save(&mut d);
        if input.contains("encodeUrl: true") {
            assert!(updated.contains("encodeUrl: true"));
        }
        d.request.settings.encode_url = !d.request.settings.encode_url;
        save(&mut d);
        d.request.settings = Settings::default();
        save(&mut d);
    }
}

#[test]
fn roundtrip_assertions_including_disabled_and_valueless_conditions() {
    for (name, input) in [("request.bru", BRU), ("request.yml", YAML)] {
        let (_dir, mut d) = doc(name, input);
        d.request.assertions = vec![
            field("res.status", "eq 201"),
            field("res.body.title", "contains two words"),
            field("res.body.active", "isTrue"),
        ];
        d.request.assertions[1].enabled = false;
        save(&mut d);
        d.request.assertions[1].enabled = true;
        d.request.assertions.remove(0);
        save(&mut d);
        d.request.assertions.clear();
        save(&mut d);
    }
}

#[test]
fn no_op_and_single_change_preserve_every_other_byte() {
    for (name, source) in [
        ("req.bru", BRU),
        ("request.yaml", YAML),
        ("types.yml", TYPED),
    ] {
        for text in [
            source.to_owned(),
            format!("\u{feff}{}", source.replace('\n', "\r\n")),
        ] {
            let (_dir, mut d) = doc(name, &text);
            assert_eq!(save(&mut d), text);
            let old = d.request.name.clone();
            d.request.name = "用户详情 #1".into();
            let new = if name.ends_with(".bru") {
                "用户详情 #1"
            } else {
                "\"用户详情 #1\""
            };
            assert_eq!(save(&mut d), text.replacen(&old, new, 1));
        }
    }
}

#[test]
fn new_bru_edit_and_no_clobber() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("create.bru");
    let req = Request {
        name: "create item".into(),
        method: "POST".into(),
        url: "{{host}}/orders".into(),
        body_type: "json".into(),
        body: "{\n  \"id\": {{id}}\n}".into(),
        headers: vec![field("x-test", "foo:bar")],
        params: vec![field("a b", "x:y")],
        vars: vec![field("id", "23")],
        auth_type: "bearer".into(),
        auth: vec![field("token", "{{token}}")],
        tests: "test('it works', () => {\n  check();\n});".into(),
        ..Default::default()
    };
    let mut d = Document::create(&path, req.clone()).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("name: create item\n") && text.contains("url: {{host}}/orders\n"));
    assert!(Document::create(&path, Request::default()).is_err());
    assert_eq!(Document::open(&path).unwrap().request, req);
    d.request.method = "PROPFIND".into();
    d.request.headers[0].enabled = false;
    d.request.auth[0].value = "{{other}}".into();
    d.request.tests.clear();
    let text = save(&mut d);
    assert!(
        text.contains("http {")
            && text.contains("method: PROPFIND")
            && text.contains("~x-test: foo:bar")
    );
    d.request.method = "GET".into();
    d.request.headers.clear();
    save(&mut d);
}

#[test]
fn bru_description_edits_preserve_annotation_order_comments_and_crlf() {
    let text = r#"get {
  url: https://example.org
}
headers {
  @example('keep')
  @description('old')
  # keep
  @other
  ~X-A: first
  X-A: second
}
params:query {
  @description("a: \"b\" \\c")
  q: one
}
params:path {
  @description('''path desc''')
  @other
  id: 42
}
"#
    .replace('\n', "\r\n");
    let (_dir, mut d) = doc("desc.bru", &text);
    assert_eq!(d.request.headers[0].description, "old");
    assert_eq!(d.request.headers[1].description, "");
    assert_eq!(d.request.params[0].description, r#"a: "b" \c"#);
    assert_eq!(d.request.path_params[0].description, "path desc");
    assert_eq!(d.render().unwrap(), text);
    d.request.headers[0].description = "new: 版本".into();
    d.request.headers[1].description = r#"it's "x" \ ''' )"#.into();
    d.request.params[0].description = "query".into();
    d.request.path_params[0].description.clear();
    let output = save(&mut d);
    assert_eq!(
        output,
        text.replace("'old'", "\"new: 版本\"")
            .replace(
                "  X-A: second",
                "  @description(\"it's \\\"x\\\" \\\\ ''' )\")\r\n  X-A: second"
            )
            .replace(r#""a: \"b\" \\c""#, "\"query\"")
            .replace("  @description('''path desc''')\r\n", "")
    );
}

#[test]
fn bru_ambiguous_and_multiline_descriptions_are_preserved() {
    let text = "get {\n  url: test\n}\nquery {\n  @description(first)\n  @description(second)\n  q: old\n  @description('''\n    line 1\n    line 2\n  ''')\n  next: 2\n}\n";
    let (_dir, mut d) = doc("desc.bru", text);
    assert_eq!(d.request.params[0].description, "first");
    assert_eq!(d.request.params[1].description, "line 1\nline 2");
    d.request.params[0].value = "new".into();
    let output = save(&mut d);
    assert_eq!(output, text.replace("q: old", "q: new"));
    for i in 0..2 {
        let mut reopened = Document::open(d.path()).unwrap();
        reopened.request.params[i].description.clear();
        assert!(matches!(reopened.save(), Err(Error::Unsupported(_))));
        assert_eq!(fs::read_to_string(d.path()).unwrap(), output);
    }
    d.request.headers.push(Field {
        description: "unsafe\ntext".into(),
        ..field("X", "ok")
    });
    assert!(matches!(d.save(), Err(Error::Unsupported(_))));
    assert_eq!(fs::read_to_string(d.path()).unwrap(), output);
}

#[test]
fn yaml_description_edits_preserve_comments_and_nested_metadata() {
    let text = r#"http:
  method: GET
  headers:
    - name: X-Test
      value: 'ok'
      description: original # preserve
      extension: {a: [1, 2]}
  params:
    - name: id
      type: path
      value: 42
      description:
        content: 'path desc' # keep
        type: text/markdown
    - name: q
      value: 2 # query
    - name: other
      description: {unknown: xyz}
"#;
    let (_dir, mut d) = doc("desc.yml", text);
    assert_eq!(d.request.headers[0].description, "original");
    assert_eq!(d.request.path_params[0].description, "path desc");
    assert_eq!(d.request.params[0].description, "");
    assert_eq!(d.render().unwrap(), text);
    d.request.headers[0].description.clear();
    d.request.path_params[0].description = "path: #1".into();
    d.request.params[0].description = "查询".into();
    let output = save(&mut d);
    for part in [
        " # preserve",
        "'ok'",
        "extension: {a: [1, 2]}",
        " # keep",
        "type: text/markdown",
        "value: 2 # query",
        "description: {unknown: xyz}",
    ] {
        assert!(output.contains(part), "{output}");
    }
    d.request.params[1].description = "replace".into();
    assert!(matches!(d.save(), Err(Error::Unsupported(_))));
    assert_eq!(fs::read_to_string(d.path()).unwrap(), output);
}

#[test]
fn yaml_flow_and_block_description_edits_keep_other_source_text() {
    let text = r#"http:
  method: GET
  headers: [{name: X, value: '1', extra: 42}] # keep flow
  params:
    - name: q
      description: |- # keep block
        first
        second
      value: 'q'
    - name: id
      type: path
      value: 42
      description: [opaque]
"#;
    let (_dir, mut d) = doc("desc.yaml", text);
    assert_eq!(d.request.params[0].description, "first\nsecond");
    d.request.headers[0].description = "header".into();
    d.request.params[0].description = "updated".into();
    let output = save(&mut d);
    assert!(output.contains("name: X, value: '1', extra: 42,"));
    assert!(output.contains("}] # keep flow"));
    assert!(output.contains("# keep block"));
    assert!(output.contains("description: [opaque]"));
    d.request.path_params[0].description = "unsafe".into();
    assert!(matches!(d.save(), Err(Error::Unsupported(_))));
    assert_eq!(fs::read_to_string(d.path()).unwrap(), output);
}

#[test]
fn descriptions_on_new_rows_round_trip() {
    for (name, text) in [
        ("new.bru", "get {\n  url: x\n}\n"),
        ("new.yml", "http:\n  method: GET\n"),
    ] {
        let (_dir, mut d) = doc(name, text);
        let item = Field {
            description: "user's id".into(),
            ..field("id", "42")
        };
        d.request.headers.push(item.clone());
        d.request.params.push(item.clone());
        d.request.path_params.push(item);
        save(&mut d);
        d.request.path_params[0].description.clear();
        save(&mut d);
    }
}

#[test]
fn bru_source_spans_preserve_examples_decorators_and_unknowns() {
    let extra="\n# untouched\nheaders {\n  @description(\"a: b\")\n  X-A: first\n  ~\"A:B\": old\n  X-A: last\n}\n\nfuture {\n  nested: {{value}}\n}\n";
    let text = format!("{BRU}{extra}").replace("  auth: none", "  extra: data\n  auth: none");
    let (_dir, mut d) = doc("foo.bru", &text);
    assert_eq!(d.request.headers[1].name, "A:B");
    assert!(!d.request.headers[1].enabled);
    d.request.headers[1].value = "new".into();
    d.request.headers[0].enabled = false;
    let output = save(&mut d);
    assert_eq!(
        output,
        text.replace("X-A: first", "~X-A: first")
            .replace(": old", ": new")
    );
    d.request.body = "{\n  \"message\": \"}\"\n}".into();
    d.request.post_script = "if (x) {\n  log('}');\n}\n".into();
    let out = save(&mut d);
    assert!(out.contains(BRU.split_once("example {").unwrap().1));
    // A deleted row takes its description annotation with it.
    d.request.headers.remove(0);
    let removed = save(&mut d);
    assert_eq!(
        removed,
        out.replace("  @description(\"a: b\")\n  ~X-A: first\n", "")
    );
}

#[test]
fn yaml_patch_preserves_comments_and_metadata() {
    let input = r#"# top
info:
  type: http
  name: '保留' # name
  version: 42
http:
  method: POST
  url: "https://example.org" # url
  headers:
    - name: X-Repeat
      value: '1'
    - name: X-Repeat
      value: '2' # keep
      description: original
      extension: {a: [1, 2]}
  params:
    - name: id
      type: path
      value: "{{id}}"
    - name: a
      value: '1'
      type: query
  body:
    type: json
    data: |- # body
      {"id":1}

# keep runtime
runtime:
  assertions:
    - expression: res.status
      value: 200
  scripts:
    - type: tests
      code: |-
        test()
    - type: unknown
      code: real
"#;
    let (_dir, mut d) = doc("foo.yml", input);
    assert_eq!(d.request.params.len(), 1);
    assert_eq!(d.request.path_params, vec![field("id", "{{id}}")]);
    d.request.url = "{{base}}/a: b#c".into();
    d.request.headers[1].enabled = false;
    d.request.headers[1].value = "3".into();
    d.request.params.clear();
    d.request.body = "{\n  \"id\": 42\n}".into();
    d.request.tests = "test2()\n".into();
    d.request.pre_script = "pre()".into();
    d.request.post_script = "post()".into();
    let out = save(&mut d);
    for s in [
        "# top",
        "'保留' # name",
        " # url",
        "'1'",
        " # keep",
        "description: original",
        "extension: {a: [1, 2]}",
        "# body",
        "# keep runtime",
        "type: unknown",
        "code: real",
        "value: 200",
    ] {
        assert!(out.contains(s), "{s}");
    }
    d.request.headers.remove(1);
    assert!(matches!(d.save(), Err(Error::Unsupported(_))));
    assert_eq!(fs::read_to_string(d.path()).unwrap(), out);
}

#[test]
fn yaml_typed_values_nested_changes_and_scope_chain() {
    let (_dir, mut d) = doc("types.yml", TYPED);
    assert_eq!(
        d.request.vars[1],
        Field {
            data_type: "number".into(),
            ..field("req_num", "42")
        }
    );
    d.request.vars[1].value = "43".into();
    d.request.body = "{\n  \"x\": 5\n}".into();
    d.request.headers[1].enabled = false;
    let out = save(&mut d);
    assert!(out.contains("type: number\n        data: \"43\""));
    assert!(out.contains(TYPED.split_once("  scripts:").unwrap().1));
    let scopes = read_inheritance(
        fixtures(),
        &fixtures().join("variable-datatypes/typed-vars.yml"),
    )
    .unwrap();
    assert_eq!(scopes.len(), 2);
    let number = |name, value| Field {
        data_type: "number".into(),
        ..field(name, value)
    };
    assert_eq!(scopes[0].vars[1], number("coll_num", "100"));
    assert_eq!(scopes[1].vars[1], number("fold_num", "200"));
}

#[test]
fn yaml_new_sections_toggle_and_empty_fields() {
    let input = "info:\n  name: old\n  type: http\nhttp:\n  method: GET\n  url: ";
    let (_dir, mut d) = doc("empty.yaml", input);
    d.request.auth_type = "basic".into();
    d.request.auth = vec![field("username", "user"), field("password", "{{pass}}")];
    d.request.headers.push(field("x", "true"));
    d.request.params.push(field("hello", "world"));
    d.request.path_params.push(field("id", "1"));
    d.request.vars.push(field("flag", "false"));
    d.request.url = "{{host}}".into();
    d.request.body_type = "text".into();
    d.request.body = "a\nb\n".into();
    d.request.post_script = "after()".into();
    save(&mut d);
    d.request.auth_type = "inherit".into();
    d.request.auth.clear();
    d.request.headers.clear();
    d.request.params.clear();
    d.request.body_type = "none".into();
    d.request.body.clear();
    save(&mut d);
    d.request.auth_type = "none".into();
    save(&mut d);
}

#[test]
fn collection_overview_loads_docs_from_both_formats() {
    for (name, text) in [
        ("collection.bru", "docs {\n  # Example\n  - first\n}\n"),
        ("opencollection.yml", "docs: |-\n  # Example\n  - first\n"),
        (
            "opencollection.yaml",
            "docs:\n  content: |-\n    # Example\n    - first\n",
        ),
    ] {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join(name), text).unwrap();
        assert_eq!(
            read_collection(dir.path()).unwrap().docs,
            "# Example\n- first"
        );
    }
}

#[test]
fn bru_scope_chain() {
    let dir = tempdir().unwrap();
    let folder = dir.path().join("nested");
    fs::create_dir(&folder).unwrap();
    fs::write(
        dir.path().join("collection.bru"),
        "auth {\n  mode: bearer\n}\nauth:bearer {\n  token: {{api}}\n}\nheaders {\n  X: one\n}\n",
    )
    .unwrap();
    fs::write(
        folder.join("folder.bru"),
        "vars:pre-request {\n  foo: bar\n}\nscript:pre-request {\n  log()\n}\n",
    )
    .unwrap();
    let scopes = read_inheritance(dir.path(), &folder.join("request.bru")).unwrap();
    assert_eq!(scopes.len(), 2);
    assert_eq!(scopes[0].headers, vec![field("X", "one")]);
    assert_eq!(scopes[0].auth, vec![field("token", "{{api}}")]);
    assert_eq!(scopes[1].vars, vec![field("foo", "bar")]);
    assert_eq!(scopes[1].pre_script, "log()");
    assert!(read_inheritance(&folder, &dir.path().join("req.bru")).is_err());
}

#[test]
fn environment_inheritance_shadows_secrets_and_keeps_enabled_parents() {
    for filename in ["dev.bru", "dev.yml"] {
        let vars = read_environment(&fixtures().join(filename)).unwrap();
        assert!(vars.contains(&field("api_url", "https://dev.example.com")));
        assert!(vars.contains(&field("shadowed_by_disabled", "from_base")));
        // Bruno reads the @object type of an environment variable too.
        assert!(vars
            .iter()
            .any(|f| f.name == "base_object" && f.value == "{\"region\":\"eu\"}"));
        assert!(!vars
            .iter()
            .any(|f| f.name == "overridden_plain" || f.name == "base_token"));
    }
    let dir = tempdir().unwrap();
    let file = dir.path().join("bad.bru");
    for parent in ["bad", "../outside"] {
        fs::write(&file, format!("extends: {parent}\nvars {{\n}}\n")).unwrap();
        assert!(read_environment(&file).is_err());
    }
}

#[test]
fn dotenv_is_literal_and_selected_explicitly() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join(".env"), "main=1").unwrap();
    fs::write(
        dir.path().join(".env.dev"),
        "export X = 1 # inline\r\nX = \"# literal\\nline\"\r\nY='  ${HOME}  '\nK=\"a\nb\"\nEMPTY=",
    )
    .unwrap();
    assert_eq!(
        read_active_dotenv(dir.path(), ".env.dev").unwrap(),
        vec![
            field("X", "# literal\nline"),
            field("Y", "  ${HOME}  "),
            field("K", "a\nb"),
            field("EMPTY", "")
        ]
    );
    assert!(read_active_dotenv(dir.path(), "../.env").is_err());
    assert!(read_active_dotenv(dir.path(), ".env.missing").is_err());
}

#[test]
fn stale_same_size_deletion_and_noop() {
    let (_dir, mut d) = doc("local.bru", BRU);
    let other = BRU.replace("create-user", "create-team");
    fs::write(d.path(), &other).unwrap();
    assert!(matches!(d.save(), Err(Error::Stale)));
    d.request.name = "local edit".into();
    assert!(matches!(d.save(), Err(Error::Stale)));
    assert_eq!(fs::read_to_string(d.path()).unwrap(), other);
    fs::remove_file(d.path()).unwrap();
    assert!(matches!(d.save(), Err(Error::Stale)));
    assert!(!d.path().exists());
}

#[test]
fn concurrent_saves_have_one_winner() {
    let (dir, mut a) = doc("race.bru", BRU);
    let mut b = Document::open(a.path()).unwrap();
    a.request.name = "first".into();
    b.request.name = "second".into();
    let one = std::thread::spawn(move || a.save());
    let two = std::thread::spawn(move || b.save());
    let results = [one.join().unwrap(), two.join().unwrap()];
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(Error::Stale)))
            .count(),
        1
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
#[cfg(unix)]
fn preserve_mode_reject_symlink() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let (dir, mut d) = doc("r.bru", BRU);
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o640)).unwrap();
    d.request.name = "edited".into();
    save(&mut d);
    assert_eq!(
        fs::metadata(d.path()).unwrap().permissions().mode() & 0o777,
        0o640
    );
    let link = dir.path().join("link.bru");
    symlink(d.path(), &link).unwrap();
    assert!(Document::open(&link).is_err());
}

#[test]
fn unsupported_and_corrupt_inputs_leave_files_alone() {
    let dir = tempdir().unwrap();
    let p = dir.path().join("bad.bru");
    for input in [
        "get {\n",
        "get {\n}\npost {\n}\n",
        "meta {\n  type: grpc\n}\n",
    ] {
        fs::write(&p, input).unwrap();
        assert!(Document::open(&p).is_err());
    }
    let input =
        "post {\n  url: https://a\n  body: multipartForm\n}\nbody:multipart-form {\n  x: foo\n}\n";
    let (_dir, mut d) = doc("opaque.bru", input);
    d.request.body = "unsupported".into();
    assert!(matches!(d.save(), Err(Error::Unsupported(_))));
    assert_eq!(fs::read_to_string(d.path()).unwrap(), input);
    d.request.body.clear();
    d.request.name = "ok".into();
    assert!(save(&mut d).contains("body:multipart-form {\n  x: foo\n}"));
}

#[test]
fn yaml_flow_repeated_edits_keep_existing_element_format() {
    let input = "info: {name: abc, type: http}\nhttp:\n  method: POST\n  url: 'https://example.org'\n  headers: [] # keep\n  params: [{name: id, type: path, value: 'abc'}, {name: q, value: '2'}]\n";
    let (_dir, mut d) = doc("flow.yml", input);
    d.request.headers.push(field("A", "1"));
    d.request.params.push(field("foo", "bar"));
    save(&mut d);
    d.request.headers.push(field("B", "2"));
    d.request.headers.push(field("C", "3"));
    d.request.params.remove(0);
    save(&mut d);
    d.request.headers.remove(0);
    d.request.headers.pop();
    d.request.headers[0].enabled = false;
    d.request.params.clear();
    let output = save(&mut d);
    assert!(output.contains(" # keep"));
    assert!(output.contains("params: [{name: id, type: path, value: 'abc'}]"));
}

#[test]
fn bru_multiline_variable_and_legacy_query() {
    let text="meta {\n  name: item\n  tags: [\n    smoke\n  ]\n}\nget {\n  url: {{base}}\n}\nquery {\n  a: one\n}\nvars:pre-request {\n  @object\n  obj: '''\n    {\n      \"a\": 1\n    }\n  '''\n}\n";
    let (_dir, mut d) = doc("old.bru", text);
    assert_eq!(d.request.vars[0].value, "{\n  \"a\": 1\n}");
    d.request.vars[0].value = "{\n  \"a\": 2\n}".into();
    d.request.params[0].enabled = false;
    let out = save(&mut d);
    assert_eq!(out, text.replace("a: one", "~a: one").replace(": 1", ": 2"));
}

/// B21: Bruno's `settings.omitHeaders` reads and writes as bru-lang and
/// filestore do, touching only that list.
#[test]
fn omit_headers_round_trip_in_both_formats() {
    const JS_BRU: &str = "meta {\n  name: r\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://x.test\n  body: none\n  auth: none\n}\n\nsettings {\n  encodeUrl: true\n  timeout: 0\n  omitHeaders: [\n    User-Agent\n    Accept\n  ]\n}\n";
    let (_dir, mut d) = doc("r.bru", JS_BRU);
    assert_eq!(d.request.settings.omit_headers, ["User-Agent", "Accept"]);
    d.request.settings.omit_headers =
        vec!["User-Agent".into(), "Accept".into(), "Connection".into()];
    let out = save(&mut d);
    assert_eq!(
        out,
        JS_BRU.replace("    Accept\n  ]", "    Accept\n    Connection\n  ]")
    );
    d.request.settings.omit_headers.clear();
    let out = save(&mut d);
    assert_eq!(
        out,
        "meta {\n  name: r\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://x.test\n  body: none\n  auth: none\n}\n\nsettings {\n  encodeUrl: true\n  timeout: 0\n}\n"
    );
    // A new list goes last in the block, as jsonToBru writes it.
    d.request.settings.omit_headers = vec!["Accept-Encoding".into()];
    let out = save(&mut d);
    assert!(
        out.ends_with("  timeout: 0\n  omitHeaders: [\n    Accept-Encoding\n  ]\n}\n"),
        "{out}"
    );
    // Another setting edit leaves the list alone.
    d.request.settings.timeout_ms = Some(5);
    let out = save(&mut d);
    assert!(
        out.contains("  timeout: 5\n  omitHeaders: [\n    Accept-Encoding\n  ]\n}\n"),
        "{out}"
    );
    // A plain value is not a list in bru-lang.
    let (_dir, d) = doc(
        "p.bru",
        &JS_BRU.replace(
            "omitHeaders: [\n    User-Agent\n    Accept\n  ]",
            "omitHeaders: User-Agent",
        ),
    );
    assert!(d.request.settings.omit_headers.is_empty());

    let yml = "info:\n  name: r\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://x.test\nsettings:\n  encodeUrl: true\n  timeout: 0\n  omitHeaders:\n    - ' User-Agent '\n    - ''\n";
    let (_dir, mut d) = doc("r.yml", yml);
    assert_eq!(d.request.settings.omit_headers, ["User-Agent"]);
    d.request.settings.omit_headers = vec!["Accept".into()];
    let out = save(&mut d);
    assert!(out.contains("  omitHeaders:\n    - \"Accept\"\n"), "{out}");
    d.request.settings.omit_headers.clear();
    let out = save(&mut d);
    assert!(!out.contains("omitHeaders"), "{out}");
}
