//! QA tests for batch B4: global environment storage and variable
//! precedence compared with Bruno's JS (WorkspaceEnvironmentsManager in
//! store/workspace-environments.js, default-workspace.js, the interpolation
//! order of ipc/network/interpolate-vars.js and process-env.js). A test
//! marked `#[ignore = "QA B4: …"]` asserts the JS behaviour the port does
//! not have.
use super::*;
use crate::workspace::Selection;
use serde_json::json;

#[test]
fn default_workspace_is_a_default_workspace_folder_of_its_own() {
    // JS keeps it in `<userData>/default-workspace`; the fork's own build
    // uses its own userData folder, and so does the port.
    let root = default_root().unwrap();
    assert_eq!(root.file_name().unwrap(), "default-workspace");
    assert!(!is_workspace(&root));
    assert!(is_workspace(Path::new("/some/workspace")));
}

#[test]
fn global_environments_are_yml_files_in_the_workspace_environments_folder() {
    let ws = tempfile::tempdir().unwrap();
    let dir = ws.path().join("environments");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("Prod.yml"), "name: Prod\n").unwrap();
    fs::write(dir.join("dev.yml"), "name: dev\ncolor: \"#2E8A54\"\n").unwrap();
    fs::write(dir.join(".yml"), "name: x\n").unwrap();
    fs::write(dir.join("notes.yaml"), "name: n\n").unwrap();
    fs::write(dir.join("x.bru"), "vars {\n}\n").unwrap();
    let (files, colors) = scan(ws.path());
    assert_eq!(files, ["Prod.yml", "dev.yml"]);
    assert_eq!(colors.len(), 1);
    assert_eq!(colors["dev.yml"], "#2E8A54");
    // The active file must be a plain name in that folder.
    for bad in [
        "../Prod.yml",
        "sub/Prod.yml",
        "/etc/x.yml",
        "Prod.bru",
        "",
        "..",
    ] {
        assert!(active_path(ws.path(), bad).is_none(), "{bad:?}");
    }
}

#[test]
fn unparseable_global_environments_are_not_listed() {
    let ws = tempfile::tempdir().unwrap();
    let dir = ws.path().join("environments");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("ok.yml"), "name: ok\n").unwrap();
    fs::write(dir.join("broken.yml"), "name: [unterminated\n  - : :\n").unwrap();
    assert_eq!(scan(ws.path()).0, ["ok.yml"]);
}

#[test]
fn scan_survives_missing_and_odd_folders() {
    let ws = tempfile::tempdir().unwrap();
    assert!(scan(ws.path()).0.is_empty());
    // `environments` as a file is no folder.
    fs::write(ws.path().join("environments"), "x").unwrap();
    assert!(scan(ws.path()).0.is_empty());
    assert!(scan(Path::new("/nonexistent/qa/b4")).0.is_empty());
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A workspace with a collection `api`, a global environment `Shared`
/// extending `Base`, and a collection environment `Local`.
fn fixture() -> (tempfile::TempDir, PathBuf, Selection) {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path();
    write(
        &ws.join("workspace.yml"),
        "opencollection: 1.0.0\ninfo:\n  name: WS\n  type: workspace\ncollections:\n  - name: api\n    path: api\n",
    );
    let root = ws.join("api");
    write(
        &root.join("bruno.json"),
        "{\"version\":\"1\",\"name\":\"api\",\"type\":\"collection\"}",
    );
    write(
        &root.join("collection.bru"),
        "vars:pre-request {\n  layer: collection\n  col_over_global: collection\n}\n",
    );
    write(
        &root.join("environments/Local.bru"),
        "vars {\n  layer: env\n  env_only: env\n  ~off_in_env: env\n}\n",
    );
    write(
        &ws.join("environments/Base.yml"),
        "name: Base\nvariables:\n  - name: base_only\n    value: base\n  - name: off_in_env\n    value: global\n  - name: shadowed\n    value: base\n",
    );
    write(
        &ws.join("environments/Shared.yml"),
        "name: Shared\nextends: Base\nvariables:\n  - name: layer\n    value: global\n  - name: col_over_global\n    value: global\n  - name: global_only\n    value: global\n  - name: shadowed\n    value: shared\n  - name: disabled\n    value: global\n    disabled: true\n",
    );
    write(&ws.join(".env"), "PE=workspace\nWS_ONLY=ws\n");
    write(&root.join(".env"), "PE=collection\n");
    let selection = Selection {
        environment: Some("Local.bru".into()),
        global: Some(ws.join("environments/Shared.yml")),
        // The active workspace (B14b): its .env is read under the collection's.
        workspace: Some(ws.to_owned()),
        ..Default::default()
    };
    (dir, root, selection)
}

#[test]
fn editor_variables_layer_global_collection_environment_like_js() {
    let (_dir, root, selection) = fixture();
    let scopes =
        bruno_files::read_inheritance(&root, &root.join("collection.bru")).unwrap_or_default();
    let vars = selection.editor_variables(&root, &scopes);
    assert_eq!(vars["layer"], json!("env"));
    assert_eq!(vars["col_over_global"], json!("collection"));
    assert_eq!(vars["global_only"], json!("global"));
    assert_eq!(vars["env_only"], json!("env"));
    // The global environment's own parent is inherited, and overridden.
    assert_eq!(vars["base_only"], json!("base"));
    assert_eq!(vars["shadowed"], json!("shared"));
    // Disabled rows never count; a disabled env row leaves the global one.
    assert!(!vars.contains_key("disabled"));
    assert_eq!(vars["off_in_env"], json!("global"));
    // process.env: the collection .env wins over the workspace .env.
    assert_eq!(vars["process"]["env"]["PE"], json!("collection"));
    assert_eq!(vars["process"]["env"]["WS_ONLY"], json!("ws"));
}

#[test]
fn runtime_state_keeps_global_below_the_collection_environment() {
    let (_dir, root, selection) = fixture();
    let mut state = bruno_script::State::default();
    selection.load_environment(&root, &mut state).unwrap();
    assert_eq!(state.scopes.global_env_name.as_deref(), Some("Shared"));
    assert_eq!(state.scopes.global_env["layer"], "global");
    assert_eq!(state.scopes.global_env["base_only"], "base");
    assert!(!state.scopes.global_env.contains_key("disabled"));
    assert_eq!(state.env["layer"], "env");
    assert!(!state.env.contains_key("off_in_env"));
}

#[test]
fn a_global_selection_outside_the_workspace_is_only_read_as_a_file() {
    // The stored choice is a path; a missing file is no variables.
    let dir = tempfile::tempdir().unwrap();
    let selection = Selection {
        global: Some(dir.path().join("environments/../../../nope.yml")),
        ..Default::default()
    };
    assert!(selection.global_fields().unwrap().is_empty());
}

#[test]
fn collection_environments_are_listed_in_locale_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        &root.join("bruno.json"),
        "{\"version\":\"1\",\"name\":\"api\",\"type\":\"collection\"}",
    );
    for name in ["c", "B", "a"] {
        write(
            &root.join(format!("environments/{name}.bru")),
            "vars {\n}\n",
        );
    }
    let tree = crate::workspace::Tree::scan(root).unwrap();
    assert_eq!(tree.environments, ["a.bru", "B.bru", "c.bru"]);
}
