//! QA B5: Folder Settings files compared with Bruno's writers
//! (bruno-lang jsonToCollectionBru for folder.bru, bruno-filestore
//! stringifyFolder for folder.yml).
use bruno_files::{Field, FolderSettings};
use std::fs;
use tempfile::tempdir;

fn field(name: &str, value: &str, enabled: bool) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        enabled,
        ..Field::default()
    }
}

/// What jsonToCollectionBru writes for a folder with every setting.
const JS_FULL_BRU: &str = "meta {
  name: Users
  seq: 2
  tags: [
    smoke
    v2
  ]
}

headers {
  X-Folder: {{token}}
  ~X-Off: 1
}

auth {
  mode: bearer
}

auth:bearer {
  token: {{secret}}
}

vars:pre-request {
  base: https://example.org
}

vars:post-response {
  id: res.body.id
}

script:pre-request {
  bru.setVar('a', 1);
}

script:post-response {
  // after
}

tests {
  test('ok', () => {});
}

docs {
  # Users
  
  Folder docs
}
";

fn fill(edit: &mut FolderSettings) {
    let scope = edit.scope_mut();
    scope.headers = vec![
        field("X-Folder", "{{token}}", true),
        field("X-Off", "1", false),
    ];
    scope.vars = vec![field("base", "https://example.org", true)];
    scope.post_vars = vec![field("id", "res.body.id", true)];
    scope.pre_script = "bru.setVar('a', 1);".into();
    scope.post_script = "// after".into();
    scope.tests = "test('ok', () => {});".into();
    scope.docs = "# Users\n\nFolder docs".into();
    scope.auth_type = "bearer".into();
    scope.auth = vec![field("token", "{{secret}}", true)];
    *edit.tags_mut() = vec!["smoke".into(), "v2".into()];
}

#[test]
fn full_bru_edit_reads_back_like_bruno() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("folder.bru");
    fs::write(
        &path,
        "meta {\n  name: Users\n  seq: 2\n}\n\nauth {\n  mode: inherit\n}\n",
    )
    .unwrap();
    let mut edit = FolderSettings::open(dir.path(), ("folder.bru", String::new())).unwrap();
    fill(&mut edit);
    edit.save().unwrap();
    // A file Bruno wrote reads as the same settings.
    let js = tempdir().unwrap();
    fs::write(js.path().join("folder.bru"), JS_FULL_BRU).unwrap();
    let bruno = FolderSettings::open(js.path(), ("folder.bru", String::new())).unwrap();
    assert_eq!(bruno.scope(), edit.scope());
    assert_eq!(bruno.tags(), edit.tags());
}

/// A folder.bru created by Bruno and then given every setting is written
/// in jsonToCollectionBru's block order (meta, headers, auth, auth:mode,
/// vars, scripts, tests, docs), so a later save in Bruno changes nothing.
#[test]
fn full_bru_edit_is_byte_compatible_with_bruno() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("folder.bru");
    fs::write(
        &path,
        "meta {\n  name: Users\n  seq: 2\n}\n\nauth {\n  mode: inherit\n}\n",
    )
    .unwrap();
    let mut edit = FolderSettings::open(dir.path(), ("folder.bru", String::new())).unwrap();
    fill(&mut edit);
    edit.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), JS_FULL_BRU);
}

/// What stringifyFolder writes for the same folder.
const JS_FULL_YML: &str = "info:
  name: Users
  type: folder
  seq: 2
  tags:
    - smoke
    - v2
request:
  headers:
    - name: X-Folder
      value: \"{{token}}\"
    - name: X-Off
      value: \"1\"
      disabled: true
  auth:
    type: bearer
    token: \"{{secret}}\"
  variables:
    - name: base
      value: https://example.org
  actions:
    - type: set-variable
      phase: after-response
      selector:
        expression: res.body.id
        method: jsonq
      variable:
        name: id
        scope: runtime
  scripts:
    - type: before-request
      code: bru.setVar('a', 1);
    - type: after-response
      code: // after
    - type: tests
      code: test('ok', () => {});
docs:
  content: |-
    # Users

    Folder docs
  type: text/markdown
";

#[test]
fn bruno_folder_yml_reads_as_the_same_settings() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("folder.yml"), JS_FULL_YML).unwrap();
    let bruno = FolderSettings::open(dir.path(), ("folder.yml", String::new())).unwrap();
    let other = tempdir().unwrap();
    fs::write(
        other.path().join("folder.yml"),
        "info:\n  name: Users\n  type: folder\n  seq: 2\n",
    )
    .unwrap();
    let mut edit = FolderSettings::open(other.path(), ("folder.yml", String::new())).unwrap();
    fill(&mut edit);
    assert_eq!(bruno.scope(), edit.scope());
    assert_eq!(bruno.tags(), edit.tags());
    edit.save().unwrap();
    let text = fs::read_to_string(other.path().join("folder.yml")).unwrap();
    let doc: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).unwrap();
    let js: serde_yaml_ng::Value = serde_yaml_ng::from_str(JS_FULL_YML).unwrap();
    // Same OpenCollection nodes as Bruno writes.
    assert_eq!(doc["info"], js["info"], "{text}");
    assert_eq!(
        doc["request"]["headers"], js["request"]["headers"],
        "{text}"
    );
    assert_eq!(doc["request"]["auth"], js["request"]["auth"], "{text}");
    assert_eq!(
        doc["request"]["variables"], js["request"]["variables"],
        "{text}"
    );
    assert_eq!(
        doc["request"]["scripts"], js["request"]["scripts"],
        "{text}"
    );
    assert_eq!(doc["docs"], js["docs"], "{text}");
    assert_eq!(
        doc["request"]["actions"][0]["variable"]["name"],
        js["request"]["actions"][0]["variable"]["name"]
    );
}

