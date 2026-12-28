//! B20 QA: adversarial tests of the Variables sidebar, the hover card's
//! writes, the D37 secrets, row drag, the System Proxy panel, PAC Refetch,
//! the JavaScript Sandbox menu and the new popovers' hold on the keyboard.
//! Tests that expose a real mismatch are kept and ignored with the reason.
use super::smoke_tests::{glyph, opened, primary, Harness};
use super::*;
use crate::varpanel::{
    self, all_sections, count_rows, request_references, used_sections, write, Disk, EnvLayer,
    FolderLayer, Inputs, Kind, RequestLayer,
};
use bruno_files::{Field, Scope};
use egui::Key;
use std::fs;

fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        enabled: true,
        ..Default::default()
    }
}

fn off(name: &str, value: &str) -> Field {
    Field {
        enabled: false,
        ..field(name, value)
    }
}

fn names(sections: &[varpanel::Section]) -> Vec<(Kind, Vec<String>)> {
    sections
        .iter()
        .map(|s| (s.kind, s.rows.iter().map(|r| r.reference.clone()).collect()))
        .collect()
}

// ---------------------------------------------------------------------
// "Used in request" counts
// ---------------------------------------------------------------------

/// A request using variables in every place Bruno's
/// `getRequestReferences` reads, plus places it does not (scripts, docs,
/// disabled rows, dynamic variables).
fn busy_request() -> (Request, Disk) {
    let mut request = Request {
        url: "{{host}}/u/{{ id }}?q={{$randomInt}}".into(),
        body_type: "json".into(),
        body: "{\"a\": \"{{bodyVar}}\", \"b\": \"{{obj.key}}\"}".into(),
        auth_type: "bearer".into(),
        pre_script: "bru.setVar('x', '{{scriptVar}}')".into(),
        post_script: "// {{postScriptVar}}".into(),
        tests: "// {{testsVar}}".into(),
        docs: "{{docsVar}}".into(),
        ..Default::default()
    };
    request.auth = vec![field("token", "{{process.env.TOKEN}}")];
    request.headers = vec![
        field("X-Req", "{{reqHeader}}"),
        off("X-Off", "{{disabledHeader}}"),
        field("{{headerName}}", "v"),
    ];
    request.params = vec![field("q", "{{paramVar}}"), off("z", "{{offParam}}")];
    request.vars = vec![field("id", "7"), field("chain", "{{runtimeOnly}}")];
    let disk = Disk {
        folders: vec![FolderLayer {
            dir: PathBuf::from("/c/f"),
            name: "f".into(),
            scope: Scope {
                headers: vec![field("X-Folder", "{{folderHeader}}")],
                vars: vec![field("folderHeader", "fh")],
                ..Default::default()
            },
        }],
        collection: Scope {
            headers: vec![field("X-Coll", "{{collHeader}}")],
            vars: vec![
                field("host", "{{base}}/api"),
                field("base", "http://b"),
                field("obj", "{\"key\": 1}"),
            ],
            ..Default::default()
        },
        environment: Some(EnvLayer {
            file: "Local.bru".into(),
            own: vec![field("reqHeader", "{{process.env.NESTED}}")],
            ..Default::default()
        }),
        global: None,
        process_env: [
            ("TOKEN".to_owned(), "tok-secret".to_owned()),
            ("NESTED".to_owned(), "nested-secret".to_owned()),
        ]
        .into(),
    };
    (request, disk)
}

#[test]
fn request_references_follow_brunos_places_and_skip_scripts() {
    let (request, disk) = busy_request();
    let found = request_references(&request, &disk);
    for name in [
        "host",
        "id",
        "bodyVar",
        "obj.key",
        "process.env.TOKEN",
        "reqHeader",
        "headerName",
        "paramVar",
        "folderHeader",
        "collHeader",
        "chain",
        "runtimeOnly",
    ] {
        assert!(found.iter().any(|f| f == name), "{name} missing: {found:?}");
    }
    // Bruno reads neither scripts, tests, docs, disabled rows nor
    // inactive fields; `{{ id }}` is trimmed and counted once.
    for name in [
        "scriptVar",
        "postScriptVar",
        "testsVar",
        "docsVar",
        "disabledHeader",
        "offParam",
    ] {
        assert!(
            !found.iter().any(|f| f == name),
            "{name} counted: {found:?}"
        );
    }
    assert_eq!(found.iter().filter(|f| *f == "id").count(), 1);
    // Dynamic variables are references but resolve nowhere and are
    // left out of the sections (isDynamicVariable).
    assert!(found.iter().any(|f| f == "$randomInt"));
}

#[test]
fn used_sections_count_nested_references_runtime_and_process_env() {
    let (request, disk) = busy_request();
    let inputs = Inputs {
        runtime: [
            ("runtimeOnly".to_owned(), "r".to_owned()),
            // A runtime value beats the collection's `base`.
            ("base".to_owned(), "http://runtime".to_owned()),
        ]
        .into(),
        request: Some(RequestLayer {
            path: Some(PathBuf::from("/c/f/r.bru")),
            request: request.clone(),
        }),
        disk: disk.clone(),
    };
    let sections = all_sections(&inputs);
    let references = request_references(&request, &disk);
    let used = used_sections(&sections, &references, &|text: &str| {
        text.replace("{{base}}", "B")
    });
    let by: HashMap<Kind, Vec<String>> = names(&used).into_iter().collect();
    // `{{obj.key}}` is a literal name in Bruno: it is not `obj`, so it
    // is not defined.
    let undefined = &by[&Kind::Undefined];
    for name in ["bodyVar", "obj.key", "headerName", "paramVar", "collHeader"] {
        assert!(undefined.iter().any(|n| n == name), "{name}: {undefined:?}");
    }
    assert!(
        !undefined.iter().any(|n| n.starts_with('$')),
        "{undefined:?}"
    );
    // `host` holds `{{base}}`, which counts too, from the runtime.
    // In walk order, as Bruno pushes them.
    assert_eq!(by[&Kind::Runtime], vec!["base", "runtimeOnly"]);
    assert_eq!(by[&Kind::Collection], vec!["host"]);
    assert_eq!(by[&Kind::Request], vec!["id", "chain"]);
    assert_eq!(by[&Kind::Folder], vec!["folderHeader"]);
    // `reqHeader` refers to .env; both count, and the .env rows are
    // listed by their `process.env.` reference.
    assert_eq!(by[&Kind::Environment], vec!["reqHeader"]);
    let process = &by[&Kind::ProcessEnv];
    assert!(
        process.contains(&"process.env.TOKEN".to_owned()),
        "{process:?}"
    );
    assert!(
        process.contains(&"process.env.NESTED".to_owned()),
        "{process:?}"
    );
    // Each name once.
    let total = count_rows(&used);
    let unique: HashSet<String> = used
        .iter()
        .flat_map(|s| s.rows.iter().map(|r| r.reference.clone()))
        .collect();
    assert_eq!(total, unique.len());
    // An environment row that refers to .env is a secret once used,
    // and its shown value is resolved, so it must start masked.
    let env = used.iter().find(|s| s.kind == Kind::Environment).unwrap();
    assert!(env.rows[0].secret, "{:?}", env.rows[0]);
    assert_eq!(
        varpanel::cell_text(&env.rows[0], env.rows[0].secret),
        "********"
    );
    // Copy value copies the value itself.
    let process = used.iter().find(|s| s.kind == Kind::ProcessEnv).unwrap();
    let token = process
        .rows
        .iter()
        .find(|r| r.name == "TOKEN")
        .expect("the TOKEN row");
    assert!(token.secret);
    assert_eq!(varpanel::copy_text(token), "tok-secret");
}

