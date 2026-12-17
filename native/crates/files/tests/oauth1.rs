use bruno_files::{Document, Field, Request};
use std::fs;

fn field(name: &str, value: &str) -> Field {
    Field {
        data_type: String::new(),
        description: String::new(),
        name: name.into(),
        value: value.into(),
        enabled: true,
    }
}

#[test]
fn oauth1_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    for file in ["req.bru", "req.yml"] {
        let request = Request {
            url: "https://example.org/path".into(),
            auth_type: "oauth1".into(),
            auth: vec![
                field("consumerKey", "{{key}}"),
                field("accessTokenSecret", "{{token_secret}}"),
                field("privateKey", "@file(keys/test.pem)"),
                field("signatureMethod", "RSA-SHA256"),
                field("placement", "query"),
                field("includeBodyHash", "true"),
            ],
            ..Default::default()
        };
        let path = dir.path().join(file);
        Document::create(&path, request.clone()).unwrap();
        let mut doc = Document::open(&path).unwrap();
        assert_eq!(doc.request, request);
        let text = fs::read_to_string(&path).unwrap();
        if file.ends_with(".bru") {
            assert!(text.contains("token_secret: {{token_secret}}"));
            assert!(text.contains("private_key: @file(keys/test.pem)"));
            assert!(text.contains("placement: query\n"));
        } else {
            let yaml: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).unwrap();
            let auth = &yaml["http"]["auth"];
            assert_eq!(auth["privateKey"]["type"], "file");
            assert_eq!(auth["includeBodyHash"], true);
        }
        doc.request.auth[2].value = "synthetic\nmultiline".into();
        doc.request.auth[5].value = "false".into();
        doc.save().unwrap();
        assert_eq!(Document::open(&path).unwrap().request, doc.request);
        doc.request.auth_type = "none".into();
        doc.request.auth.clear();
        doc.save().unwrap();
        assert_eq!(Document::open(&path).unwrap().request, doc.request);
    }
}

#[test]
fn oauth1_edit_sparse_source() {
    let dir = tempfile::tempdir().unwrap();
    for (name, input) in [
        ("r.bru", "get {\n  url: http://example.org\n  auth: oauth1\n}\n\nauth:oauth1 {\n  consumer_key: abc\n  custom: keep\n}\n"),
        ("r.yml", "http:\n  method: GET\n  auth:\n    type: oauth1\n    custom: keep\n    consumerKey: abc\n"),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, input).unwrap();
        let mut doc = Document::open(&path).unwrap();
        assert_eq!(doc.request.auth, [field("consumerKey", "abc")]);
        doc.request.auth[0].value = "updated".into();
        doc.request.auth.push(field("callbackUrl", "oob"));
        doc.save().unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("custom: keep"));
    }
}
