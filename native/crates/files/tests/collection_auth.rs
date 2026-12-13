use bruno_files::{read_collection, read_inheritance, CollectionAuth, Error, Field};
use std::fs;
use tempfile::tempdir;

fn set(doc: &mut CollectionAuth, mode: &str, pairs: &[(&str, &str)]) {
    let req = doc.request_mut();
    req.auth_type = mode.to_owned();
    req.auth = pairs
        .iter()
        .map(|(name, value)| Field {
            name: name.to_string(),
            value: value.to_string(),
            ..Default::default()
        })
        .collect();
}

#[test]
fn create_edit_inherit_switch_and_remove() {
    for file in [
        "collection.bru",
        "opencollection.yml",
        "opencollection.yaml",
    ] {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let path = root.join(file);
        if file != "collection.bru" {
            fs::write(&path, "opencollection: 1.0.0\ninfo:\n  name: example\n").unwrap();
        }
        let mut doc = CollectionAuth::open(root).unwrap();
        assert!(!doc.is_dirty());
        doc.save().unwrap();
        assert_eq!(path.exists(), file != "collection.bru");
        for (mode, fields) in [
            (
                "basic",
                vec![("username", "client"), ("password", "{{pass}}")],
            ),
            ("bearer", vec![("token", "{{access}}")]),
            (
                "apikey",
                vec![
                    ("key", "x-token"),
                    ("value", "{{token}}"),
                    ("placement", "query"),
                ],
            ),
            (
                "oauth1",
                vec![
                    ("consumerKey", "abc"),
                    ("privateKey", "@file(key.pem)"),
                    ("includeBodyHash", "true"),
                ],
            ),
            (
                "oauth2",
                vec![
                    ("grant_type", "client_credentials"),
                    ("client_id", "client"),
                    ("client_secret", "{{secret}}"),
                    ("token_placement", "header"),
                    ("token_header_prefix", "Bearer"),
                ],
            ),
        ] {
            set(&mut doc, mode, &fields);
            assert!(doc.is_dirty());
            doc.save().unwrap_or_else(|e| panic!("{file} {mode}: {e}"));
            assert!(!doc.is_dirty());
            let scopes = read_inheritance(root, &root.join("child.bru")).unwrap();
            assert_eq!(scopes[0].auth_type, mode);
            assert!(doc
                .request_mut()
                .auth
                .iter()
                .all(|f| scopes[0].auth.contains(f)));
            doc = CollectionAuth::open(root).unwrap();
        }
        doc.request_mut()
            .auth
            .iter_mut()
            .find(|f| f.name == "client_id")
            .unwrap()
            .value = "new-id".into();
        doc.save().unwrap();
        assert!(read_collection(root)
            .unwrap()
            .auth
            .iter()
            .any(|f| f.value == "new-id"));
        set(&mut doc, "none", &[]);
        doc.save().unwrap();
        let source = fs::read_to_string(&path).unwrap();
        for value in [
            "{{pass}}",
            "{{access}}",
            "{{token}}",
            "@file(",
            "{{secret}}",
            "new-id",
        ] {
            assert!(!source.contains(value));
        }
        assert_eq!(
            CollectionAuth::open(root).unwrap().request_mut().auth_type,
            "none"
        );
    }
}

#[test]
fn edits_keep_comments_bom_crlf_and_metadata() {
    for (file, text) in [
        ("collection.bru", "auth {\n  mode: bearer\n}\nauth:bearer {\n  token: abc\n  custom: keep\n}\n# keep\ndocs {\n  hello\n}\n"),
        ("opencollection.yml", "info: {name: demo}\nrequest:\n  auth:\n    type: bearer\n    token: abc\n    custom: keep\n  # keep\n  variables:\n    - name: n\n      value: abc\ndocs: hello\n"),
    ] {
        let dir = tempdir().unwrap();
        let path = dir.path().join(file);
        let input = format!("\u{feff}{}", text.replace('\n', "\r\n"));
        fs::write(&path, &input).unwrap();
        let mut doc = CollectionAuth::open(dir.path()).unwrap();
        set(&mut doc, "bearer", &[("token", "updated")]);
        doc.save().unwrap();
        let updated = fs::read_to_string(&path).unwrap();
        let replacement = if file.ends_with(".bru") {
            "token: updated"
        } else {
            "token: \"updated\""
        };
        assert_eq!(updated, input.replacen("token: abc", replacement, 1));
        set(&mut doc, "none", &[]);
        assert!(doc.save().is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), updated);
    }
}

