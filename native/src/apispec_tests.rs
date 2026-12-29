use super::*;
use serde_json::json;
use std::fs;

const PETS: &str = "openapi: 3.0.0\ninfo:\n  title: Pet Store\n  version: 1.2.0\npaths:\n  /pets:\n    get:\n      summary: List pets\n    post:\n      summary: Add a pet\n  /pets/{id}:\n    parameters: []\n    delete: {}\n";

fn workspace() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("ws");
    fs::create_dir_all(&ws).unwrap();
    crate::workspaces::write(&ws, &crate::workspaces::Config::new("Team")).unwrap();
    (dir, ws)
}

#[test]
fn only_yaml_yml_and_json_files_are_specs() {
    for ok in ["a.yaml", "a.YML", "a.json"] {
        assert!(validate(Path::new(ok)).is_ok(), "{ok}");
    }
    for bad in ["a.txt", "a", "a.yaml.bak"] {
        assert_eq!(
            validate(Path::new(bad)).unwrap_err().to_string(),
            INVALID_EXTENSION
        );
    }
}

#[test]
fn the_display_name_is_the_title_else_the_file_stem() {
    let data = parse(PETS).unwrap();
    assert!(is_openapi(&data));
    assert_eq!(
        display_name(Some(&data), Path::new("/x/p.yaml")),
        "Pet Store"
    );
    assert_eq!(
        display_name(
            Some(&json!({"info": {"title": "  "}})),
            Path::new("/x/p.yaml")
        ),
        "p"
    );
    assert_eq!(display_name(None, Path::new("/x/spec.json")), "spec");
    assert!(!is_openapi(&json!({"openapi": "3.0.0"})));
    assert!(!is_openapi(&json!({"info": {}, "openapi": " "})));
    assert!(is_openapi(&json!({"info": {}, "swagger": "2.0"})));
}

#[test]
fn a_url_spec_must_be_openapi_3() {
    assert_eq!(
        rejection(&json!({}), false).unwrap(),
        "That URL does not return an OpenAPI specification."
    );
    assert_eq!(
        rejection(&json!({"swagger": "2.0"}), true).unwrap(),
        "Swagger 2.0 is not supported. Provide an OpenAPI 3.x specification."
    );
    assert_eq!(
        rejection(&json!({"openapi": "4.0"}), true).unwrap(),
        "OpenAPI 4.0 is not supported. Provide an OpenAPI 3.x specification."
    );
    assert_eq!(
        rejection(&json!({}), true).unwrap(),
        "OpenAPI version is not supported. Provide an OpenAPI 3.x specification."
    );
    assert!(rejection(&json!({"openapi": "3.1.0"}), true).is_none());
    assert_eq!(extension_of("{\"a\":1}"), ".json");
    assert_eq!(extension_of("a: 1"), ".yaml");
    assert_eq!(
        name_from_url(&json!({"info": {"title": "My/API"}}), "https://x/y.json"),
        "My-API"
    );
    assert_eq!(
        name_from_url(&json!({}), "https://x.test/v1/openapi.YAML"),
        "openapi"
    );
    assert_eq!(name_from_url(&json!({}), "https://x.test/"), "");
}

#[test]
fn the_outline_lists_operations_in_file_order() {
    let Outline {
        title,
        version,
        servers,
        ops,
    } = outline(PETS).unwrap();
    assert_eq!((title.as_str(), version.as_str()), ("Pet Store", "1.2.0"));
    assert!(servers.is_empty());
    let listed: Vec<(&str, &str, &str)> = ops
        .iter()
        .map(|o| (o.method.as_str(), o.path.as_str(), o.summary.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            ("GET", "/pets", "List pets"),
            ("POST", "/pets", "Add a pet"),
            ("DELETE", "/pets/{id}", "")
        ]
    );
    assert_eq!(outline("  ").unwrap_err(), PREVIEW_EMPTY);
    assert_eq!(outline("a: [").unwrap_err(), PREVIEW_INVALID);
    assert_eq!(outline("a: 1").unwrap_err(), PREVIEW_NOT_OPENAPI);
}