#[test]
fn a_self_referencing_value_does_not_loop() {
    let request = Request {
        url: "{{a}}".into(),
        ..Default::default()
    };
    let disk = Disk {
        collection: Scope {
            vars: vec![field("a", "{{b}}"), field("b", "{{a}}{{a}}")],
            ..Default::default()
        },
        ..Default::default()
    };
    let inputs = Inputs {
        request: Some(RequestLayer {
            path: None,
            request: request.clone(),
        }),
        disk: disk.clone(),
        ..Default::default()
    };
    let sections = all_sections(&inputs);
    let used = used_sections(&sections, &request_references(&request, &disk), &|t| {
        t.to_owned()
    });
    assert_eq!(count_rows(&used), 2);
}

// ---------------------------------------------------------------------
// Writing a value where it is defined: other bytes stay
// ---------------------------------------------------------------------

fn root_with_collection(dir: &Path) -> Result<PathBuf> {
    let root = bruno_files::paths::canonical(dir)?;
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"c","type":"collection"}"#,
    )?;
    fs::create_dir_all(root.join("environments"))?;
    Ok(root)
}

#[test]
fn environment_write_keeps_crlf_order_disabled_rows_and_secrets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = root_with_collection(dir.path())?;
    let text = "vars {\r\n  a: 1\r\n  ~b: off\r\n  c: 3\r\n}\r\n\r\nvars:secret [\r\n  apiKey\r\n]\r\n\r\ncolor: #CE4F3B\r\n";
    let file = root.join("environments").join("Local.bru");
    fs::write(&file, text)?;
    let existed = write::write_environment(&root, "Local.bru", "c", "three", None)?;
    assert!(existed);
    assert_eq!(
        fs::read_to_string(&file)?,
        text.replace("  c: 3\r\n", "  c: three\r\n")
    );
    let after = fs::read_to_string(&file)?;
    assert!(
        after.contains("vars:secret [\r\n  apiKey\r\n]"),
        "{after:?}"
    );
    // A secret's value is never written (D10/D37).
    let before = fs::read(&file)?;
    assert!(write::write_environment(&root, "Local.bru", "apiKey", "leak", None).is_err());
    assert_eq!(fs::read(&file)?, before);
    Ok(())
}

#[test]
fn environment_write_beside_a_disabled_row_of_that_name() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = root_with_collection(dir.path())?;
    let file = root.join("environments").join("Local.bru");
    fs::write(&file, "vars {\r\n  a: 1\r\n  ~b: off\r\n}\r\n")?;
    let existed = write::write_environment(&root, "Local.bru", "b", "on", None)?;
    assert!(!existed);
    let after = fs::read_to_string(&file)?;
    assert!(after.contains("  ~b: off\r\n"), "{after:?}");
    assert!(after.contains("  b: on\r\n"), "{after:?}");
    Ok(())
}

#[test]
fn yaml_environment_write_keeps_comments_and_other_rows() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = root_with_collection(dir.path())?;
    let text = "# top comment\r\nname: Dev\r\nvariables:\r\n  # first\r\n  - name: a\r\n    value: \"1\"\r\n  - name: b\r\n    value: two # trailing\r\n    enabled: false\r\n  - name: s\r\n    secret: true\r\n";
    let file = root.join("environments").join("Dev.yml");
    fs::write(&file, text)?;
    assert!(write::write_environment(
        &root, "Dev.yml", "a", "one", None
    )?);
    let after = fs::read_to_string(&file)?;
    assert!(
        after.starts_with("# top comment\r\nname: Dev\r\nvariables:\r\n  # first\r\n"),
        "{after:?}"
    );
    assert!(
        after.contains("    value: two # trailing\r\n    enabled: false\r\n"),
        "{after:?}"
    );
    assert!(
        after.contains("  - name: s\r\n    secret: true"),
        "{after:?}"
    );
    assert!(!after.contains("\"1\""), "{after:?}");
    let doc = bruno_files::EnvironmentDocument::open(&root, "Dev.yml")?;
    let a = doc.variables().find(|f| f.name == "a").unwrap();
    assert_eq!(a.value, "one");
    // The secret's value is never written.
    assert!(write::write_environment(&root, "Dev.yml", "s", "leak", None).is_err());
    assert!(!fs::read_to_string(&file)?.contains("leak"));
    Ok(())
}

#[test]
fn collection_and_folder_writes_keep_other_blocks() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = root_with_collection(dir.path())?;
    let text = "headers {\r\n  X-A: 1\r\n}\r\n\r\nvars:pre-request {\r\n  a: 1\r\n  ~a: old\r\n  b: 2\r\n}\r\n\r\nscript:pre-request {\r\n  // keep {{a}}\r\n}\r\n\r\ndocs {\r\n  # Notes\r\n}\r\n";
    fs::write(root.join("collection.bru"), text)?;
    assert!(write::write_collection(&root, "a", "one", None)?);
    assert_eq!(
        fs::read_to_string(root.join("collection.bru"))?,
        text.replace("  a: 1\r\n", "  a: one\r\n")
    );
    // A folder without a settings file gets one on the first write.
    let folder = root.join("users");
    fs::create_dir_all(&folder)?;
    assert!(!write::write_folder(&root, &folder, "fv", "x", None)?);
    let scope = bruno_files::read_scope(&folder.join("folder.bru"))?;
    assert_eq!(scope.vars, vec![field("fv", "x")]);
    // Writing it again updates in place.
    assert!(write::write_folder(&root, &folder, "fv", "y", None)?);
    let scope = bruno_files::read_scope(&folder.join("folder.bru"))?;
    assert_eq!(scope.vars.len(), 1);
    assert_eq!(scope.vars[0].value, "y");
    Ok(())
}

