//! QA tests for batch B4: environment Import and Export compared with
//! Bruno's JS (importers/bruno-environment.js, postman-env-to-bruno-env.js,
//! file-reader.js, ImportEnvironmentModal hooks, exporters and the Electron
//! `renderer:export-environment` handler). Expected export bytes were made
//! with node from the JS source. A test marked `#[ignore = "QA B4: …"]`
//! asserts the JS behaviour the port does not have.
use super::*;

fn file(name: &str, text: &str) -> (String, Vec<u8>) {
    (name.to_owned(), text.as_bytes().to_vec())
}

fn read_one(text: &str) -> (Vec<ImportedEnv>, Vec<Unreadable>) {
    read_files(&[file("env.json", text)])
}

fn errors(invalid: &[Unreadable]) -> Vec<&str> {
    invalid.iter().map(|u| u.error.as_str()).collect()
}

/// `JSON.stringify(environmentWithInfo(env), null, 2)` from the JS export.
const JS_SINGLE_OBJECT: &str = r##"{
  "name": "Base ü",
  "variables": [
    {
      "name": "host",
      "value": "https://x/\"q\"\n\t",
      "type": "text",
      "enabled": true,
      "secret": false
    },
    {
      "name": "n",
      "value": "1",
      "type": "text",
      "enabled": false,
      "secret": false,
      "dataType": "number",
      "description": "desc ✓"
    },
    {
      "name": "tok",
      "value": "",
      "type": "text",
      "enabled": true,
      "secret": true
    }
  ],
  "color": "#CE4F3B",
  "info": {
    "type": "bruno-environment",
    "exportedAt": "2026-12-17T00:00:00.000Z",
    "exportedUsing": "Bruno/vX"
  }
}"##;

/// `JSON.stringify({ info, environments }, null, 2)` from the JS export.
const JS_SINGLE_FILE: &str = r##"{
  "info": {
    "type": "bruno-environment",
    "exportedAt": "2026-12-17T00:00:00.000Z",
    "exportedUsing": "Bruno/vX"
  },
  "environments": [
    {
      "name": "Base ü",
      "variables": [
        {
          "name": "host",
          "value": "https://x/\"q\"\n\t",
          "type": "text",
          "enabled": true,
          "secret": false
        },
        {
          "name": "n",
          "value": "1",
          "type": "text",
          "enabled": false,
          "secret": false,
          "dataType": "number",
          "description": "desc ✓"
        },
        {
          "name": "tok",
          "value": "",
          "type": "text",
          "enabled": true,
          "secret": true
        }
      ],
      "color": "#CE4F3B"
    },
    {
      "name": "Child",
      "variables": [],
      "extends": "Base ü"
    }
  ]
}"##;

fn js_like(text: &str) -> String {
    text.replace(
        &format!("Bruno Native/v{}", env!("CARGO_PKG_VERSION")),
        "Bruno/vX",
    )
}

fn sample() -> Vec<ExportEnv> {
    vec![
        ExportEnv {
            name: "Base ü".into(),
            variables: vec![
                EnvVar {
                    name: "host".into(),
                    value: "https://x/\"q\"\n\t".into(),
                    enabled: true,
                    ..Default::default()
                },
                EnvVar {
                    name: "n".into(),
                    value: "1".into(),
                    enabled: false,
                    data_type: "number".into(),
                    description: "desc ✓".into(),
                    ..Default::default()
                },
                EnvVar {
                    value: "hidden".into(),
                    ..EnvVar::secret("tok", true)
                },
            ],
            color: Some("#CE4F3B".into()),
            parent: None,
        },
        ExportEnv {
            name: "Child".into(),
            variables: vec![],
            color: None,
            parent: Some("Base ü".into()),
        },
    ]
}

const NOW: &str = "2026-12-17T00:00:00.000Z";

#[test]
fn single_object_export_is_byte_identical_to_js() {
    let dir = tempfile::tempdir().unwrap();
    let path = export(
        dir.path(),
        &sample()[..1],
        ExportFormat::SingleObject,
        "collection",
        NOW,
    )
    .unwrap();
    assert_eq!(path.file_name().unwrap(), "Base__.json");
    assert_eq!(
        js_like(&fs::read_to_string(&path).unwrap()),
        JS_SINGLE_OBJECT
    );
}

