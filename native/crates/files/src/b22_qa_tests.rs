//! B22 QA: single-file conversions of "Migrate to YML" (convert.rs).
use super::convert::*;
use super::*;

const SEED: &str = "opencollection: 1.0.0\n\ninfo:\n  name: x\nbundled: false\n";

fn collection(text: &str) -> Result<String> {
    let folder = read_bru_folder(text)?;
    collection_scope_to_yml(SEED, &folder.scope)
}

// ---- collection.bru shapes from Bruno's own test collections ----

#[test]
fn qa_collection_bru_with_auth_mode_none_converts() {
    // packages/bruno-tests/collection_oauth2/collection.bru, cut down.
    let out = collection("headers {\n  check: again\n}\n\nauth {\n  mode: none\n}\n");
    let out = out.expect("Bruno migrates a collection.bru whose auth mode is none");
    let back = yaml::scope(&out).unwrap();
    assert_eq!(back.headers[0].name, "check");
}

#[test]
fn qa_collection_bru_docs_with_blank_indented_line_converts() {
    let text = "docs {\n  # bruno-testbench 🐶\n  \n  This is a test collection\n}\n";
    let out = collection(text).expect("docs with a whitespace-only line");
    assert_eq!(
        yaml::scope(&out).unwrap().docs,
        bru::scope(text).unwrap().docs
    );
}

#[test]
fn qa_collection_oauth2_demo_collection_bru_converts() {
    let text = "headers {\n  check: again\n}\n\nauth {\n  mode: none\n}\n\ndocs {\n  # bruno-testbench 🐶\n  \n  This is a test collection that I am using to test various functionalities around bruno\n}\n";
    collection(text).expect("collection_oauth2/collection.bru");
}

// ---- stripBruExtInRunRequest edge cases ----

#[test]
fn qa_strip_run_request_unterminated_string_at_newline_does_not_panic() {
    // JS: findStringLiteralEnd stops at the newline, content slice is ''
    // and the call is left as it is. A panic here kills the migration
    // thread and the modal waits forever.
    for code in [
        "bru.runRequest(\"\n)",
        "bru.runRequest('\n)",
        "bru.runRequest(\"\r\n)",
        "x; bru.runRequest( \"\n  )",
    ] {
        let out = std::panic::catch_unwind(|| strip_bru_ext_in_run_request(code));
        assert_eq!(out.ok().as_deref(), Some(code), "{code:?}");
    }
}

#[test]
fn qa_strip_run_request_matches_js_cases() {
    let cases = [
        // plain, spaces, single quotes and template literals
        (
            "await bru.runRequest(\"a/b.bru\")",
            "await bru.runRequest(\"a/b\")",
        ),
        ("bru.runRequest ( 'x.bru' )", "bru.runRequest ( 'x' )"),
        ("bru.runRequest(`x.bru`)", "bru.runRequest(`x`)"),
        // compound argument, commented calls, strings and regexes stay
        (
            "bru.runRequest(\"a.bru\" + s)",
            "bru.runRequest(\"a.bru\" + s)",
        ),
        (
            "// bru.runRequest(\"a.bru\")",
            "// bru.runRequest(\"a.bru\")",
        ),
        (
            "/* bru.runRequest(\"a.bru\") */",
            "/* bru.runRequest(\"a.bru\") */",
        ),
        (
            "s = 'bru.runRequest(\"a.bru\")'",
            "s = 'bru.runRequest(\"a.bru\")'",
        ),
        (
            "r = /bru.runRequest(\"a.bru\")/g",
            "r = /bru.runRequest(\"a.bru\")/g",
        ),
        // inside a template substitution it is code again
        (
            "`${await bru.runRequest(\"a.bru\")}`",
            "`${await bru.runRequest(\"a\")}`",
        ),
        // the identifier must start there
        ("xbru.runRequest(\"a.bru\")", "xbru.runRequest(\"a.bru\")"),
        // not ending in .bru, or .BRU
        ("bru.runRequest(\"a.yml\")", "bru.runRequest(\"a.yml\")"),
        ("bru.runRequest(\"a.BRU\")", "bru.runRequest(\"a.BRU\")"),
        // non-ASCII before and inside
        (
            "// é\nbru.runRequest(\"ü/ß.bru\")",
            "// é\nbru.runRequest(\"ü/ß\")",
        ),
        // division after a call result is not a regex
        (
            "a = f() / 2; bru.runRequest(\"a.bru\")",
            "a = f() / 2; bru.runRequest(\"a\")",
        ),
        (
            "return /x/.test(s) && bru.runRequest('r.bru')",
            "return /x/.test(s) && bru.runRequest('r')",
        ),
        // only the token
        ("bru.runRequest", "bru.runRequest"),
        ("bru.runRequest(", "bru.runRequest("),
        ("bru.runRequest(\"", "bru.runRequest(\""),
        ("bru.runRequest(\".bru\")", "bru.runRequest(\"\")"),
    ];
    for (code, want) in cases {
        let got = std::panic::catch_unwind(|| strip_bru_ext_in_run_request(code));
        assert_eq!(got.ok().as_deref(), Some(want), "{code:?}");
    }
}

