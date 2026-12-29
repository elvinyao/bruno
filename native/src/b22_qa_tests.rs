//! B22 QA: data safety of "Migrate to YML" (crate::migrate) on realistic
//! collections: Bruno's own test collections, every request kind, tricky
//! scripts, environments, odd files, failures and cancels midway, and the
//! backup ZIP.
use super::*;
use std::collections::BTreeMap;

/// Every file under `root` (symlinks as their target text), relative,
/// with its bytes.
fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let kind = entry.file_type().unwrap();
            if kind.is_symlink() {
                let target = fs::read_link(&path).unwrap();
                out.insert(
                    format!("{rel} -> symlink"),
                    target.to_string_lossy().as_bytes().to_vec(),
                );
            } else if kind.is_dir() {
                stack.push(path);
            } else {
                out.insert(rel, fs::read(&path).unwrap());
            }
        }
    }
    out
}

#[cfg(unix)]
fn modes(root: &Path) -> BTreeMap<String, u32> {
    use std::os::unix::fs::PermissionsExt;
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                stack.push(path);
            } else if kind.is_file() {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                out.insert(rel, entry.metadata().unwrap().permissions().mode() & 0o7777);
            }
        }
    }
    out
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let name = entry.file_name();
        if name == "node_modules" {
            continue;
        }
        let target = to.join(&name);
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            copy_tree(&entry.path(), &target);
        } else if kind.is_file() {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn run(root: &Path, control: &Control) -> (Result<Migrated>, Vec<String>, tempfile::TempDir) {
    let backups = tempfile::tempdir().unwrap();
    let reports = Reports::default();
    let result = migrate(root, backups.path(), control, &reports);
    let reports = reports.lock().unwrap().clone();
    (result, reports, backups)
}

fn w(root: &Path, rel: &str, text: impl AsRef<[u8]>) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// The request a file reads as, minus the inactive bodies a .yml file
/// never keeps (Bruno's yml writer keeps only the active body too).
fn request_of(path: &Path, bytes: &[u8]) -> bruno_files::Request {
    let text = String::from_utf8_lossy(bytes);
    let mut r = bruno_files::parse_request(path, &text)
        .unwrap_or_else(|e| panic!("{}: {e:#}\n{text}", path.display()));
    r.inactive_bodies.clear();
    // OAuth2 fields have no order of their own (the converter sorts too).
    r.auth.sort_by(|a, b| a.name.cmp(&b.name));
    for p in &mut r.oauth2_params {
        p.enabled = true;
    }
    r
}

/// Compare each migrated HTTP/GraphQL request with its .bru original,
/// field by field, through the port's own readers.
fn assert_requests_survive(
    root: &Path,
    before: &BTreeMap<String, Vec<u8>>,
    migrated: &Migrated,
) -> usize {
    let mut checked = 0;
    for (bru, yml) in migrated {
        let rel = bru
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let name = bru.file_name().unwrap().to_string_lossy();
        if name == "folder.bru" || rel.starts_with("environments/") {
            continue;
        }
        let text = String::from_utf8_lossy(&before[&rel]).into_owned();
        let kind = bruno_files::convert::bru_kind(&text).unwrap_or_default();
        if !matches!(
            kind.as_str(),
            "http" | "graphql" | "http-request" | "graphql-request"
        ) {
            continue;
        }
        let a = request_of(bru, &before[&rel]);
        let b = request_of(yml, &fs::read(yml).unwrap());
        let mut a2 = a.clone();
        // The migration drops the .bru of bru.runRequest("x.bru") paths.
        for code in [&mut a2.pre_script, &mut a2.post_script, &mut a2.tests] {
            *code = bruno_files::convert::strip_bru_ext_in_run_request(code);
        }
        // OpenCollection keeps the method in capitals.
        a2.method = a2.method.to_ascii_uppercase();
        let mut b2 = b.clone();
        b2.method = b2.method.to_ascii_uppercase();
        assert_eq!(a2, b2, "{rel} changed in YML");
        let ea = bruno_files::parse_examples(bru, &text).unwrap();
        let eb = bruno_files::parse_examples(yml, &fs::read_to_string(yml).unwrap()).unwrap();
        assert_eq!(ea.len(), eb.len(), "{rel}: examples");
        checked += 1;
    }
    checked
}

// ---------------------------------------------------------------------
// Bruno's own test collections: JS's migration converts them; the port
// should too, and keep every request.
// ---------------------------------------------------------------------

fn bruno_tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../packages/bruno-tests")
}