#[test]
fn single_file_export_is_byte_identical_to_js() {
    let dir = tempfile::tempdir().unwrap();
    let path = export(
        dir.path(),
        &sample(),
        ExportFormat::SingleFile,
        "collection",
        NOW,
    )
    .unwrap();
    assert_eq!(
        path.file_name().unwrap(),
        "bruno-collection-environments.json"
    );
    assert_eq!(js_like(&fs::read_to_string(&path).unwrap()), JS_SINGLE_FILE);
}

#[test]
fn folder_export_writes_one_js_object_per_file_with_unique_names() {
    let dir = tempfile::tempdir().unwrap();
    let mut envs = sample();
    // Two names that sanitize to the same base get "copy" suffixes.
    envs.push(ExportEnv {
        name: "Child".into(),
        ..Default::default()
    });
    envs.push(ExportEnv {
        name: "".into(),
        ..Default::default()
    });
    let folder = export(dir.path(), &envs, ExportFormat::Folder, "global", NOW).unwrap();
    assert_eq!(folder.file_name().unwrap(), "bruno-global-environments");
    assert_eq!(
        js_like(&fs::read_to_string(folder.join("Base__.json")).unwrap()),
        JS_SINGLE_OBJECT
    );
    assert!(folder.join("Child.json").is_file());
    assert!(folder.join("Child copy.json").is_file());
    assert!(folder.join("environment.json").is_file());
    // A second export goes to a new folder.
    let again = export(dir.path(), &envs, ExportFormat::Folder, "global", NOW).unwrap();
    assert_eq!(again.file_name().unwrap(), "bruno-global-environments copy");
    let third = export(dir.path(), &envs, ExportFormat::Folder, "global", NOW).unwrap();
    assert_eq!(
        third.file_name().unwrap(),
        "bruno-global-environments copy 2"
    );
}

#[test]
fn export_file_names_cannot_escape_the_folder() {
    for (name, base) in [
        ("../../etc/passwd", "______etc_passwd"),
        ("a/b\\c", "a_b_c"),
        ("..", "__"),
        ("😀", "__"),
        ("CON", "CON"),
    ] {
        assert_eq!(file_base(name), base, "{name}");
    }
    let dir = tempfile::tempdir().unwrap();
    let env = ExportEnv {
        name: "../x".into(),
        ..Default::default()
    };
    let path = export(
        dir.path(),
        &[env],
        ExportFormat::SingleObject,
        "collection",
        NOW,
    )
    .unwrap();
    assert_eq!(path.parent().unwrap(), dir.path());
    // Single object needs exactly one environment; a file is not a folder.
    assert!(export(
        dir.path(),
        &sample(),
        ExportFormat::SingleObject,
        "collection",
        NOW
    )
    .is_err());
    assert!(export(
        &path,
        &sample(),
        ExportFormat::SingleFile,
        "collection",
        NOW
    )
    .is_err());
}

#[test]
fn export_round_trips_through_import() {
    let dir = tempfile::tempdir().unwrap();
    let path = export(
        dir.path(),
        &sample(),
        ExportFormat::SingleFile,
        "collection",
        NOW,
    )
    .unwrap();
    let (valid, invalid) = read_files(&[("all.json".into(), fs::read(path).unwrap())]);
    assert!(invalid.is_empty());
    assert_eq!(valid.len(), 2);
    assert_eq!(valid[0].name, "Base ü");
    assert_eq!(valid[0].color.as_deref(), Some("#CE4F3B"));
    assert_eq!(valid[0].variables[0].value, "https://x/\"q\"\n\t");
    assert_eq!(valid[0].variables[1].data_type, "number");
    assert!(!valid[0].variables[1].enabled);
    assert_eq!(valid[0].variables[1].description, "desc ✓");
    assert!(valid[0].variables[2].secret);
    assert_eq!(valid[0].variables[2].value, "");
    assert_eq!(valid[1].parent.as_deref(), Some("Base ü"));
}

