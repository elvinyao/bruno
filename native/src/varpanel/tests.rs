use super::write::{self, DataType};
use super::*;
use bruno_files::Field;
use std::path::Path;

fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        ..Default::default()
    }
}

fn inputs() -> Inputs {
    let mut request = Request {
        url: "{{host}}/users/{{id}}".into(),
        ..Default::default()
    };
    request.headers = vec![field("Authorization", "Bearer {{token}}")];
    request.vars = vec![field("id", "7")];
    request.post_vars = vec![field("seen", "res.body.id")];
    Inputs {
        runtime: [("token".to_owned(), "run-tok".to_owned())].into(),
        request: Some(RequestLayer {
            path: Some(PathBuf::from("/c/users/get.bru")),
            request,
        }),
        disk: Disk {
            folders: vec![FolderLayer {
                dir: PathBuf::from("/c/users"),
                name: "Users".into(),
                scope: Scope {
                    vars: vec![field("folder_var", "f")],
                    ..Default::default()
                },
            }],
            collection: Scope {
                vars: vec![field("host", "{{base}}/api"), field("base", "http://x")],
                headers: vec![field("X-Trace", "{{trace}}")],
                ..Default::default()
            },
            environment: Some(EnvLayer {
                file: "Local.bru".into(),
                color: Some("#CE4F3B".into()),
                own: vec![field("base", "http://env"), {
                    let mut f = field("off", "x");
                    f.enabled = false;
                    f
                }],
                secrets: vec!["apiKey".into()],
                inherited: vec![(field("parent_var", "p"), false)],
            }),
            global: None,
            process_env: [("SECRET".to_owned(), "s3".to_owned())].into(),
        },
    }
}

#[test]
fn all_sections_follow_brunos_order_and_drop_empty_ones() {
    let sections = all_sections(&inputs());
    let kinds: Vec<Kind> = sections.iter().map(|s| s.kind).collect();
    assert_eq!(
        kinds,
        vec![
            Kind::Runtime,
            Kind::Request,
            Kind::Folder,
            Kind::Environment,
            Kind::Collection,
            Kind::ProcessEnv
        ]
    );
    let titles: Vec<&str> = sections.iter().map(Section::title).collect();
    assert_eq!(
        titles,
        vec![
            "Runtime Variable",
            "Request Variable",
            "Folder Variable",
            "Collection Environment",
            "Collection Variable",
            "Process Env (.env)"
        ]
    );
    // Post-response variables are listed read-only.
    let request = &sections[1];
    assert_eq!(request.rows.len(), 2);
    assert!(request.rows[1].read_only && request.rows[1].post_response);
    // The folder's pill is its name; the environment's carries its color.
    assert_eq!(sections[2].pill.as_ref().unwrap().label, "Users");
    assert_eq!(
        sections[2].key,
        format!("folder:{}", Path::new("/c/users").display())
    );
    let env = &sections[3];
    assert_eq!(
        env.pill,
        Some(Pill {
            label: "Local".into(),
            color: Some("#CE4F3B".into())
        })
    );
    // Disabled rows are left out; secrets come with no value; inherited
    // rows are read-only.
    let names: Vec<&str> = env.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, vec!["base", "apiKey", "parent_var"]);
    assert!(env.rows[1].secret && env.rows[1].no_value);
    assert!(env.rows[2].read_only);
    // .env rows are secret and referenced as process.env.NAME.
    let process = sections.last().unwrap();
    assert!(process.rows[0].secret);
    assert_eq!(process.rows[0].reference, "process.env.SECRET");
}

#[test]
fn used_sections_place_each_reference_where_it_resolves() {
    let inputs = inputs();
    let all = all_sections(&inputs);
    let request = &inputs.request.as_ref().unwrap().request;
    let references = request_references(request, &inputs.disk);
    // URL, collection then request headers, and the request's own vars.
    assert_eq!(references, vec!["host", "id", "trace", "token", "seen"]);
    let used = used_sections(&all, &references, &|text: &str| {
        text.replace("{{base}}", "http://env")
    });
    let summary: Vec<(Kind, Vec<&str>)> = used
        .iter()
        .map(|s| (s.kind, s.rows.iter().map(|r| r.name.as_str()).collect()))
        .collect();
    assert_eq!(
        summary,
        vec![
            (Kind::Undefined, vec!["trace"]),
            (Kind::Runtime, vec!["token"]),
            (Kind::Request, vec!["id", "seen"]),
            // `base` is used through `host` and resolves from the
            // environment, which comes before the collection.
            (Kind::Environment, vec!["base"]),
            (Kind::Collection, vec!["host"]),
        ]
    );
    // A used value that holds references shows them resolved.
    let host = &used[4].rows[0];
    assert_eq!(host.value, "http://env/api");
    assert_eq!(host.raw, "{{base}}/api");
    assert_eq!(count_rows(&used), 6);
}

#[test]
fn a_secret_child_makes_the_used_row_secret_and_dynamic_names_are_skipped() {
    let mut inputs = inputs();
    inputs.request.as_mut().unwrap().request.url = "{{wrap}}/{{$guid}}".into();
    inputs
        .disk
        .collection
        .vars
        .push(field("wrap", "{{process.env.SECRET}}"));
    let all = all_sections(&inputs);
    let request = &inputs.request.as_ref().unwrap().request;
    let references = request_references(request, &inputs.disk);
    let used = used_sections(&all, &references, &|t: &str| t.to_owned());
    let wrap = used
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| r.name == "wrap")
        .unwrap();
    assert!(wrap.secret);
    assert!(!used.iter().flat_map(|s| &s.rows).any(|r| r.name == "$guid"));
}