#[test]
fn yaml_collection_write_keeps_the_other_keys() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = bruno_files::paths::canonical(dir.path())?;
    let text = "opencollection: 1.0.0\ninfo:\n  name: c\n# keep me\nrequest:\n  variables:\n    - name: a\n      value: \"1\"\n    - name: b\n      value: \"2\"\nextensions:\n  custom: true\n";
    fs::write(root.join("opencollection.yml"), text)?;
    assert!(write::write_collection(&root, "b", "two", None)?);
    let after = fs::read_to_string(root.join("opencollection.yml"))?;
    assert!(after.contains("# keep me\n"), "{after}");
    assert!(after.contains("extensions:\n  custom: true\n"), "{after}");
    assert!(after.contains("value: \"1\""), "{after}");
    let scope = bruno_files::read_collection(&root)?;
    assert_eq!(scope.vars[1].value, "two");
    Ok(())
}

// ---------------------------------------------------------------------
// .env lines (D37)
// ---------------------------------------------------------------------

#[test]
fn dotenv_set_line_round_trips_awkward_values() {
    use crate::dotenvrows::set_line;
    let base = "# comment\r\nA=1\r\nexport B = 2\r\n";
    for value in [
        "has # hash",
        " padded ",
        "it's",
        "quote\"s",
        "line1\nline2",
        "",
        "=starts=with=",
    ] {
        let text = set_line(base, "NEW", value).unwrap();
        assert!(text.starts_with(base), "{text:?}");
        let fields = bruno_files::parse_dotenv(&text).unwrap();
        let got = fields
            .iter()
            .find(|f| f.name == "NEW")
            .map(|f| f.value.as_str());
        assert_eq!(got, Some(value), "{text:?}");
        assert_eq!(fields.iter().find(|f| f.name == "A").unwrap().value, "1");
        assert_eq!(fields.iter().find(|f| f.name == "B").unwrap().value, "2");
        // Rewriting the same name in place.
        let again = set_line(&text, "NEW", "x").unwrap();
        assert_eq!(again, format!("{base}NEW=x\r\n"));
    }
}

#[test]
fn dotenv_set_line_round_trips_every_quote_kind() {
    use crate::dotenvrows::set_line;
    // Each awkward character on its own reads back exactly.
    for value in [
        "a'b # c",
        "a`b # c",
        "a\"b # c",
        "back\\slash \\n # x",
        "C:\\new\\dir",
        "'quoted'",
        "\"quoted\"",
        "multi\nline 'q' \"d\"",
        "lit\\n and\nnew",
        "mix 'q' `b` \"d\"",
    ] {
        let text = set_line("A=1\n", "NEW", value).unwrap();
        let fields = bruno_files::parse_dotenv(&text).unwrap();
        let got = fields.iter().find(|f| f.name == "NEW").unwrap();
        assert_eq!(got.value, value, "{text:?}");
        assert_eq!(fields[0].value, "1");
    }
    // ', `, " and # together have no dotenv spelling: refused, never
    // written with a changed value.
    let value = "mix 'q' `b` # \"d\"";
    let error = set_line("", "NEW", value).unwrap_err();
    assert!(error.contains("can't be written"), "{error}");
}

#[test]
fn dotenv_set_line_replaces_a_whole_multi_line_value() {
    use crate::dotenvrows::set_line;
    let text = "KEY=\"-----BEGIN\nabc=\n-----END\"\nOTHER=1\n";
    let fields = bruno_files::parse_dotenv(text).unwrap();
    assert_eq!(fields.len(), 2, "dotenv reads a multi-line value");
    let after = set_line(text, "KEY", "new").unwrap();
    let fields = bruno_files::parse_dotenv(&after).unwrap();
    let names: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["KEY", "OTHER"], "{after:?}");
    assert_eq!(fields[0].value, "new");
    assert_eq!(after, "KEY=new\nOTHER=1\n");
}

#[test]
fn dotenv_set_line_never_writes_inside_another_value() {
    use crate::dotenvrows::set_line;
    let text = "CERT=\"line1\nTOKEN=inside\nline3\"\n";
    let after = set_line(text, "TOKEN", "real").unwrap();
    let fields = bruno_files::parse_dotenv(&after).unwrap();
    let cert = fields.iter().find(|f| f.name == "CERT").unwrap();
    assert_eq!(cert.value, "line1\nTOKEN=inside\nline3", "{after:?}");
    assert_eq!(
        fields
            .iter()
            .find(|f| f.name == "TOKEN")
            .map(|f| f.value.as_str()),
        Some("real"),
        "{after:?}"
    );
}

// ---------------------------------------------------------------------
// Secrets through the app (D37)
// ---------------------------------------------------------------------

/// The collection opened, with `Local` selected and `token` in it.
fn secret_app(dir: &Path, env: &str) -> Result<(Harness, PathBuf, PathBuf)> {
    let (mut h, path, _) = opened(dir, "/{{path}}")?;
    let root = path.parent().unwrap().to_path_buf();
    fs::write(root.join("environments").join("Local.bru"), env)?;
    h.app.c.selection.environment = Some("Local.bru".into());
    h.frames(2);
    Ok((h, path, root))
}

#[test]
fn mark_as_secret_moves_awkward_values_and_keeps_the_dotenv_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _, root) = secret_app(
        dir.path(),
        "vars {\r\n  path: env-value\r\n  token: a#b 'c' \"d\"\r\n}\r\n",
    )?;
    fs::write(root.join(".env"), "# mine\r\nOTHER=1\r\n")?;
    mark(&mut h, varpanel::AddScope::Environment, "token", None)?;
    let env = fs::read_to_string(root.join("environments").join("Local.bru"))?;
    assert_eq!(
        env,
        "vars {\r\n  path: env-value\r\n  token: {{process.env.token}}\r\n}\r\n"
    );
    let dotenv = fs::read_to_string(root.join(".env"))?;
    assert!(dotenv.starts_with("# mine\r\nOTHER=1\r\n"), "{dotenv:?}");
    let fields = bruno_files::parse_dotenv(&dotenv)?;
    assert_eq!(
        fields
            .iter()
            .find(|f| f.name == "token")
            .map(|f| f.value.as_str()),
        Some("a#b 'c' \"d\"")
    );
    // The value is in no environment file any more.
    assert!(!env.contains("a#b"));
    // Marking it again changes nothing.
    mark(&mut h, varpanel::AddScope::Environment, "token", None)?;
    assert_eq!(fs::read_to_string(root.join(".env"))?, dotenv);
    Ok(())
}

