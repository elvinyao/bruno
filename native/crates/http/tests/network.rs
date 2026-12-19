use bruno_http::{Client, ClientCertificate, Error, IdentityFiles, Network, Proxy, Request};
use p12_keystore::{KeyStore, KeyStoreEntry, PrivateKey, PrivateKeyChain};
use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, KeyPair};
use std::{fs, sync::Arc, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{
    rustls::{server::WebPkiClientVerifier, RootCertStore, ServerConfig},
    TlsAcceptor,
};

async fn listener() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").await.unwrap()
}

async fn headers(stream: &mut (impl AsyncRead + Unpin)) -> String {
    let mut reader = BufReader::new(stream);
    let mut text = String::new();
    while !text.ends_with("\r\n\r\n") {
        assert_ne!(reader.read_line(&mut text).await.unwrap(), 0);
    }
    text.to_lowercase()
}

fn request(url: String) -> Request {
    Request {
        url,
        timeout: Duration::from_secs(5),
        ..Default::default()
    }
}

fn proxy(mock: &TcpListener, bypass: &str) -> Proxy {
    Proxy::manual(
        "http",
        "127.0.0.1",
        Some(mock.local_addr().unwrap().port()),
        Some(("sample", "abc")),
        bypass,
    )
    .unwrap()
}