/// Unrelated blocks, sequence numbers and an unknown block survive every
/// settings edit, including a full clear.
#[test]
fn clearing_everything_keeps_meta_and_unknown_blocks() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("folder.bru");
    fs::write(
        &path,
        JS_FULL_BRU.replace("docs {", "settings {\n  encodeUrl: false\n}\n\ndocs {"),
    )
    .unwrap();
    let mut edit = FolderSettings::open(dir.path(), ("folder.bru", String::new())).unwrap();
    assert_eq!(edit.tags(), ["smoke", "v2"]);
    let scope = edit.scope_mut();
    scope.headers.clear();
    scope.vars.clear();
    scope.post_vars.clear();
    scope.pre_script.clear();
    scope.post_script.clear();
    scope.tests.clear();
    scope.docs.clear();
    scope.auth_type = "inherit".into();
    scope.auth.clear();
    edit.tags_mut().clear();
    edit.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.starts_with("meta {\n  name: Users\n  seq: 2\n}"),
        "{text}"
    );
    assert!(text.contains("settings {\n  encodeUrl: false\n}"), "{text}");
    for gone in ["auth:bearer", "tags", "smoke", "X-Folder", "res.body.id"] {
        assert!(!text.contains(gone), "{gone} in {text}");
    }
    let reread = FolderSettings::open(dir.path(), ("folder.bru", String::new())).unwrap();
    assert_eq!(reread.scope(), edit.scope());
    assert!(reread.tags().is_empty());
}

/// jsonToCollectionBru writes a block only when it has content; clearing
/// a folder's settings natively leaves `headers {}`, `tests {}` and the
/// like behind (and a double blank line).
#[test]
fn clearing_everything_drops_empty_blocks_like_bruno() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("folder.bru");
    fs::write(&path, JS_FULL_BRU).unwrap();
    let mut edit = FolderSettings::open(dir.path(), ("folder.bru", String::new())).unwrap();
    let scope = edit.scope_mut();
    scope.headers.clear();
    scope.vars.clear();
    scope.post_vars.clear();
    scope.pre_script.clear();
    scope.post_script.clear();
    scope.tests.clear();
    scope.docs.clear();
    scope.auth_type = "inherit".into();
    scope.auth.clear();
    edit.tags_mut().clear();
    edit.save().unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "meta {\n  name: Users\n  seq: 2\n}\n\nauth {\n  mode: inherit\n}\n"
    );
}

/// Header and variable values with colons, braces and leading spaces, and
/// multi-line scripts, survive the round trip.
#[test]
fn tricky_values_round_trip_in_both_formats() {
    for (name, seed) in [
        ("folder.bru", "meta {\n  name: F\n}\n"),
        ("folder.yml", "info:\n  name: F\n  type: folder\n"),
    ] {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join(name), seed).unwrap();
        let mut edit = FolderSettings::open(dir.path(), (name, String::new())).unwrap();
        let scope = edit.scope_mut();
        scope.headers = vec![
            field("Authorization", "Bearer a:b:c", true),
            field("X-Json", "{\"a\": [1, 2]}", true),
            field("X-Url", "https://x.org:8443/p?q=1#f", false),
        ];
        scope.vars = vec![field("t", "12:30", true), field("e", "", true)];
        scope.pre_script = "const a = 1;\n\n  // indented\nif (a) {\n  b();\n}".into();
        scope.docs = "line: one\n\n- two".into();
        edit.tags_mut().push("smoke-1_a".into());
        edit.save().unwrap();
        let reread = FolderSettings::open(dir.path(), (name, String::new())).unwrap();
        assert_eq!(reread.scope(), edit.scope(), "{name}");
        assert_eq!(reread.tags(), edit.tags(), "{name}");
    }
}

#[test]
fn broken_folder_files_are_errors() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("folder.bru"), b"meta {\n  name: \xff\n}\n").unwrap();
    assert!(FolderSettings::open(dir.path(), ("folder.bru", String::new())).is_err());
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("folder.yml"), "info: [unclosed\n").unwrap();
    assert!(FolderSettings::open(dir.path(), ("folder.yml", String::new())).is_err());
    let dir = tempdir().unwrap();
    assert!(FolderSettings::open(dir.path(), ("../folder.bru", String::new())).is_err());
    assert!(FolderSettings::open(dir.path(), ("request.bru", String::new())).is_err());
}