#[test]
fn mark_as_secret_in_a_yaml_environment_writes_only_the_reference() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _, root) = secret_app(dir.path(), "vars {\n  path: env-value\n}\n")?;
    fs::write(
        root.join("environments").join("Dev.yml"),
        "name: Dev\nvariables:\n  - name: pw\n    value: hunter2\n",
    )?;
    h.app.c.selection.environment = Some("Dev.yml".into());
    h.frames(2);
    mark(&mut h, varpanel::AddScope::Environment, "pw", None)?;
    let env = fs::read_to_string(root.join("environments").join("Dev.yml"))?;
    assert!(!env.contains("hunter2"), "{env}");
    assert!(env.contains("{{process.env.pw}}"), "{env}");
    assert_eq!(fs::read_to_string(root.join(".env"))?, "pw=hunter2");
    Ok(())
}

#[test]
fn mark_as_secret_in_two_environments_keeps_both_values() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _, root) = secret_app(
        dir.path(),
        "vars {\n  path: env-value\n  token: dev-token\n}\n",
    )?;
    let prod = root.join("environments").join("Prod.bru");
    fs::write(&prod, "vars {\n  token: prod-token\n}\n")?;
    mark(&mut h, varpanel::AddScope::Environment, "token", None)?;
    mark(
        &mut h,
        varpanel::AddScope::Environment,
        "token",
        Some("Prod.bru".into()),
    )?;
    // The second is refused (D37): .env keeps Dev's value and Prod keeps
    // its plain value.
    let dotenv = fs::read_to_string(root.join(".env"))?;
    assert_eq!(dotenv, "token=dev-token");
    assert_eq!(
        fs::read_to_string(&prod)?,
        "vars {\n  token: prod-token\n}\n"
    );
    assert!(
        h.app
            .toasts
            .texts()
            .iter()
            .any(|t| t.contains("\"token\" already exists in .env with a different value")),
        "{:?}",
        h.app.toasts.texts()
    );
    Ok(())
}

/// Mark as secret through the popover's path, waiting for its write.
fn mark(
    h: &mut Harness,
    scope: varpanel::AddScope,
    name: &str,
    file: Option<String>,
) -> Result<()> {
    let ctx = h.ctx.clone();
    h.app
        .mark_as_secret(&ctx, scope, name, file, egui::Id::new("mark-test"))?;
    h.settle_vars();
    Ok(())
}

#[test]
fn sensitive_field_does_not_warn_once_the_variable_is_kept_in_dotenv() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _, _) = secret_app(
        dir.path(),
        "vars {\n  path: env-value\n  token: {{process.env.token}}\n  plain: abc\n}\n",
    )?;
    let mut known = crate::codeedit::Known::default();
    known.add(
        crate::codeedit::Scope::Environment,
        [("token", "{{process.env.token}}"), ("plain", "abc")],
    );
    assert!(crate::sensitive::classify("{{token}}", Some(&known)).is_none());
    assert!(crate::sensitive::classify("{{process.env.token}}", Some(&known)).is_none());
    let plain = crate::sensitive::classify("{{plain}}", Some(&known)).unwrap();
    assert_eq!(plain.message, crate::sensitive::MARK_AS_SECRET);
    // Literal text around a reference still warns, as in Bruno.
    let text = crate::sensitive::classify("Bearer {{token}}", Some(&known)).unwrap();
    assert_eq!(text.message, crate::sensitive::USED_AS_PLAIN_TEXT);
    let literal = crate::sensitive::classify("abc123", Some(&known)).unwrap();
    assert_eq!(literal.scope, "plaintext");
    h.frames(1);
    Ok(())
}

#[test]
fn a_header_with_a_literal_token_gets_no_warning_as_in_bruno() -> Result<()> {
    // Bruno warns on auth fields only (SENSITIVE_REQUEST_PATHS), never
    // on headers.
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/x")?;
    let text =
        fs::read_to_string(&path)? + "\nheaders {\n  Authorization: Bearer literal-token\n}\n";
    fs::write(&path, text)?;
    h.frames(2);
    open_ping(&mut h, &path);
    h.click("Headers");
    h.wait_for("Authorization");
    h.frames(10);
    let triangle = glyph(Icon::AlertTriangle);
    assert!(
        !h.painted
            .iter()
            .any(|(t, r)| *t == triangle && r.left() > 240.),
        "a header warns"
    );
    Ok(())
}

#[test]
fn an_auth_field_warns_for_a_literal_but_not_for_a_dotenv_reference() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, root) = secret_app(
        dir.path(),
        "vars {\n  path: env-value\n  tok: {{process.env.tok}}\n}\n",
    )?;
    fs::write(root.join(".env"), "tok=s3cr3t-value\n")?;
    let text = fs::read_to_string(&path)?.replace("auth: none", "auth: bearer")
        + "\nauth:bearer {\n  token: {{tok}}\n}\n";
    fs::write(&path, text)?;
    h.frames(2);
    open_ping(&mut h, &path);
    h.click("Auth");
    h.frames(30);
    let triangle = glyph(Icon::AlertTriangle);
    let warned = |h: &mut Harness| {
        h.painted
            .iter()
            .any(|(t, r)| *t == triangle && r.left() > 240.)
    };
    assert!(!warned(&mut h), "a .env reference warns");
    // The secret's value is painted nowhere.
    assert!(!h.shows("s3cr3t-value"), "{:?}", h.painted_texts());
    // A literal token warns.
    let tab = h.app.c.active;
    if let Some(f) = h.app.c.tabs[tab]
        .request
        .auth
        .iter_mut()
        .find(|f| f.name == "token")
    {
        f.value = "literal".into();
    }
    h.until("the literal's warning", warned);
    Ok(())
}

// ---------------------------------------------------------------------
// The Variables sidebar in the real frame
// ---------------------------------------------------------------------

fn open_ping(h: &mut Harness, path: &Path) {
    h.click("Ping");
    h.until("the request tab", |h| {
        h.app.c.page == Page::Requests && h.app.c.tabs[h.app.c.active].path() == Some(path)
    });
}