// ---- requests: every body mode and auth mode reads back the same ----

fn http(blocks: &str, mode: &str, auth: &str) -> String {
    format!(
        "meta {{\n  name: R\n  type: http\n  seq: 3\n}}\n\npost {{\n  url: {{{{b}}}}/x\n  body: {mode}\n  auth: {auth}\n}}\n\n{blocks}"
    )
}

fn round(bru_text: &str) -> Result<String> {
    let yml = request_to_yml(bru_text, |s| s.to_owned())?;
    let mut a = bru::request(bru_text)?;
    a.inactive_bodies.clear();
    let mut b = yaml::request(&yml)?;
    b.inactive_bodies.clear();
    let norm = |mut r: Request| {
        r.method = r.method.to_ascii_uppercase();
        r.auth.sort_by(|x, y| x.name.cmp(&y.name));
        for p in &mut r.oauth2_params {
            p.enabled = true;
        }
        r
    };
    assert_eq!(norm(a), norm(b), "{bru_text}\n----\n{yml}");
    Ok(yml)
}

#[test]
fn qa_every_body_mode_converts() {
    let bodies = [
        ("json", "body:json {\n  {\n    \"a\": \"}\"\n  }\n}\n"),
        ("text", "body:text {\n  line 1\n    indented\n  \n  last: x\n}\n"),
        ("xml", "body:xml {\n  <a><b>1</b></a>\n}\n"),
        ("sparql", "body:sparql {\n  SELECT * WHERE { ?s ?p ?o }\n}\n"),
        (
            "formUrlEncoded",
            "body:form-urlencoded {\n  a: 1\n  ~b: 2\n  c: \n}\n",
        ),
        (
            "multipartForm",
            "body:multipart-form {\n  text: hi\n  ~off: no\n  file: @file(a.txt|b/c.png)\n  typed: x @contentType(text/plain)\n}\n",
        ),
        (
            "file",
            "body:file {\n  file: @file(blob.bin) @contentType(application/octet-stream)\n  ~file: @file(other.bin) @contentType(text/plain)\n}\n",
        ),
        ("none", ""),
    ];
    for (mode, block) in bodies {
        round(&http(block, mode, "none")).unwrap_or_else(|e| panic!("{mode}: {e:#}"));
    }
}

#[test]
fn qa_graphql_request_converts() {
    let text = "meta {\n  name: Q\n  type: graphql\n  seq: 1\n}\n\npost {\n  url: {{b}}/graphql\n  body: graphql\n  auth: inherit\n}\n\nbody:graphql {\n  query Q($id: ID!) {\n    user(id: $id) { name }\n  }\n}\n\nbody:graphql:vars {\n  {\n    \"id\": \"1\"\n  }\n}\n";
    let yml = round(text).unwrap();
    assert!(yml.contains("graphql"), "{yml}");
}

