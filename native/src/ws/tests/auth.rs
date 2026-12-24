use super::*;

// Exercise the saved file path and capture what the server actually receives.
async fn check_upgrade(
    rt: &Runtime,
    listener: &TcpListener,
    root: &Path,
    path: &Path,
    check: impl FnOnce(&Upgrade) + Unpin,
) -> Result<()> {
    let mut doc = Document::open(path)?;
    doc.request.name.push_str(" edited");
    doc.save(path)?;
    let doc = Document::open(path)?;
    let session = Session::start(
        rt,
        &egui::Context::default(),
        &doc.request,
        Some(root),
        Some(path),
        &Selection::default(),
    );
    let (stream, _) = listener.accept().await?;
    let mut socket = accept_hdr_async(stream, |upgrade: &Upgrade, response: Response| {
        check(upgrade);
        Ok(response)
    })
    .await?;
    wait(&session, |h| h.state == State::Connected).await;
    session.disconnect();
    assert!(socket.next().await.unwrap()?.is_close());
    Ok(())
}

#[test]
fn edited_request_scripts_supply_api_keys_after_reopen() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let dir = tempdir()?;
        for ext in ["bru", "yaml"] {
            let path = dir.path().join(format!("edited.{ext}"));
            let mut doc = Document::default();
            doc.request.url = format!("ws://{}/echo", listener.local_addr()?);
            doc.request.select_auth("basic");
            doc.request.auth[0].value = "initial".into();
            doc.request.pre_script = "throw Error('old script');".into();
            doc.save(&path)?;
            let mut doc = Document::open(&path)?;
            doc.request.select_auth("apikey");
            doc.request.auth[0].value = "X-Example".into();
            doc.request.auth[1].value = "{{example}}".into();
            doc.request.auth[2].value = "query".into();
            doc.request.pre_script =
                "bru.setVar('example', 'new demo');\nreq.setHeader('X-Changed', 'yes');".into();
            doc.save(&path)?;
            check_upgrade(&rt, &listener, dir.path(), &path, |upgrade| {
                assert_eq!(upgrade.uri().query(), Some("X-Example=new+demo"));
                assert_eq!(upgrade.headers()["x-changed"], "yes");
                assert!(!upgrade.headers().contains_key("authorization"));
            })
            .await?;
        }
        Ok(())
    })
}

#[test]
fn saved_basic_and_bearer_replace_stale_headers_and_respect_none() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let dir = tempdir()?;
        let root = dir.path();
        let path = root.join("echo.bru");
        let template =
            "meta {\n  name: Demo\n  type: ws\n}\nws {\n  url: ws://HOST/\n  auth: MODE\n}\n"
                .replace("HOST", &listener.local_addr()?.to_string());
        for (mode, block, expected) in [
            (
                "basic",
                "auth:basic {\n  username: {{user}}\n  password: demo\n}\n",
                "Basic ZWNobzpkZW1v",
            ),
            (
                "bearer",
                "auth:bearer {\n  token: {{user}}-demo\n}\n",
                "Bearer echo-demo",
            ),
        ] {
            for inherited in [false, true] {
                let (request_mode, local, parent) = if inherited {
                    ("inherit", "", block)
                } else {
                    (mode, block, "")
                };
                let parent_mode = if inherited { mode } else { "none" };
                fs::write(
                    root.join("collection.bru"),
                    format!("auth {{\n  mode: {parent_mode}\n}}\n{parent}"),
                )?;
                let mut source = template.replace("MODE", request_mode);
                source.push_str(local);
                source.push_str("vars:pre-request {\n  user: echo\n}\nheaders {\n  Authorization: stale\n  authorization: old\n}\n");
                fs::write(&path, source)?;
                check_upgrade(&rt, &listener, root, &path, |upgrade| {
                    assert_eq!(upgrade.headers().get_all("authorization").iter().count(), 1);
                    assert_eq!(upgrade.headers()["authorization"], expected);
                })
                .await?;
            }
        }
        fs::write(&path, template.replace("MODE", "none"))?;
        check_upgrade(&rt, &listener, root, &path, |upgrade| {
            assert!(!upgrade.headers().contains_key("authorization"));
        })
        .await?;
        Ok(())
    })
}

#[test]
fn yaml_direct_and_inherited_api_key_header_and_query() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let dir = tempdir()?;
        let root = dir.path();
        let path = root.join("echo.yml");
        let addr = listener.local_addr()?;
        for placement in ["header", "query"] {
            let auth = format!(
                "{{type: apikey, key: X-Demo, value: '{{{{keyValue}}}}', placement: {placement}}}"
            );
            for inherited in [false, true] {
                let (parent, local) = if inherited {
                    (auth.as_str(), "inherit")
                } else {
                    ("none", auth.as_str())
                };
                fs::write(
                    root.join("opencollection.yml"),
                    format!("request:\n  auth: {parent}\n"),
                )?;
                let (query, headers) = if placement == "query" {
                    ("?keep=1&X-Demo=stale&keep=2&X-Demo=old", "[]")
                } else {
                    ("", "[{name: x-demo, value: stale}]")
                };
                fs::write(
                    &path,
                    format!(
                        "info:
  type: websocket
  name: Echo
websocket:
  url: ws://{addr}/echo{query}
  headers: {headers}
  auth: {local}
runtime:
  scripts:
    - type: before-request
      code: |-
        bru.setVar('keyValue', 'a&b=1');
    - type: after-response
      code: throw Error()
"
                    ),
                )?;
                check_upgrade(&rt, &listener, root, &path, |upgrade| {
                    if placement == "query" {
                        assert_eq!(
                            upgrade.uri().query(),
                            Some("keep=1&keep=2&X-Demo=a%26b%3D1")
                        );
                        assert!(!upgrade.headers().contains_key("x-demo"));
                    } else {
                        assert!(upgrade.uri().query().is_none());
                        assert_eq!(upgrade.headers().get_all("x-demo").iter().count(), 1);
                        assert_eq!(upgrade.headers()["x-demo"], "a&b=1");
                    }
                })
                .await?;
            }
        }
        Ok(())
    })
}