fn open_sidebar(h: &mut Harness) {
    let toggle = h
        .ctx
        .data(|d| d.get_temp::<Rect>(Id::new("variables-toggle")))
        .expect("the Variables button was drawn");
    h.click_at(toggle.center());
    assert!(h.app.vars.panel.open);
    h.wait_for("Used in request");
}

#[test]
fn smoke_sidebar_masks_dotenv_values_by_default() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, root) = secret_app(
        dir.path(),
        "vars {\n  path: {{process.env.SECRET_PATH}}\n}\n",
    )?;
    fs::write(root.join(".env"), "SECRET_PATH=very-secret-path\n")?;
    h.app.vars.invalidate();
    h.frames(2);
    open_ping(&mut h, &path);
    open_sidebar(&mut h);
    h.wait_for("Collection Environment");
    h.wait_for("Process Env (.env)");
    h.frames(5);
    assert!(h.shows("********"), "{:?}", h.painted_texts());
    assert!(
        !h.shows("very-secret-path"),
        "a secret shows unmasked: {:?}",
        h.painted_texts()
    );
    // "All variables" masks the .env row too.
    h.click("All variables");
    h.wait_for("Process Env (.env)");
    h.frames(3);
    assert!(!h.shows("very-secret-path"), "{:?}", h.painted_texts());
    Ok(())
}

#[test]
fn smoke_sidebar_counts_the_request_and_the_tab_label_matches() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, root) = secret_app(
        dir.path(),
        "vars {\n  path: env-{{inner}}\n  inner: i\n  unused: u\n}\n",
    )?;
    fs::write(
        root.join("collection.bru"),
        "headers {\n  X-C: {{collHeader}}\n}\n\nvars:pre-request {\n  collHeader: h\n}\n",
    )?;
    h.app.vars.invalidate();
    h.frames(2);
    open_ping(&mut h, &path);
    open_sidebar(&mut h);
    // `path`, its `inner` and the collection header's variable.
    h.until("the used count", |h| h.painted_texts().contains(&"3"));
    // The used value is shown resolved.
    h.wait_for("\"env-i\"");
    assert!(!h.shows("\"u\""), "an unused variable is listed");
    Ok(())
}

#[test]
fn smoke_sidebar_edit_of_a_collection_variable_keeps_crlf() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, root) = secret_app(dir.path(), "vars {\n  other: o\n}\n")?;
    let text = "vars:pre-request {\r\n  path: coll-value\r\n}\r\n\r\ndocs {\r\n  keep\r\n}\r\n";
    fs::write(root.join("collection.bru"), text)?;
    h.app.vars.invalidate();
    h.frames(2);
    open_ping(&mut h, &path);
    open_sidebar(&mut h);
    h.wait_for("Collection Variable");
    let value = h.wait_for("\"coll-value\"");
    h.click_at(value.center());
    h.until("the value editor", |h| h.app.vars.panel.editing.is_some());
    h.key(Key::End, Modifiers::NONE);
    h.type_text("-2");
    h.frames(2);
    h.click_at(pos2(650., 700.));
    h.until("the collection file", |_| {
        fs::read_to_string(root.join("collection.bru")).is_ok_and(|t| t.contains("coll-value-2"))
    });
    assert_eq!(
        fs::read_to_string(root.join("collection.bru"))?,
        text.replace("coll-value", "coll-value-2")
    );
    Ok(())
}

#[test]
fn smoke_sidebar_escape_cancels_an_edit_without_writing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, root) = secret_app(dir.path(), "vars {\n  path: env-value\n}\n")?;
    let env = root.join("environments").join("Local.bru");
    let before = fs::read(&env)?;
    open_ping(&mut h, &path);
    open_sidebar(&mut h);
    let value = h.wait_for("\"env-value\"");
    h.click_at(value.center());
    h.until("the value editor", |h| h.app.vars.panel.editing.is_some());
    h.type_text("zzz");
    h.key(Key::Escape, Modifiers::NONE);
    h.until("the edit to end", |h| h.app.vars.panel.editing.is_none());
    h.frames(5);
    assert_eq!(fs::read(&env)?, before);
    Ok(())
}

#[test]
fn smoke_sidebar_typing_holds_global_shortcuts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = secret_app(dir.path(), "vars {\n  path: env-value\n}\n")?;
    open_ping(&mut h, &path);
    open_sidebar(&mut h);
    let value = h.wait_for("\"env-value\"");
    h.click_at(value.center());
    h.until("the value editor", |h| h.app.vars.panel.editing.is_some());
    // Ctrl/Cmd+E is Edit Environment.
    h.key(Key::E, primary());
    h.frames(2);
    assert!(h.app.c.page == Page::Requests);
    Ok(())
}

// ---------------------------------------------------------------------
// "Add to" each scope
// ---------------------------------------------------------------------

#[test]
fn add_to_each_scope_creates_or_updates_the_variable() -> Result<()> {
    use crate::varpanel::AddScope;
    let dir = tempfile::tempdir()?;
    let (mut h, path, root) = secret_app(dir.path(), "vars {\n  path: env-value\n}\n")?;
    open_ping(&mut h, &path);
    let ctx = h.ctx.clone();
    let focus = h.app.var_focus();
    // Collection: no collection.bru yet.
    assert!(!root.join("collection.bru").exists());
    h.app
        .define_variable(&ctx, &focus, "nv", "1", AddScope::Collection, None);
    h.settle_vars();
    assert_eq!(
        bruno_files::read_collection(&root)?.vars,
        vec![field("nv", "1")]
    );
    assert!(h.app.toasts.texts().contains(&"Variable \"nv\" created"));
    // The same name again updates it.
    h.app
        .define_variable(&ctx, &focus, "nv", "2", AddScope::Collection, None);
    h.settle_vars();
    let vars = bruno_files::read_collection(&root)?.vars;
    assert_eq!(vars.len(), 1);
    assert_eq!(vars[0].value, "2");
    assert!(h.app.toasts.texts().contains(&"Variable \"nv\" updated"));
    // Environment: the selected one.
    h.app
        .define_variable(&ctx, &focus, "path", "changed", AddScope::Environment, None);
    h.settle_vars();
    let env = fs::read_to_string(root.join("environments").join("Local.bru"))?;
    assert_eq!(env, "vars {\n  path: changed\n}\n");
    // Folder: a parent folder without folder.bru (the request is at the
    // root here, so there is no folder to add to).
    let folder_targets = h.app.add_context(&focus).folder;
    assert!(folder_targets.is_none());
    // Request: the tab's own vars, saved to its file.
    h.app
        .define_variable(&ctx, &focus, "rv", "r", AddScope::Request, None);
    h.settle_vars();
    h.until("the request file", |_| {
        fs::read_to_string(&path).is_ok_and(|t| t.contains("rv: r"))
    });
    // Global: none active.
    h.app
        .define_variable(&ctx, &focus, "g", "1", AddScope::Global, None);
    h.settle_vars();
    assert!(h
        .app
        .toasts
        .texts()
        .contains(&"No active global environment"));
    // Environment, with the selected file gone.
    fs::remove_file(root.join("environments").join("Local.bru"))?;
    h.app
        .define_variable(&ctx, &focus, "x", "1", AddScope::Environment, None);
    h.settle_vars();
    assert!(!root.join("environments").join("Local.bru").exists());
    Ok(())
}

