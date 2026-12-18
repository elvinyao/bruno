use super::*;

fn request(base: &str, grant: &str, extra: &[(&str, &str)]) -> Request {
    let token_url = format!("{base}/token");
    let auth = [
        ("grant_type", grant),
        ("client_id", "desktop"),
        ("access_token_url", &token_url),
    ]
    .into_iter()
    .chain(extra.iter().copied())
    .map(|(name, value)| Field {
        data_type: String::new(),
        description: String::new(),
        name: name.into(),
        value: value.into(),
        enabled: true,
    })
    .collect();
    Request {
        auth_type: "oauth2".into(),
        auth,
        url: format!("{base}/resource"),
        ..Default::default()
    }
}

fn expired() -> Result<Token> {
    Token::parse(
        br#"{"access_token":"old","refresh_token":"rotate","expires_in":0}"#,
        None,
    )
}

#[tokio::test]
async fn inherited_auto_fetch_and_refresh_are_shared_across_runner_and_proxy() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let proxy = serde_json::json!({"proxy":{"inherit":false,"config":{
        "hostname":"127.0.0.1","port":listener.local_addr()?.port()
    }}});
    fs::write(root.join("bruno.json"), proxy.to_string())?;
    fs::write(
        root.join("opencollection.yml"),
        r#"request:
  auth:
    type: oauth2
    flow: client_credentials
    credentials:
      clientId: desktop
    accessTokenUrl: http://127.0.0.1:1/token
    refreshTokenUrl: http://127.0.0.1:1/refresh
    settings:
      autoFetchToken: true
      autoRefreshToken: true
"#,
    )?;
    let engine = Engine::new()?;
    let (runner, _) = engine.for_run();
    let req = Request {
        auth_type: "inherit".into(),
        url: "http://127.0.0.1:1/resource".into(),
        ..Default::default()
    };
    let account = engine.review_oauth(&req, Some(root), None, Selection::default())?;
    assert!(account.lock()?.is_none());
    for (endpoint, grant) in [
        ("token", "client_credentials"),
        ("refresh", "refresh_token"),
    ] {
        if grant == "refresh_token" {
            *account.lock()? = Some(expired()?);
        }
        let server = async {
            let token = respond(
                &listener,
                200,
                r#"{"access_token":"shared","refresh_token":"next"}"#,
            )
            .await?;
            assert_eq!(
                token.first_line.trim(),
                format!("POST http://127.0.0.1:1/{endpoint} HTTP/1.1")
            );
            assert_eq!(token.form["grant_type"], grant);
            if grant == "refresh_token" {
                assert_eq!(token.form["refresh_token"], "rotate");
            }
            for _ in 0..2 {
                let resource = respond(&listener, 200, "{}").await?;
                assert_eq!(resource.headers["authorization"], "Bearer shared");
            }
            Ok::<_, anyhow::Error>(())
        };
        tokio::try_join!(
            server,
            engine.send(req.clone(), Some(root.into()), None, Selection::default()),
            runner.send(req.clone(), Some(root.into()), None, Selection::default())
        )?;
        let slot = account.lock()?;
        assert_eq!(slot.as_ref().unwrap().refresh.as_deref(), Some("next"));
    }
    Ok(())
}

#[tokio::test]
async fn failed_refresh_falls_back_to_password_for_introspection() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let engine = Engine::new()?;
    let mut req = request(
        &base,
        "password",
        &[
            ("auto_refresh_token", "true"),
            ("username", "synthetic"),
            ("password", "test"),
        ],
    );
    req.pre_script = "throw new Error('should not run')".into();
    let account = engine.review_oauth(&req, None, None, Selection::default())?;
    *account.lock()? = Some(expired()?);
    let server = async {
        let refresh = respond(&listener, 400, "{}").await?;
        assert_eq!(refresh.form["grant_type"], "refresh_token");
        let issue = respond(&listener, 200, r#"{"access_token":"new"}"#).await?;
        assert_eq!(issue.form["grant_type"], "password");
        assert_eq!(issue.form["username"], "synthetic");
        let resource=respond(&listener,200,r#"{"data":{"__schema":{"queryType":{"name":"Query"},"types":[{"kind":"OBJECT","name":"Query","fields":[]}]}}}"#).await?;
        assert_eq!(resource.headers["authorization"], "Bearer new");
        Ok::<_, anyhow::Error>(())
    };
    tokio::try_join!(
        server,
        engine.introspect(req, None, None, Selection::default())
    )?;
    Ok(())
}

#[tokio::test]
async fn browser_sign_in_is_explicit_but_an_existing_token_can_refresh() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let engine = Engine::new()?;
    let req = request(
        &base,
        "authorization_code",
        &[
            ("auto_fetch_token", "true"),
            ("auto_refresh_token", "true"),
            ("authorization_url", &base),
        ],
    );
    let account = engine.review_oauth(&req, None, None, Selection::default())?;
    assert!(!account.settings.auto_fetch);
    assert!(engine
        .send(req.clone(), None, None, Selection::default())
        .await
        .is_err());
    *account.lock()? = Some(expired()?);
    let server = async {
        let refresh = respond(&listener, 200, r#"{"access_token":"renewed"}"#).await?;
        assert_eq!(refresh.form["grant_type"], "refresh_token");
        let resource = respond(&listener, 200, "{}").await?;
        assert_eq!(resource.headers["authorization"], "Bearer renewed");
        Ok::<_, anyhow::Error>(())
    };
    tokio::try_join!(server, engine.send(req, None, None, Selection::default()))?;
    Ok(())
}

#[tokio::test]
async fn send_timeout_includes_the_token_exchange() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let engine = Engine::new()?;
    let mut req = request(&base, "client_credentials", &[]);
    req.settings.timeout_ms = Some(50);
    let account = engine.review_oauth(&req, None, None, Selection::default())?;
    // Leave the token endpoint connected without returning a response.
    let result = timeout(
        Duration::from_secs(2),
        engine.send(req, None, None, Selection::default()),
    )
    .await?;
    let error = result.err().context("expected request timeout")?;
    assert!(matches!(
        error.downcast_ref::<bruno_http::Error>(),
        Some(bruno_http::Error::Timeout)
    ));
    assert!(account.lock()?.is_none());
    Ok(())
}

#[tokio::test]
async fn cancelled_send_releases_slot_and_waiters_share_a_failed_attempt() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let engine = Engine::new()?;
    let req = request(&base, "client_credentials", &[("auto_fetch_token", "true")]);
    let account = engine.review_oauth(&req, None, None, Selection::default())?;
    let job = tokio::spawn(async move { engine.send(req, None, None, Selection::default()).await });
    let (mut socket, _) = timeout(Duration::from_secs(3), listener.accept()).await??;
    assert!(account.lock().is_err());
    job.abort();
    assert!(matches!(job.await,Err(e) if e.is_cancelled()));
    assert!(account.lock()?.is_none());
    let mut discarded = Vec::new();
    timeout(Duration::from_secs(2), socket.read_to_end(&mut discarded)).await??;

    let (first, second, response) = timeout(Duration::from_secs(3), async {
        tokio::join!(
            account.placement(),
            account.placement(),
            respond(&listener, 400, "{}")
        )
    })
    .await?;
    assert!(first.is_err() && second.is_err());
    assert_eq!(response?.form["grant_type"], "client_credentials");
    let (auth, retry) = tokio::join!(
        account.placement(),
        respond(&listener, 200, r#"{"access_token":"retry"}"#)
    );
    retry?;
    assert!(matches!(auth?,Auth::ApiKey {value,..} if value=="Bearer retry"));
    Ok(())
}