#[test]
fn qa_every_auth_mode_converts() {
    let modes = [
        ("none", ""),
        ("inherit", ""),
        ("bearer", "auth:bearer {\n  token: {{t}}\n}\n"),
        ("basic", "auth:basic {\n  username: u\n  password: p: w\n}\n"),
        ("digest", "auth:digest {\n  username: u\n  password: p\n}\n"),
        (
            "ntlm",
            "auth:ntlm {\n  username: u\n  password: p\n  domain: d\n}\n",
        ),
        ("wsse", "auth:wsse {\n  username: u\n  password: p\n}\n"),
        (
            "apikey",
            "auth:apikey {\n  key: X-Key\n  value: v\n  placement: queryparams\n}\n",
        ),
        (
            "awsv4",
            "auth:awsv4 {\n  accessKeyId: a\n  secretAccessKey: s\n  sessionToken: t\n  service: execute-api\n  region: eu-west-1\n  profileName: \n}\n",
        ),
        (
            "oauth2",
            "auth:oauth2 {\n  grant_type: client_credentials\n  access_token_url: {{h}}/token\n  refresh_token_url: \n  client_id: c\n  client_secret: {{s}}\n  scope: openid\n  credentials_placement: body\n  credentials_id: credentials\n  token_placement: header\n  token_header_prefix: Bearer\n  auto_fetch_token: true\n  auto_refresh_token: false\n}\n\nauth:oauth2:additional_params:access_token_req:body {\n  audience: api\n  ~off: 1\n}\n",
        ),
    ];
    for (mode, block) in modes {
        round(&http(block, "none", mode)).unwrap_or_else(|e| panic!("{mode}: {e:#}"));
    }
}

#[test]
fn qa_scripts_docs_vars_asserts_settings_examples_convert() {
    let blocks = r#"params:query {
  q: a b
  ~off: 1
}

params:path {
  id: 7
}

headers {
  Content-Type: application/json
  ~X-Off: 1
}

vars:pre-request {
  n: 1
  ~m: 2
}

vars:post-response {
  tok: res.body.token
}

assert {
  res.status: eq 200
  ~res.body.x: isDefined
  res("a.b"): neq "c d"
}

script:pre-request {
  // a } brace in a comment
  const s = "}";
  const t = `multi
  line ${1 + 1}`;
  if (x) {
    await bru.runRequest("folder/login.bru");
  }
}

script:post-response {
  bru.setVar("x", res.body?.a ?? '#not a comment');
}

tests {
  test("ok", function () {
    expect(res.status).to.equal(200);
  });
}

settings {
  encodeUrl: true
  timeout: 1500
  followRedirects: false
  maxRedirects: 2
}

docs {
  # Title

  ```js
  const a = { b: "}" };
  ```

  - item: with colon
  > quote
}
"#;
    let text = http(blocks, "none", "none");
    let yml = round(&text).unwrap();
    assert!(yml.contains("```js"), "{yml}");
    // the script's .bru path is dropped on the way
    let out = request_to_yml(&text, strip_bru_ext_in_run_request).unwrap();
    assert!(
        out.contains("await bru.runRequest(\"folder/login\")"),
        "{out}"
    );
}

#[test]
fn qa_crlf_request_converts_with_the_same_data() {
    let text = http(
        "headers {\n  A: 1\n}\n\nscript:pre-request {\n  let a = 1;\n  let b = 2;\n}\n",
        "none",
        "none",
    )
    .replace('\n', "\r\n");
    let yml = request_to_yml(&text, |s| s.to_owned()).expect("a CRLF .bru converts");
    let back = yaml::request(&yml).unwrap();
    assert_eq!(back.headers[0].name, "A");
    assert_eq!(
        back.pre_script.replace("\r\n", "\n"),
        "let a = 1;\nlet b = 2;"
    );
}

#[test]
fn qa_names_and_urls_that_need_quoting_convert() {
    for (name, url) in [
        ("a: b", "http://x/?a=1#frag"),
        ("- dash", "{{b}}/x y"),
        ("# hash", "'quoted'"),
        ("true", "null"),
        ("  spaced  ", "@at"),
        ("日本語 ✓", "http://x/%20"),
        ("123", "*"),
    ] {
        let text = format!(
            "meta {{\n  name: {name}\n  type: http\n  seq: 1\n}}\n\nget {{\n  url: {url}\n  body: none\n  auth: none\n}}\n"
        );
        let yml = round(&text).unwrap_or_else(|e| panic!("{name:?} {url:?}: {e:#}"));
        let back = yaml::request(&yml).unwrap();
        assert_eq!(back.url, bru::request(&text).unwrap().url, "{yml}");
    }
}

#[test]
fn qa_unknown_block_is_refused_not_dropped() {
    let text = http("mystery {\n  a: 1\n}\n", "none", "none");
    assert!(request_to_yml(&text, |s| s.to_owned()).is_err());
}

// ---- environments ----