fn migrate_real(name: &str) {
    let src = bruno_tests_dir().join(name);
    if !src.join("bruno.json").is_file() {
        eprintln!("skipped: {} not in this checkout", src.display());
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join(name);
    copy_tree(&src, &root);
    let before = snapshot(&root);
    let (result, reports, _b) = run(&root, &Control::default());
    let migrated = match result {
        Ok(m) => m,
        Err(e) => {
            // Nothing may have changed when it is refused.
            assert_eq!(snapshot(&root), before, "{name}: changed after a refusal");
            panic!("{name}: Bruno migrates this collection, the port refuses it: {e:#}");
        }
    };
    assert!(reports.is_empty(), "{reports:?}");
    let n = assert_requests_survive(&root, &before, &migrated);
    assert!(
        n > 0 || before.keys().all(|k| !k.ends_with(".bru")),
        "{name}"
    );
    // Non-.bru files keep their bytes.
    let after = snapshot(&root);
    for (rel, bytes) in &before {
        if !rel.ends_with(".bru") && rel != "bruno.json" {
            assert_eq!(after.get(rel), Some(bytes), "{name}: {rel}");
        }
    }
}

#[test]
fn qa_bruno_testbench_collection_migrates() {
    migrate_real("collection");
}

#[test]
fn qa_bruno_oauth2_collection_migrates() {
    migrate_real("collection_oauth2");
}

#[test]
fn qa_bruno_collection_level_oauth2_migrates() {
    migrate_real("collection_level_oauth2");
}

#[test]
fn qa_bruno_keycloak_collections_migrate() {
    migrate_real("keycloak-client-credentials");
    migrate_real("keycloak-authorization_code");
    migrate_real("keycloak-password-credentials");
}

#[test]
fn qa_bruno_exec_order_and_safe_mode_collections_migrate() {
    migrate_real("sequential_exec");
    migrate_real("sandwich_exec");
    migrate_real("safe-mode");
}

// ---------------------------------------------------------------------
// A collection with every kind of file Bruno users keep.
// ---------------------------------------------------------------------

const GRPC_FULL: &str = "meta {\n  name: Greet\n  type: grpc\n  seq: 7\n}\n\ngrpc {\n  url: {{grpcHost}}\n  method: /hello.Greeter/SayHello\n  body: grpc\n  auth: bearer\n  methodType: unary\n  protoPath: protos/hello.proto\n}\n\nmetadata {\n  x-trace: META_MARK\n  ~x-off: 1\n}\n\nauth:bearer {\n  token: GRPC_TOKEN_MARK\n}\n\nbody:grpc {\n  name: first\n  content: '''\n    {\"name\": \"GRPC_MSG_MARK\"}\n  '''\n}\n\nscript:grpc:before-call-start {\n  bru.setVar(\"GRPC_SCRIPT_MARK\", 1);\n  await bru.runRequest(\"ping.bru\");\n}\n\ntests {\n  test(\"GRPC_TEST_MARK\", () => {});\n}\n\ndocs {\n  GRPC_DOCS_MARK\n}\n";

const WS_FULL: &str = "meta {\n  name: Socket\n  type: ws\n  seq: 8\n}\n\nws {\n  url: ws://127.0.0.1:1/live\n  body: ws\n  auth: inherit\n}\n\nheaders {\n  X-WS: WS_HEADER_MARK\n}\n\nbody:ws {\n  name: hello\n  type: json\n  content: '''\n    {\"WS_MSG_MARK\": true}\n  '''\n}\n\nscript:pre-request {\n  bru.setVar(\"WS_SCRIPT_MARK\", 1);\n}\n\nsettings {\n  timeout: 4321\n  keepAliveInterval: 1234\n}\n\ndocs {\n  WS_DOCS_MARK\n}\n";

const HTTP_FULL: &str = r#"meta {
  name: Create user
  type: http
  seq: 2
  tags: [
    smoke
  ]
}

post {
  url: {{base}}/users/:id?verbose=true
  body: json
  auth: basic
}

params:query {
  verbose: true
  ~debug: 1
}

params:path {
  id: 42
}

headers {
  Content-Type: application/json
  ~X-Off: no
}

auth:basic {
  username: admin
  password: {{pw}}
}

body:json {
  {
    "name": "Ada",
    "nested": { "brace": "}" }
  }
}

body:text {
  inactive text body
}

vars:pre-request {
  count: 3
}

vars:post-response {
  uid: res.body.id
}

assert {
  res.status: eq 201
  ~res.body.name: isString
}

script:pre-request {
  // comment with bru.runRequest("not/rewritten.bru")
  const re = /bru\.runRequest\("x\.bru"\)/;
  const t = `template ${await bru.runRequest("api/get-users.bru")}`;
  await bru.runRequest('api/get-users.bru');
}

script:post-response {
  bru.setVar("uid", res.body.id);
}

tests {
  test("created", function () {
    expect(res.status).to.equal(201);
  });
}

settings {
  encodeUrl: true
  timeout: 2500
}

docs {
  # Create user

  ```json
  { "a": "}" }
  ```
}

example {
  name: Created
  description: A created user

  request: {
    url: {{base}}/users/:id?verbose=true
    method: post
    mode: json

    params:query: {
      verbose: true
    }

    body:json: {
      {"name": "Ada"}
    }
  }

  response: {
    headers: {
      Content-Type: application/json
    }

    status: {
      code: 201
      text: Created
    }

    body: {
      type: json
      content: '''
        {"id": 1}
      '''
    }
  }
}
"#;