#[tokio::test]
async fn redirect_rechecks_proxy_and_never_forwards_proxy_auth_to_bypass() {
    let mock = listener().await;
    let origin = listener().await;
    let address = origin.local_addr().unwrap();
    let client = Client::with_network(Network {
        proxy: proxy(&mock, &format!("localhost; {address}")),
        ..Default::default()
    })
    .unwrap();
    let task = tokio::spawn(async move {
        let (mut conn, _) = mock.accept().await.unwrap();
        let text = headers(&mut conn).await;
        assert!(text.starts_with("get http://127.0.0.1:1/start "));
        assert!(text.contains("proxy-authorization: basic c2ftcgxlomfiyw=="));
        conn.write_all(format!("HTTP/1.1 302 Found\r\nLocation: http://{address}/end\r\nSet-Cookie: test=1; Path=/\r\nContent-Length: 0\r\n\r\n").as_bytes()).await.unwrap();
        for expect_cookie in [true, true, false] {
            let (mut conn, _) = origin.accept().await.unwrap();
            let text = headers(&mut conn).await;
            assert!(text.starts_with("get /end "));
            assert!(!text.contains("proxy-authorization"));
            assert_eq!(text.contains("cookie: test=1"), expect_cookie);
            conn.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
        }
    });
    let response = client
        .execute(request("http://127.0.0.1:1/start".into()))
        .await
        .unwrap();
    assert_eq!(response.redirects, 1);
    let url = format!("http://{address}/end");
    client
        .clone()
        .inner()
        .get(&url)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .unwrap();
    Client::with_network(client.network().clone())
        .unwrap()
        .execute(request(url))
        .await
        .unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn cancel_while_proxy_is_waiting() {
    let mock = listener().await;
    let client = Client::with_network(Network {
        proxy: proxy(&mock, ""),
        ..Default::default()
    })
    .unwrap();
    let request = request("https://127.0.0.1:1/".into());
    let cancel = request.cancel.clone();
    let task = tokio::spawn(async move { client.execute(request).await });
    let (mut conn, _) = tokio::time::timeout(Duration::from_secs(3), mock.accept())
        .await
        .unwrap()
        .unwrap();
    assert!(headers(&mut conn).await.starts_with("connect 127.0.0.1:1 "));
    cancel.cancel();
    assert!(matches!(task.await.unwrap(), Err(Error::Cancelled)));
}

struct Pki {
    root: rcgen::Certificate,
    server: rcgen::Certificate,
    server_key: KeyPair,
    client: rcgen::Certificate,
    client_key: KeyPair,
}

impl Pki {
    fn new() -> Self {
        let mut ca = CertificateParams::default();
        ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let signing = KeyPair::generate().unwrap();
        let root = ca.self_signed(&signing).unwrap();
        let leaf = |name: &str| {
            let mut params = CertificateParams::new(vec!["127.0.0.1".into()]).unwrap();
            params.distinguished_name.push(DnType::CommonName, name);
            let key = KeyPair::generate().unwrap();
            (params.signed_by(&key, &root, &signing).unwrap(), key)
        };
        let (server, server_key) = leaf("server");
        let (client, client_key) = leaf("client");
        Self {
            root,
            server,
            server_key,
            client,
            client_key,
        }
    }

    fn acceptor(&self, require_cert: bool) -> TlsAcceptor {
        self.acceptor_with_alpn(require_cert, Vec::new())
    }

    fn acceptor_with_alpn(&self, require_cert: bool, protocols: Vec<Vec<u8>>) -> TlsAcceptor {
        let mut roots = RootCertStore::empty();
        roots.add(self.root.der().clone()).unwrap();
        // Use the same ring provider as reqwest for the loopback fixture.
        #[allow(deprecated)]
        let provider = Arc::new(tokio_rustls::rustls::crypto::ring::default_provider());
        let verifier = WebPkiClientVerifier::builder_with_provider(roots.into(), provider.clone());
        let verifier = if require_cert {
            verifier
        } else {
            verifier.allow_unauthenticated()
        };
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_client_cert_verifier(verifier.build().unwrap())
            .with_single_cert(
                vec![self.server.der().clone()],
                self.server_key.serialize_der().try_into().unwrap(),
            )
            .unwrap();
        config.alpn_protocols = protocols;
        TlsAcceptor::from(Arc::new(config))
    }

    fn pfx(&self) -> Vec<u8> {
        let mut store = KeyStore::new();
        let chain = PrivateKeyChain::new(
            "id",
            PrivateKey::from_der(&self.client_key.serialize_der()).unwrap(),
            [p12_keystore::Certificate::from_der(self.client.der()).unwrap()],
        );
        store.add_entry("client", KeyStoreEntry::PrivateKeyChain(chain));
        store.writer("temporary").write().unwrap()
    }
}

#[tokio::test]
async fn mtls_over_connect_then_redirect_to_port_without_identity() {
    let files = tempfile::tempdir().unwrap();
    let pki = Pki::new();
    let ca = files.path().join("ca.pem");
    let certificate = files.path().join("client.pem");
    let key = files.path().join("key.pem");
    fs::write(&ca, pki.root.pem()).unwrap();
    fs::write(&certificate, pki.client.pem()).unwrap();
    fs::write(&key, pki.client_key.serialize_pem()).unwrap();
    let mock = listener().await;
    let first = listener().await;
    let next = listener().await;
    let target = first.local_addr().unwrap();
    let redirect = next.local_addr().unwrap();
    let client = Client::with_network(Network {
        proxy: proxy(&mock, &redirect.to_string()),
        ca_bundle: Some(ca),
        certificates: vec![ClientCertificate::new(
            &target.to_string(),
            IdentityFiles::Pem { certificate, key },
            String::new(),
        )
        .unwrap()],
        ..Default::default()
    })
    .unwrap();

    let tunnel = tokio::spawn(async move {
        let (mut conn, _) = mock.accept().await.unwrap();
        let text = headers(&mut conn).await;
        assert!(text.starts_with(&format!("connect {target} ")));
        assert!(text.contains("proxy-authorization: basic "));
        let mut upstream = TcpStream::connect(target).await.unwrap();
        conn.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
            .await
            .unwrap();
        let _ = tokio::io::copy_bidirectional(&mut conn, &mut upstream).await;
    });
    let origin = tokio::spawn(async move {
        let (conn, _) = first.accept().await.unwrap();
        let mut tls = pki.acceptor(true).accept(conn).await.unwrap();
        assert_eq!(
            &tls.get_ref().1.peer_certificates().unwrap()[0],
            pki.client.der()
        );
        assert!(!headers(&mut tls).await.contains("proxy-authorization"));
        tls.write_all(format!("HTTP/1.1 302 Found\r\nConnection: close\r\nLocation: https://{redirect}/\r\nSet-Cookie: secure=1; Secure\r\nContent-Length: 0\r\n\r\n").as_bytes()).await.unwrap();
        tls.shutdown().await.unwrap();
        drop(tls);
        let (conn, _) = next.accept().await.unwrap();
        let mut tls = pki.acceptor(false).accept(conn).await.unwrap();
        assert!(tls.get_ref().1.peer_certificates().is_none());
        assert!(headers(&mut tls).await.contains("cookie: secure=1"));
        tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
            .await
            .unwrap();
    });
    let response = client
        .execute(request(format!("https://{target}/")))
        .await
        .unwrap();
    assert_eq!(response.body, b"ok");
    origin.await.unwrap();
    tunnel.await.unwrap();
}

#[tokio::test]
async fn pkcs12_preserves_server_verification_and_requires_matching_domain() {
    let files = tempfile::tempdir().unwrap();
    let pki = Pki::new();
    let ca = files.path().join("ca.pem");
    let pfx = files.path().join("client.p12");
    fs::write(&ca, pki.root.pem()).unwrap();
    fs::write(&pfx, pki.pfx()).unwrap();
    let server = listener().await;
    let url = format!("https://{}/", server.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let acceptor = pki.acceptor(true);
        for _ in 0..2 {
            let (conn, _) = server.accept().await.unwrap();
            assert!(acceptor.accept(conn).await.is_err());
        }
        let (conn, _) = server.accept().await.unwrap();
        let mut tls = acceptor.accept(conn).await.unwrap();
        assert_eq!(
            &tls.get_ref().1.peer_certificates().unwrap()[0],
            pki.client.der()
        );
        headers(&mut tls).await;
        tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
            .await
            .unwrap();
    });
    for (domain, trusted) in [
        ("127.0.0.1", false),
        ("127.0.0.10", true),
        ("127.0.0.1", true),
    ] {
        let client = Client::with_network(Network {
            proxy: Proxy::Direct,
            ca_bundle: trusted.then(|| ca.clone()),
            certificates: vec![ClientCertificate::new(
                domain,
                IdentityFiles::Pkcs12(pfx.clone()),
                "temporary".into(),
            )
            .unwrap()],
            ..Default::default()
        })
        .unwrap();
        let result = client.execute(request(url.clone())).await;
        if trusted && domain == "127.0.0.1" {
            assert_eq!(result.unwrap().status, 200);
        } else {
            assert!(matches!(result, Err(Error::Http(_))), "{result:?}");
        }
    }
    task.await.unwrap();
}

