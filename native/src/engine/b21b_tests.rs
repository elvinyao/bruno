//! B21: Bruno's runtime default headers and `settings.omitHeaders` on the
//! wire.
use super::*;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// A 127.0.0.1 server that answers once and hands back the request's
/// header lines (lower-cased names).
async fn one_request() -> Result<(String, tokio::task::JoinHandle<Vec<(String, String)>>)> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let url = format!("http://{}/h", listener.local_addr()?);
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut lines = BufReader::new(&mut socket).lines();
        let _ = lines.next_line().await;
        let mut headers = Vec::new();
        while let Ok(Some(line)) = lines.next_line().await {
            if line.is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                headers.push((name.trim().to_lowercase(), value.trim().to_owned()));
            }
        }
        let _ = socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .await;
        headers
    });
    Ok((url, task))
}

fn get<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
}

#[tokio::test]
async fn defaults_go_out_unless_omitted_or_set() -> Result<()> {
    let engine = Engine::new()?;
    let (url, task) = one_request().await?;
    let request = Request {
        url,
        ..Default::default()
    };
    engine
        .send(request, None, None, Selection::default())
        .await?;
    let headers = task.await?;
    assert_eq!(get(&headers, "user-agent"), Some("bruno-runtime/2.0.0"));
    assert_eq!(
        get(&headers, "accept"),
        Some("application/json, text/plain, */*")
    );
    assert_eq!(get(&headers, "accept-encoding"), Some("gzip, deflate, br"));
    assert_eq!(get(&headers, "connection"), Some("keep-alive"));
    assert!(get(&headers, "host").is_some());

    // Omitted: User-Agent and Connection stay off the wire; Host cannot be
    // omitted; a header the request sets wins over the list.
    let (url, task) = one_request().await?;
    let mut request = Request {
        url,
        headers: vec![Field {
            name: "Accept".into(),
            value: "text/csv".into(),
            enabled: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    request.settings.omit_headers = vec![
        "User-Agent".into(),
        "connection".into(),
        "Host".into(),
        "Accept".into(),
    ];
    engine
        .send(request, None, None, Selection::default())
        .await?;
    let headers = task.await?;
    assert_eq!(get(&headers, "user-agent"), None);
    assert_eq!(get(&headers, "connection"), None);
    assert!(get(&headers, "host").is_some());
    assert_eq!(get(&headers, "accept"), Some("text/csv"));

    // A script's own header wins too.
    let (url, task) = one_request().await?;
    let mut request = Request {
        url,
        pre_script: "req.setHeader('User-Agent', 'mine');".into(),
        ..Default::default()
    };
    request.settings.omit_headers = vec!["User-Agent".into()];
    engine
        .send(request, None, None, Selection::default())
        .await?;
    let headers = task.await?;
    assert_eq!(get(&headers, "user-agent"), Some("mine"));

    // A header a script deleted is not added back as a default (Bruno's
    // __headersToDelete), across the request's scripts.
    let (url, task) = one_request().await?;
    let request = Request {
        url,
        pre_script: "req.deleteHeader('User-Agent');\nreq.headerList.remove('Accept');".into(),
        ..Default::default()
    };
    engine
        .send(request, None, None, Selection::default())
        .await?;
    let headers = task.await?;
    assert_eq!(get(&headers, "user-agent"), None, "{headers:?}");
    // headerList.remove of a header the request does not have records
    // nothing (bruno-js tracks only an enabled header it removed), so the
    // Accept default still goes out.
    assert_eq!(
        get(&headers, "accept"),
        Some("application/json, text/plain, */*"),
        "{headers:?}"
    );
    assert_eq!(get(&headers, "connection"), Some("keep-alive"));
    Ok(())
}

/// RS-078–080: a request script that throws reports its file, line, the
/// lines around it, its error type and its stack to the errors card.
#[tokio::test]
async fn script_errors_carry_their_source_context() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    std::fs::create_dir(root.join("users"))?;
    let path = root.join("users").join("get.bru");
    let mut engine = Engine::new()?;
    let recorder = crate::response::timeline::Recorder::default();
    engine.trace = Some(recorder.clone());
    let request = Request {
        url: "http://127.0.0.1:1/never".into(),
        pre_script: "const a = 1;\nconst b = 2;\nfunction f() {\n  null.x;\n}\nf();\n".into(),
        ..Default::default()
    };
    let Err(error) = engine
        .send(
            request,
            Some(root.to_owned()),
            Some(path),
            Selection::default(),
        )
        .await
    else {
        panic!("the pre-request script throws");
    };
    let outcome = recorder.finish(Err("x"), pre_request_error(&error).as_deref());
    let pane = &outcome.errors[0];
    let context = pane.context.as_deref().expect("a source context");
    assert_eq!(context.file, "users/get.bru");
    assert_eq!(context.line, 4);
    assert_eq!(context.location(), "users/get.bru:4");
    assert_eq!(context.source_label(), "Request");
    assert_eq!(context.error_type, "TypeError");
    let lines: Vec<_> = context.lines.iter().map(|(n, _, e)| (*n, *e)).collect();
    assert_eq!(
        lines,
        [
            (1, false),
            (2, false),
            (3, false),
            (4, true),
            (5, false),
            (6, false),
            (7, false)
        ]
    );
    assert_eq!(context.lines[3].1, "  null.x;");
    assert_eq!(
        context.stack.as_deref(),
        Some("    at f (users/get.bru:4:3)\n    at <eval> (users/get.bru:6:1)")
    );
    assert_eq!(
        pane.clipboard(),
        format!(
            "File: users/get.bru:4\n\nTypeError: {}\n\nStack trace:\n    at f (users/get.bru:4:3)\n    at <eval> (users/get.bru:6:1)",
            pane.message
        )
    );
    // An error without a location keeps the plain message.
    assert!(crate::response::timeline::PaneError::script("test", "x").clipboard() == "x");
    Ok(())
}

/// The errors card names a request inside the collection by its relative
/// path, and one outside it (or with no collection) by its file name only.
#[test]
fn script_file_label_never_shows_an_outside_absolute_path() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("coll");
    let inside = root.join("users").join("get.bru");
    assert_eq!(
        super::script_file_label(Some(&root), &inside),
        "users/get.bru"
    );
    let outside = dir.path().join("elsewhere").join("secret.bru");
    assert_eq!(
        super::script_file_label(Some(&root), &outside),
        "secret.bru"
    );
    assert_eq!(super::script_file_label(None, &outside), "secret.bru");
}

/// GraphQL schema introspection goes through Bruno's Axios instance too:
/// the runtime defaults are sent with its own Accept, and a request's
/// omitHeaders does not apply (Bruno's introspection carries no settings).
#[tokio::test]
async fn introspection_sends_the_runtime_defaults() -> Result<()> {
    let engine = Engine::new()?;
    let (url, task) = one_request().await?;
    let mut request = Request {
        url,
        body_type: "graphql".into(),
        ..Default::default()
    };
    request.settings.omit_headers = vec!["User-Agent".into()];
    let _ = engine
        .introspect(request, None, None, Selection::default())
        .await;
    let headers = task.await?;
    assert_eq!(
        get(&headers, "user-agent"),
        Some(crate::default_headers::user_agent().as_str())
    );
    assert_eq!(get(&headers, "accept"), Some("application/json"));
    assert_eq!(get(&headers, "accept-encoding"), Some("gzip, deflate, br"));
    assert_eq!(get(&headers, "connection"), Some("keep-alive"));
    Ok(())
}
