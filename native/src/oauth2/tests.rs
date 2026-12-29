use super::*;
mod automatic;
use crate::engine::Engine;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use bruno_files::Request;
use std::fs;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    time::timeout,
};

struct Captured {
    first_line: String,
    headers: BTreeMap<String, String>,
    form: BTreeMap<String, String>,
}

async fn respond(listener: &TcpListener, status: u16, body: &str) -> Result<Captured> {
    let (socket, _) = timeout(Duration::from_secs(5), listener.accept()).await??;
    let mut reader = BufReader::new(socket);
    let mut first_line = String::new();
    reader.read_line(&mut first_line).await?;
    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).await?;
        if line.trim().is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').unwrap();
        headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
    }
    let len = headers
        .get("content-length")
        .map_or(0, |v| v.parse().unwrap());
    let mut bytes = vec![0; len];
    reader.read_exact(&mut bytes).await?;
    let form = url::form_urlencoded::parse(&bytes).into_owned().collect();
    let response=format!("HTTP/1.1 {status} Response\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{body}",body.len());
    reader.get_mut().write_all(response.as_bytes()).await?;
    Ok(Captured {
        first_line,
        headers,
        form,
    })
}

#[tokio::test]
async fn inherited_client_credentials_refresh_and_placement() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("api"))?;
    fs::write(root.join("collection.bru"), "auth {\n  mode: basic\n}\n")?;
    fs::write(
        root.join("api/folder.yml"),
        r#"request:
  auth:
    type: oauth2
    flow: client_credentials
    accessTokenUrl: "{{base}}/token"
    refreshTokenUrl: "{{base}}/rotate"
    credentials:
      clientId: synthetic
      clientSecret: "{{process.env.TEST_CLIENT}}"
      placement: body
    scope: read write
    tokenConfig:
      id: test
      placement:
        header: Custom
      source: access_token
    settings:
      autoFetchToken: false
      autoRefreshToken: false
"#,
    )?;
    fs::write(root.join(".env"), "TEST_CLIENT=dummy\n")?;
    let path = root.join("api/request.bru");
    let mut req = Request {
        auth_type: "inherit".into(),
        url: format!("{base}/resource"),
        ..Default::default()
    };
    req.vars.push(Field {
        data_type: String::new(),
        description: String::new(),
        name: "base".into(),
        value: base,
        enabled: true,
    });
    let engine = Engine::new()?;
    let send = |req: Request| {
        engine.send(
            req,
            Some(root.to_owned()),
            Some(path.clone()),
            Selection::default(),
        )
    };
    let recorder = crate::response::timeline::Recorder::default();
    let account = engine
        .review_oauth(&req, Some(root), Some(&path), Selection::default())?
        .with_trace(recorder.clone());
    assert!(send(req.clone()).await.is_err());
    let (issued, received) = tokio::join!(
        account.fetch(|_| panic!("client credentials must not open a browser")),
        respond(
            &listener,
            200,
            r#"{"access_token":"first","refresh_token":"r1","expires_in":"0"}"#
        )
    );
    issued?;
    let received = received?;
    assert_eq!(received.first_line.trim(), "POST /token HTTP/1.1");
    // Bruno's Axios instance: its runtime defaults go with the token
    // request's explicit Accept.
    assert_eq!(
        received.headers["user-agent"],
        crate::default_headers::user_agent()
    );
    assert_eq!(received.headers["accept"], "application/json");
    assert_eq!(received.headers["accept-encoding"], "gzip, deflate, br");
    assert_eq!(received.headers["connection"], "keep-alive");
    assert_eq!(received.form["scope"], "read write");
    assert_eq!(received.form["grant_type"], "client_credentials");
    assert_eq!(received.form["client_id"], "synthetic");
    assert_eq!(received.form["client_secret"], "dummy");
    assert!(send(req.clone()).await.is_err());
    for (expected, body) in [
        (
            "r1",
            r#"{"access_token":"next","refresh_token":"r2","expires_in":3600}"#,
        ),
        ("r2", r#"{"access_token":"updated"}"#),
    ] {
        let (result, received) = tokio::join!(account.refresh(), respond(&listener, 200, body));
        result?;
        let received = received?;
        assert_eq!(received.first_line.trim(), "POST /rotate HTTP/1.1");
        assert_eq!(received.form["grant_type"], "refresh_token");
        assert_eq!(received.form["refresh_token"], expected);
    }
    let (result, received) = tokio::join!(
        account.refresh(),
        respond(&listener, 400, "sensitive error payload")
    );
    assert!(!format!("{:#}", result.unwrap_err()).contains("sensitive"));
    assert_eq!(received?.form["refresh_token"], "r2");
    // Each token call joins the timeline as an oauth2.0 entry.
    let calls = recorder.finish(Err("not sent"), None).exchanges;
    let seen: Vec<_> = calls
        .iter()
        .map(|e| {
            let path = e.url.rsplit('/').next().unwrap_or_default().to_owned();
            (
                e.method.clone(),
                path,
                e.response.as_ref().map(|r| r.status),
            )
        })
        .collect();
    let post = |path: &str, status| ("POST".to_string(), path.to_string(), Some(status));
    assert_eq!(
        seen,
        [
            post("token", 200),
            post("rotate", 200),
            post("rotate", 200),
            post("rotate", 400)
        ]
    );
    assert!(calls[..3].iter().all(|e| e.error.is_none()));
    assert!(calls[3].error.as_deref().unwrap().contains("HTTP 400"));
    assert!(calls[0].response.as_ref().unwrap().body.starts_with(b"{"));
    let (result, received) = tokio::join!(send(req.clone()), respond(&listener, 200, "{}"));
    assert_eq!(result?.status, 200);
    assert_eq!(received?.headers["authorization"], "Custom updated");
    req.auth_type = "none".into();
    assert!(engine
        .review_oauth(&req, Some(root), Some(&path), Selection::default())
        .is_err());
    let (reply, received) = tokio::join!(send(req), respond(&listener, 200, "{}"));
    reply?;
    assert!(!received?.headers.contains_key("authorization"));
    Ok(())
}

