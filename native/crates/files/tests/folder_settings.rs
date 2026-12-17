use bruno_files::{read_inheritance, read_scope, Field, FolderSettings};
use std::fs;
use tempfile::tempdir;

fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        ..Field::default()
    }
}

const BRU_SEED: &str = "meta {\n  name: Users\n}\n\nauth {\n  mode: inherit\n}\n";
const YML_SEED: &str = "info:\n  name: Users\n  type: folder\n\nrequest:\n  auth: inherit\n";

fn edit_everything(edit: &mut FolderSettings) {
    let scope = edit.scope_mut();
    scope.headers.push(field("X-Folder", "{{token}}"));
    scope.vars.push(field("base", "https://example.org"));
    scope.post_vars.push(field("id", "res.body.id"));
    scope.pre_script = "bru.setVar('a', 1);".into();
    scope.post_script = "// after".into();
    scope.tests = "test('ok', () => {});".into();
    scope.docs = "# Users\n\nFolder docs".into();
    scope.auth_type = "bearer".into();
    scope.auth = vec![field("token", "{{secret}}")];
    edit.tags_mut().push("smoke".into());
    edit.tags_mut().push("v2".into());
}

#[test]
fn bru_round_trip_keeps_meta_and_unrelated_blocks() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("folder.bru");
    let original = "meta {\n  name: Users\n  seq: 3\n}\n\nauth {\n  mode: inherit\n}\n\nsettings {\n  encodeUrl: true\n}\n";
    fs::write(&path, original).unwrap();
    let mut edit = FolderSettings::open(dir.path(), ("folder.bru", String::new())).unwrap();
    assert!(edit.exists());
    assert_eq!(edit.scope().auth_type, "inherit");
    assert!(edit.tags().is_empty());
    edit_everything(&mut edit);
    edit.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("meta {\n  name: Users\n  seq: 3\n"));
    assert!(text.contains("settings {\n  encodeUrl: true\n}"));
    assert!(text.contains("  tags: [\n    smoke\n    v2\n  ]\n"));
    assert!(text.contains("auth:bearer {\n  token: {{secret}}\n}"));
    let reread = FolderSettings::open(dir.path(), ("folder.bru", String::new())).unwrap();
    assert_eq!(reread.scope(), edit.scope());
    assert_eq!(reread.tags(), ["smoke", "v2"]);
    assert_eq!(&read_scope(&path).unwrap(), edit.scope());

    // Back to Inherit drops the credentials; removing every tag drops the list.
    let mut edit = reread;
    edit.scope_mut().auth_type = "inherit".into();
    edit.scope_mut().auth.clear();
    edit.tags_mut().clear();
    edit.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("auth:bearer"));
    assert!(!text.contains("tags"));
    assert!(text.contains("mode: inherit"));
    assert!(text.contains("seq: 3"));
    assert!(text.contains("docs {"));
}

#[test]
fn yml_round_trip_keeps_info_comments_and_unknown_keys() {
    for name in ["folder.yml", "folder.yaml"] {
        let dir = tempdir().unwrap();
        let path = dir.path().join(name);
        let original = "# folder comment\ninfo:\n  name: Users\n  type: folder\n  seq: 2\n\nrequest:\n  auth: inherit\n\nextensions:\n  custom: kept # trailing\n";
        fs::write(&path, original).unwrap();
        let mut edit = FolderSettings::open(dir.path(), ("folder.yml", String::new())).unwrap();
        assert_eq!(edit.scope().auth_type, "inherit");
        edit_everything(&mut edit);
        edit.save().unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.starts_with("# folder comment\ninfo:\n  name: Users\n  type: folder\n  seq: 2\n")
        );
        assert!(text.contains("custom: kept # trailing"));
        let reread = FolderSettings::open(dir.path(), ("folder.yml", String::new())).unwrap();
        assert_eq!(reread.scope(), edit.scope());
        assert_eq!(reread.tags(), ["smoke", "v2"]);
        let mut edit = reread;
        edit.tags_mut().remove(0);
        edit.scope_mut().headers[0].enabled = false;
        edit.save().unwrap();
        let reread = FolderSettings::open(dir.path(), ("folder.yml", String::new())).unwrap();
        assert_eq!(reread.tags(), ["v2"]);
        assert!(!reread.scope().headers[0].enabled);
        assert!(fs::read_to_string(&path).unwrap().contains("seq: 2"));
    }
}

#[test]
fn missing_folder_file_is_created_only_on_a_change() {
    for (name, seed) in [("folder.bru", BRU_SEED), ("folder.yml", YML_SEED)] {
        let dir = tempdir().unwrap();
        let mut edit = FolderSettings::open(dir.path(), (name, seed.into())).unwrap();
        assert!(!edit.exists());
        assert_eq!(edit.scope().auth_type, "inherit");
        edit.save().unwrap();
        assert!(!dir.path().join(name).exists());
        edit_everything(&mut edit);
        edit.save().unwrap();
        assert!(edit.exists());
        let text = fs::read_to_string(dir.path().join(name)).unwrap();
        assert!(text.contains("Users"));
        let reread = FolderSettings::open(dir.path(), (name, String::new())).unwrap();
        assert_eq!(reread.scope(), edit.scope());
        assert_eq!(reread.tags(), edit.tags());
    }
}

#[test]
fn saved_folder_layers_apply_in_inheritance_order() {
    let dir = tempdir().unwrap();
    let folder = dir.path().join("users");
    fs::create_dir(&folder).unwrap();
    fs::write(
        dir.path().join("collection.bru"),
        "headers {\n  X: collection\n}\n",
    )
    .unwrap();
    let mut edit = FolderSettings::open(&folder, ("folder.bru", BRU_SEED.into())).unwrap();
    edit.scope_mut().headers.push(field("X", "folder"));
    edit.save().unwrap();
    let scopes = read_inheritance(dir.path(), &folder.join("get.bru")).unwrap();
    assert_eq!(scopes.len(), 2);
    assert_eq!(scopes[0].headers, vec![field("X", "collection")]);
    assert_eq!(scopes[1].headers, vec![field("X", "folder")]);
}

#[test]
fn stale_and_ambiguous_files_are_refused() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("folder.bru");
    fs::write(&path, BRU_SEED).unwrap();
    let mut edit = FolderSettings::open(dir.path(), ("folder.bru", String::new())).unwrap();
    edit.scope_mut().tests = "// t".into();
    fs::write(&path, format!("{BRU_SEED}\ndocs {{\n  changed\n}}\n")).unwrap();
    assert!(edit.save().is_err());
    fs::write(dir.path().join("folder.yml"), YML_SEED).unwrap();
    assert!(FolderSettings::open(dir.path(), ("folder.bru", String::new())).is_err());
}