#[test]
fn create_clone_rename_remove_and_delete_keep_workspace_yml_in_step() {
    let (_dir, ws) = workspace();
    let location = default_location(&ws, false, "").unwrap();
    assert_eq!(location, ws.join("apispec"));
    assert!(location.is_dir());
    // Create: a new file, listed by its title.
    let path = create(&ws, "pets.yaml", &location, PETS).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), PETS);
    let (specs, files) = list(&ws);
    assert_eq!(
        specs,
        [Spec {
            name: "Pet Store".into(),
            path: path.clone()
        }]
    );
    assert_eq!(files[&path].as_deref().unwrap(), PETS);
    let text = fs::read_to_string(ws.join("workspace.yml")).unwrap();
    assert!(
        text.contains("specs:\n  - name: \"Pet Store\"\n    path: \"apispec/pets.yaml\""),
        "{text}"
    );
    // Never over an existing file.
    let error = create(&ws, "pets.yaml", &location, "")
        .unwrap_err()
        .to_string();
    assert!(error.contains("already exists"), "{error}");
    assert!(create(&ws, "../x.yaml", &location, "").is_err());
    assert!(create(&ws, "x.txt", &location, "").is_err());
    // Opening a listed file again adds nothing.
    open_file(&ws, &path).unwrap();
    assert_eq!(list(&ws).0.len(), 1);
    // Save writes the text.
    save(&path, Some(PETS), "openapi: 3.0.1\ninfo: {title: T}\n").unwrap();
    assert!(fs::read_to_string(&path)
        .unwrap()
        .starts_with("openapi: 3.0.1"));
    // Clone: the file copied and listed under the new name.
    let copy = clone(&ws, &path, "Pet Store copy", &location).unwrap();
    assert_eq!(copy, location.join("Pet Store copy.yaml"));
    assert_eq!(fs::read(&copy).unwrap(), fs::read(&path).unwrap());
    assert!(clone(&ws, &path, "Pet Store copy", &location).is_err());
    assert!(clone(&ws, &path, "bad\nname", &location).is_err());
    // Rename changes only the listed name.
    crate::workspaces::rename_spec(&ws, &copy, "Second").unwrap();
    let names: Vec<String> = list(&ws).0.into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["Pet Store", "Second"]);
    assert!(crate::workspaces::rename_spec(&ws, &copy, "  ").is_err());
    // Remove keeps the file.
    assert!(crate::workspaces::remove_spec(&ws, &copy).unwrap());
    assert!(copy.is_file());
    assert_eq!(list(&ws).0.len(), 1);
    // A file that is not listed cannot be deleted.
    assert!(delete(&ws, &copy).is_err());
    assert!(copy.is_file());
}

#[cfg(unix)]
#[test]
fn delete_moves_the_file_to_the_trash_and_unlists_it() {
    let (dir, ws) = workspace();
    let trash = dir.path().join("trash");
    fs::create_dir_all(&trash).unwrap();
    crate::wsops::TEST_TRASH.with(|t| *t.borrow_mut() = Some(trash.clone()));
    let location = default_location(&ws, false, "").unwrap();
    let path = create(&ws, "pets.yaml", &location, PETS).unwrap();
    let result = delete(&ws, &path);
    crate::wsops::TEST_TRASH.with(|t| *t.borrow_mut() = None);
    assert!(result.unwrap());
    assert!(!path.exists());
    assert!(list(&ws).0.is_empty());
    let trashed = walk(&trash);
    assert!(
        trashed
            .iter()
            .any(|p| fs::read_to_string(p).is_ok_and(|t| t == PETS)),
        "{trashed:?}"
    );
}

#[cfg(unix)]
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for entry in fs::read_dir(dir).unwrap().flatten() {
        if entry.path().is_dir() {
            out.extend(walk(&entry.path()));
        } else {
            out.push(entry.path());
        }
    }
    out
}

#[test]
fn the_default_location_is_the_preference_in_the_default_workspace() {
    let (dir, ws) = workspace();
    let preferred = dir.path().join("pref").display().to_string();
    assert_eq!(
        default_location(&ws, true, &preferred).unwrap(),
        PathBuf::from(&preferred)
    );
    assert_eq!(default_location(&ws, true, "").unwrap(), ws.join("apispec"));
    assert_eq!(
        default_location(&ws, false, &preferred).unwrap(),
        ws.join("apispec")
    );
}

#[test]
fn a_draft_reads_as_unsaved_until_it_matches_the_file() {
    let mut loaded = Loaded::new(Ok("a".into()));
    assert!(!loaded.dirty());
    loaded.draft = Some("b".into());
    assert!(loaded.dirty());
    assert_eq!(loaded.text(), "b");
    loaded.draft = Some("a".into());
    assert!(!loaded.dirty());
}