/// A collection like a real user's: requests of every kind and body,
/// folders, environments, a .env, a git repo, node_modules, hidden files,
/// symlinks, CRLF and BOM files.
fn rich_collection(dir: &Path) -> PathBuf {
    let root = dir.join("rich");
    w(
        &root,
        "bruno.json",
        r#"{
  "version": "1",
  "name": "Rich",
  "type": "collection",
  "collectionVersion": "3.0",
  "ignore": ["node_modules", ".git", "vendor"],
  "presets": {"requestType": "graphql", "requestUrl": "http://127.0.0.1:9"},
  "proxy": {"inherit": false, "config": {"protocol": "http", "hostname": "proxy.local", "port": 3128, "auth": {"username": "u", "password": "p", "disabled": true}, "bypassProxy": "localhost"}},
  "clientCertificates": {"enabled": true, "certs": [{"domain": "*.example.com", "type": "cert", "certFilePath": "certs/a.pem", "keyFilePath": "certs/a.key", "passphrase": ""}]},
  "protobuf": {"protoFiles": [{"path": "protos/hello.proto"}], "importPaths": [{"path": "protos", "enabled": false}]},
  "scripts": {"moduleWhitelist": ["crypto"], "flow": "sequential", "additionalContextRoots": ["../lib"]}
}"#,
    );
    w(
        &root,
        "collection.bru",
        "headers {\n  X-Coll: 1\n}\n\nauth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: {{token}}\n}\n\nvars:pre-request {\n  cv: 1\n}\n\nvars:post-response {\n  cpost: res.body.x\n}\n\nscript:pre-request {\n  await bru.runRequest(\"ping.bru\");\n}\n\ntests {\n  test(\"coll\", () => {});\n}\n\ndocs {\n  # Rich\n\n  ```\n  code } here\n  ```\n}\n",
    );
    w(
        &root,
        "ping.bru",
        "meta {\n  name: Ping\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{base}}/ping\n  body: none\n  auth: inherit\n}\n",
    );
    w(&root, "api/create-user.bru", HTTP_FULL);
    w(
        &root,
        "api/folder.bru",
        "meta {\n  name: API v1\n  seq: 3\n}\n\nheaders {\n  X-Folder: f\n}\n\nauth {\n  mode: apikey\n}\n\nauth:apikey {\n  key: k\n  value: {{key}}\n  placement: header\n}\n\nscript:post-response {\n  bru.runRequest(\"ping.bru\");\n}\n",
    );
    w(
        &root,
        "api/get-users.bru",
        "meta {\n  name: Get users\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{base}}/users\n  body: none\n  auth: inherit\n}\n",
    );
    w(
        &root,
        "api/deep/er/form.bru",
        "meta {\n  name: Form\n  type: http\n  seq: 1\n}\n\npost {\n  url: {{base}}/form\n  body: multipartForm\n  auth: none\n}\n\nbody:multipart-form {\n  name: Ada\n  file: @file(files/a.png)\n  ~off: x\n}\n",
    );
    w(
        &root,
        "api/deep/urlenc.bru",
        "meta {\n  name: Urlenc\n  type: http\n  seq: 2\n}\n\nput {\n  url: {{base}}/f\n  body: formUrlEncoded\n  auth: none\n}\n\nbody:form-urlencoded {\n  a: 1\n  ~b: 2\n}\n",
    );
    w(
        &root,
        "graphql/query.bru",
        "meta {\n  name: Query\n  type: graphql\n  seq: 1\n}\n\npost {\n  url: {{base}}/graphql\n  body: graphql\n  auth: none\n}\n\nbody:graphql {\n  query { me { id } }\n}\n\nbody:graphql:vars {\n  {\"a\": 1}\n}\n",
    );
    w(
        &root,
        "raw/xml.bru",
        "meta {\n  name: Xml\n  type: http\n  seq: 1\n}\n\npost {\n  url: {{base}}/x\n  body: xml\n  auth: none\n}\n\nbody:xml {\n  <a>1</a>\n}\n",
    );
    w(
        &root,
        "raw/sparql.bru",
        "meta {\n  name: Sparql\n  type: http\n  seq: 2\n}\n\npost {\n  url: {{base}}/q\n  body: sparql\n  auth: none\n}\n\nbody:sparql {\n  SELECT * WHERE { ?s ?p ?o }\n}\n",
    );
    w(
        &root,
        "raw/file.bru",
        "meta {\n  name: Binary\n  type: http\n  seq: 3\n}\n\npost {\n  url: {{base}}/bin\n  body: file\n  auth: none\n}\n\nbody:file {\n  file: @file(blob.bin) @contentType(application/octet-stream)\n}\n",
    );
    // CRLF line endings, and a byte order mark.
    w(
        &root,
        "raw/crlf.bru",
        "meta {\n  name: Crlf\n  type: http\n  seq: 4\n}\n\nget {\n  url: {{base}}/crlf\n  body: none\n  auth: none\n}\n\nscript:pre-request {\n  let a = 1;\n  let b = 2;\n}\n"
            .replace('\n', "\r\n"),
    );
    w(
        &root,
        "raw/bom.bru",
        "\u{feff}meta {\n  name: Bom\n  type: http\n  seq: 5\n}\n\nget {\n  url: {{base}}/bom\n  body: none\n  auth: none\n}\n",
    );
    w(&root, "protocols/greet.bru", GRPC_FULL);
    w(&root, "protocols/socket.bru", WS_FULL);
    w(
        &root,
        "environments/Local.bru",
        "vars {\n  base: http://127.0.0.1:3000\n  token: {{process.env.TOKEN}}\n  ~old: x\n}\nvars:secret [\n  pw,\n  key\n]\n",
    );
    w(
        &root,
        "environments/Prod.bru",
        "vars {\n  base: https://api.example.com\n}\ncolor: #CE4F3B\n",
    );
    w(&root, ".env", "TOKEN=abc\nSECRET=\"x y\"\n");
    w(&root, ".env.local", "TOKEN=local\n");
    w(&root, ".gitignore", ".env\n");
    w(&root, ".hidden/notes.md", "# hidden\n");
    w(&root, ".git/HEAD", "ref: refs/heads/main\n");
    w(&root, ".git/stash.bru", "not touched");
    w(&root, "node_modules/pkg/x.bru", "not touched");
    w(&root, "vendor/third.bru", "ignored by bruno.json");
    w(
        &root,
        "files/a.png",
        [0x89u8, b'P', b'N', b'G', 0, 0xff, 0xfe],
    );
    w(&root, "blob.bin", (0u8..=255).collect::<Vec<u8>>());
    w(&root, "lib/helper.js", "module.exports = 1;\r\n");
    w(&root, "readme.md", "Ümlaut\n");
    #[cfg(unix)]
    {
        let outside = dir.join("outside");
        w(&outside, "linked.bru", "meta {\n  name: L\n  type: http\n  seq: 1\n}\n\nget {\n  url: x\n  body: none\n  auth: none\n}\n");
        std::os::unix::fs::symlink(outside.join("linked.bru"), root.join("linked.bru")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("linked-dir")).unwrap();
    }
    root
}

