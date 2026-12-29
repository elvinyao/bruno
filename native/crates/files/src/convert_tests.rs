use super::*;

const REQUEST: &str = r#"meta {
  name: Create user
  type: http
  seq: 4
  tags: [
    smoke
  ]
}

post {
  url: {{base}}/users?limit=1
  body: json
  auth: bearer
}

params:query {
  limit: 1
  ~page: 2
}

headers {
  X-Trace: abc
  ~X-Off: 1
}

auth:bearer {
  token: {{token}}
}

body:json {
  {
    "name": "Ada"
  }
}

body:text {
  stays in bru only
}

vars:pre-request {
  id: 7
}

vars:post-response {
  last: res.body.id
}

assert {
  res.status: eq 201
}

script:pre-request {
  await bru.runRequest("auth/login.bru");
}

script:post-response {
  bru.setVar("x", 1);
}

tests {
  test("ok", () => expect(res.status).to.equal(201));
}

docs {
  # Create
  Makes a user.
}

settings {
  encodeUrl: true
  timeout: 500
}
"#;

fn same(a: &str) -> String {
    a.to_owned()
}

#[test]
fn a_request_reads_back_the_same_in_yml() {
    let yml = request_to_yml(REQUEST, strip_bru_ext_in_run_request).unwrap();
    let bru = parse_request(Path::new("a.bru"), REQUEST).unwrap();
    let back = parse_request(Path::new("a.yml"), &yml).unwrap();
    assert_eq!(back.name, "Create user");
    assert_eq!(back.method, "POST");
    assert_eq!(back.url, bru.url);
    assert_eq!(back.params, bru.params);
    assert_eq!(back.headers, bru.headers);
    assert_eq!(back.auth, bru.auth);
    assert_eq!(back.body, bru.body);
    assert_eq!(back.vars, bru.vars);
    assert_eq!(back.post_vars, bru.post_vars);
    assert_eq!(back.assertions, bru.assertions);
    assert_eq!(back.tests, bru.tests);
    assert_eq!(back.docs, bru.docs);
    assert_eq!(back.tags, bru.tags);
    assert_eq!(back.settings, bru.settings);
    assert_eq!(back.post_script, bru.post_script);
    // The runRequest path loses its .bru.
    assert_eq!(back.pre_script, "await bru.runRequest(\"auth/login\");");
    // OpenCollection keeps only the active body, as JS does.
    assert!(!yml.contains("stays in bru only"));
    assert!(yml.contains("seq: 4"), "{yml}");
    // Saving the migrated file unchanged writes the same bytes.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.yml");
    std::fs::write(&path, &yml).unwrap();
    let mut doc = Document::open(&path).unwrap();
    assert_eq!(doc.render().unwrap(), yml);
    doc.save().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), yml);
}

#[test]
fn a_missing_sequence_becomes_one_as_bru_to_json_reads_it() {
    let bru =
        "meta {\n  name: A\n  type: http\n}\n\nget {\n  url: x\n  body: none\n  auth: none\n}\n";
    let yml = request_to_yml(bru, same).unwrap();
    assert!(yml.contains("seq: 1"), "{yml}");
}

#[test]
fn examples_move_with_the_request() {
    let bru = "meta {\n  name: A\n  type: http\n  seq: 1\n}\n\nget {\n  url: http://x\n  body: none\n  auth: none\n}\n\nexample {\n  name: Ok\n  description: fine\n\n  request: {\n    url: http://x\n    method: get\n    mode: none\n  }\n\n  response: {\n    status: {\n      code: 200\n      text: OK\n    }\n\n    body: {\n      type: json\n      content: '''\n        {\"a\": 1}\n      '''\n    }\n  }\n}\n";
    let examples = parse_examples(Path::new("a.bru"), bru).unwrap();
    assert_eq!(examples.len(), 1);
    let yml = request_to_yml(bru, same).unwrap();
    let back = parse_examples(Path::new("a.yml"), &yml).unwrap();
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].name, "Ok");
}

#[test]
fn a_block_with_no_yml_form_is_refused() {
    let bru = "meta {\n  name: A\n  type: http\n  seq: 1\n}\n\nget {\n  url: x\n  body: none\n  auth: none\n}\n\nmystery {\n  a: 1\n}\n";
    assert!(request_to_yml(bru, same).is_err());
}

#[test]
fn a_folder_reads_back_the_same_in_yml() {
    let bru = "meta {\n  name: Users\n  seq: 3\n}\n\nheaders {\n  X-Folder: 1\n}\n\nauth {\n  mode: basic\n}\n\nauth:basic {\n  username: u\n  password: p\n}\n\nscript:pre-request {\n  bru.runRequest('a.bru')\n}\n\ndocs {\n  Folder docs\n}\n";
    let folder = read_bru_folder(bru).unwrap();
    assert_eq!(folder.name, "Users");
    assert_eq!(folder.seq, "3");
    let seed = "info:\n  name: Users\n  type: folder\n  seq: 3\n\nrequest:\n  auth: inherit\n";
    let yml = folder_to_yml(seed, &folder, strip_bru_ext_in_run_request).unwrap();
    let back = yaml::scope(&yml).unwrap();
    assert_eq!(back.headers, folder.scope.headers);
    assert_eq!(back.auth_type, "basic");
    assert_eq!(back.auth, folder.scope.auth);
    assert_eq!(back.docs, "Folder docs");
    assert_eq!(back.pre_script, "bru.runRequest('a')");
    assert!(yml.starts_with("info:\n  name: Users\n"), "{yml}");
}