#[test]
fn qa_environment_values_and_secrets_read_back_the_same() {
    let text = "vars {\n  host: http://localhost:3000\n  colon: a: b\n  hash: x #y\n  quote: 'q'\n  empty: \n  ~off: 1\n  json: {\"a\":1}\n  braces: {{other}}\n}\nvars:secret [\n  token\n]\n";
    let yml = environment_to_yml(text, "Local").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let b = dir.path().join("Local.bru");
    let y = dir.path().join("Local.yml");
    std::fs::write(&b, text).unwrap();
    std::fs::write(&y, &yml).unwrap();
    let (fa, sa) = read_environment_with_secrets(&b).unwrap();
    let (fb, sb) = read_environment_with_secrets(&y).unwrap();
    assert_eq!(fa, fb, "{yml}");
    assert_eq!(sa, sb, "{yml}");
    assert!(yml.contains("name: Local"), "{yml}");
}

#[test]
fn qa_environment_multiline_value_reads_back() {
    let text = "vars {\n  cert: '''\n    -----BEGIN-----\n    abc\n    -----END-----\n  '''\n}\n";
    let Ok(yml) = environment_to_yml(text, "E") else {
        return; // refusing is safe
    };
    let dir = tempfile::tempdir().unwrap();
    let b = dir.path().join("E.bru");
    let y = dir.path().join("E.yml");
    std::fs::write(&b, text).unwrap();
    std::fs::write(&y, &yml).unwrap();
    assert_eq!(
        read_environment(&b).unwrap(),
        read_environment(&y).unwrap(),
        "{yml}"
    );
}

// ---- folders ----

#[test]
fn qa_folder_with_auth_scripts_tags_and_docs_converts() {
    let text = "meta {\n  name: My Folder\n  seq: 4\n  tags: [\n    smoke\n    slow\n  ]\n}\n\nheaders {\n  X-F: 1\n}\n\nauth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: {{t}}\n}\n\nvars:pre-request {\n  a: 1\n}\n\nscript:pre-request {\n  bru.runRequest('x/y.bru');\n}\n\ndocs {\n  ```\n  }\n  ```\n}\n";
    let folder = read_bru_folder(text).unwrap();
    let seed = "info:\n  name: My Folder\n  type: folder\n  seq: 4\n\nrequest:\n  auth: inherit\n";
    let Ok(yml) = folder_to_yml(seed, &folder, |s| s.to_owned()) else {
        panic!("a folder with auth, tags and docs should convert");
    };
    let back = yaml::scope(&yml).unwrap();
    assert_eq!(back, folder.scope, "{yml}");
    assert_eq!(yaml::folder_tags(&yml).unwrap(), ["smoke", "slow"]);
}

#[test]
fn qa_literal_oauth2_client_secret_request_converts() {
    // Bruno writes the literal secret into the .yml as it is; the port's
    // editor rule (use a variable) refuses the whole migration instead.
    let text = http(
        "auth:oauth2 {\n  grant_type: client_credentials\n  access_token_url: http://h/token\n  client_id: c\n  client_secret: literal-secret\n  scope: \n}\n",
        "none",
        "oauth2",
    );
    let yml = round(&text).expect("a request with a literal OAuth2 client_secret");
    assert!(yml.contains("literal-secret"), "{yml}");
}

#[test]
fn qa_folder_bru_with_auth_mode_none_or_inherit_converts() {
    for mode in ["none", "inherit"] {
        let text = format!("meta {{\n  name: F\n  seq: 1\n}}\n\nauth {{\n  mode: {mode}\n}}\n");
        let folder = read_bru_folder(&text).unwrap();
        let out = folder_to_yml(
            "info:\n  name: F\n  type: folder\n  seq: 1\n\nrequest:\n  auth: inherit\n",
            &folder,
            |s| s.to_owned(),
        );
        assert!(out.is_ok(), "{mode}: {:?}", out.err());
    }
}

#[test]
fn qa_disabled_secret_stays_disabled() {
    let text = "vars {\n  a: 1\n}\nvars:secret [\n  ~off\n]\n";
    let yml = environment_to_yml(text, "E").unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("E.bru"), text).unwrap();
    std::fs::write(dir.path().join("E.yml"), &yml).unwrap();
    let (_, sa) = read_environment_with_secrets(&dir.path().join("E.bru")).unwrap();
    let (_, sb) = read_environment_with_secrets(&dir.path().join("E.yml")).unwrap();
    assert_eq!(sa, sb, "a disabled secret came out enabled:\n{yml}");
}
