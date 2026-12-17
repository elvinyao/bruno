use bruno_files::{Document, Field, Request};
use std::fs;

fn field(key: &str, value: &str) -> Field {
    Field {
        data_type: String::new(),
        description: String::new(),
        name: key.into(),
        value: value.into(),
        enabled: true,
    }
}

#[test]
fn oauth2_round_trip_and_change_placement() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    for ext in ["bru", "yml"] {
        let path = dir.path().join(format!("auth.{ext}"));
        let req = Request {
            name: "Auth".into(),
            url: "https://example.test/".into(),
            auth_type: "oauth2".into(),
            auth: vec![
                field("grant_type", "authorization_code"),
                field("access_token_url", "{{base}}/token"),
                field("client_id", "desktop"),
                field("client_secret", "{{secret}}"),
                field("pkce", "true"),
                field("token_placement", "header"),
                field("token_header_prefix", "Bearer"),
            ],
            ..Default::default()
        };
        Document::create(&path, req)?;
        let mut doc = Document::open(&path)?;
        assert!(doc.request.auth.contains(&field("pkce", "true")));
        doc.request.auth.retain(|f| !f.name.starts_with("token_"));
        doc.request.auth.extend([
            field("token_placement", "url"),
            field("token_query_key", "access"),
        ]);
        doc.save()?;
        let doc = Document::open(&path)?;
        assert!(doc
            .request
            .auth
            .contains(&field("token_query_key", "access")));
        assert!(doc
            .request
            .auth
            .contains(&field("client_secret", "{{secret}}")));
        assert!(!doc
            .request
            .auth
            .iter()
            .any(|f| f.name == "token_header_prefix"));
    }
    Ok(())
}

#[test]
fn open_collection_preserves_extension_fields() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("req.yml");
    fs::write(&path, "info:\n  name: OAuth\n  type: http\nhttp:\n  url: /api\n  method: GET\n  auth:\n    type: oauth2\n    flow: authorization_code\n    credentials:\n      placement: basic_auth_header\n      clientId: client\n      vendor: keep # comment\n    pkce:\n      disabled: true\n    tokenConfig:\n      placement:\n        header: ''\n      source: id_token\n    settings:\n      autoRefreshToken: true\n")?;
    let mut doc = Document::open(&path)?;
    assert!(doc.request.auth.contains(&field("pkce", "false")));
    assert!(doc.request.auth.contains(&field("token_header_prefix", "")));
    assert!(doc
        .request
        .auth
        .contains(&field("auto_refresh_token", "true")));
    doc.request
        .auth
        .iter_mut()
        .find(|f| f.name == "client_id")
        .unwrap()
        .value = "new".into();
    doc.save()?;
    assert!(fs::read_to_string(&path)?.contains("vendor: keep # comment"));
    doc.request.auth_type = "none".into();
    doc.request.auth.clear();
    assert!(doc.render().is_err());
    Ok(())
}

#[test]
fn save_new_secrets_as_references_and_preserve_existing_values(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    for name in ["client_secret", "password"] {
        for extension in ["bru", "yml"] {
            let path = dir.path().join(format!("{name}.{extension}"));
            let request = Request {
                auth_type: "oauth2".into(),
                auth: vec![field("grant_type", "password"), field(name, "example")],
                ..Default::default()
            };
            assert!(Document::create(&path, request.clone()).is_err());
            assert!(!path.exists());
            let mut request = request;
            request.auth[1].value = "{{process.env.VALUE}}".into();
            Document::create(&path, request)?;
            let original = fs::read_to_string(&path)?.replace("{{process.env.VALUE}}", "existing");
            fs::write(&path, &original)?;
            let mut doc = Document::open(&path)?;
            doc.request.url = "https://example.org".into();
            doc.save()?;
            assert!(fs::read_to_string(&path)?.contains("existing"));
            doc.request
                .auth
                .iter_mut()
                .find(|v| v.name == name)
                .unwrap()
                .value = "new".into();
            assert!(doc.save().is_err());
        }
    }
    Ok(())
}
