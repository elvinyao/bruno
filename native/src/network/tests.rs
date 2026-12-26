use super::*;

#[test]
fn legacy_and_current_proxy_modes_override_app_defaults() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let file = root.join("bruno.json");
    let settings: Settings = serde_json::from_str(
        r#"{
        "proxy":{"source":"manual","config":{"hostname":"127.0.0.1","port":"3128"}}
    }"#,
    )?;
    let dotenv = Dotenv::from([("process.env.PASS".into(), "generated".into())]);
    let proxy = || {
        settings
            .resolve(Some(root), &dotenv)
            .map(|settings| settings.proxy)
    };
    let default = Proxy::manual("http", "127.0.0.1", Some(3128), None, "")?;
    assert!(proxy()? == default);
    fs::write(&file, r#"{"proxy":{"enabled":false}}"#)?;
    assert!(proxy()? == Proxy::Direct);
    fs::write(&file, r#"{"proxy":{"enabled":"global"}}"#)?;
    assert!(proxy()? == default);
    fs::write(
        &file,
        r#"{"proxy":{"enabled":true,"protocol":"http","hostname":"localhost","port":9000,
        "auth":{"enabled":false,"username":"user","password":"ignored"}}}"#,
    )?;
    assert!(proxy()? == Proxy::manual("http", "localhost", Some(9000), None, "")?);
    fs::write(
        &file,
        r#"{"proxy":{"inherit":false,"config":{"hostname":"localhost","port":9100,
        "auth":{"username":"user","password":"{{process.env.PASS}}"}}}}"#,
    )?;
    assert!(
        proxy()?
            == Proxy::manual(
                "http",
                "localhost",
                Some(9100),
                Some(("user", "generated")),
                ""
            )?
    );
    assert!(settings.resolve(Some(root), &Dotenv::new()).is_err());
    Ok(())
}

#[test]
fn yaml_aliases_and_disabled_rules_preserve_collection_priority() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut settings: Settings = serde_json::from_str(
        r#"{
        "request":{"clientCertificates":{"certs":[{"domain":"localhost","type":"pfx","pfxFilePath":"unused"}]}}
    }"#,
    )?;
    fs::write(
        root.join("opencollection.yml"),
        r#"
config:
  proxy:
    disabled: true
  clientCertificates:
    - domain: localhost
      disabled: true
    - domain: localhost
      type: pem
      certificateFilePath: ./cert.pem
      privateKeyFilePath: ./key.pem
"#,
    )?;
    fs::write(root.join("cert.pem"), "")?;
    fs::write(root.join("key.pem"), "")?;
    let network = settings.resolve(Some(root), &Dotenv::new())?;
    assert!(network.proxy == Proxy::Direct);
    assert_eq!(network.certificates.len(), 2);
    assert!(
        network.certificates[0]
            == ClientCertificate::new(
                "localhost",
                IdentityFiles::Pem {
                    certificate: bruno_files::paths::canonical(&root.join("cert.pem"))?,
                    key: bruno_files::paths::canonical(&root.join("key.pem"))?,
                },
                String::new()
            )?
    );
    settings
        .collections
        .insert(root.to_owned(), Collection::default());
    let network = settings.resolve(Some(root), &Dotenv::new())?;
    assert!(network.proxy == Proxy::System);
    assert_eq!(network.certificates.len(), 1);
    Ok(())
}

#[test]
fn local_overrides_persist_references_and_reject_literal_secrets_atomically() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let file = root.join("network.json");
    let mut settings = Settings::default();
    let mut collection = Collection::default();
    collection.proxy.config.auth.password = "{{process.env.PASS}}".into();
    collection.client_certificates.certs.push(Certificate {
        disabled: true,
        passphrase: "{{process.env.PHRASE}}".into(),
        ..Default::default()
    });
    settings.collections.insert(root.to_owned(), collection);
    settings.save(&file)?;
    let persisted = fs::read_to_string(&file)?;
    assert!(persisted.contains("{{process.env.PASS}}"));
    let mut settings = Settings::read(&file)?;
    settings
        .collections
        .get_mut(root)
        .unwrap()
        .client_certificates
        .certs[0]
        .passphrase = "literal".into();
    assert!(settings.save(&file).is_err());
    assert_eq!(persisted, fs::read_to_string(&file)?);
    let mut settings = Settings::read(&file)?;
    settings.proxy.config.auth.password = "literal".into();
    assert!(settings.save(&file).is_err());
    assert_eq!(persisted, fs::read_to_string(&file)?);
    Ok(())
}

#[tokio::test]
async fn engine_uses_selected_dotenv_for_collection_proxy() -> Result<()> {
    use crate::{engine::Engine, workspace::Selection};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mock = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let config = serde_json::json!({"proxy":{"inherit":false,"config":{
        "hostname":"127.0.0.1","port": mock.local_addr()?.port(),
        "auth":{"username":"sample","password":"{{process.env.PASS}}"}
    }}});
    fs::write(root.join("bruno.json"), config.to_string())?;
    fs::write(root.join(".env.local"), "PASS=abc\n")?;
    let server = tokio::spawn(async move {
        let (mut socket, _) = mock.accept().await?;
        let mut lines = BufReader::new(&mut socket).lines();
        let mut received = Vec::new();
        while let Some(line) = lines.next_line().await? {
            if line.is_empty() {
                break;
            }
            received.push(line);
        }
        socket
            .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            .await?;
        Ok::<_, std::io::Error>(received)
    });
    let request = bruno_files::Request {
        url: "http://127.0.0.1:1/route".into(),
        ..Default::default()
    };
    let selection = Selection {
        dotenv: Some(".env.local".into()),
        ..Default::default()
    };
    let reply = Engine::new()?
        .send(request, Some(root.into()), None, selection)
        .await?;
    assert_eq!(reply.status, 204);
    let received = server.await??;
    assert!(received[0].starts_with("GET http://127.0.0.1:1/route "));
    assert!(received
        .iter()
        .any(|line| line.eq_ignore_ascii_case("Proxy-Authorization: Basic c2FtcGxlOmFiYw==")));
    Ok(())
}

#[test]
fn app_pac_setting_roundtrips_and_collection_can_override_it() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("network.json");
    let mut settings: Settings = serde_json::from_str(
        r#"{"proxy":{"source":"pac","pac":{"source":"https://example.org/proxy.pac"}}}"#,
    )?;
    settings.save(&path)?;
    let read = Settings::read(&path)?;
    assert!(
        read.resolve(None, &Dotenv::default())?.proxy
            == Proxy::pac("https://example.org/proxy.pac")?
    );
    fs::write(
        temp.path().join("bruno.json"),
        r#"{"proxy":{"disabled":true}}"#,
    )?;
    assert!(read.resolve(Some(temp.path()), &Dotenv::default())?.proxy == Proxy::Direct);
    settings.proxy.pac.source.clear();
    assert!(settings.save(&path).is_err());
    Ok(())
}