#[test]
fn reference_names_match_brunos_pattern() {
    assert_eq!(reference_names("a {{ x }} {{y}}"), vec!["x", "y"]);
    assert!(reference_names("{{}} {{a}b}}").is_empty());
    assert!(holds_reference("x{{a}}"));
    assert!(!holds_reference("{{}}"));
}

#[test]
fn add_targets_follow_scope_config_and_the_sidebar_order() {
    let context = AddContext {
        environment: Some("Local".into()),
        global: None,
        request: true,
        folder: Some(("Users".into(), false)),
        collection: true,
    };
    let labels: Vec<(String, bool)> = add_targets(&context)
        .into_iter()
        .map(|t| (t.label, t.enabled))
        .collect();
    assert_eq!(
        labels,
        vec![
            ("Global Environment".into(), false),
            ("Collection Environment (Local)".into(), true),
            ("Collection Variable".into(), true),
            ("Request Variable".into(), true),
            ("Parent Folder (Users)".into(), true),
        ]
    );
    let order: Vec<AddScope> = sidebar_order(add_targets(&context))
        .into_iter()
        .map(|t| t.scope)
        .collect();
    assert_eq!(
        order,
        vec![
            AddScope::Request,
            AddScope::Folder,
            AddScope::Collection,
            AddScope::Environment,
            AddScope::Global
        ]
    );
    let own = AddContext {
        folder: Some(("Users".into(), true)),
        ..Default::default()
    };
    assert_eq!(add_targets(&own).last().unwrap().label, "Folder");
}

#[test]
fn cell_text_and_inferred_types_follow_bruno() {
    let mut row = Row::stored(&field("a", "abc"));
    assert_eq!(cell_text(&row, false), "\"abc\"");
    assert_eq!(cell_text(&row, true), "********");
    row.value = "{{x}}".into();
    assert_eq!(cell_text(&row, false), "{{x}}");
    row.value = "5".into();
    row.data_type = "number".into();
    assert_eq!(cell_text(&row, false), "5");
    row.value = "{\"a\":1}".into();
    row.data_type = "object".into();
    assert!(row.is_object());
    assert_eq!(copy_text(&row), "{\n  \"a\": 1\n}");
    assert_eq!(infer_data_type("12"), "number");
    assert_eq!(infer_data_type("007"), "string");
    assert_eq!(infer_data_type("1e3"), "string");
    assert_eq!(infer_data_type("true"), "boolean");
    assert_eq!(infer_data_type("[1]"), "object");
    assert_eq!(infer_data_type("null"), "string");
    assert_eq!(infer_data_type(""), "string");
}

#[test]
fn set_field_updates_the_last_enabled_row_or_adds_one() {
    let mut off = field("a", "old");
    off.enabled = false;
    let mut fields = vec![field("a", "1"), off, field("a", "2")];
    assert!(write::set_field(
        &mut fields,
        "a",
        "9",
        DataType::Set(Some("number"))
    ));
    assert_eq!(fields[2].value, "9");
    assert_eq!(fields[2].data_type, "number");
    assert_eq!(fields[0].value, "1");
    // No type: Bruno spreads `dataType: undefined`, the string type.
    assert!(write::set_field(&mut fields, "a", "", DataType::Set(None)));
    assert_eq!(fields[2].data_type, "");
    assert!(!write::set_field(
        &mut fields,
        "b",
        "x",
        DataType::Set(Some("string"))
    ));
    assert_eq!(fields[3].name, "b");
    assert!(fields[3].enabled);
    assert_eq!(fields[3].data_type, "");
}

#[test]
fn writes_reach_environment_collection_and_folder_files() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = bruno_files::paths::canonical(dir.path())?;
    std::fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"c","type":"collection"}"#,
    )?;
    std::fs::create_dir_all(root.join("environments"))?;
    std::fs::write(
        root.join("environments").join("Local.bru"),
        "vars {\r\n  host: a\r\n}\r\nvars:secret [\r\n  token\r\n]\r\n",
    )?;
    assert!(write::write_environment(
        &root,
        "Local.bru",
        "host",
        "b",
        None
    )?);
    assert!(!write::write_environment(
        &root,
        "Local.bru",
        "port",
        "8",
        Some("number")
    )?);
    let text = std::fs::read_to_string(root.join("environments").join("Local.bru"))?;
    assert!(text.contains("host: b"), "{text}");
    assert!(text.contains("port: 8"), "{text}");
    assert!(text.contains("vars:secret"), "{text}");
    // A secret keeps no value here (D10).
    assert!(write::write_environment(&root, "Local.bru", "token", "x", None).is_err());
    assert!(!write::write_collection(&root, "c1", "v", None)?);
    let scope = bruno_files::read_collection(&root)?;
    assert_eq!(scope.vars[0].name, "c1");
    let folder = root.join("users");
    std::fs::create_dir_all(&folder)?;
    assert!(!write::write_folder(&root, &folder, "f1", "v", None)?);
    assert!(write::write_folder(&root, &folder, "f1", "w", None)?);
    let scope = bruno_files::read_scope(&folder.join("folder.bru"))?;
    assert_eq!(scope.vars.len(), 1);
    assert_eq!(scope.vars[0].value, "w");
    assert_eq!(write::saved_toast("a", true), "Variable \"a\" updated");
    assert_eq!(write::saved_toast("a", false), "Variable \"a\" created");
    Ok(())
}