#[test]
fn iso8601_matches_to_iso_string() {
    use std::time::Duration;
    assert_eq!(iso8601(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
    // new Date(951782400123).toISOString(): leap day 2000.
    assert_eq!(
        iso8601(UNIX_EPOCH + Duration::from_millis(951_782_400_123)),
        "2000-02-29T00:00:00.123Z"
    );
    assert_eq!(
        iso8601(UNIX_EPOCH + Duration::from_millis(4_102_444_799_999)),
        "2099-12-31T23:59:59.999Z"
    );
}

#[test]
fn only_parseable_json_files_are_read() {
    let (valid, invalid) = read_files(&[
        file("env.yml", "name: x\nvariables: []\n"),
        file("env.JSON", r#"{"name":"Upper","variables":[]}"#),
        file("bad.json", "{ not json"),
        file("scalar.json", "5"),
        file("null.json", "null"),
        file("str.json", "\"x\""),
        file("empty.json", ""),
    ]);
    assert_eq!(valid.len(), 1);
    assert_eq!(valid[0].name, "Upper");
    assert_eq!(
        errors(&invalid),
        [
            "Only JSON files are supported",
            "Unable to parse JSON",
            "Unable to parse JSON",
            "Unable to parse JSON",
            "Unable to parse JSON",
            "Unable to parse JSON",
        ]
    );
    assert_eq!(invalid[0].file_name, "env.yml");
}

#[test]
fn bom_and_invalid_utf8_are_decoded_like_file_reader() {
    // FileReader.readAsText drops a UTF-8 BOM and replaces bad bytes.
    let mut bytes = b"\xef\xbb\xbf{\"name\":\"A\xff\",\"variables\":[]}".to_vec();
    let (valid, invalid) = read_files(&[("bom.json".into(), std::mem::take(&mut bytes))]);
    assert!(invalid.is_empty(), "{invalid:?}");
    assert_eq!(valid[0].name, "A\u{fffd}");
}

#[test]
fn bruno_validation_errors_match_js_messages() {
    let cases = [
        (
            r#"{"info":{"type":"bruno-environment"},"environments":[1]}"#,
            "Invalid environment: expected an object",
        ),
        (
            r#"{"variables":[]}"#,
            "Invalid environment: missing or invalid name",
        ),
        (
            r#"{"name":"  ","variables":[]}"#,
            "Invalid environment: missing or invalid name",
        ),
        (
            r#"{"name":true,"variables":[]}"#,
            "Invalid environment: missing or invalid name",
        ),
        (
            r#"{"name":"a"}"#,
            "Invalid environment: missing or invalid variables array",
        ),
        (
            r#"{"name":"a","variables":{}}"#,
            "Invalid environment: missing or invalid variables array",
        ),
        (
            r#"{"name":"a","variables":[null]}"#,
            "Invalid variable at index 0: expected an object",
        ),
        (
            r#"{"name":"a","variables":[{"name":"x"},{"value":"1"}]}"#,
            "Invalid variable at index 1: missing or invalid name",
        ),
        (
            r#"{"name":"a","variables":[{"name":""}]}"#,
            "Invalid variable at index 0: missing or invalid name",
        ),
        (
            r#"{"name":"a","variables":[{"name":5}]}"#,
            "Invalid variable at index 0: missing or invalid name",
        ),
        (
            r#"{"name":"a","variables":[],"extends":"../x"}"#,
            "Invalid environment: extends is not a valid environment name",
        ),
        (
            r#"{"name":"a","variables":[],"extends":"CON"}"#,
            "Invalid environment: extends is not a valid environment name",
        ),
        (
            r#"{"name":"a","variables":[],"extends":5}"#,
            "Invalid environment: extends is not a valid environment name",
        ),
    ];
    for (text, error) in cases {
        let (valid, invalid) = read_one(text);
        assert!(valid.is_empty(), "{text}");
        assert_eq!(errors(&invalid), [error], "{text}");
    }
    // A blank or null extends is no parent; a padded one is trimmed.
    let (valid, _) = read_one(r#"{"name":"a","variables":[],"extends":""}"#);
    assert_eq!(valid[0].parent, None);
    let (valid, _) = read_one(r#"{"name":"a","variables":[],"extends":null}"#);
    assert_eq!(valid[0].parent, None);
    let (valid, _) = read_one(r#"{"name":"a","variables":[],"extends":" base "}"#);
    assert_eq!(valid[0].parent.as_deref(), Some("base"));
    // A number name is kept as text, a padded name is kept as is.
    let (valid, _) = read_one(r#"{"name":42,"variables":[]}"#);
    assert_eq!(valid[0].name, "42");
    let (valid, _) = read_one(r#"{"name":" padded ","variables":[]}"#);
    assert_eq!(valid[0].name, " padded ");
}

#[test]
fn arrays_and_bruno_export_wrappers_keep_valid_entries() {
    let (valid, invalid) = read_one(
        r#"{"info":{"type":"bruno-environment"},"environments":[{"name":"a","variables":[]},{"name":""},{"name":"b","variables":[]}]}"#,
    );
    assert_eq!(
        valid.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(invalid.len(), 1);
    // An array with one Bruno export entry is Bruno, entry by entry.
    let (valid, invalid) = read_one(
        r#"[{"name":"a","variables":[],"info":{"type":"bruno-environment"}},{"name":"b"}]"#,
    );
    assert_eq!(valid.len(), 1);
    assert_eq!(invalid.len(), 1);
    // Bruno info without an environments array is a single environment.
    let (valid, _) =
        read_one(r#"{"info":{"type":"bruno-environment"},"name":"one","variables":[]}"#);
    assert_eq!(valid[0].name, "one");
}

#[test]
fn variable_fields_follow_build_env_variable() {
    let (valid, _) = read_one(
        r#"{"name":"a","variables":[
            {"name":"s","value":"v","secret":"yes"},
            {"name":"n","value":7,"enabled":0},
            {"name":"b","value":true,"dataType":"string"},
            {"name":"o","value":null,"dataType":"object","description":""},
            {"name":"d","value":"x","enabled":false,"description":"text"}
        ]}"#,
    );
    let vars = &valid[0].variables;
    // Truthy secret: secret with no value.
    assert!(vars[0].secret);
    assert_eq!(vars[0].value, "");
    // enabled !== false.
    assert!(vars[1].enabled);
    assert_eq!(vars[1].value, "7");
    assert_eq!(vars[2].value, "true");
    assert_eq!(vars[2].data_type, "");
    assert_eq!(vars[3].value, "");
    assert_eq!(vars[3].data_type, "object");
    assert!(!vars[4].enabled);
    assert_eq!(vars[4].description, "text");
}

#[test]
fn float_zero_secret_flag_is_not_a_secret() {
    let (valid, _) =
        read_one(r#"{"name":"a","variables":[{"name":"x","value":"v","secret":0.0}]}"#);
    assert!(!valid[0].variables[0].secret);
    assert_eq!(valid[0].variables[0].value, "v");
}

#[test]
fn number_names_are_formatted_like_js_string() {
    // Two Bruno-format files: an array without export info is Postman format.
    let (valid, _) = read_files(&[
        file("a.json", r#"{"name":1.0,"variables":[]}"#),
        file("b.json", r#"{"name":1e21,"variables":[]}"#),
    ]);
    assert_eq!(valid[0].name, "1");
    assert_eq!(valid[1].name, "1e+21");
}

#[test]
#[ignore = "Accepted difference: environment colours are stored and drawn as hex only, so named, rgb() and hsl() colours are dropped on import"]
fn css_colors_polished_accepts_are_kept() {
    let (valid, _) = read_one(
        r#"[{"name":"a","variables":[],"color":"red"},{"name":"b","variables":[],"color":"rgb(1, 2, 3)"}]"#,
    );
    assert_eq!(valid[0].color.as_deref(), Some("red"));
    assert_eq!(valid[1].color.as_deref(), Some("rgb(1, 2, 3)"));
}

#[test]
fn padded_hex_color_is_dropped_like_js() {
    let (valid, _) = read_one(r#"{"name":"a","variables":[],"color":" #fff"}"#);
    assert_eq!(valid[0].color, None);
}

#[test]
fn extends_array_is_accepted_like_js() {
    let (valid, invalid) = read_one(r#"{"name":"a","variables":[],"extends":["base"]}"#);
    assert!(invalid.is_empty(), "{invalid:?}");
    assert_eq!(valid.len(), 1);
}

#[test]
fn imported_secrets_are_deduplicated_keeping_one_with_a_value() {
    let (valid, _) = read_one(
        r#"{"id":"1","name":"pm","values":[
            {"key":"tok","value":"","type":"secret"},
            {"key":"tok","value":"s3cr3t","type":"secret"},
            {"key":"tok","value":"other","type":"secret"},
            {"key":"tok","value":"plain"}
        ]}"#,
    );
    let vars = &valid[0].variables;
    assert_eq!(vars.len(), 2);
    assert_eq!(vars[0].value, "s3cr3t");
    assert!(vars[0].secret);
    assert_eq!(vars[1].value, "plain");
    // The seed declares the secret once and never writes its value.
    let seed = valid[0].seed();
    assert_eq!(seed.secrets, [("tok".to_string(), true)]);
    assert_eq!(seed.fields.len(), 1);
}

#[test]
fn postman_environments_follow_the_converter() {
    let (valid, invalid) = read_one(
        r#"{"id":"x","name":"Postman","values":[
            {"key":"base url","value":"http://a","enabled":true},
            {"key":"ключ","value":"v"},
            {"key":"😀","value":"e"},
            {"key":null,"value":null},
            {"value":"only value"},
            {"key":"off","value":1,"enabled":false},
            {"key":"d","value":"","description":{"content":"from object"}},
            {"key":"s","value":"sv","secret":true}
        ]}"#,
    );
    assert!(invalid.is_empty());
    let vars = &valid[0].variables;
    let names: Vec<_> = vars.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["base_url", "____", "__", "", "off", "d", "s"]);
    assert_eq!(vars[3].value, "only value");
    assert_eq!(vars[4].value, "1");
    assert!(!vars[4].enabled);
    assert_eq!(vars[5].description, "from object");
    assert!(vars[6].secret);
    assert_eq!(
        vars[6].value, "sv",
        "Postman secrets keep their value for the import"
    );
    assert_eq!(valid[0].parent, None);
    assert_eq!(valid[0].color, None);
    // An array without Bruno info is read as Postman and has no name.
    let (valid, invalid) = read_one(r#"[{"name":"a","variables":[]}]"#);
    assert!(valid.is_empty());
    assert_eq!(
        errors(&invalid),
        ["Invalid environment: missing or invalid name"]
    );
    // Postman values that are not an array.
    let (_, invalid) = read_one(r#"{"id":"x","name":"p","values":{}}"#);
    assert_eq!(
        errors(&invalid),
        ["Unable to parse the postman environment json file"]
    );
}

#[test]
fn empty_postman_id_is_read_as_bruno_like_js() {
    let (valid, invalid) = read_one(r#"{"id":"","name":"p","values":[]}"#);
    assert!(valid.is_empty());
    assert_eq!(
        errors(&invalid),
        ["Invalid environment: missing or invalid variables array"]
    );
}

fn imported(name: &str, parent: Option<&str>) -> ImportedEnv {
    ImportedEnv {
        name: name.into(),
        parent: parent.map(Into::into),
        file_name: "x.json".into(),
        ..Default::default()
    }
}

#[test]
fn statuses_and_copy_names_normalize_case_and_spaces() {
    let existing = vec!["Dev".to_string(), "dev copy".to_string()];
    let envs = vec![imported(" DEV ", None), imported("qa", None)];
    assert_eq!(statuses(&envs, &existing), [Status::Duplicate, Status::New]);
    assert_eq!(copy_name("Dev", &existing), "Dev copy 2");
    assert_eq!(copy_name("x", &[]), "x copy");
}

#[test]
fn plan_follows_commit_environments() {
    let existing = vec!["Base".to_string(), "Dev".to_string()];
    let envs = vec![
        imported("Dev", Some("Base")),
        imported("Base", None),
        imported("Base", None),
        imported("New", Some("Base")),
    ];
    let st = statuses(&envs, &existing);
    assert_eq!(
        st,
        [
            Status::Duplicate,
            Status::Duplicate,
            Status::Duplicate,
            Status::New
        ]
    );
    // Replace both "Base"s: only the first replaces, the second is a copy.
    let replace = HashSet::from([1, 2]);
    let steps = plan(&envs, &st, &[0, 1, 2, 3], &replace, &existing);
    assert_eq!(
        steps,
        [
            (
                Step::Replace {
                    index: 1,
                    existing: "Base".into()
                },
                None
            ),
            (
                Step::Create {
                    index: 0,
                    name: "Dev copy".into()
                },
                Some("Base".into())
            ),
            (
                Step::Create {
                    index: 2,
                    name: "Base copy".into()
                },
                None
            ),
            (
                Step::Create {
                    index: 3,
                    name: "New".into()
                },
                Some("Base".into())
            ),
        ]
    );
    // Default "New": the parent lands as a copy and the children follow it.
    let steps = plan(&envs, &st, &[0, 1, 3], &HashSet::new(), &existing);
    assert_eq!(
        steps,
        [
            (
                Step::Create {
                    index: 1,
                    name: "Base copy".into()
                },
                None
            ),
            (
                Step::Create {
                    index: 0,
                    name: "Dev copy".into()
                },
                Some("Base copy".into())
            ),
            (
                Step::Create {
                    index: 3,
                    name: "New".into()
                },
                Some("Base copy".into())
            ),
        ]
    );
    // Two new environments of the same name: the second becomes a copy.
    let envs = vec![imported("X", None), imported("x", None)];
    let st = statuses(&envs, &[]);
    let steps = plan(&envs, &st, &[0, 1], &HashSet::new(), &[]);
    assert_eq!(
        steps,
        [
            (
                Step::Create {
                    index: 0,
                    name: "X".into()
                },
                None
            ),
            (
                Step::Create {
                    index: 1,
                    name: "x copy".into()
                },
                None
            ),
        ]
    );
}

#[test]
fn inheritance_order_survives_cycles_and_unselected_parents() {
    let envs = vec![
        imported("a", Some("b")),
        imported("b", Some("a")),
        imported("c", Some("missing")),
        imported("d", Some("c")),
    ];
    let order = inheritance_order(&envs, &[3, 2, 1, 0]);
    assert_eq!(order.len(), 4);
    let pos = |i: usize| order.iter().position(|&x| x == i).unwrap();
    assert!(pos(2) < pos(3));
    // An unselected parent does not pull itself in.
    assert_eq!(inheritance_order(&envs, &[3]), [3]);
}

#[test]
fn imported_names_are_sanitized_like_create_environment() {
    let envs = vec![imported("Prod: EU", None), imported("../evil", None)];
    let st = statuses(&envs, &[]);
    let steps = plan(&envs, &st, &[0, 1], &HashSet::new(), &[]);
    let names: Vec<_> = steps
        .iter()
        .map(|(s, _)| match s {
            Step::Create { name, .. } => name.clone(),
            Step::Replace { existing, .. } => existing.clone(),
        })
        .collect();
    assert_eq!(names, ["Prod- EU", "..-evil"]);
}

#[test]
fn export_lists_and_warns_about_unselected_parents() {
    let envs = vec![
        ("root".to_string(), None),
        ("mid".to_string(), Some("root".to_string())),
        ("leaf".to_string(), Some("mid".to_string())),
        ("lost".to_string(), Some("ghost".to_string())),
        ("x".to_string(), Some("x".to_string())),
    ];
    assert_eq!(export_visible(&envs, &[2]), [0, 1, 2]);
    assert_eq!(export_visible(&envs, &[]), [0, 1, 2, 3, 4]);
    assert_eq!(export_visible(&envs, &[4]), [4]);
    let warn = unselected_parents(&envs, &[false, false, true, true, true]);
    assert_eq!(warn[2], ["root", "mid"]);
    assert_eq!(warn[3], ["ghost"]);
    assert!(warn[4].is_empty());
    assert!(warn[0].is_empty());
    assert_eq!(
        adjust_format(ExportFormat::Folder, 1),
        ExportFormat::SingleObject
    );
    assert_eq!(
        adjust_format(ExportFormat::SingleObject, 2),
        ExportFormat::SingleFile
    );
    assert_eq!(adjust_format(ExportFormat::Folder, 3), ExportFormat::Folder);
}

#[test]
fn a_large_import_is_read_without_trouble() {
    let mut text = String::from(r#"{"name":"big","variables":["#);
    for i in 0..20_000 {
        if i > 0 {
            text.push(',');
        }
        text.push_str(&format!(
            r#"{{"name":"v{i}","value":"{}"}}"#,
            "x".repeat(50)
        ));
    }
    text.push_str("]}");
    let (valid, invalid) = read_one(&text);
    assert!(invalid.is_empty());
    assert_eq!(valid[0].variables.len(), 20_000);
    // Deeply nested JSON is refused instead of overflowing the stack.
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    let (valid, invalid) = read_one(&deep);
    assert!(valid.is_empty());
    assert_eq!(errors(&invalid), ["Unable to parse JSON"]);
}