#[tokio::test]
async fn socks5h_resolves_the_target_on_the_proxy() {
    use tokio::io::AsyncReadExt;
    let mock = listener().await;
    let client = Client::with_network(Network {
        proxy: Proxy::manual(
            "socks5h",
            "127.0.0.1",
            Some(mock.local_addr().unwrap().port()),
            None,
            "",
        )
        .unwrap(),
        ..Default::default()
    })
    .unwrap();
    let peer = tokio::spawn(async move {
        let (mut socket, _) = mock.accept().await.unwrap();
        let mut greeting = [0; 3];
        socket.read_exact(&mut greeting).await.unwrap();
        assert_eq!(greeting, [5, 1, 0]);
        socket.write_all(&[5, 0]).await.unwrap();
        let mut connect = [0; 5];
        socket.read_exact(&mut connect).await.unwrap();
        assert_eq!(&connect[..4], &[5, 1, 0, 3]);
        let mut domain = vec![0; connect[4] as usize];
        socket.read_exact(&mut domain).await.unwrap();
        assert_eq!(domain, b"service.invalid");
        assert_eq!(socket.read_u16().await.unwrap(), 8081);
        socket
            .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
            .await
            .unwrap();
        assert!(headers(&mut socket).await.starts_with("get /demo "));
        socket
            .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
    });
    let reply = client
        .execute(request("http://service.invalid:8081/demo".into()))
        .await
        .unwrap();
    assert_eq!(reply.status, 204);
    peer.await.unwrap();
}