#[test]
fn add_to_a_parent_folder_creates_its_settings_file() -> Result<()> {
    use crate::varpanel::AddScope;
    let dir = tempfile::tempdir()?;
    let (mut h, path, root) = secret_app(dir.path(), "vars {\n  path: env-value\n}\n")?;
    let folder = root.join("users");
    fs::create_dir_all(&folder)?;
    let moved = folder.join("ping.bru");
    fs::copy(&path, &moved)?;
    let ctx = h.ctx.clone();
    let focus = super::variables::Focus::Request(Some(moved.clone()), Box::default());
    let context = h.app.add_context(&focus);
    assert_eq!(context.folder.as_ref().map(|f| f.1), Some(false));
    h.app
        .define_variable(&ctx, &focus, "fx", "1", AddScope::Folder, None);
    h.settle_vars();
    let scope = bruno_files::read_scope(&folder.join("folder.bru"))?;
    assert_eq!(scope.vars, vec![field("fx", "1")]);
    Ok(())
}

// ---------------------------------------------------------------------
// Drag reorder
// ---------------------------------------------------------------------

#[test]
fn environment_drag_keeps_disabled_rows_secrets_and_crlf() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = root_with_collection(dir.path())?;
    let text = "vars {\r\n  a: 1\r\n  ~b: 2\r\n  c: {{process.env.C}}\r\n}\r\n\r\nvars:secret [\r\n  s1,\r\n  ~s2\r\n]\r\n";
    let file = root.join("environments").join("E.bru");
    fs::write(&file, text)?;
    let mut doc = bruno_files::EnvironmentDocument::open(&root, "E.bru")?;
    assert!(doc.move_variable(2, 0));
    doc.save()?;
    assert_eq!(
        fs::read_to_string(&file)?,
        "vars {\r\n  c: {{process.env.C}}\r\n  a: 1\r\n  ~b: 2\r\n}\r\n\r\nvars:secret [\r\n  s1,\r\n  ~s2\r\n]\r\n"
    );
    // Moving a row added in this session with saved ones.
    let mut doc = bruno_files::EnvironmentDocument::open(&root, "E.bru")?;
    doc.push(field("new", "n"));
    assert!(doc.move_variable(3, 1));
    doc.save()?;
    let doc = bruno_files::EnvironmentDocument::open(&root, "E.bru")?;
    let order: Vec<(&str, bool)> = doc
        .variables()
        .map(|f| (f.name.as_str(), f.enabled))
        .collect();
    assert_eq!(
        order,
        [("c", true), ("new", true), ("a", true), ("b", false)]
    );
    assert!(fs::read_to_string(&file)?.contains("vars:secret [\r\n  s1,\r\n  ~s2\r\n]"));
    assert!(!fs::read_to_string(&file)?
        .replace("\r\n", "")
        .contains('\n'));
    Ok(())
}

#[test]
fn yaml_environment_drag_keeps_each_rows_keys() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = root_with_collection(dir.path())?;
    let text = "name: E\nvariables:\n  - name: a\n    value: \"1\"\n    enabled: false\n  - name: s\n    secret: true\n  - name: b\n    value: two\n";
    fs::write(root.join("environments").join("E.yml"), text)?;
    let mut doc = bruno_files::EnvironmentDocument::open(&root, "E.yml")?;
    let before: Vec<Field> = doc.variables().cloned().collect();
    let last = before.len() - 1;
    assert!(doc.move_variable(last, 0));
    doc.save()?;
    let doc = bruno_files::EnvironmentDocument::open(&root, "E.yml")?;
    let after: Vec<Field> = doc.variables().cloned().collect();
    assert_eq!(after[0], before[last]);
    assert_eq!(&after[1..], &before[..last]);
    let saved = fs::read_to_string(root.join("environments").join("E.yml"))?;
    assert!(saved.contains("  - name: s\n    secret: true\n"), "{saved}");
    Ok(())
}

#[test]
fn smoke_environment_rows_drag_by_the_handle() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _, root) = secret_app(
        dir.path(),
        "vars {\r\n  path: env-value\r\n  ~second: 2\r\n  third: 3\r\n}\r\n",
    )?;
    h.app.c.page = Page::Overview;
    h.app.c.collection_section = collection::Section::Environments;
    h.app.c.viewed_environment = Some("Local.bru".into());
    h.frames(3);
    let third = h.wait_for("third");
    let first = h.wait_for("path");
    // The grip sits at the row's left edge: find it by its grab cursor,
    // left of the name cell. Missing it fails the test.
    let y = third.center().y;
    let mut grip = None;
    let mut x = third.left() - 4.;
    while x > 0. && grip.is_none() {
        h.hover(pos2(x, y));
        h.frames(1);
        if h.cursor == egui::CursorIcon::Grab {
            grip = Some(pos2(x, y));
        }
        x -= 2.;
    }
    let from = grip.expect("the row's drag handle");
    h.drag(from, pos2(from.x, first.top() + 2.));
    h.frames(2);
    let names: Vec<String> = h
        .app
        .c
        .env_editor
        .doc
        .as_ref()
        .map(|d| d.variables().map(|f| f.name.clone()).collect())
        .unwrap_or_default();
    assert_eq!(names, ["third", "path", "second"], "{names:?}");
    assert!(h.app.c.env_editor.dirty());
    // The file is untouched until Save; Save writes the whole rows in the
    // new order.
    let file = root.join("environments").join("Local.bru");
    assert_eq!(
        fs::read_to_string(&file)?,
        "vars {\r\n  path: env-value\r\n  ~second: 2\r\n  third: 3\r\n}\r\n"
    );
    h.click("Save");
    h.until("the saved order", |_| {
        fs::read_to_string(&file).is_ok_and(|t| {
            t == "vars {\r\n  third: 3\r\n  path: env-value\r\n  ~second: 2\r\n}\r\n"
        })
    });
    Ok(())
}