#[test]
fn nested_scripts_prepare_url_auth_and_messages_in_order() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let dir = tempdir()?;
        let root = dir.path();
        let folder = root.join("nested");
        fs::create_dir(&folder)?;
        fs::create_dir(root.join("environments"))?;
        fs::write(
            root.join("environments/mock.bru"),
            "vars {\n  prefix: echo\n}\n",
        )?;
        fs::write(
            root.join("collection.bru"),
            "auth {
  mode: basic
}
vars:pre-request {
  tenant: outer
}
script:pre-request {
  bru.setVar('route', bru.getCollectionVar('tenant') + '-' + bru.getEnvVar('prefix'));
  req.setHeader('X-Remove', 'discard');
}
",
        )?;
        fs::write(
            folder.join("folder.bru"),
            "auth {
  mode: bearer
}
auth:bearer {
  token: {{route}}
}
vars:pre-request {
  area: inner
}
script:pre-request {
  bru.setVar('route', bru.getVar('route') + '-' + bru.getFolderVar('area'));
  req.deleteHeader('X-Remove');
}
",
        )?;
        let path = folder.join("chat.bru");
        fs::write(
            &path,
            "meta {
  name: Chat
  type: ws
}
ws {
  url: ws://HOST/original
  auth: inherit
}
vars:pre-request {
  suffix: chat
}
script:pre-request {
  bru.setVar('route', bru.getVar('route') + '-' + bru.getRequestVar('suffix'));
  bru.setEnvVar('payload', bru.interpolate('{{route}}'));
  req.setUrl(req.getUrl().replace('original', '{{route}}'));
  req.setHeader('X-Demo', bru.getEnvName());
}
body:ws {
  content: {{payload}}
}
"
            .replace("HOST", &listener.local_addr()?.to_string()),
        )?;
        let doc = Document::open(&path)?;
        let selection = Selection {
            environment: Some("mock.bru".into()),
            ..Default::default()
        };
        let session = Session::start(
            &rt,
            &egui::Context::default(),
            &doc.request,
            Some(root),
            Some(&path),
            &selection,
        );
        let (stream, _) = listener.accept().await?;
        let mut socket = accept_hdr_async(stream, |upgrade: &Upgrade, response: Response| {
            assert_eq!(upgrade.uri().path(), "/outer-echo-inner-chat");
            assert_eq!(
                upgrade.headers()["authorization"],
                "Bearer outer-echo-inner-chat"
            );
            assert_eq!(upgrade.headers()["x-demo"], "mock");
            assert!(!upgrade.headers().contains_key("x-remove"));
            Ok(response)
        })
        .await?;
        wait(&session, |h| h.state == State::Connected).await;
        session.send(&doc.request.messages[0])?;
        assert_eq!(
            socket.next().await.unwrap()?,
            Message::text("outer-echo-inner-chat")
        );
        assert_eq!(doc.request.url.split('/').next_back(), Some("original"));
        Ok(())
    })
}

#[test]
fn unsupported_auth_and_script_failures_stop_before_connect() -> Result<()> {
    let rt = Runtime::new()?;
    local_test(&rt, async {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let dir = tempdir()?;
        let root = dir.path();
        fs::write(root.join("collection.bru"), "auth {\n  mode: digest\n}\n")?;
        let path = root.join("chat.bru");
        for (mode, block, expected) in [
            // B15d: OAuth 2.0 is supported, but needs the session's tokens.
            ("oauth2", "", "OAuth 2.0 needs the request opened from a collection"),
            ("awsv4", "", "Unsupported WebSocket authorization: awsv4"),
            ("inherit", "", "Unsupported WebSocket authorization: digest"),
            (
                "bearer",
                "auth:bearer {\n  token: {{missing}}\n}\n",
                "Unresolved variable",
            ),
            (
                "none",
                "script:pre-request {\n  console.info('ws-line-before-throw');\n  throw Error('private-demo');\n}\n",
                "pre-request script failed",
            ),
            (
                "apikey",
                "auth:apikey {\n  key: X-Demo\n  value: private-demo\n  placement: body\n}\n",
                "Unsupported WebSocket API key placement",
            ),
        ] {
            fs::write(&path,format!("meta {{\n  name: Demo\n  type: ws\n}}\nws {{\n  url: ws://{}/\n  auth: {mode}\n}}\n{block}",listener.local_addr()?))?;
            let doc = Document::open(&path)?;
            let session = Session::start(
                &rt,
                &egui::Context::default(),
                &doc.request,
                Some(root),
                Some(&path),
                &Selection::default(),
            );
            let history = wait(&session, |h| h.state == State::Closed).await;
            assert!(history
                .events
                .iter()
                .any(|e| e.direction == Direction::Error && e.text.contains(expected)));
            assert!(history
                .events
                .iter()
                .all(|e| !e.text.contains("private-demo")));
        }
        assert!(timeout(Duration::from_millis(50), listener.accept())
            .await
            .is_err());
        // The console line before the throw still reaches Devtools.
        assert!(crate::devtools::store()
            .logs
            .iter()
            .any(|e| e.text == "ws-line-before-throw" && e.level == crate::devtools::Level::Info));
        Ok(())
    })
}
