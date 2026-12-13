use bruno_files::{read_collection, CollectionAuth, CollectionSettings, Error, Field, Scope};
use std::fs;
use tempfile::tempdir;

fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        ..Field::default()
    }
}

fn populate(scope: &mut Scope) {
    scope.vars.push(field("base", "https://example.org"));
    scope.headers.push(field("X-Base", "{{base}}"));
    scope.pre_script = "if (true) {\n  // before\n}".into();
    scope.post_script = "// after".into();
    scope.tests = "// verify".into();
    scope.docs = "# Overview\n\nExample".into();
}

#[test]
fn create_only_on_edit_and_repeat_saves_in_all_formats() {
    for name in [
        "collection.bru",
        "opencollection.yml",
        "opencollection.yaml",
    ] {
        let dir = tempdir().unwrap();
        let path = dir.path().join(name);
        if name != "collection.bru" {
            fs::write(&path, "info: {name: Example} # original").unwrap();
        }
        let mut edit = CollectionSettings::open(dir.path()).unwrap();
        let empty = edit.scope().clone();
        edit.save().unwrap();
        assert_eq!(path.exists(), name != "collection.bru");
        assert!(!edit.is_dirty());
        populate(edit.scope_mut());
        edit.scope_mut()
            .post_vars
            .push(field("saved", "res.body.name"));
        assert!(edit.is_dirty());
        edit.save().unwrap();
        assert!(!edit.is_dirty());
        assert_eq!(&read_collection(dir.path()).unwrap(), edit.scope());
        let mut edit = CollectionSettings::open(dir.path()).unwrap();
        edit.scope_mut().vars[0].enabled = false;
        edit.scope_mut().post_vars[0].enabled = false;
        edit.scope_mut().post_vars[0].value = "res.status".into();
        edit.scope_mut().headers[0].value = "updated".into();
        edit.save().unwrap();
        assert_eq!(&read_collection(dir.path()).unwrap(), edit.scope());
        *edit.scope_mut() = empty.clone();
        edit.save().unwrap();
        assert_eq!(read_collection(dir.path()).unwrap(), empty);
        if name != "collection.bru" {
            assert!(fs::read_to_string(path)
                .unwrap()
                .starts_with("info: {name: Example} # original"));
        }
    }
}

#[test]
fn bru_retains_unrelated_blocks_comments_and_annotations() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("collection.bru");
    let text = "\u{feff}meta {\n  name: Example\n}\n\
        # auth\nauth {\n  mode: bearer\n}\nauth:bearer {\n  token: {{token}}\n}\n\
        headers {\n  // keep\n  @custom(42)\n  X-Trace: old\n}\n\
        vars:pre-request {\n  @description('''origin''')\n  ~url: old\n}\n\
        vars:post-response {\n  url: untouched\n}\n\
        docs {\n  Old\n}\nfuture {\n  k: v\n}\n";
    let text = text.replace('\n', "\r\n");
    fs::write(&path, &text).unwrap();
    let mut edit = CollectionSettings::open(dir.path()).unwrap();
    let scope = edit.scope_mut();
    assert_eq!(scope.vars[0].description, "origin");
    scope.headers[0].value = "new".into();
    scope.vars[0].enabled = true;
    scope.docs = "New".into();
    edit.save().unwrap();
    let expected = text
        .replace("X-Trace: old", "X-Trace: new")
        .replace("~url", "url")
        .replace("Old", "New");
    assert_eq!(fs::read_to_string(path).unwrap(), expected);
}

#[test]
fn yaml_preserves_auth_unknown_scripts_extensions_and_rich_docs() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("opencollection.yaml");
    let text = r#"opencollection: '1.0.0'
info: {name: Sample}
request:
  auth: {type: bearer, token: '{{token}}'} # keep
  headers:
    - {name: X, value: old, custom: 42} # header
  scripts:
    - type: grpc:before-call-start
      code: untouched
    - type: before-request
      code: |- # keep code
        old
      custom: true
docs:
  content: old # docs
  type: text/markdown
  extra: keep
bundled: false
extensions: {vendor: true}
"#;
    let text = format!("\u{feff}{}", text.replace('\n', "\r\n"));
    fs::write(&path, &text).unwrap();
    let mut edit = CollectionSettings::open(dir.path()).unwrap();
    let scope = edit.scope_mut();
    scope.headers[0].enabled = false;
    populate(scope);
    edit.save().unwrap();
    assert_eq!(edit.scope(), &read_collection(dir.path()).unwrap());
    let saved = fs::read_to_string(path).unwrap();
    assert!(saved.starts_with(&text[..text.find("  headers:").unwrap()]));
    assert!(!saved.replace("\r\n", "").contains('\n'));
    for keep in [
        "custom: 42",
        "# header",
        "grpc:before-call-start\r\n      code: untouched",
        "# keep code",
        "custom: true",
        "# docs",
        "type: text/markdown",
        "extra: keep",
        "bundled: false",
        "extensions: {vendor: true}",
    ] {
        assert!(saved.contains(keep), "{keep}");
    }
}

