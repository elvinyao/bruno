//! Fix round 1: proto files and import folders a collection names stay
//! inside it, unless the user picked them in this app.
use super::collection::Collection;
use super::picked;
use std::fs;

const PROTO: &str = r#"syntax="proto3"; message M {} service Api {rpc Ping(M) returns(M);}"#;

fn collection(root: &std::path::Path) -> Collection {
    Collection {
        root: Some(root.into()),
        path: Some(root.join("rpc.bru")),
        ..Default::default()
    }
}

#[test]
fn a_proto_outside_the_collection_is_refused_unless_picked() {
    let dir = tempfile::tempdir().unwrap();
    let base = bruno_files::paths::canonical(dir.path()).unwrap();
    let root = base.join("col");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("bruno.json"), "{}").unwrap();
    fs::write(root.join("in.proto"), PROTO).unwrap();
    fs::write(base.join("out.proto"), PROTO).unwrap();
    let c = collection(&root);
    assert!(c.compile("in.proto", "").is_ok());
    for bad in [
        "../out.proto".to_owned(),
        base.join("out.proto").to_string_lossy().into_owned(),
        r"\\host\share\x.proto".into(),
        "//host/share/x.proto".into(),
        r"\\.\pipe\x".into(),
    ] {
        let err = c.compile(&bad, "").err().map(|e| e.to_string());
        assert!(
            err.as_deref()
                .is_some_and(|e| e.contains("outside the collection")),
            "{bad}: {err:?}"
        );
    }
    // An include folder from the request is checked the same way.
    let err = c.compile("in.proto", "..").err().map(|e| e.to_string());
    assert!(err.is_some_and(|e| e.contains("outside the collection")));
    // Picked in this app: allowed.
    picked::remember(&root, &base.join("out.proto")).unwrap();
    assert!(c.compile("../out.proto", "").is_ok());
    assert!(!fs::read_to_string(root.join("bruno.json"))
        .unwrap()
        .contains("out"));
}

#[test]
fn a_collections_import_path_outside_it_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let base = bruno_files::paths::canonical(dir.path()).unwrap();
    let root = base.join("col");
    fs::create_dir_all(base.join("shared")).unwrap();
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("in.proto"), PROTO).unwrap();
    fs::write(
        root.join("bruno.json"),
        r#"{"protobuf":{"importPaths":[{"path":"../shared","enabled":true}]}}"#,
    )
    .unwrap();
    let err = collection(&root)
        .compile("in.proto", "")
        .err()
        .map(|e| e.to_string());
    assert!(err.is_some_and(|e| e.contains("outside the collection")));
    picked::remember(&root, &base.join("shared")).unwrap();
    assert!(collection(&root).compile("in.proto", "").is_ok());
}

#[cfg(unix)]
#[test]
fn a_linked_proto_leading_out_of_the_collection_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let base = bruno_files::paths::canonical(dir.path()).unwrap();
    let root = base.join("col");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("bruno.json"), "{}").unwrap();
    fs::write(base.join("out.proto"), PROTO).unwrap();
    std::os::unix::fs::symlink(base.join("out.proto"), root.join("link.proto")).unwrap();
    let err = collection(&root)
        .compile("link.proto", "")
        .err()
        .map(|e| e.to_string());
    assert!(err.is_some_and(|e| e.contains("outside the collection")));
}

#[test]
fn unc_paths_are_never_checked_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!crate::collconfig::proto_file_exists(
        dir.path(),
        r"\\host\share\a.proto"
    ));
    assert!(!crate::collconfig::import_path_exists(
        dir.path(),
        "//host/share"
    ));
}
