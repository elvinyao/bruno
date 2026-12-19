//! QA B8: Digest, NTLM, WSSE, AWS Sig v4 and Akamai EdgeGrid in files
//! written by Bruno's JS (bruno-lang jsonToBru, bruno-filestore YAML) and
//! round trips of awkward values.
use bruno_files::{auth_fields, Document, Field, FolderSettings, Request};
use std::fs;
use tempfile::tempdir;

fn field(name: &str, value: &str) -> Field {
    Field {
        name: name.into(),
        value: value.into(),
        ..Field::default()
    }
}

fn values(request: &Request) -> Vec<(String, String)> {
    request
        .auth
        .iter()
        .map(|f| (f.name.clone(), f.value.clone()))
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(n, v)| (n.to_string(), v.to_string()))
        .collect()
}

/// bruno-lang's v2 fixture `request.bru`, as jsonToBru writes inactive
/// auth blocks next to the active one, read with each mode switched on.
#[test]
fn reads_the_bruno_lang_fixture_blocks() {
    let fixture = "meta {\n  name: Send Bulk SMS\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://api.textlocal.in/send/:id\n  body: json\n  auth: MODE\n}\n\nheaders {\n  content-type: application/json\n}\n\nauth:awsv4 {\n  accessKeyId: A12345678\n  secretAccessKey: thisisasecret\n  sessionToken: thisisafakesessiontoken\n  service: execute-api\n  region: us-east-1\n  profileName: test_profile\n}\n\nauth:basic {\n  username: john\n  password: secret\n}\n\nauth:wsse {\n  username: john\n  password: secret\n}\n\nauth:bearer {\n  token: 123\n}\n\nauth:digest {\n  username: john\n  password: secret\n}\n\nauth:ntlm {\n  username: u\n  password: p\n  domain: d\n\n}\n\nauth:akamai-edgegrid {\n  accessToken: at\n  clientToken: ct\n  clientSecret: cs\n  nonce: \n  timestamp: \n  baseURL: https://akaa.example\n  headersToSign: X-A,X-B\n  maxBodySize: 131072\n}\n\nbody:json {\n  {}\n}\n";
    let dir = tempdir().unwrap();
    let expected = [
        (
            "awsv4",
            pairs(&[
                ("accessKeyId", "A12345678"),
                ("secretAccessKey", "thisisasecret"),
                ("sessionToken", "thisisafakesessiontoken"),
                ("service", "execute-api"),
                ("region", "us-east-1"),
                ("profileName", "test_profile"),
            ]),
        ),
        (
            "wsse",
            pairs(&[("username", "john"), ("password", "secret")]),
        ),
        (
            "digest",
            pairs(&[("username", "john"), ("password", "secret")]),
        ),
        (
            "ntlm",
            pairs(&[("username", "u"), ("password", "p"), ("domain", "d")]),
        ),
        (
            "akamai-edgegrid",
            pairs(&[
                ("accessToken", "at"),
                ("clientToken", "ct"),
                ("clientSecret", "cs"),
                ("nonce", ""),
                ("timestamp", ""),
                ("baseURL", "https://akaa.example"),
                ("headersToSign", "X-A,X-B"),
                ("maxBodySize", "131072"),
            ]),
        ),
    ];
    for (mode, fields) in expected {
        let path = dir.path().join(format!("{mode}.bru"));
        let text = fixture.replace("MODE", mode);
        fs::write(&path, &text).unwrap();
        let mut doc = Document::open(&path).unwrap();
        assert_eq!(doc.request.auth_type, mode);
        assert_eq!(values(&doc.request), fields, "{mode}");
        // Editing one value touches only that line; other blocks stay.
        doc.request.auth[0].value = "edited".into();
        doc.save().unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        let first = auth_fields(mode)[0];
        let old_line = format!("  {first}: {}\n", fields[0].1);
        let mut want = text.clone();
        let block = want.find(&format!("auth:{mode} {{")).unwrap();
        let at = block + want[block..].find(&old_line).unwrap();
        want.replace_range(at..at + old_line.len(), &format!("  {first}: edited\n"));
        assert_eq!(saved, want, "{mode}");
    }
}

/// bruToJson: an ntlm block without its domain line reads as an empty
/// domain; Rust's form adds the line when a domain is typed.
#[test]
fn ntlm_without_domain_line() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("n.bru");
    fs::write(
        &path,
        "get {\n  url: https://x\n  auth: ntlm\n}\n\nauth:ntlm {\n  username: u\n  password: p\n}\n",
    )
    .unwrap();
    let mut doc = Document::open(&path).unwrap();
    assert_eq!(
        values(&doc.request),
        pairs(&[("username", "u"), ("password", "p")])
    );
    doc.request.auth.push(field("domain", "CORP"));
    doc.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("auth:ntlm {\n  username: u\n  password: p\n  domain: CORP\n}"),
        "{text}"
    );
}

