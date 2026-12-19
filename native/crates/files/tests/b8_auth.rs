//! B8: Digest, NTLM, WSSE, AWS Sig v4 and Akamai EdgeGrid authentication
//! in .bru and OpenCollection YAML, at request, folder and collection level.
use bruno_files::{auth_fields, CollectionAuth, Document, Error, Field, FolderSettings, Request};
use std::fs;
use tempfile::tempdir;

fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        ..Field::default()
    }
}

fn fields(mode: &str) -> Vec<Field> {
    auth_fields(mode)
        .iter()
        .map(|name| {
            let value = match *name {
                "maxBodySize" => "2048".to_owned(),
                "password" | "secretAccessKey" | "clientSecret" => "{{secret}}".to_owned(),
                other => format!("{other}-value"),
            };
            field(name, &value)
        })
        .collect()
}

const MODES: [&str; 5] = ["digest", "ntlm", "wsse", "awsv4", "akamai-edgegrid"];

#[test]
fn request_round_trip_in_both_formats() {
    let dir = tempdir().unwrap();
    for mode in MODES {
        for ext in ["bru", "yml"] {
            let path = dir.path().join(format!("{mode}.{ext}"));
            let request = Request {
                url: "https://example.org".into(),
                auth_type: mode.into(),
                auth: fields(mode),
                ..Request::default()
            };
            Document::create(&path, request.clone()).unwrap();
            let mut doc = Document::open(&path).unwrap();
            assert_eq!(doc.request, request, "{mode}.{ext}");
            let text = fs::read_to_string(&path).unwrap();
            if ext == "bru" {
                assert!(text.contains(&format!("  auth: {mode}\n")), "{text}");
                assert!(text.contains(&format!("auth:{mode} {{\n")), "{text}");
            } else {
                let yaml: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).unwrap();
                let auth = &yaml["http"]["auth"];
                assert_eq!(auth["type"], mode);
                if mode == "akamai-edgegrid" {
                    assert_eq!(auth["maxBodySize"], 2048);
                }
            }
            // Change one value, then switch to another mode and back off.
            doc.request.auth[0].value = "changed".into();
            doc.save().unwrap();
            assert_eq!(Document::open(&path).unwrap().request, doc.request);
            doc.request.auth_type = "none".into();
            doc.request.auth.clear();
            doc.save().unwrap();
            assert_eq!(Document::open(&path).unwrap().request.auth_type, "none");
        }
    }
}

/// What bruno-lang's jsonToBru and bruno-filestore write.
#[test]
fn reads_bruno_written_files() {
    let dir = tempdir().unwrap();
    let bru = "meta {\n  name: r\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://x\n  body: none\n  auth: ntlm\n}\n\nauth:ntlm {\n  username: bob\n  password: {{pw}}\n  domain: CORP\n\n}\n";
    let path = dir.path().join("ntlm.bru");
    fs::write(&path, bru).unwrap();
    assert_eq!(
        Document::open(&path).unwrap().request.auth,
        [
            field("username", "bob"),
            field("password", "{{pw}}"),
            field("domain", "CORP")
        ]
    );
    let edge = "get {\n  url: https://x\n  auth: akamai-edgegrid\n}\n\nauth:akamai-edgegrid {\n  accessToken: a\n  clientToken: c\n  clientSecret: s\n  nonce: \n  timestamp: \n  baseURL: \n  headersToSign: \n  maxBodySize: \n}\n";
    let path = dir.path().join("edge.bru");
    fs::write(&path, edge).unwrap();
    let doc = Document::open(&path).unwrap();
    assert_eq!(doc.request.auth_type, "akamai-edgegrid");
    assert_eq!(doc.request.auth.len(), 8);
    assert_eq!(doc.request.auth[7], field("maxBodySize", ""));
    let yml = "info:\n  name: r\n  type: http\nhttp:\n  method: GET\n  url: https://x\n  auth:\n    type: awsv4\n    accessKeyId: AKID\n    secretAccessKey: \"{{secret}}\"\n    service: execute-api\n    region: us-east-1\n";
    let path = dir.path().join("aws.yml");
    fs::write(&path, yml).unwrap();
    let mut doc = Document::open(&path).unwrap();
    assert_eq!(doc.request.auth.len(), 4);
    // A field the file lacks is appended where Bruno's form fills it in.
    doc.request.auth.push(field("profileName", "work"));
    doc.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("    profileName: work\n"), "{text}");
    assert_eq!(Document::open(&path).unwrap().request, doc.request);
}