#[tokio::test]
async fn pac_download_cached_but_route_reselected_on_redirect() {
    let pac = listener().await;
    let mock = listener().await;
    let origin = listener().await;
    let address = origin.local_addr().unwrap();
    let client = Client::with_network(Network {
        proxy: Proxy::pac(&format!("http://{}/proxy.pac", pac.local_addr().unwrap())).unwrap(),
        ..Default::default()
    })
    .unwrap();
    let task = tokio::spawn(async move {
        let (mut conn, _) = pac.accept().await.unwrap();
        assert!(headers(&mut conn).await.starts_with("get /proxy.pac "));
        let js = format!(
            r#"function FindProxyForURL(url, host) {{
            if (dnsDomainIs(host, ".example") && shExpMatch(url, "http://*/start?")) return "PROXY {}; DIRECT";
            if (isInNet(host,"127.0.0.0","255.0.0.0")) return "DIRECT";
            throw new Error("unexpected host");
        }}"#,
            mock.local_addr().unwrap()
        );
        conn.write_all(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{js}",
                js.len()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
        drop(pac);
        let (mut proxied, _) = mock.accept().await.unwrap();
        assert!(headers(&mut proxied)
            .await
            .starts_with("get http://api.example/start1 "));
        proxied.write_all(format!("HTTP/1.1 302 Found\r\nLocation: http://{address}/end\r\nContent-Length: 0\r\n\r\n").as_bytes()).await.unwrap();
        let (mut direct, _) = origin.accept().await.unwrap();
        assert!(headers(&mut direct).await.starts_with("get /end "));
        direct
            .write_all(b"HTTP/1.1 204 No Content\r\n\r\n")
            .await
            .unwrap();
    });
    let response = client
        .execute(request("http://api.example/start1".into()))
        .await
        .unwrap();
    assert_eq!(response.status, 204);
    assert_eq!(response.redirects, 1);
    task.await.unwrap();
}