#[test]
fn qa_rich_collection_migrates_every_request_without_loss() {
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    let before = snapshot(&root);
    let config_before = crate::collconfig::read(&root).unwrap();
    let scope_before = bruno_files::read_collection(&root).unwrap();
    let (result, reports, backups) = run(&root, &Control::default());
    let migrated = result.unwrap_or_else(|e| panic!("{e:#}"));
    assert!(reports.is_empty(), "{reports:?}");
    assert_eq!(fs::read_dir(backups.path()).unwrap().count(), 0);
    let after = snapshot(&root);
    // Every .bru the walk owns is gone, its .yml is there.
    for rel in before.keys() {
        let owned = rel.ends_with(".bru")
            && !rel.contains(" -> symlink")
            && !rel.starts_with(".git/")
            && !rel.starts_with("node_modules/")
            && !rel.starts_with("vendor/");
        if owned {
            assert!(!after.contains_key(rel), "{rel} left behind");
            if rel != "collection.bru" {
                let yml = format!("{}.yml", rel.trim_end_matches(".bru"));
                assert!(after.contains_key(&yml), "{yml} missing");
            }
        } else if rel != "bruno.json" {
            assert_eq!(after.get(rel), Some(&before[rel]), "{rel} was touched");
        }
    }
    assert!(!after.contains_key("bruno.json"));
    // Requests read back the same, examples included.
    let n = assert_requests_survive(&root, &before, &migrated);
    assert_eq!(n, 11, "HTTP/GraphQL requests compared");
    // The collection layer and settings.
    let scope_after = bruno_files::read_collection(&root).unwrap();
    let mut want = scope_before.clone();
    want.pre_script = want.pre_script.replace("ping.bru", "ping");
    assert_eq!(scope_after, want);
    let config_after = crate::collconfig::read(&root).unwrap();
    assert_eq!(config_after, config_before);
    let oc = fs::read_to_string(root.join("opencollection.yml")).unwrap();
    assert!(oc.contains("flow: sequential"), "{oc}");
    assert!(oc.contains("../lib"), "{oc}");
    // Folder: its name, sequence, headers, auth and rewritten script.
    let folder = bruno_files::read_scope(&root.join("api/folder.yml")).unwrap();
    assert_eq!(folder.headers[0].value, "f");
    assert_eq!(folder.auth_type, "apikey");
    assert!(
        folder.post_script.contains("bru.runRequest(\"ping\")"),
        "{}",
        folder.post_script
    );
    // Scripts: only real calls lose their .bru.
    let create = fs::read_to_string(root.join("api/create-user.yml")).unwrap();
    assert!(create.contains("not/rewritten.bru"), "{create}");
    assert!(
        create.contains(r#"/bru\.runRequest\("x\.bru"\)/"#),
        "{create}"
    );
    assert!(
        create.contains("${await bru.runRequest(\"api/get-users\")}"),
        "{create}"
    );
    assert!(
        create.contains("await bru.runRequest('api/get-users');"),
        "{create}"
    );
    // Environments: values, disabled rows, secrets and color.
    for name in ["Local", "Prod"] {
        let b = bruno_files::read_environment_with_secrets(&{
            let p = dir.path().join(format!("{name}.bru"));
            fs::write(&p, &before[&format!("environments/{name}.bru")]).unwrap();
            p
        })
        .unwrap();
        let y = bruno_files::read_environment_with_secrets(
            &root.join(format!("environments/{name}.yml")),
        )
        .unwrap();
        assert_eq!(b, y, "{name}");
    }
    let prod = fs::read_to_string(root.join("environments/Prod.yml")).unwrap();
    assert!(prod.contains("CE4F3B"), "{prod}");
    // gRPC and WebSocket keep every block Bruno's yml writer keeps.
    let grpc = fs::read_to_string(root.join("protocols/greet.yml")).unwrap();
    for mark in [
        "META_MARK",
        "GRPC_TOKEN_MARK",
        "GRPC_MSG_MARK",
        "GRPC_SCRIPT_MARK",
        "GRPC_TEST_MARK",
        "GRPC_DOCS_MARK",
        "protos/hello.proto",
        "/hello.Greeter/SayHello",
        "seq: 7",
    ] {
        assert!(grpc.contains(mark), "{mark} lost:\n{grpc}");
    }
    assert!(grpc.contains("bru.runRequest(\"ping\")"), "{grpc}");
    let ws = fs::read_to_string(root.join("protocols/socket.yml")).unwrap();
    for mark in [
        "WS_HEADER_MARK",
        "WS_MSG_MARK",
        "WS_SCRIPT_MARK",
        "WS_DOCS_MARK",
        "4321",
        "1234",
        "seq: 8",
    ] {
        assert!(ws.contains(mark), "{mark} lost:\n{ws}");
    }
    // The tree reads every request again, in the same order.
    let tree = crate::workspace::Tree::scan(&root).unwrap();
    let titles: Vec<&str> = tree.rows.iter().map(|r| r.title.as_str()).collect();
    for t in [
        "Ping",
        "API v1",
        "Create user",
        "Get users",
        "Form",
        "Query",
        "Greet",
        "Socket",
        "Crlf",
        "Bom",
    ] {
        assert!(titles.contains(&t), "{t} missing from {titles:?}");
    }
    // Migrating twice is refused and changes nothing.
    let again = snapshot(&root);
    let (second, _, _b2) = run(&root, &Control::default());
    assert!(second
        .unwrap_err()
        .to_string()
        .contains("already in YML format"));
    assert_eq!(snapshot(&root), again);
}

#[test]
fn qa_backup_zip_holds_every_original_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    let before = snapshot(&root);
    let bytes = crate::transfer::zip::archive_collection(&root).unwrap();
    let files = crate::transfer::zip::read(&bytes).unwrap();
    let zipped: BTreeMap<String, Vec<u8>> = files
        .into_iter()
        .map(|f| {
            let name = f.path.to_string_lossy().replace('\\', "/");
            let name = name.strip_prefix("rich/").unwrap_or(&name).to_owned();
            (name, f.contents)
        })
        .collect();
    for (rel, bytes) in &before {
        let left_out = rel.starts_with(".git/")
            || rel.starts_with("node_modules/")
            || rel.starts_with(".env")
            || rel.contains(" -> symlink");
        if left_out {
            assert!(
                !zipped.contains_key(rel),
                "{rel} should not be in the backup (D14/D24)"
            );
        } else {
            assert_eq!(
                zipped.get(rel),
                Some(bytes),
                "{rel} not byte-exact in the backup"
            );
        }
    }
    // The ZIP opens as the same collection.
    let out = tempfile::tempdir().unwrap();
    let files = crate::transfer::zip::read(&bytes).unwrap();
    crate::transfer::zip::extract(&files, out.path()).unwrap();
    let crlf = fs::read(out.path().join("rich/raw/crlf.bru")).unwrap();
    assert_eq!(crlf, before["raw/crlf.bru"]);
}