#[tokio::test]
async fn authorization_code_pkce_via_loopback_and_id_token_query() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("collection.bru"),
        r#"auth {
  mode: oauth2
}

auth:oauth2 {
  grant_type: authorization_code
  authorization_url: {{provider}}/authorize?prompt=consent
  access_token_url: {{provider}}/token
  callback_url: http://127.0.0.1:0/return
  client_id: desktop
  client_secret: dummy
  credentials_placement: basic_auth_header
  scope: openid offline_access
  pkce: true
  token_placement: url
  token_query_key: session
  token_source: id_token
}
"#,
    )?;
    let req = Request {
        url: format!("{base}/resource?session=replace&keep=1"),
        vars: vec![Field {
            data_type: String::new(),
            description: String::new(),
            name: "provider".into(),
            value: base,
            enabled: true,
        }],
        auth_type: "inherit".into(),
        ..Default::default()
    };
    let engine = Engine::new()?;
    let account = engine.review_oauth(&req, Some(root), None, Selection::default())?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let fetch = account.fetch(move |url| {
        tx.send(url.clone()).unwrap();
        Ok(())
    });
    let browser = async {
        let url = rx.await?;
        let args: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(args["client_id"], "desktop");
        assert_eq!(args["prompt"], "consent");
        assert_eq!(args["response_type"], "code");
        assert_eq!(args["scope"], "openid offline_access");
        assert_eq!(args["code_challenge_method"], "S256");
        assert!(!args.contains_key("client_secret"));
        assert!(args["state"].len() >= 32);
        let redirect = &args["redirect_uri"];
        assert_eq!(
            reqwest::get(format!("{redirect}?state=wrong&code=test"))
                .await?
                .status(),
            400
        );
        let valid = format!("{redirect}?state={}&code=synthetic%2Bcode", args["state"]);
        assert_eq!(
            reqwest::get(valid.replace("/return", "/other"))
                .await?
                .status(),
            400
        );
        assert_eq!(reqwest::get(&valid).await?.status(), 200);
        let captured = respond(
            &listener,
            200,
            r#"{"access_token":"opaque","id_token":"test+value"}"#,
        )
        .await?;
        assert_eq!(
            captured.headers["authorization"],
            "Basic ZGVza3RvcDpkdW1teQ=="
        );
        assert!(!captured.form.contains_key("client_secret"));
        assert_eq!(captured.form["grant_type"], "authorization_code");
        assert_eq!(captured.form["code"], "synthetic+code");
        assert_eq!(&captured.form["redirect_uri"], redirect);
        let verifier = &captured.form["code_verifier"];
        assert_eq!(verifier.len(), 43);
        assert_eq!(
            URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier.as_bytes())),
            args["code_challenge"]
        );
        Ok::<_, anyhow::Error>(())
    };
    timeout(Duration::from_secs(8), async {
        tokio::try_join!(fetch, browser)
    })
    .await??;
    let (sent, captured) = tokio::join!(
        engine.send(req, Some(root.to_owned()), None, Selection::default()),
        respond(&listener, 200, "{}")
    );
    sent?;
    let captured = captured?;
    assert!(!captured.headers.contains_key("authorization"));
    let target = captured.first_line.split_whitespace().nth(1).unwrap();
    assert!(target.contains("keep=1"));
    assert!(target.contains("session=test%2Bvalue"));
    assert_eq!(target.matches("session=").count(), 1);
    Ok(())
}