#[test]
fn populate_scalar_yaml_auth_and_refuse_external_changes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("opencollection.yaml");
    fs::write(&path, "request:\n  auth: bearer\n").unwrap();
    let mut doc = CollectionAuth::open(dir.path()).unwrap();
    set(&mut doc, "bearer", &[("token", "{{access}}")]);
    doc.save().unwrap();
    assert_eq!(
        read_collection(dir.path()).unwrap().auth[0].value,
        "{{access}}"
    );
    set(&mut doc, "none", &[]);
    let external = "request:\n  auth: none\ndocs: external edit\n";
    fs::write(&path, external).unwrap();
    assert!(matches!(doc.save(), Err(Error::Stale)));
    assert_eq!(fs::read_to_string(path).unwrap(), external);
}

#[test]
fn switch_inline_yaml_credentials_then_remove_and_recreate() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("opencollection.yml");
    fs::write(&path, "opencollection: 1.0.0\nrequest: {auth: {type: basic, username: user, password: '{{pass}}'}}\ndocs: keep\n").unwrap();
    let mut doc = CollectionAuth::open(dir.path()).unwrap();
    set(
        &mut doc,
        "oauth2",
        &[
            ("grant_type", "password"),
            ("username", "user"),
            ("password", "{{pass}}"),
        ],
    );
    doc.save().unwrap();
    set(&mut doc, "none", &[]);
    doc.save().unwrap();
    let source = fs::read_to_string(&path).unwrap();
    assert!(source.contains("request: {}"));
    assert!(source.ends_with("docs: keep\n"));
    set(&mut doc, "bearer", &[("token", "{{next}}")]);
    doc.save().unwrap();
    assert_eq!(
        read_collection(dir.path()).unwrap().auth[0].value,
        "{{next}}"
    );
}

#[test]
fn stale_replacement_creation_deletion_and_ambiguous_formats() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let path = root.join("collection.bru");
    let mut a = CollectionAuth::open(root).unwrap();
    let mut b = CollectionAuth::open(root).unwrap();
    set(&mut a, "bearer", &[("token", "aaa")]);
    set(&mut b, "bearer", &[("token", "bbb")]);
    a.save().unwrap();
    assert!(matches!(b.save(), Err(Error::Stale)));
    let mut c = CollectionAuth::open(root).unwrap();
    set(&mut c, "none", &[]);
    set(&mut a, "bearer", &[("token", "ccc")]);
    a.save().unwrap();
    assert!(matches!(c.save(), Err(Error::Stale)));
    assert_eq!(read_collection(root).unwrap().auth[0].value, "ccc");
    fs::write(root.join("opencollection.yaml"), "info: {name: example}\n").unwrap();
    assert!(CollectionAuth::open(root).is_err());
    assert!(a.save().is_err());
    fs::remove_file(&path).unwrap();
    assert!(matches!(a.save(), Err(Error::Stale)));
    assert!(!path.exists());
}

#[test]
fn refuses_unknown_modes_inactive_data_and_literal_oauth2_secrets() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    for input in [
        "auth {\n  mode: custom\n}\n",
        "auth:bearer {\n  token: keep\n}\n",
        "",
    ] {
        let path = root.join("collection.bru");
        fs::write(&path, input).unwrap();
        let mut doc = CollectionAuth::open(root).unwrap();
        if input.is_empty() {
            set(&mut doc, "oauth2", &[("client_secret", "literal")]);
        } else {
            set(&mut doc, "bearer", &[("token", "different")]);
        }
        assert!(doc.save().is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), input);
    }
}