#[tokio::test]
async fn local_pac_respects_limits_and_never_silently_goes_direct() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("local proxy.pac");
    let url = "https://service.example".parse().unwrap();
    for (body, success) in [
        ("return 'SOCKS5 localhost:1090'", true),
        ("return 'BROKEN'", false),
        ("while (true) {}", false),
    ] {
        fs::write(
            &path,
            format!("function FindProxyForURL(url,host) {{ {body} }}"),
        )
        .unwrap();
        let client = Client::with_network(Network {
            proxy: Proxy::pac(path.to_str().unwrap()).unwrap(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(client.for_url(&url).await.is_ok(), success);
    }
}

#[tokio::test]
async fn upgraded_streams_select_destination_identity_and_protocol() {
    use bruno_http::Protocol;
    let files = tempfile::tempdir().unwrap();
    let pki = Pki::new();
    let ca = files.path().join("trusted.pem");
    let pfx = files.path().join("identity.p12");
    fs::write(&ca, pki.root.pem()).unwrap();
    fs::write(&pfx, pki.pfx()).unwrap();
    let target = listener().await;
    let addr = target.local_addr().unwrap();
    let client = Client::with_network(Network {
        proxy: Proxy::Direct,
        ca_bundle: Some(ca),
        certificates: vec![ClientCertificate::new(
            &addr.to_string(),
            IdentityFiles::Pkcs12(pfx),
            "temporary".into(),
        )
        .unwrap()],
        ..Default::default()
    })
    .unwrap();
    let server = tokio::spawn(async move {
        for expected in ["http/1.1", "h2"] {
            let (tcp, _) = target.accept().await.unwrap();
            let stream = pki
                .acceptor_with_alpn(true, vec![b"h2".to_vec(), b"http/1.1".to_vec()])
                .accept(tcp)
                .await
                .unwrap();
            let tls = &stream.get_ref().1;
            assert_eq!(tls.alpn_protocol(), Some(expected.as_bytes()));
            assert_eq!(&tls.peer_certificates().unwrap()[0], pki.client.der());
        }
    });
    for (scheme, protocol) in [("wss", Protocol::Http1), ("https", Protocol::Grpc)] {
        let url = format!("{scheme}://{addr}/").parse().unwrap();
        tokio::time::timeout(Duration::from_secs(5), client.socket(&url, protocol))
            .await
            .unwrap()
            .unwrap();
    }
    server.await.unwrap();
}

#[tokio::test]
async fn nested_https_proxy_never_receives_target_identity() {
    let files = tempfile::tempdir().unwrap();
    let pki = Pki::new();
    let ca = files.path().join("trusted.pem");
    let pfx = files.path().join("identity.p12");
    fs::write(&ca, pki.root.pem()).unwrap();
    fs::write(&pfx, pki.pfx()).unwrap();
    let proxy = listener().await;
    let target = "127.0.0.1:8543";
    let client = Client::with_network(Network {
        proxy: Proxy::manual(
            "https",
            "127.0.0.1",
            Some(proxy.local_addr().unwrap().port()),
            Some(("sample", "abc")),
            "",
        )
        .unwrap(),
        ca_bundle: Some(ca),
        certificates: vec![ClientCertificate::new(
            target,
            IdentityFiles::Pkcs12(pfx),
            "temporary".into(),
        )
        .unwrap()],
        ..Default::default()
    })
    .unwrap();
    let server = tokio::spawn(async move {
        for index in 0..2 {
            let (tcp, _) = proxy.accept().await.unwrap();
            let mut outer = pki.acceptor(false).accept(tcp).await.unwrap();
            assert!(outer.get_ref().1.peer_certificates().is_none());
            let connect = headers(&mut outer).await;
            assert!(connect.starts_with(&format!("connect {target} ")));
            assert!(connect.contains("proxy-authorization: basic "));
            outer.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
            let mut origin = pki.acceptor(true).accept(outer).await.unwrap();
            assert_eq!(
                &origin.get_ref().1.peer_certificates().unwrap()[0],
                pki.client.der()
            );
            let message = headers(&mut origin).await;
            assert!(!message.contains("proxy-authorization"));
            if index == 0 {
                assert!(message.starts_with("get /alpha?x=1 "));
                origin.write_all(b"HTTP/1.1 302 Found\r\nLocation: /beta\r\nContent-Length: 0\r\nSet-Cookie: local=1; Secure\r\n\r\n").await.unwrap();
            } else {
                assert!(message.starts_with("get /beta "));
                assert!(message.contains("cookie: local=1"));
                origin
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                    .await
                    .unwrap();
            }
            origin.flush().await.unwrap();
        }
    });
    let response = client
        .execute(request(format!("https://{target}/alpha?x=1")))
        .await
        .unwrap();
    server.await.unwrap();
    assert_eq!(response.body, b"ok");
    assert_eq!(response.final_url, format!("https://{target}/beta"));
}

#[tokio::test]
async fn pac_failover_only_retries_connection_failures() {
    let files = tempfile::tempdir().unwrap();
    let pac = files.path().join("failover.pac");
    let proxy = listener().await;
    let reserved = tokio::net::TcpSocket::new_v4().unwrap();
    reserved.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let unavailable = reserved.local_addr().unwrap();
    let addr = proxy.local_addr().unwrap();
    fs::write(
        &pac,
        format!(
            "function FindProxyForURL() {{return 'PROXY {unavailable}; PROXY {addr}; DIRECT';}}"
        ),
    )
    .unwrap();
    let client = Client::with_network(Network {
        proxy: Proxy::pac(pac.to_str().unwrap()).unwrap(),
        ..Default::default()
    })
    .unwrap();
    let server = tokio::spawn(async move {
        let (mut connection, _) = proxy.accept().await.unwrap();
        assert!(headers(&mut connection)
            .await
            .starts_with("post http://api.invalid/test "));
        connection
            .write_all(b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n")
            .await
            .unwrap();
        let (mut connection, _) = proxy.accept().await.unwrap();
        assert!(headers(&mut connection)
            .await
            .starts_with("connect api.invalid:80 "));
        connection
            .write_all(b"HTTP/1.1 200 OK\r\n\r\n")
            .await
            .unwrap();
    });
    let mut req = request("http://api.invalid/test".into());
    req.method = "POST".into();
    assert_eq!(client.execute(req).await.unwrap().status, 503);
    let url = "ws://api.invalid/test".parse().unwrap();
    let socket = client.socket(&url, bruno_http::Protocol::Http1);
    tokio::time::timeout(Duration::from_secs(5), socket)
        .await
        .unwrap()
        .unwrap();
    server.await.unwrap();
}

/// B8 (RQ-094): the NTLM handshake to an mTLS destination through an
/// HTTPS proxy runs on one nested connection, like any request there.
#[tokio::test]
async fn ntlm_handshake_through_https_proxy_with_client_identity() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let files = tempfile::tempdir().unwrap();
    let pki = Pki::new();
    let ca = files.path().join("trusted.pem");
    let pfx = files.path().join("identity.p12");
    fs::write(&ca, pki.root.pem()).unwrap();
    fs::write(&pfx, pki.pfx()).unwrap();
    let proxy = listener().await;
    let target = "127.0.0.1:8544";
    let client = Client::with_network(Network {
        proxy: Proxy::manual(
            "https",
            "127.0.0.1",
            Some(proxy.local_addr().unwrap().port()),
            None,
            "",
        )
        .unwrap(),
        ca_bundle: Some(ca),
        certificates: vec![ClientCertificate::new(
            target,
            IdentityFiles::Pkcs12(pfx),
            "temporary".into(),
        )
        .unwrap()],
        ..Default::default()
    })
    .unwrap();
    let mut type2 = b"NTLMSSP\0\x02\0\0\0\0\0\0\0\x30\0\0\0".to_vec();
    type2.extend_from_slice(&0x0008_0001u32.to_le_bytes());
    type2.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    type2.extend_from_slice(&[0; 16]);
    let type2 = STANDARD.encode(type2);
    let server = tokio::spawn(async move {
        let (tcp, _) = proxy.accept().await.unwrap();
        let mut outer = pki.acceptor(false).accept(tcp).await.unwrap();
        assert!(headers(&mut outer)
            .await
            .starts_with(&format!("connect {target} ")));
        outer.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
        let mut origin = pki.acceptor(true).accept(outer).await.unwrap();
        assert_eq!(
            &origin.get_ref().1.peer_certificates().unwrap()[0],
            pki.client.der()
        );
        let mut messages = Vec::new();
        for reply in [
            "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: NTLM\r\nContent-Length: 0\r\n\r\n".to_owned(),
            format!("HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: NTLM {type2}\r\nContent-Length: 0\r\n\r\n"),
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_owned(),
        ] {
            let message = headers(&mut origin).await;
            messages.push(message.contains("\r\nauthorization: ntlm "));
            origin.write_all(reply.as_bytes()).await.unwrap();
            origin.flush().await.unwrap();
        }
        messages
    });
    let mut req = request(format!("https://{target}/secure"));
    req.auth = bruno_http::Auth::Ntlm {
        username: "bob".into(),
        password: "pw".into(),
        domain: "CORP".into(),
    };
    let response = client.execute(req).await.unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"ok");
    let messages = server.await.unwrap();
    assert_eq!(messages, [false, true, true]);
}

#[tokio::test]
async fn an_https_pac_download_follows_the_tls_preferences() {
    let pki = Pki::new();
    let server = listener().await;
    let addr = server.local_addr().unwrap();
    let serve = tokio::spawn(async move {
        loop {
            let (tcp, _) = server.accept().await.unwrap();
            let Ok(mut stream) = pki.acceptor(false).accept(tcp).await else {
                continue;
            };
            headers(&mut stream).await;
            let body = "function FindProxyForURL(url, host) { return 'DIRECT'; }";
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes()).await.unwrap();
            let _ = stream.shutdown().await;
        }
    });
    // The server's root is not trusted: only "SSL/TLS Certificate
    // Verification" off lets the PAC file load, as it does requests.
    for verify in [true, false] {
        let client = Client::with_network(Network {
            proxy: Proxy::pac(&format!("https://{addr}/proxy.pac")).unwrap(),
            tls: bruno_http::TlsPolicy {
                verify,
                builtin_roots: true,
            },
            ..Default::default()
        })
        .unwrap();
        let url = "http://example.com/".parse().unwrap();
        let result = tokio::time::timeout(Duration::from_secs(10), client.for_url(&url))
            .await
            .unwrap();
        assert_eq!(result.is_ok(), !verify, "verify {verify}");
    }
    serve.abort();
}