#[test]
fn yaml_typed_values_and_scalar_docs_keep_their_shape() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("opencollection.yml");
    let text = concat!(
        include_str!("fixtures/opencollection.yml"),
        "docs: old # overview\n"
    );
    fs::write(&path, text).unwrap();
    let mut edit = CollectionSettings::open(dir.path()).unwrap();
    edit.scope_mut().vars[1].value = "200".into();
    edit.scope_mut().docs = "new".into();
    edit.save().unwrap();
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        text.replace("100", "200").replace("old", "\"new\"")
    );
}

#[test]
fn stale_creation_replacement_removal_and_format_conflicts() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let path = root.join("collection.bru");
    let mut edit = CollectionSettings::open(root).unwrap();
    edit.scope_mut().docs = "draft".into();
    let mut auth = CollectionAuth::open(root).unwrap();
    auth.request_mut().auth_type = "bearer".into();
    auth.request_mut().auth.push(field("token", "{{token}}"));
    auth.save().unwrap();
    assert!(matches!(edit.save(), Err(Error::Stale)));
    let mut edit = CollectionSettings::open(root).unwrap();
    fs::write(&path, "# external").unwrap();
    assert!(matches!(edit.save(), Err(Error::Stale)));
    edit.scope_mut().docs = "draft".into();
    assert!(matches!(edit.save(), Err(Error::Stale)));
    assert!(edit.is_dirty());
    assert_eq!(fs::read_to_string(&path).unwrap(), "# external");
    fs::remove_file(&path).unwrap();
    assert!(matches!(edit.save(), Err(Error::Stale)));
    fs::write(root.join("opencollection.yml"), "info: {}").unwrap();
    assert!(matches!(edit.save(), Err(Error::Stale)));
    fs::write(path, "").unwrap();
    assert!(matches!(
        CollectionSettings::open(root),
        Err(Error::Unsupported(_))
    ));
}

#[test]
fn unsafe_edits_keep_disk_and_draft_intact() {
    for (name, text) in [
        ("collection.bru", "headers {\n  @custom(42)\n  X: old\n}\n"),
        (
            "opencollection.yml",
            "request:\n  headers: [{name: X, value: old, custom: 42}]\n",
        ),
    ] {
        let dir = tempdir().unwrap();
        let path = dir.path().join(name);
        fs::write(&path, text).unwrap();
        let mut edit = CollectionSettings::open(dir.path()).unwrap();
        let original = edit.scope().clone();
        edit.scope_mut().auth_type = "basic".into();
        assert!(matches!(edit.save(), Err(Error::Unsupported(_))));
        *edit.scope_mut() = original;
        edit.scope_mut().headers.clear();
        assert!(matches!(edit.save(), Err(Error::Unsupported(_))));
        assert!(edit.is_dirty());
        assert_eq!(fs::read_to_string(path).unwrap(), text);
    }
}

#[test]
fn initialize_empty_and_comment_only_yaml_in_place() {
    for text in ["", "# collection\r\n# first edit"] {
        let dir = tempdir().unwrap();
        let path = dir.path().join("opencollection.yml");
        fs::write(&path, text).unwrap();
        let mut edit = CollectionSettings::open(dir.path()).unwrap();
        populate(edit.scope_mut());
        edit.scope_mut().vars[0].description = "service URL".into();
        edit.save().unwrap();
        assert!(fs::read_to_string(&path).unwrap().starts_with(text));
        assert_eq!(&read_collection(dir.path()).unwrap(), edit.scope());
    }
}

#[test]
fn edit_request_response_variable_preserves_other_actions_and_nested_metadata() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("ping.yaml");
    fs::write(
        &path,
        r#"info:
  name: Demo
  type: http
http:
  method: GET
  url: https://example.org
runtime:
  actions:
    - type: custom
      phase: before-request
    - type: set-variable
      phase: after-response
      selector:
        method: jsonq
        expression: res.status
        extra: preserve
      variable:
        scope: runtime
        name: code
"#,
    )
    .unwrap();
    let mut doc = bruno_files::Document::open(&path).unwrap();
    assert_eq!(doc.request.post_vars.len(), 1);
    doc.request.post_vars[0].value = "res.body.code".into();
    doc.request.post_vars.push(field("second", "res.status"));
    doc.save().unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("type: custom"));
    assert!(saved.contains("extra: preserve"));
    let mut doc = bruno_files::Document::open(&path).unwrap();
    doc.request.post_vars.remove(0);
    assert!(matches!(doc.save(), Err(Error::Unsupported(_))));
    assert_eq!(fs::read_to_string(&path).unwrap(), saved);
}