#[test]
fn qa_failure_after_writing_restores_every_byte() {
    // The backup folder cannot be made (a file is in its way): the yml
    // files are written by then and must all go again.
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    let before = snapshot(&root);
    let blocker = dir.path().join("not-a-dir");
    fs::write(&blocker, "x").unwrap();
    let reports = Reports::default();
    let error = migrate(
        &root,
        &blocker.join("yml-migration"),
        &Control::default(),
        &reports,
    )
    .unwrap_err();
    assert!(!was_cancelled(&error));
    assert_eq!(snapshot(&root), before, "{error:#}");
    assert!(reports.lock().unwrap().is_empty());
}

#[test]
fn qa_cancel_in_every_phase_restores_every_byte() {
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    let before = snapshot(&root);
    let backups = tempfile::tempdir().unwrap();
    for at in [
        (Phase::Parsing, 1),
        (Phase::Parsing, 10),
        (Phase::Writing, 1),
        (Phase::Writing, 17),
        (Phase::Finalizing, 1),
        (Phase::Finalizing, 12),
        (Phase::Finalizing, 17),
    ] {
        let control = Control {
            cancel_after: Some(at),
            ..Default::default()
        };
        let reports = Reports::default();
        let error = migrate(&root, backups.path(), &control, &reports).unwrap_err();
        assert!(was_cancelled(&error), "{at:?}: {error:#}");
        assert_eq!(snapshot(&root), before, "{at:?}");
        assert!(reports.lock().unwrap().is_empty(), "{at:?}");
        assert_eq!(fs::read_dir(backups.path()).unwrap().count(), 0, "{at:?}");
    }
}