#[tokio::test]
async fn declined_or_cancelled_browser_flow_releases_listener_and_slot() -> Result<()> {
    let fields = [
        ("grant_type", "authorization_code"),
        ("client_id", "desktop"),
        ("authorization_url", "http://127.0.0.1:1234/auth"),
        ("access_token_url", "http://127.0.0.1:1234/token"),
        ("state", "synthetic"),
    ]
    .map(|(name, value)| Field {
        data_type: String::new(),
        description: String::new(),
        name: name.into(),
        value: value.into(),
        enabled: true,
    });
    let account = Arc::new(Tokens::default().account(
        &fields,
        &BTreeMap::new(),
        None,
        &Selection::default(),
    )?);
    for cancel in [true, false] {
        let current = account.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            current
                .fetch(move |url| {
                    let args: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
                    tx.send(args).unwrap();
                    Ok(())
                })
                .await
        });
        let args = rx.await?;
        assert_eq!(args["state"], "synthetic");
        assert!(account.lock().is_err());
        let redirect = Url::parse(&args["redirect_uri"])?;
        if cancel {
            task.abort();
            assert!(task.await.unwrap_err().is_cancelled());
        } else {
            let denied = format!("{redirect}?state=synthetic&error=access_denied");
            assert_eq!(reqwest::get(denied).await?.status(), 400);
            let err = timeout(Duration::from_secs(2), task).await??.unwrap_err();
            assert!(err.to_string().contains("declined"));
        }
        assert!(account.lock()?.is_none());
        assert!(
            tokio::net::TcpStream::connect(("127.0.0.1", redirect.port().unwrap()))
                .await
                .is_err()
        );
    }
    Ok(())
}