// ---------------------------------------------------------------------
// System Proxy
// ---------------------------------------------------------------------

#[test]
fn system_proxy_environment_reads_like_bruno() {
    use crate::network::system_proxy::*;
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (*v).to_owned())
        }
    };
    // Lowercase first, uppercase next, then all_proxy.
    let p = from_environment(env(&[
        ("HTTP_PROXY", "upper:1"),
        ("http_proxy", "lower:2"),
        ("ALL_PROXY", "socks5://all:3"),
    ]));
    assert_eq!(p.http_proxy.as_deref(), Some("http://lower:2"));
    assert_eq!(p.https_proxy.as_deref(), Some("socks5://all:3"));
    assert_eq!(p.source, "environment");
    // An empty lowercase value falls through to the uppercase one (JS ||).
    let p = from_environment(env(&[("https_proxy", ""), ("HTTPS_PROXY", "HTTPS://h:4")]));
    assert_eq!(p.https_proxy.as_deref(), Some("HTTPS://h:4"));
    assert_eq!(p.http_proxy, None);
    // no_proxy lists: `;`, `,` and white space, joined with commas.
    let p = from_environment(env(&[("no_proxy", " localhost; 127.0.0.1 ,,.corp\t*.x ")]));
    assert_eq!(p.no_proxy.as_deref(), Some("localhost,127.0.0.1,.corp,*.x"));
    let p = from_environment(env(&[("no_proxy", " ;, "), ("NO_PROXY", "never")]));
    assert_eq!(
        p.no_proxy, None,
        "JS takes the truthy blank value and finds nothing"
    );
    let p = from_environment(env(&[("NO_PROXY", "a,b")]));
    assert_eq!(p.no_proxy.as_deref(), Some("a,b"));
    // Nothing set.
    assert_eq!(
        from_environment(|_| None),
        SystemProxy {
            source: "environment".into(),
            ..Default::default()
        }
    );
    // Scheme detection as /^[a-z][a-z0-9+.-]*:\/\//i.
    assert_eq!(normalize_proxy_url("proxy:8080"), "http://proxy:8080");
    assert_eq!(normalize_proxy_url("[::1]:8080"), "http://[::1]:8080");
    assert_eq!(normalize_proxy_url("socks5h://p:1"), "socks5h://p:1");
    assert_eq!(normalize_proxy_url("1http://p"), "http://1http://p");
    assert_eq!(normalize_proxy_url(""), "");
    // The environment wins, the system fills in, the source says both.
    let merged = merge(
        from_environment(env(&[("http_proxy", "e:1")])),
        Some(SystemProxy {
            http_proxy: Some("http://s:1".into()),
            https_proxy: Some("http://s:2".into()),
            no_proxy: Some("sys".into()),
            pac_url: Some("http://pac".into()),
            source: "windows-system".into(),
        }),
    );
    assert_eq!(merged.http_proxy.as_deref(), Some("http://e:1"));
    assert_eq!(merged.https_proxy.as_deref(), Some("http://s:2"));
    assert_eq!(merged.no_proxy.as_deref(), Some("sys"));
    assert_eq!(merged.pac_url.as_deref(), Some("http://pac"));
    assert_eq!(merged.source, "windows-system + environment");
    // `formatProxyTimestamp`: midnight and noon.
    assert_eq!(format_at(0, 0), "01 Jan 1970, 12:00 AM");
    assert_eq!(
        format_at(12 * 3_600_000 + 5 * 60_000, 0),
        "01 Jan 1970, 12:05 PM"
    );
    assert_eq!(format_at(0, 9 * 3600), "01 Jan 1970, 09:00 AM");
}

// ---------------------------------------------------------------------
// PAC Refetch
// ---------------------------------------------------------------------

#[tokio::test]
async fn pac_refetch_downloads_the_script_again() -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let pac = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let origin = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let pac_url = format!("http://{}/proxy.pac", pac.local_addr()?);
    let origin_url = format!("http://{}/x", origin.local_addr()?);
    let downloads = Arc::new(AtomicUsize::new(0));
    let count = downloads.clone();
    async fn answer(mut socket: tokio::net::TcpStream, body: &'static str) {
        let mut reader = BufReader::new(&mut socket);
        let mut line = String::new();
        while reader.read_line(&mut line).await.unwrap_or(0) > 0 && !line.ends_with("\r\n\r\n") {}
        let _ = socket
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await;
    }
    tokio::spawn(async move {
        while let Ok((socket, _)) = pac.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(answer(
                socket,
                "function FindProxyForURL(url, host) { return \"DIRECT\"; }",
            ));
        }
    });
    tokio::spawn(async move {
        while let Ok((socket, _)) = origin.accept().await {
            tokio::spawn(answer(socket, "ok"));
        }
    });
    let client = bruno_http::Client::with_network(bruno_http::Network {
        proxy: bruno_http::Proxy::pac(&pac_url)?,
        ..Default::default()
    })?;
    let request = || bruno_http::Request {
        url: origin_url.clone(),
        timeout: std::time::Duration::from_secs(5),
        ..Default::default()
    };
    client.execute(request()).await?;
    client.execute(request()).await?;
    assert_eq!(downloads.load(Ordering::SeqCst), 1, "the script is cached");
    assert!(client.clear_pac_cache());
    client.execute(request()).await?;
    assert_eq!(
        downloads.load(Ordering::SeqCst),
        2,
        "Refetch downloads again"
    );
    // A client for another HTTP version shares the session's cache.
    let other = client.with_http_version(bruno_http::HttpVersion::Http1)?;
    assert!(other.clear_pac_cache());
    client.execute(request()).await?;
    assert_eq!(downloads.load(Ordering::SeqCst), 3);
    Ok(())
}

// ---------------------------------------------------------------------
// JavaScript Sandbox
// ---------------------------------------------------------------------