#[test]
fn the_collection_layer_reads_back_the_same_in_yml() {
    let bru = "headers {\n  X-All: 1\n}\n\nvars:pre-request {\n  base: http://localhost\n}\n\ntests {\n  test('a', () => {});\n}\n";
    let folder = read_bru_folder(bru).unwrap();
    let seed = "opencollection: 1.0.0\n\ninfo:\n  name: api\nbundled: false\n";
    let yml = collection_scope_to_yml(seed, &folder.scope).unwrap();
    assert_eq!(yaml::scope(&yml).unwrap(), folder.scope);
    assert!(yml.starts_with("opencollection: 1.0.0\n"), "{yml}");
}

#[test]
fn an_environment_reads_back_the_same_in_yml() {
    let bru = "vars {\n  host: localhost\n  ~port: 80\n}\nvars:secret [\n  token,\n  ~old\n]\ncolor: #CE4F3B\n";
    let yml = environment_to_yml(bru, "Local").unwrap();
    let from_bru = bru::environment(bru, true).unwrap();
    let back = yaml::environment(&yml, true).unwrap();
    assert_eq!(back.fields, from_bru.fields);
    assert_eq!(back.secrets, from_bru.secrets);
    assert_eq!(back.color, from_bru.color);
    assert!(yml.starts_with("name: Local\n"), "{yml}");
    // Plain variables first, then the secret declarations.
    let host = yml.find("host").unwrap();
    let token = yml.find("token").unwrap();
    assert!(host < token, "{yml}");
}

#[test]
fn run_request_paths_lose_their_bru_as_js_rewrites_them() {
    let s = strip_bru_ext_in_run_request;
    assert_eq!(
        s("await bru.runRequest(\"folder/one.bru\");\nawait bru.runRequest('folder/two.bru');\nawait bru.runRequest(`folder/three.bru`);"),
        "await bru.runRequest(\"folder/one\");\nawait bru.runRequest('folder/two');\nawait bru.runRequest(`folder/three`);"
    );
    assert_eq!(
        s("bru.runRequest(\"a.bru\"); bru.runRequest(\"b.bru\");"),
        "bru.runRequest(\"a\"); bru.runRequest(\"b\");"
    );
    let out = s("// bru.runRequest(\"commented.bru\")\nbru.runRequest(\"real.bru\");");
    assert!(out.contains("// bru.runRequest(\"commented.bru\")"));
    assert!(out.contains("bru.runRequest(\"real\")"));
    let out = s("/* bru.runRequest(\"block.bru\") */ bru.runRequest(\"real.bru\");");
    assert!(out.contains("/* bru.runRequest(\"block.bru\") */"));
    assert!(out.contains("bru.runRequest(\"real\")"));
    for unchanged in [
        "const s = 'bru.runRequest(\"outer.bru\")';",
        "const s = \"bru.runRequest('outer.bru')\";",
        "bru.runRequest(\"first.bru\" + suffix)",
        "bru.runRequest(\"first.bru\", { retries: 1 })",
        "bru.runRequest(getPath(\"first.bru\"))",
        "bru.runRequest(`${prefix}` + \".bru\")",
        "bru.runRequest(\"no-ext\")",
        "bru.runRequest(\"looks/like.bruv\")",
        "bru.runRequest(\"\")",
        "notbru.runRequest(\"foo.bru\"); mybru.runRequest(\"bar.bru\");",
        "const x = 1;\nfunction f() { return x + 2; }",
        "",
        "const s = `text bru.runRequest(\"outer.bru\") text`;",
        "const re = /bru\\.runRequest\\(\"foo\\.bru\"\\)/;",
        "if (source.match(/bru\\.runRequest\\(\"bar.bru\"\\)/)) {}",
        "const re = /[a-z]bru\\.runRequest\\(\"baz.bru\"\\)/g;",
        "function f() { return /bru\\.runRequest\\(\"kw.bru\"\\)/; }",
    ] {
        assert_eq!(s(unchanged), unchanged);
    }
    assert_eq!(
        s("bru.runRequest\n(\n  \"spaced/out.bru\"\n)"),
        "bru.runRequest\n(\n  \"spaced/out\"\n)"
    );
    assert_eq!(
        s("const msg = `Result: ${await bru.runRequest(\"nested/one.bru\")}`;"),
        "const msg = `Result: ${await bru.runRequest(\"nested/one\")}`;"
    );
    assert_eq!(
        s("const s = `${`inner ${bru.runRequest(\"deep.bru\")}`}`;"),
        "const s = `${`inner ${bru.runRequest(\"deep\")}`}`;"
    );
    assert_eq!(
        s("const half = total / 2; bru.runRequest(\"real.bru\");"),
        "const half = total / 2; bru.runRequest(\"real\");"
    );
    // Non-ASCII text around a call keeps its characters.
    assert_eq!(
        s("// 日本\nbru.runRequest(\"ä/ö.bru\")"),
        "// 日本\nbru.runRequest(\"ä/ö\")"
    );
}