#[cfg(unix)]
#[test]
fn qa_cancel_while_removing_keeps_file_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    for rel in [
        "ping.bru",
        "api/create-user.bru",
        "bruno.json",
        "collection.bru",
    ] {
        fs::set_permissions(root.join(rel), fs::Permissions::from_mode(0o664)).unwrap();
    }
    let before = modes(&root);
    let backups = tempfile::tempdir().unwrap();
    let control = Control {
        cancel_after: Some((Phase::Finalizing, 17)),
        ..Default::default()
    };
    let error = migrate(&root, backups.path(), &control, &Reports::default()).unwrap_err();
    assert!(was_cancelled(&error));
    // fs-extra's copy keeps the mode; a restored file should too.
    assert_eq!(modes(&root), before);
}

#[cfg(unix)]
#[test]
fn qa_unreadable_file_aborts_before_anything_changes() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    let locked = root.join("api/get-users.bru");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&locked).is_ok() {
        // Running as root: permissions do not lock the file.
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();
        return;
    }
    let before_names: Vec<String> = fs::read_dir(root.join("api"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    let (result, _, _b) = run(&root, &Control::default());
    let error = format!("{:#}", result.unwrap_err());
    assert!(error.contains("get-users.bru"), "{error}");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();
    let after_names: Vec<String> = fs::read_dir(root.join("api"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(before_names, after_names);
    assert!(root.join("bruno.json").is_file());
}

#[test]
fn qa_non_utf8_bru_aborts_and_names_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    w(
        &root,
        "latin1.bru",
        b"meta {\n  name: Caf\xe9\n  type: http\n  seq: 9\n}\n\nget {\n  url: x\n  body: none\n  auth: none\n}\n",
    );
    let before = snapshot(&root);
    let (result, _, _b) = run(&root, &Control::default());
    let error = format!("{:#}", result.unwrap_err());
    assert!(error.contains("latin1.bru"), "{error}");
    assert!(error.contains("failed to parse"), "{error}");
    assert_eq!(snapshot(&root), before);
}

#[test]
fn qa_garbage_and_empty_bru_files() {
    // A file Bruno cannot parse aborts the migration in JS too; nothing
    // may change. An empty .bru must not panic.
    for (name, text) in [("garbage.bru", "{{{ not bru"), ("empty.bru", "")] {
        let dir = tempfile::tempdir().unwrap();
        let root = rich_collection(dir.path());
        w(&root, name, text);
        let before = snapshot(&root);
        let (result, _, _b) = run(&root, &Control::default());
        if let Err(e) = result {
            assert!(format!("{e:#}").contains(name), "{e:#}");
            assert_eq!(snapshot(&root), before, "{name}");
        }
    }
}

#[test]
fn qa_script_with_unterminated_run_request_does_not_panic_the_migration() {
    // bru.runRequest(" with the string broken by a newline: JS leaves the
    // script as it is; a panic would kill the worker thread and leave the
    // modal waiting forever.
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    w(
        &root,
        "broken-script.bru",
        "meta {\n  name: Broken\n  type: http\n  seq: 9\n}\n\nget {\n  url: x\n  body: none\n  auth: none\n}\n\nscript:pre-request {\n  bru.runRequest(\"\n  )\n}\n",
    );
    let before = snapshot(&root);
    let result = std::panic::catch_unwind(|| run(&root, &Control::default()).0.map(|_| ()));
    match result {
        Ok(Ok(())) => {
            let yml = fs::read_to_string(root.join("broken-script.yml")).unwrap();
            assert!(yml.contains("bru.runRequest(\""), "{yml}");
        }
        Ok(Err(e)) => {
            assert_eq!(snapshot(&root), before, "{e:#}");
        }
        Err(_) => panic!("the migration panicked"),
    }
}

#[test]
fn qa_collection_and_folder_with_auth_mode_none_migrate() {
    // Bruno writes `auth { mode: none }` into collection.bru / folder.bru
    // whenever the Auth tab was saved with No Auth.
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    w(
        &root,
        "collection.bru",
        "headers {\n  check: again\n}\n\nauth {\n  mode: none\n}\n",
    );
    w(
        &root,
        "api/folder.bru",
        "meta {\n  name: API v1\n  seq: 3\n}\n\nauth {\n  mode: none\n}\n",
    );
    let before = snapshot(&root);
    let (result, _, _b) = run(&root, &Control::default());
    if let Err(e) = &result {
        assert_eq!(snapshot(&root), before);
        panic!("refused: {e:#}");
    }
    assert_eq!(
        bruno_files::read_collection(&root).unwrap().headers[0].name,
        "check"
    );
}

#[test]
fn qa_refusal_names_the_file_that_failed() {
    // A collection.bru the converter refuses: the error should say which
    // file, as every per-file error does.
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    w(
        &root,
        "collection.bru",
        "headers {\n  a: 1\n}\n\nauth {\n  mode: none\n}\n",
    );
    let (result, _, _b) = run(&root, &Control::default());
    if let Err(e) = result {
        let e = format!("{e:#}");
        assert!(e.contains("collection.bru"), "{e}");
    }
}

#[test]
fn qa_disabled_environment_secret_stays_disabled_after_migration() {
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    w(
        &root,
        "environments/Local.bru",
        "vars {\n  a: 1\n}\nvars:secret [\n  on,\n  ~off\n]\n",
    );
    let copy = dir.path().join("Local.bru");
    fs::copy(root.join("environments/Local.bru"), &copy).unwrap();
    let (result, _, _b) = run(&root, &Control::default());
    result.unwrap();
    let want = bruno_files::read_environment_with_secrets(&copy).unwrap();
    let got =
        bruno_files::read_environment_with_secrets(&root.join("environments/Local.yml")).unwrap();
    assert_eq!(got, want);
}

#[test]
fn qa_legacy_proxy_in_bruno_json_migrates() {
    // Older bruno.json files hold the proxy as {enabled, protocol, …};
    // Bruno runs transformProxyConfig before writing opencollection.yml.
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    let json = fs::read_to_string(root.join("bruno.json")).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
    v["proxy"] = serde_json::json!({"enabled": true, "protocol": "https", "hostname": "legacy.proxy", "port": 8080, "auth": {"enabled": false, "username": "", "password": ""}, "bypassProxy": ""});
    fs::write(
        root.join("bruno.json"),
        serde_json::to_string_pretty(&v).unwrap(),
    )
    .unwrap();
    let before = snapshot(&root);
    let config_before = crate::collconfig::read(&root);
    let (result, _, _b) = run(&root, &Control::default());
    match result {
        Ok(_) => {
            let oc = fs::read_to_string(root.join("opencollection.yml")).unwrap();
            assert!(oc.contains("legacy.proxy"), "the proxy was dropped:\n{oc}");
            if let Ok(c) = config_before {
                assert_eq!(crate::collconfig::read(&root).unwrap().proxy, c.proxy);
            }
        }
        Err(e) => {
            assert_eq!(snapshot(&root), before);
            panic!("Bruno migrates a legacy proxy config, the port refuses: {e:#}");
        }
    }
}

#[test]
fn qa_a_yml_named_like_a_target_but_in_an_ignored_folder_does_not_block() {
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    w(&root, "vendor/third.yml", "mine");
    let (result, _, _b) = run(&root, &Control::default());
    result.unwrap();
    assert_eq!(
        fs::read_to_string(root.join("vendor/third.yml")).unwrap(),
        "mine"
    );
    assert_eq!(
        fs::read_to_string(root.join("vendor/third.bru")).unwrap(),
        "ignored by bruno.json"
    );
}

#[test]
fn qa_grpc_and_websocket_requests_with_variables_migrate() {
    // Bruno's yml writer keeps a gRPC/WebSocket request's vars
    // (runtime.variables); the port refuses the whole migration.
    for (name, text) in [
        (
            "g.bru",
            GRPC_FULL.replace(
                "tests {",
                "vars:pre-request {\n  gv: GRPC_VAR_MARK\n}\n\ntests {",
            ),
        ),
        (
            "s.bru",
            WS_FULL.replace(
                "script:pre-request {",
                "vars:pre-request {\n  wv: WS_VAR_MARK\n}\n\nscript:pre-request {",
            ),
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = rich_collection(dir.path());
        w(&root, name, &text);
        let before = snapshot(&root);
        let (result, _, _b) = run(&root, &Control::default());
        if let Err(e) = &result {
            assert_eq!(snapshot(&root), before);
            panic!("{name}: {e:#}");
        }
        let yml = fs::read_to_string(root.join(name.replace(".bru", ".yml"))).unwrap();
        assert!(yml.contains("VAR_MARK"), "{yml}");
    }
}

#[test]
fn qa_collection_bru_holding_only_auth_none_does_not_panic() {
    // Bruno's usual collection.bru after saving the Auth tab with No Auth.
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    w(&root, "collection.bru", "auth {\n  mode: none\n}\n");
    let before = snapshot(&root);
    let outcome = std::panic::catch_unwind(|| run(&root, &Control::default()).0.map(|_| ()));
    let Ok(result) = outcome else {
        panic!("the migration panicked (its worker thread dies and the modal never ends)");
    };
    if result.is_err() {
        assert_eq!(snapshot(&root), before);
    }
}

const GRPC_HEAD: &str = "meta {\n  name: G\n  type: grpc\n  seq: 1\n}\n\ngrpc {\n  url: localhost:50051\n  method: /a.B/C\n  body: grpc\n  auth: inherit\n}\n\n";

#[test]
fn qa_grpc_scripts_survive() {
    // gRPC keeps its four script phases (GRPC_SCRIPT_KEYS); Bruno's yml
    // writer drops a gRPC file's script:pre-request too, so that is not
    // checked here.
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    let mut text = GRPC_HEAD.to_owned();
    for phase in [
        "before-call-start",
        "before-message-send",
        "after-message-receive",
        "after-call-end",
    ] {
        text.push_str(&format!(
            "script:grpc:{phase} {{\n  bru.setVar(\"{phase}-MARK\", 1);\n}}\n\n"
        ));
    }
    w(&root, "protocols/greet.bru", text);
    let (result, _, _b) = run(&root, &Control::default());
    let _ = result.map_err(|e| panic!("{e:#}"));
    let yml = fs::read_to_string(root.join("protocols/greet.yml")).unwrap();
    for phase in [
        "before-call-start",
        "before-message-send",
        "after-message-receive",
        "after-call-end",
    ] {
        assert!(
            yml.contains(&format!("{phase}-MARK")),
            "{phase} lost:\n{yml}"
        );
    }
}

#[test]
fn qa_grpc_unknown_block_is_refused_not_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    w(
        &root,
        "protocols/greet.bru",
        format!("{GRPC_HEAD}mystery {{\n  a: MYSTERY_MARK\n}}\n"),
    );
    let before = snapshot(&root);
    let (result, _, _b) = run(&root, &Control::default());
    if result.is_ok() {
        let yml = fs::read_to_string(root.join("protocols/greet.yml")).unwrap();
        assert!(
            yml.contains("MYSTERY_MARK"),
            "an unknown block was dropped, not refused (D44③):\n{yml}"
        );
    } else {
        assert_eq!(snapshot(&root), before);
    }
}

#[test]
fn qa_websocket_unknown_block_is_refused_not_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    w(
        &root,
        "protocols/socket.bru",
        WS_FULL.replace("docs {", "mystery {\n  a: MYSTERY_MARK\n}\n\ndocs {"),
    );
    let before = snapshot(&root);
    let (result, _, _b) = run(&root, &Control::default());
    if result.is_ok() {
        let yml = fs::read_to_string(root.join("protocols/socket.yml")).unwrap();
        assert!(
            yml.contains("MYSTERY_MARK"),
            "an unknown block was dropped, not refused (D44③):\n{yml}"
        );
    } else {
        assert_eq!(snapshot(&root), before);
    }
}

#[test]
fn qa_grpc_assertions_survive() {
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    w(
        &root,
        "protocols/greet.bru",
        format!("{GRPC_HEAD}assert {{\n  res.status: eq ASSERT_MARK\n}}\n"),
    );
    let (result, _, _b) = run(&root, &Control::default());
    let _ = result.map_err(|e| panic!("{e:#}"));
    let yml = fs::read_to_string(root.join("protocols/greet.yml")).unwrap();
    assert!(yml.contains("ASSERT_MARK"), "assertions lost:\n{yml}");
}

#[test]
fn qa_websocket_tests_block_survives() {
    // Bruno's stringifyWebsocketRequest keeps request.tests
    // (toOpenCollectionScripts adds a `tests` script).
    let dir = tempfile::tempdir().unwrap();
    let root = rich_collection(dir.path());
    w(
        &root,
        "protocols/socket.bru",
        WS_FULL.replace(
            "settings {",
            "tests {\n  test(\"WS_TEST_MARK\", () => {});\n}\n\nsettings {",
        ),
    );
    let (result, _, _b) = run(&root, &Control::default());
    let _ = result.map_err(|e| panic!("{e:#}"));
    let yml = fs::read_to_string(root.join("protocols/socket.yml")).unwrap();
    assert!(yml.contains("WS_TEST_MARK"), "tests lost:\n{yml}");
}