#[test]
fn smoke_sandbox_choice_never_touches_the_collection_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/x")?;
    let root = path.parent().unwrap().to_path_buf();
    let bruno = fs::read(root.join("bruno.json"))?;
    let shield = h.wait_for(&glyph(Icon::ShieldCheck));
    h.click_at(shield.center());
    h.wait_for("JavaScript Sandbox");
    h.click("Collection modules");
    h.until("the sandbox choice", |h| h.app.c.selection.modules);
    // Clicking again turns it off.
    h.frames(2);
    if !h.shows("Collection modules") {
        let shield = h.wait_for(&glyph(Icon::ShieldOff));
        h.click_at(shield.center());
    }
    h.click("Collection modules");
    h.until("the choice off", |h| !h.app.c.selection.modules);
    assert!(!h.app.prefs.selections[&root].modules);
    assert_eq!(fs::read(root.join("bruno.json"))?, bruno);
    assert!(!root.join("opencollection.yml").exists());
    Ok(())
}

// ---------------------------------------------------------------------
// Popovers hold the global shortcuts
// ---------------------------------------------------------------------

#[test]
fn smoke_secret_form_holds_global_shortcuts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/x")?;
    let text = fs::read_to_string(&path)?.replace("auth: none", "auth: bearer")
        + "\nauth:bearer {\n  token: abc\n}\n";
    fs::write(&path, text)?;
    h.app.c.selection.environment = Some("Local.bru".into());
    h.frames(2);
    open_ping(&mut h, &path);
    h.click("Auth");
    let triangle = glyph(Icon::AlertTriangle);
    h.until("the field's warning", |h| {
        h.painted
            .iter()
            .any(|(t, r)| *t == triangle && r.left() > 240.)
    });
    h.frames(30);
    let at = h
        .painted
        .iter()
        .find(|(t, r)| *t == triangle && r.left() > 240.)
        .map(|(_, r)| *r)
        .unwrap();
    h.click_at(at.center());
    h.click("Save as secret variable");
    h.wait_for("Save as a secret variable");
    // Ctrl/Cmd+E (Edit Environment) while the form is up.
    h.key(Key::E, primary());
    h.frames(2);
    assert!(
        h.app.c.page == Page::Requests,
        "the shortcut acted behind the form"
    );
    // Ctrl/Cmd+N (New Request) neither.
    let tabs = h.app.c.tabs.len();
    h.key(Key::N, primary());
    h.frames(2);
    assert_eq!(h.app.c.tabs.len(), tabs);
    Ok(())
}

#[test]
fn smoke_hover_card_editor_holds_global_shortcuts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/{{path}}")?;
    h.app.c.selection.environment = Some("Local.bru".into());
    h.frames(2);
    open_ping(&mut h, &path);
    h.until("the variables", |h| {
        h.app.known.1.find("path") != crate::codeedit::Found::Missing
    });
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    let at = h.wait_for(&url);
    h.hover(pos2(at.right() - 12., at.center().y));
    h.frames(2);
    let value = h.wait_for("env-value");
    h.click_at(value.center());
    h.until("the card's editor", |h| {
        h.ctx.memory(|m| m.focused().is_some())
    });
    h.key(Key::E, primary());
    h.frames(2);
    assert!(
        h.app.c.page == Page::Requests,
        "the shortcut acted behind the card"
    );
    // Escape cancels without writing.
    let env = path
        .parent()
        .unwrap()
        .join("environments")
        .join("Local.bru");
    let before = fs::read(&env)?;
    h.type_text("zz");
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(3);
    assert_eq!(fs::read(&env)?, before);
    Ok(())
}

#[test]
fn smoke_hover_card_add_to_an_existing_name_updates_it() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/{{dup}}")?;
    let root = path.parent().unwrap().to_path_buf();
    // `dup` exists as a disabled collection variable only, so the card
    // calls it undefined.
    fs::write(
        root.join("collection.bru"),
        "vars:pre-request {\n  ~dup: old\n}\n",
    )?;
    h.frames(2);
    open_ping(&mut h, &path);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    let at = h.wait_for(&url);
    h.hover(pos2(at.right() - 12., at.center().y));
    h.frames(2);
    let toggle = h.wait_for("Add to  Request Variable");
    h.click_at(toggle.center());
    h.click("Collection Variable");
    h.wait_for("Add to  Collection Variable");
    h.until("the card's editor", |h| {
        h.ctx.memory(|m| m.focused().is_some())
    });
    h.type_text("new");
    h.key(Key::Enter, Modifiers::NONE);
    let file = root.join("collection.bru");
    h.until("the collection file", |_| {
        fs::read_to_string(&file).is_ok_and(|t| t.contains("  dup: new"))
    });
    let text = fs::read_to_string(&file)?;
    assert!(text.contains("  ~dup: old\n"), "{text}");
    Ok(())
}

// ---------------------------------------------------------------------
// Header autocomplete
// ---------------------------------------------------------------------

#[test]
fn smoke_header_hints_leave_enter_alone_after_focus_moves() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _path, _) = opened(dir.path(), "/x")?;
    h.app.c.page = Page::Overview;
    h.app.c.collection_section = collection::Section::Headers;
    let name = h.wait_for("Name");
    let cell = h
        .painted
        .iter()
        .filter(|(t, r)| t == "Name" && r.top() > name.bottom())
        .map(|(_, r)| *r)
        .next()
        .unwrap_or(name);
    h.click_at(cell.center());
    h.type_text("content-t");
    h.wait_for("Content-Type");
    // Focus moves away; the list closes and Enter completes nothing.
    h.click_at(pos2(700., 760.));
    h.frames(2);
    h.key(Key::Enter, Modifiers::NONE);
    h.key(Key::Tab, Modifiers::NONE);
    h.frames(3);
    let names: Vec<String> = h
        .app
        .c
        .settings
        .scope()
        .map(|s| s.headers.iter().map(|f| f.name.clone()).collect())
        .unwrap_or_default();
    assert_eq!(names, ["content-t"], "{names:?}");
    assert!(!h.shows("Content-Type"), "{:?}", h.painted_texts());
    Ok(())
}

#[test]
fn header_words_are_not_offered_in_the_url_or_body() {
    use crate::codeedit::words::*;
    // The URL bar and body have no word list: `word_at` alone finds a
    // word, but hints come only from a field's own list.
    assert!(hints(&[], "content-t").is_empty());
    // A value field offers MIME types, never header names.
    assert!(!hints(MIME_TYPES, "content")
        .iter()
        .any(|h| h == "Content-Type"));
    // Bruno's WORD_PATTERN stops at a colon and a space.
    let c = word_at("Accept: appl", 12).unwrap();
    assert_eq!(c.word, "appl");
}