// ---- B22 rework: gRPC / WebSocket parts the editors do not write ----

fn keys(mode: &str) -> &'static [&'static str] {
    match mode {
        "bearer" => &["token"],
        _ => &[],
    }
}

const GRPC: &str = "meta {\n  name: G\n  type: grpc\n  seq: 1\n}\n\ngrpc {\n  url: h\n  method: /a.B/C\n  body: grpc\n  auth: bearer\n}\n\nauth:bearer {\n  token: T\n}\n\n";

#[test]
fn rework_protocol_extras_carry_vars_assertions_and_scripts() {
    let text = format!(
        "{GRPC}vars:pre-request {{\n  on: 1\n  ~off: 2\n}}\n\nassert {{\n  res.status: eq 0\n  ~res.body: isDefined\n}}\n"
    );
    let extras = protocol_extras(&text, Protocol::Grpc, keys, |s| s.to_owned()).unwrap();
    assert_eq!(extras.vars.len(), 2);
    assert!(!extras.vars[1].enabled);
    assert_eq!(extras.assertions.len(), 2);
    let yml = add_protocol_extras(
        "info:\n  name: G\n  type: grpc\n  seq: 1\n\ngrpc:\n  url: h\n  method: /a.B/C\nruntime:\n  scripts:\n    - type: tests\n      code: x\n",
        &extras,
    )
    .unwrap();
    assert!(yml.contains("disabled: true"), "{yml}");
    assert!(yml.contains("expression: res.status"), "{yml}");
    assert!(yml.contains("code: x"), "{yml}");
    // A WebSocket request's post-response script and tests.
    let ws = "meta {\n  name: W\n  type: ws\n  seq: 1\n}\n\nws {\n  url: ws://h\n  auth: inherit\n}\n\nscript:post-response {\n  bru.runRequest(\"a.bru\");\n}\n\ntests {\n  test(\"t\", () => {});\n}\n";
    let extras =
        protocol_extras(ws, Protocol::WebSocket, keys, strip_bru_ext_in_run_request).unwrap();
    assert_eq!(
        extras.scripts,
        [
            ("after-response", "bru.runRequest(\"a\");".to_owned()),
            ("tests", "test(\"t\", () => {});".to_owned())
        ]
    );
    let yml = add_protocol_extras("info:\n  name: W\n  type: websocket\n", &extras).unwrap();
    assert!(
        yml.contains("after-response") && yml.contains("tests"),
        "{yml}"
    );
}

#[test]
fn rework_protocol_extras_refuse_what_has_no_yml_form() {
    for (text, protocol, want) in [
        (
            format!("{GRPC}mystery {{\n  a: 1\n}}\n"),
            Protocol::Grpc,
            "`mystery` block",
        ),
        (
            format!("{GRPC}vars:post-response {{\n  a: res.body\n}}\n"),
            Protocol::Grpc,
            "post-response variables",
        ),
        (
            GRPC.replace("token: T", "token: T\n  extra: E"),
            Protocol::Grpc,
            "bearer auth",
        ),
        (
            "meta {\n  name: W\n  type: ws\n}\n\nws {\n  url: u\n}\n\nassert {\n  a: eq 1\n}\n"
                .to_owned(),
            Protocol::WebSocket,
            "`assert` block",
        ),
        (
            format!("{GRPC}script:pre-request {{\n  x()\n}}\n"),
            Protocol::Grpc,
            "`script:pre-request` block",
        ),
    ] {
        let error = protocol_extras(&text, protocol, keys, |s| s.to_owned()).unwrap_err();
        assert!(error.contains(want), "{want}: {error}");
    }
}

#[test]
fn rework_collection_and_folder_auth_none_read_back_as_none() {
    // bruno-filestore leaves `none` out; toBrunoAuth reads no auth as none.
    let folder =
        read_bru_folder("meta {\n  name: F\n  seq: 1\n}\n\nauth {\n  mode: none\n}\n").unwrap();
    let yml = folder_to_yml(
        "info:\n  name: F\n  type: folder\n  seq: 1\n\nrequest:\n  auth: inherit\n",
        &folder,
        |s| s.to_owned(),
    )
    .unwrap();
    assert!(!yml.contains("auth"), "{yml}");
    assert_eq!(yaml::scope(&yml).unwrap().auth_type, "none");
    // Inherit stays written.
    let folder =
        read_bru_folder("meta {\n  name: F\n  seq: 1\n}\n\nauth {\n  mode: inherit\n}\n").unwrap();
    let yml = folder_to_yml(
        "info:\n  name: F\n  type: folder\n  seq: 1\n\nrequest:\n  auth: inherit\n",
        &folder,
        |s| s.to_owned(),
    )
    .unwrap();
    assert_eq!(yaml::scope(&yml).unwrap().auth_type, "inherit");
}
