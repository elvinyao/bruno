//! Imported environments: created whole, or replacing an existing file.
use bruno_files::{
    parse_dotenv, read_environment, read_environment_color, EnvironmentDocument as Env,
    EnvironmentSeed, Field,
};
use std::fs;
use tempfile::tempdir;

fn field(name: &str, value: &str, enabled: bool) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        enabled,
        ..Default::default()
    }
}

fn seed() -> EnvironmentSeed {
    let mut port = field("port", "8080", false);
    port.data_type = "number".into();
    EnvironmentSeed {
        fields: vec![field("host", "https://x.test", true), port],
        secrets: vec![("token".into(), true), ("old".into(), false)],
        color: Some("#2E8A54".into()),
        parent: Some("base".into()),
    }
}

#[test]
fn bru_and_yaml_imports_keep_every_part() {
    for ext in ["bru", "yml"] {
        let root = tempdir().unwrap();
        let file = format!("Imported.{ext}");
        let doc = Env::create_seeded(root.path(), &file, &seed()).unwrap();
        assert_eq!(doc.parent_name(), Some("base"));
        assert_eq!(doc.color(), Some("#2E8A54"));
        assert_eq!(doc.secret_names(), ["token", "old"]);
        assert_eq!(doc.active_secret_names(), ["token"]);
        let fields: Vec<_> = doc.variables().cloned().collect();
        assert_eq!(fields, seed().fields, "{ext}");
        let path = root.path().join("environments").join(&file);
        assert_eq!(
            read_environment_color(&path).unwrap().as_deref(),
            Some("#2E8A54")
        );
        // Never replaces an existing file.
        assert!(Env::create_seeded(root.path(), &file, &seed()).is_err());
        if ext == "yml" {
            let text = fs::read_to_string(&path).unwrap();
            assert!(text.starts_with("name: \"Imported\"\n"), "{text}");
        }
    }
}

#[test]
fn empty_seed_matches_a_plain_create() {
    let root = tempdir().unwrap();
    let doc = Env::create_seeded(root.path(), "a.bru", &EnvironmentSeed::default()).unwrap();
    assert!(doc.variables().next().is_none());
    assert_eq!(
        fs::read_to_string(root.path().join("environments/a.bru")).unwrap(),
        "vars {\n}\n"
    );
}

#[test]
fn replace_rewrites_variables_and_keeps_the_name() {
    let root = tempdir().unwrap();
    let dir = root.path().join("environments");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("qa.yml"),
        "name: qa\ncolor: \"#CE4F3B\"\nvariables:\n  - name: a\n    value: one\n",
    )
    .unwrap();
    fs::write(dir.join("base.yml"), "name: base\n").unwrap();
    let doc = Env::open(root.path(), "qa.yml").unwrap();
    let replaced = doc.replace_seeded(&seed()).unwrap();
    assert_eq!(replaced.name(), "qa");
    let text = fs::read_to_string(dir.join("qa.yml")).unwrap();
    assert!(text.starts_with("name: \"qa\"\n"), "{text}");
    let fields = read_environment(&dir.join("qa.yml")).unwrap();
    assert_eq!(fields[0].name, "host");
    assert!(fields.iter().all(|f| f.name != "a"));
    // A stale snapshot is refused.
    assert!(doc.replace_seeded(&EnvironmentSeed::default()).is_err());
}

#[test]
fn bad_metadata_is_refused() {
    let root = tempdir().unwrap();
    let bad_color = EnvironmentSeed {
        color: Some("red\nvars {".into()),
        ..Default::default()
    };
    assert!(Env::create_seeded(root.path(), "a.bru", &bad_color).is_err());
    let bad_parent = EnvironmentSeed {
        parent: Some("../x".into()),
        ..Default::default()
    };
    assert!(Env::create_seeded(root.path(), "a.yml", &bad_parent).is_err());
    let bad_secret = EnvironmentSeed {
        secrets: vec![("a]\nvars {".into(), true)],
        ..Default::default()
    };
    assert!(Env::create_seeded(root.path(), "a.bru", &bad_secret).is_err());
    assert!(!root.path().join("environments/a.bru").exists());
}

#[test]
fn dotenv_text_parses_like_a_file() {
    let fields = parse_dotenv("\u{feff}# c\nA=1\nexport B=\"x\\ny\"\nA=2\n").unwrap();
    let pairs: Vec<_> = fields.iter().map(|f| (&*f.name, &*f.value)).collect();
    assert_eq!(pairs, [("A", "2"), ("B", "x\ny")]);
}