/// Values that need care: unicode, colons, braces, quotes, `#`, `~`,
/// templates, and multiline text (bruno-lang's ''' blocks).
#[test]
fn awkward_values_round_trip_in_both_formats() {
    let awkward = [
        "pässwörd 日本 🔑",
        "a: b: c",
        "}{ p}w{",
        "\"dq\" 'sq' `bt`",
        "#not-a-comment",
        "{{process.env.SECRET}}",
        "~tilde",
        "a\\b\\\\c",
        "x=1&y=2;z",
        "line1\nline2",
        "AKIA/+==",
    ];
    let dir = tempdir().unwrap();
    for ext in ["bru", "yml"] {
        for mode in ["digest", "ntlm", "wsse", "awsv4", "akamai-edgegrid"] {
            for (i, value) in awkward.iter().enumerate() {
                let path = dir.path().join(format!("{mode}-{i}.{ext}"));
                let auth: Vec<Field> = auth_fields(mode)
                    .iter()
                    .map(|name| {
                        if *name == "maxBodySize" {
                            field(name, "1024")
                        } else {
                            field(name, value)
                        }
                    })
                    .collect();
                let request = Request {
                    url: "https://example.org".into(),
                    auth_type: mode.into(),
                    auth,
                    ..Request::default()
                };
                Document::create(&path, request.clone()).unwrap();
                let mut doc = Document::open(&path).unwrap();
                assert_eq!(doc.request, request, "{mode}.{ext} {value:?}");
                // Edit in place, then reopen.
                let last = doc.request.auth.len() - 2;
                doc.request.auth[last].value = format!("{value}-2");
                doc.save().unwrap();
                assert_eq!(
                    Document::open(&path).unwrap().request,
                    doc.request,
                    "{mode}.{ext} {value:?} (edited)"
                );
            }
        }
    }
}

/// What bruno-filestore writes: every string field, maxBodySize as a
/// number or left out, quoted values.
#[test]
fn reads_filestore_yaml() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("e.yml");
    fs::write(
        &path,
        "info:\n  name: e\n  type: http\n  seq: 1\n\nhttp:\n  method: POST\n  url: https://x\n  auth:\n    type: akamai-edgegrid\n    accessToken: at\n    clientToken: ct\n    clientSecret: \"{{cs}}\"\n    nonce: ''\n    timestamp: ''\n    baseURL: https://akaa.example\n    headersToSign: X-A, X-B\n    maxBodySize: 65536\n",
    )
    .unwrap();
    let doc = Document::open(&path).unwrap();
    assert_eq!(
        values(&doc.request),
        pairs(&[
            ("accessToken", "at"),
            ("clientToken", "ct"),
            ("clientSecret", "{{cs}}"),
            ("nonce", ""),
            ("timestamp", ""),
            ("baseURL", "https://akaa.example"),
            ("headersToSign", "X-A, X-B"),
            ("maxBodySize", "65536"),
        ])
    );
    // No maxBodySize at all (JS leaves out a null).
    let path = dir.path().join("n.yml");
    fs::write(
        &path,
        "info:\n  name: n\n  type: http\nhttp:\n  method: GET\n  url: https://x\n  auth:\n    type: akamai-edgegrid\n    accessToken: at\n    clientToken: ct\n    clientSecret: cs\n",
    )
    .unwrap();
    let doc = Document::open(&path).unwrap();
    assert_eq!(doc.request.auth_type, "akamai-edgegrid");
    assert!(doc
        .request
        .auth
        .iter()
        .all(|f| f.name != "maxBodySize" || f.value.is_empty()));
    // NTLM and WSSE in YAML, unicode and a template.
    let path = dir.path().join("w.yml");
    fs::write(
        &path,
        "info:\n  name: w\n  type: http\nhttp:\n  method: GET\n  url: https://x\n  auth:\n    type: ntlm\n    username: \"Jürgen\"\n    password: \"{{process.env.PW}}\"\n    domain: ''\n",
    )
    .unwrap();
    assert_eq!(
        values(&Document::open(&path).unwrap().request),
        pairs(&[
            ("username", "Jürgen"),
            ("password", "{{process.env.PW}}"),
            ("domain", "")
        ])
    );
}

/// jsonToBru writes an ntlm block with a blank line before its brace;
/// a new Rust file has none (cosmetic: JS reads both the same).
#[test]
fn ntlm_block_text_like_json_to_bru() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("n.bru");
    Document::create(
        &path,
        Request {
            url: "https://x".into(),
            auth_type: "ntlm".into(),
            auth: vec![
                field("username", "u"),
                field("password", "p"),
                field("domain", "d"),
            ],
            ..Request::default()
        },
    )
    .unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("auth:ntlm {\n  username: u\n  password: p\n  domain: d\n\n}\n"),
        "{text}"
    );
}

/// bruno-filestore leaves `maxBodySize` out when it is empty (null);
/// Rust writes `maxBodySize: ''`.
#[test]
fn yaml_empty_max_body_size_is_left_out() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("e.yml");
    let auth = auth_fields("akamai-edgegrid")
        .iter()
        .map(|n| field(n, if *n == "maxBodySize" { "" } else { "v" }))
        .collect();
    Document::create(
        &path,
        Request {
            url: "https://x".into(),
            auth_type: "akamai-edgegrid".into(),
            auth,
            ..Request::default()
        },
    )
    .unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("maxBodySize"), "{text}");
}

/// Folder inheritance: a folder's `auth { mode: inherit }` with stale
/// blocks of other modes still opens, and switching to ntlm writes its
/// block.
#[test]
fn folder_with_inherit_and_stale_blocks() {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("folder.bru"),
        "meta {\n  name: F\n}\n\nauth {\n  mode: inherit\n}\n\nauth:wsse {\n  username: old\n  password: old\n}\n",
    )
    .unwrap();
    let seed = ("folder.bru", "meta {\n  name: F\n}\n".to_owned());
    let mut folder = FolderSettings::open(dir.path(), seed.clone()).unwrap();
    assert_eq!(folder.scope().auth_type, "inherit");
    folder.scope_mut().auth_type = "ntlm".into();
    folder.scope_mut().auth = vec![
        field("username", "u"),
        field("password", "{{pw}}"),
        field("domain", "D"),
    ];
    folder.save().unwrap();
    let reopened = FolderSettings::open(dir.path(), seed).unwrap();
    assert_eq!(reopened.scope().auth_type, "ntlm");
    assert_eq!(
        values(&Request {
            auth: reopened.scope().auth.clone(),
            ..Request::default()
        }),
        pairs(&[("username", "u"), ("password", "{{pw}}"), ("domain", "D")])
    );
}