#[test]
fn edgegrid_body_size_must_be_a_number() {
    let dir = tempdir().unwrap();
    for ext in ["bru", "yml"] {
        let path = dir.path().join(format!("e.{ext}"));
        Document::create(
            &path,
            Request {
                url: "https://x".into(),
                ..Request::default()
            },
        )
        .unwrap();
        let mut doc = Document::open(&path).unwrap();
        doc.request.auth_type = "akamai-edgegrid".into();
        doc.request.auth = fields("akamai-edgegrid");
        doc.request.auth[7].value = "{{size}}".into();
        assert!(matches!(doc.save(), Err(Error::Invalid(_))));
        doc.request.auth[7].value = String::new();
        doc.save().unwrap();
        assert_eq!(Document::open(&path).unwrap().request, doc.request);
    }
}

#[test]
fn collection_and_folder_levels() {
    for file in ["collection.bru", "opencollection.yml"] {
        let dir = tempdir().unwrap();
        let root = dir.path();
        if file != "collection.bru" {
            fs::write(root.join(file), "opencollection: 1.0.0\ninfo:\n  name: c\n").unwrap();
        }
        for mode in MODES {
            let mut doc = CollectionAuth::open(root).unwrap();
            doc.request_mut().auth_type = mode.into();
            doc.request_mut().auth = fields(mode);
            doc.save().unwrap();
            let mut reopened = CollectionAuth::open(root).unwrap();
            assert_eq!(reopened.request_mut().auth_type, mode, "{file}");
            assert_eq!(reopened.request_mut().auth, fields(mode), "{file}");
        }
        let text = fs::read_to_string(root.join(file)).unwrap();
        // Switching modes removes the previous mode's credentials.
        assert!(!text.contains("auth:digest"), "{text}");
        assert!(!text.contains("domain"), "{text}");
    }
    for (name, seed) in [
        ("folder.bru", "meta {\n  name: F\n}\n"),
        ("folder.yml", "info:\n  name: F\n"),
    ] {
        let dir = tempdir().unwrap();
        for mode in MODES {
            let mut folder = FolderSettings::open(dir.path(), (name, seed.into())).unwrap();
            folder.scope_mut().auth_type = mode.into();
            folder.scope_mut().auth = fields(mode);
            folder.save().unwrap();
            let reopened = FolderSettings::open(dir.path(), (name, seed.into())).unwrap();
            assert_eq!(reopened.scope().auth_type, mode, "{name}");
            assert_eq!(reopened.scope().auth, fields(mode), "{name}");
        }
    }
}

/// B8 review: the body limit is checked only when it changes, so a value
/// the file already holds never blocks an edit of another field.
#[test]
fn edgegrid_body_size_is_checked_only_when_it_changes() {
    let dir = tempdir().unwrap();
    let files = [
        (
            "e.bru",
            "meta {\n  name: e\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://x\n  body: none\n  auth: akamai-edgegrid\n}\n\nauth:akamai-edgegrid {\n  accessToken: a\n  clientToken: c\n  clientSecret: s\n  nonce: \n  timestamp: \n  baseURL: \n  headersToSign: \n  maxBodySize: {{size}}\n}\n",
        ),
        (
            "e.yml",
            "info:\n  name: e\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://x\n  auth:\n    type: akamai-edgegrid\n    accessToken: a\n    clientToken: c\n    clientSecret: s\n    maxBodySize: '{{size}}'\n",
        ),
    ];
    for (name, text) in files {
        let path = dir.path().join(name);
        fs::write(&path, text).unwrap();
        let mut doc = Document::open(&path).unwrap();
        let at = |doc: &Document, name: &str| {
            doc.request
                .auth
                .iter()
                .position(|f| f.name == name)
                .unwrap()
        };
        let token = at(&doc, "accessToken");
        doc.request.auth[token].value = "b".into();
        doc.save().unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("{{size}}"), "{name}: {saved}");
        let size = at(&doc, "maxBodySize");
        doc.request.auth[size].value = "12kb".into();
        assert!(matches!(doc.save(), Err(Error::Invalid(_))), "{name}");
    }
}

/// A .yml request without `maxBodySize` reads it as empty, and an empty
/// one is left out again.
#[test]
fn yaml_without_max_body_size_reads_empty() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("e.yml");
    fs::write(
        &path,
        "info:\n  name: e\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://x\n  auth:\n    type: akamai-edgegrid\n    accessToken: a\n",
    )
    .unwrap();
    let mut doc = Document::open(&path).unwrap();
    let size = doc.request.auth.iter().find(|f| f.name == "maxBodySize");
    assert_eq!(size.map(|f| f.value.as_str()), Some(""));
    doc.request.auth[0].value = "b".into();
    doc.save().unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(!saved.contains("maxBodySize"), "{saved}");
    assert_eq!(Document::open(&path).unwrap().request, doc.request);
}
