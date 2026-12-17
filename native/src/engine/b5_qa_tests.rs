//! QA B5: folder and collection layers at request time, compared with
//! Bruno's mergeHeaders / mergeVars / mergeAuth (bruno-electron
//! utils/collection.js).
use super::*;
use std::fs;

fn header<'a>(state: &'a State, name: &str) -> Vec<&'a str> {
    state
        .headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
        .collect()
}

fn layers(
    collection: &str,
    folder: &str,
    req: &Request,
) -> Result<(State, Vec<bruno_files::Scope>)> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::create_dir_all(root.join("f"))?;
    fs::write(root.join("collection.bru"), collection)?;
    fs::write(root.join("f/folder.bru"), folder)?;
    let mut state = State::default();
    let (scopes, _) = load_scopes(
        Some(root),
        Some(&root.join("f/req.bru")),
        &Selection::default(),
        req,
        &mut state,
    )?;
    Ok((state, scopes))
}

/// Folder headers override collection headers by name; content-type is
/// matched without case; disabled variables never remove a value.
#[test]
fn enabled_folder_rows_override_collection_rows() -> Result<()> {
    let (state, _) = layers(
        "headers {\n  X-Env: collection\n  content-type: text/plain\n}\n\nvars:pre-request {\n  a: c\n  b: c\n}\n",
        "meta {\n  name: F\n}\n\nheaders {\n  X-Env: folder\n  Content-Type: application/json\n}\n\nvars:pre-request {\n  a: f\n  ~b: off\n}\n",
        &Request::default(),
    )?;
    assert_eq!(header(&state, "X-Env"), ["folder"]);
    assert_eq!(header(&state, "content-type"), ["application/json"]);
    assert_eq!(state.scopes.collection["b"], "c");
    assert_eq!(state.scopes.folder["a"], "f");
    assert!(!state.scopes.folder.contains_key("b"));
    Ok(())
}

/// mergeHeaders only lets enabled rows replace a name; a disabled folder
/// (or request) header leaves the collection's header in place.
#[test]
fn disabled_folder_header_keeps_the_collection_header() {
    let req = Request {
        headers: vec![Field {
            name: "X-Req".into(),
            value: "off".into(),
            enabled: false,
            ..Field::default()
        }],
        ..Request::default()
    };
    let (state, _) = layers(
        "headers {\n  X-Env: collection\n  X-Req: collection\n}\n",
        "meta {\n  name: F\n}\n\nheaders {\n  ~X-Env: folder\n}\n",
        &req,
    )
    .unwrap();
    assert_eq!(header(&state, "X-Env"), ["collection"]);
    assert_eq!(header(&state, "X-Req"), ["collection"]);
}

/// mergeAuth: the deepest folder whose mode is set and not inherit wins,
/// "none" included; otherwise the collection.
#[test]
fn inherited_auth_at_request_time_follows_merge_auth() -> Result<()> {
    let req = Request {
        auth_type: "inherit".into(),
        ..Request::default()
    };
    let collection = "auth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: c\n}\n";
    let (_, scopes) = layers(
        collection,
        "meta {\n  name: F\n}\n\nauth {\n  mode: none\n}\n",
        &req,
    )?;
    assert_eq!(effective_auth(&req, &scopes).0, "none");
    let (_, scopes) = layers(
        collection,
        "meta {\n  name: F\n}\n\nauth {\n  mode: inherit\n}\n",
        &req,
    )?;
    assert_eq!(effective_auth(&req, &scopes).0, "bearer");
    let (_, scopes) = layers(collection, "meta {\n  name: F\n}\n", &req)?;
    assert_eq!(effective_auth(&req, &scopes).0, "bearer");
    let own = Request {
        auth_type: "basic".into(),
        ..Request::default()
    };
    assert_eq!(effective_auth(&own, &scopes).0, "basic");
    Ok(())
}