#[tokio::test]
async fn token_scope_and_error_handling() -> Result<()> {
    let tokens = Tokens::default();
    let mut fields = defaults();
    fields.extend([
        Field {
            data_type: String::new(),
            description: String::new(),
            name: "client_id".into(),
            value: "desktop".into(),
            enabled: true,
        },
        Field {
            data_type: String::new(),
            description: String::new(),
            name: "access_token_url".into(),
            value: "https://issuer.example.test/token".into(),
            enabled: true,
        },
    ]);
    let vars = BTreeMap::new();
    let account = tokens.account(&fields, &vars, None, &Selection::default())?;
    *account.lock()? = Some(Token::parse(br#"{"access_token":"test"}"#, None)?);
    assert!(
        matches!(account.placement().await?,Auth::ApiKey {name,value,..} if name=="Authorization" && value=="Bearer test")
    );
    let selected = Selection {
        environment: Some("other.yml".into()),
        ..Default::default()
    };
    assert!(tokens
        .account(&fields, &vars, None, &selected)?
        .lock()?
        .is_none());
    fields.push(Field {
        data_type: String::new(),
        description: String::new(),
        name: "scope".into(),
        value: "other".into(),
        enabled: true,
    });
    assert!(tokens
        .account(&fields, &vars, None, &Selection::default())?
        .lock()?
        .is_none());
    assert!(Token::parse(br#"{"access_token":"test","expires_in":"bad"}"#, None).is_err());
    assert!(endpoint("http://issuer.example.test/token").is_err());
    assert!(endpoint("https://user:dummy@issuer.example.test/token").is_err());
    Ok(())
}

#[tokio::test]
async fn password_grant_roundtrip_and_runner_scope() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let engine = Engine::new()?;
    let request = Request {
        auth_type: "oauth2".into(),
        url: format!("{base}/resource"),
        auth: [
            ("grant_type", "password"),
            ("access_token_url", &format!("{base}/token")),
            ("username", "test-user"),
            ("password", "{{test_value}}"),
        ]
        .into_iter()
        .map(|(name, value)| Field {
            data_type: String::new(),
            description: String::new(),
            name: name.into(),
            value: value.into(),
            enabled: true,
        })
        .collect(),
        vars: vec![Field {
            data_type: String::new(),
            description: String::new(),
            name: "test_value".into(),
            value: "example+&".into(),
            enabled: true,
        }],
        ..Default::default()
    };
    for ext in ["bru", "yml"] {
        let path = root.join(format!("resource.{ext}"));
        bruno_files::Document::create(&path, request.clone())?;
        let mut saved = bruno_files::Document::open(&path)?.request;
        let account = engine.review_oauth(&saved, Some(root), Some(&path), Selection::default())?;
        let (issued, captured) = tokio::join!(
            account.fetch(|_| unreachable!()),
            respond(&listener, 200, r#"{"access_token":"synthetic"}"#)
        );
        issued?;
        let form = captured?.form;
        assert_eq!(form["grant_type"], "password");
        assert_eq!(form["username"], "test-user");
        assert_eq!(form["password"], "example+&");
        assert!(!form.contains_key("client_id"));
        let (run, _) = engine.for_run();
        let (result, captured) = tokio::join!(
            run.send(
                saved.clone(),
                Some(root.into()),
                Some(path.clone()),
                Selection::default()
            ),
            respond(&listener, 200, "{}")
        );
        result?;
        assert_eq!(captured?.headers["authorization"], "Bearer synthetic");
        saved.vars[0].value = "another-account".into();
        assert!(run
            .review_oauth(&saved, Some(root), Some(&path), Selection::default())?
            .lock()?
            .is_none());
    }
    Ok(())
}

#[tokio::test]
async fn implicit_grant_reads_the_token_from_the_redirect_fragment() -> Result<()> {
    let fields = [
        ("grant_type", "implicit"),
        ("client_id", "spa"),
        ("authorization_url", "http://127.0.0.1:1234/auth"),
        ("callback_url", "http://127.0.0.1:0/cb"),
        ("scope", "read"),
        ("state", "synthetic"),
    ]
    .map(|(name, value)| Field {
        data_type: String::new(),
        description: String::new(),
        name: name.into(),
        value: value.into(),
        enabled: true,
    });
    let account = Arc::new(Tokens::default().account(
        &fields,
        &BTreeMap::new(),
        None,
        &Selection::default(),
    )?);
    let (tx, rx) = tokio::sync::oneshot::channel();
    let current = account.clone();
    let task = tokio::spawn(async move {
        current
            .fetch(move |url| {
                let args: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
                tx.send(args).unwrap();
                Ok(())
            })
            .await
    });
    let args = rx.await?;
    assert_eq!(args["response_type"], "token");
    assert_eq!(args["client_id"], "spa");
    assert_eq!(args["scope"], "read");
    assert!(!args.contains_key("code_challenge"));
    let redirect = &args["redirect_uri"];
    // The bare redirect (fragment stays in the browser) gets the relay page.
    let page = reqwest::get(redirect.as_str()).await?;
    assert_eq!(page.status(), 200);
    assert!(page.text().await?.contains("location.hash"));
    // A relayed fragment with another state is ignored.
    let wrong = format!("{redirect}?access_token=bad&state=other");
    assert_eq!(reqwest::get(wrong).await?.status(), 400);
    let relayed = format!(
        "{redirect}?access_token=implicit%2Btoken&token_type=Bearer&expires_in=60&state=synthetic"
    );
    let answer = reqwest::get(relayed).await?;
    assert_eq!(answer.status(), 200);
    // The answer's page takes the token out of the address bar and the
    // history, and holds no copy of it.
    let page = answer.text().await?;
    assert!(
        page.contains("history.replaceState(null,'',location.pathname)"),
        "{page}"
    );
    assert!(!page.contains("implicit"), "{page}");
    timeout(Duration::from_secs(2), task).await???;
    match account.placement().await? {
        Auth::ApiKey { name, value, .. } => {
            assert_eq!(name, "Authorization");
            assert_eq!(value, "Bearer implicit+token");
        }
        _ => panic!("expected a header token"),
    }
    Ok(())
}

/// RQ-113: the request's Additional Parameters go with Bruno's token
/// request (headers, query and body) and with its refresh request; a
/// disabled one is not sent.
#[tokio::test]
async fn additional_params_reach_the_token_and_refresh_requests() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let field = |name: &str, value: &str| Field {
        data_type: String::new(),
        description: String::new(),
        name: name.into(),
        value: value.into(),
        enabled: true,
    };
    let fields = vec![
        field("grant_type", "client_credentials"),
        field("access_token_url", &format!("{base}/token")),
        field("client_id", "desktop"),
        field("auto_refresh_token", "true"),
    ];
    let param = |kind: &str, send_in: &str, name: &str, value: &str, enabled: bool| {
        bruno_files::OAuth2Param {
            kind: kind.into(),
            send_in: send_in.into(),
            name: name.into(),
            value: value.into(),
            enabled,
        }
    };
    let params = vec![
        param("token", "headers", "X-Tenant", "{{tenant}}", true),
        param("token", "queryparams", "realm", "main", true),
        param("token", "body", "audience", "api", true),
        param("token", "body", "skipped", "x", false),
        param("refresh", "body", "again", "yes", true),
    ];
    let vars = BTreeMap::from([("tenant".to_owned(), "acme".to_owned())]);
    let account = Tokens::default()
        .account(&fields, &vars, None, &Selection::default())?
        .with_params(&params, &vars);
    let (issued, received) = tokio::join!(
        account.fetch(|_| panic!("no browser")),
        respond(
            &listener,
            200,
            r#"{"access_token":"a","refresh_token":"r1","expires_in":"0"}"#
        )
    );
    issued?;
    let received = received?;
    assert_eq!(
        received.first_line.trim(),
        "POST /token?realm=main HTTP/1.1"
    );
    assert_eq!(received.headers["x-tenant"], "acme");
    assert_eq!(received.form["audience"], "api");
    assert!(!received.form.contains_key("skipped"));
    assert!(!received.form.contains_key("again"));
    let (refreshed, received) = tokio::join!(
        account.refresh(),
        respond(&listener, 200, r#"{"access_token":"b"}"#)
    );
    refreshed?;
    let received = received?;
    assert_eq!(received.form["grant_type"], "refresh_token");
    assert_eq!(received.form["again"], "yes");
    assert!(!received.form.contains_key("audience"));
    assert!(!received.headers.contains_key("x-tenant"));
    Ok(())
}
