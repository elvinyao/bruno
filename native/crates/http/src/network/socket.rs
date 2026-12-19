//! Destination streams for upgraded requests and HTTP/2. The proxy, if
//! encrypted, has its own TLS handshake and never gets the client identity.
use super::{Client, Error, Invalid, Matcher, Network, Proxy, Url};
use hyper::Uri;
use hyper_util::{
    client::{
        legacy::connect::proxy::{SocksV4, SocksV5, Tunnel},
        proxy::matcher::Intercept,
    },
    rt::TokioIo,
};
use std::sync::Arc;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
};
use tokio_rustls::{
    rustls::{
        self,
        pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer, ServerName},
        RootCertStore,
    },
    TlsConnector,
};
use tower::{service_fn, ServiceExt};

pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin + Sync {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin + Sync> Stream for T {}
pub type Socket = Box<dyn Stream>;
/// One HTTP/1.1 connection over a nested (HTTPS proxy) stream.
pub(super) type Nested = hyper::client::conn::http1::SendRequest<reqwest::Body>;

#[derive(Clone, Copy, PartialEq)]
pub enum Protocol {
    Http1,
    /// HTTP/1.1 for a ws:// or wss:// request, so `wss://` certificate
    /// domains apply.
    WebSocket,
    Grpc,
}

impl Protocol {
    /// The secure scheme a certificate domain names for this protocol.
    fn scheme(self) -> &'static str {
        match self {
            Self::Http1 => "https",
            Self::WebSocket => "wss",
            Self::Grpc => "grpcs",
        }
    }
}

impl Proxy {
    pub(super) fn https_proxy(&self, url: &Url) -> Result<bool, Error> {
        let origin = url
            .origin()
            .ascii_serialization()
            .parse()
            .map_err(|_| Error::InvalidUrl)?;
        Ok(self
            .intercept(url, &origin)?
            .is_some_and(|proxy| proxy.uri().scheme_str() == Some("https")))
    }

    fn intercept(&self, url: &Url, target: &Uri) -> Result<Option<Intercept>, Error> {
        match self {
            Proxy::Direct => Ok(None),
            Proxy::System => Ok(Matcher::from_system().intercept(target)),
            Proxy::Manual(proxy) => {
                if proxy.bypass.iter().any(|rule| rule.matches(url)) {
                    return Ok(None);
                }
                Matcher::builder()
                    .all(proxy.endpoint.as_str())
                    .build()
                    .intercept(target)
                    .map(Some)
                    .ok_or(Invalid("Invalid proxy address"))
            }
            Proxy::Pac(_) => Err(Invalid("Expected a resolved PAC route")),
        }
    }
}

impl Network {
    fn tls(&self, destination: Option<&Url>, protocol: Protocol) -> Result<TlsConnector, Error> {
        let mut roots = RootCertStore::empty();
        if self.tls.keeps_builtin_roots(self.ca_bundle.as_deref()) {
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            if protocol == Protocol::Grpc {
                roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
            }
        }
        let invalid = || Invalid("Invalid CA bundle or client identity");
        if let Some(path) = &self.ca_bundle {
            let data = std::fs::read(path).map_err(|_| Invalid("Cannot read CA bundle"))?;
            for cert in CertificateDer::pem_slice_iter(&data) {
                roots
                    .add(cert.map_err(|_| invalid())?)
                    .map_err(|_| invalid())?;
            }
        }
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let builder = rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .map_err(|_| invalid())?;
        let builder = if self.tls.verify {
            builder.with_root_certificates(roots)
        } else {
            builder
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(AcceptAnyCertificate(provider)))
        };
        let identity = destination.and_then(|target| {
            self.certificates
                .iter()
                .find(|c| c.target.matches(target, protocol.scheme()))
        });
        let mut config = if let Some(cert) = identity {
            let pem = cert.pem()?;
            let chain = CertificateDer::pem_slice_iter(&pem)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| invalid())?;
            let key = PrivateKeyDer::from_pem_slice(&pem).map_err(|_| invalid())?;
            builder
                .with_client_auth_cert(chain, key)
                .map_err(|_| invalid())?
        } else {
            builder.with_no_client_auth()
        };
        config.alpn_protocols.push(match protocol {
            Protocol::Grpc => b"h2".to_vec(),
            Protocol::Http1 | Protocol::WebSocket => b"http/1.1".to_vec(),
        });
        Ok(TlsConnector::from(Arc::new(config)))
    }
}

fn host(uri: &Uri) -> Result<&str, Error> {
    Ok(uri
        .host()
        .ok_or(Error::InvalidUrl)?
        .trim_matches(['[', ']']))
}

async fn secure(
    uri: &Uri,
    stream: Socket,
    tls: TlsConnector,
    protocol: Protocol,
) -> Result<Socket, Error> {
    let name = ServerName::try_from(host(uri)?.to_owned()).map_err(|_| Error::InvalidUrl)?;
    let stream = tls.connect(name, stream).await.map_err(|_| {
        Invalid("TLS handshake failed. Check server name, CA and client certificate")
    })?;
    if protocol == Protocol::Grpc && stream.get_ref().1.alpn_protocol() != Some(b"h2") {
        return Err(Invalid("Server did not negotiate HTTP/2"));
    }
    Ok(Box::new(stream))
}

async fn dial(uri: Uri, tls: Option<TlsConnector>) -> Result<TokioIo<Socket>, Error> {
    let port = uri.port_u16().unwrap_or(match uri.scheme_str() {
        Some("http") => 80,
        Some("https") => 443,
        _ => 1080,
    });
    let tcp = TcpStream::connect((host(&uri)?, port))
        .await
        .map_err(|_| Error::Connect)?;
    let _ = tcp.set_nodelay(true);
    let stream: Socket = Box::new(tcp);
    Ok(TokioIo::new(if let Some(tls) = tls {
        secure(&uri, stream, tls, Protocol::Http1).await?
    } else {
        stream
    }))
}

async fn tunnel(proxy: Intercept, target: Uri, tls: Option<TlsConnector>) -> Result<Socket, Error> {
    let endpoint = proxy.uri().clone();
    let connector = service_fn(move |uri| dial(uri, tls.clone()));
    let failure = |error: &dyn std::error::Error, message| {
        if matches!(
            error.source().and_then(|e| e.downcast_ref::<Error>()),
            Some(Error::Connect)
        ) {
            Error::Connect
        } else {
            Invalid(message)
        }
    };
    let io = match endpoint.scheme_str() {
        Some("socks4" | "socks4a") => {
            let local = endpoint.scheme_str() == Some("socks4");
            SocksV4::new(endpoint, connector)
                .local_dns(local)
                .oneshot(target)
                .await
                .map_err(|e| failure(&e, "SOCKS4 connection failed"))?
        }
        Some("socks5" | "socks5h") => {
            let local = endpoint.scheme_str() == Some("socks5");
            let mut route = SocksV5::new(endpoint, connector).local_dns(local);
            if let Some((user, pass)) = proxy.raw_auth() {
                route = route.with_auth(user.to_owned(), pass.to_owned());
            }
            route
                .oneshot(target)
                .await
                .map_err(|e| failure(&e, "SOCKS5 connection failed"))?
        }
        Some("http" | "https") => {
            let mut route = Tunnel::new(endpoint, connector);
            if let Some(auth) = proxy.basic_auth() {
                route = route.with_auth(auth.clone());
            }
            route
                .oneshot(target)
                .await
                .map_err(|e| failure(&e, "Proxy CONNECT failed"))?
        }
        _ => return Err(Invalid("Unknown proxy protocol")),
    };
    Ok(io.into_inner())
}

impl Client {
    pub async fn socket(&self, url: &Url, protocol: Protocol) -> Result<Socket, Error> {
        let mut url = url.clone();
        let scheme = match url.scheme() {
            "ws" | "http" => "http",
            "wss" | "https" => "https",
            _ => return Err(Error::InvalidUrl),
        };
        url.set_scheme(scheme).map_err(|_| Error::InvalidUrl)?;
        crate::request::validate_url(&url)?;
        let mut routes = self.routes(&url).await?.into_iter().peekable();
        while let Some(route) = routes.next() {
            let has_fallback = routes.peek().is_some();
            let result = self
                .connect_route(url.clone(), protocol, route, has_fallback)
                .await;
            if has_fallback && result.as_ref().is_err_and(Error::can_fail_over) {
                continue;
            }
            return result;
        }
        Err(Invalid("Missing network route"))
    }

    /// reqwest 0.12 cannot attach different identities to its outer and
    /// inner rustls contexts. Send this one combination over a nested stream.
    pub(super) async fn nested_https(
        &self,
        request: reqwest::Request,
        route: Proxy,
        has_fallback: bool,
    ) -> Result<reqwest::Response, Error> {
        let mut send = self
            .nested_connect(request.url().clone(), route, has_fallback)
            .await?;
        self.nested_send(&mut send, request).await
    }

    /// An HTTP/1.1 connection over the nested stream, to send one request
    /// after another on (NTLM authenticates the connection).
    pub(super) async fn nested_connect(
        &self,
        url: Url,
        route: Proxy,
        has_fallback: bool,
    ) -> Result<Nested, Error> {
        let stream = self
            .connect_route(url, Protocol::Http1, route, has_fallback)
            .await?;
        let (send, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .map_err(|_| Invalid("HTTP handshake failed"))?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        Ok(send)
    }

    /// Send `request` on a nested connection, with the session's cookies.
    pub(super) async fn nested_send(
        &self,
        send: &mut Nested,
        request: reqwest::Request,
    ) -> Result<reqwest::Response, Error> {
        use reqwest::{cookie::CookieStore, header, ResponseBuilderExt};
        let url = request.url().clone();
        let mut outgoing: hyper::Request<reqwest::Body> = request.try_into()?;
        let authority = outgoing
            .uri()
            .authority()
            .ok_or(Error::InvalidUrl)?
            .as_str()
            .to_string();
        *outgoing.uri_mut() = outgoing
            .uri()
            .path_and_query()
            .ok_or(Error::InvalidUrl)?
            .as_str()
            .parse()
            .map_err(|_| Error::InvalidUrl)?;
        let headers = outgoing.headers_mut();
        headers.remove(header::PROXY_AUTHORIZATION);
        headers
            .entry(header::HOST)
            .or_insert(authority.parse().map_err(|_| Error::InvalidHeader)?);
        if let Some(cookie) = self.jar.cookies(&url) {
            headers.entry(header::COOKIE).or_insert(cookie);
        }
        let incoming = send
            .send_request(outgoing)
            .await
            .map_err(|_| Invalid("HTTP request through HTTPS proxy failed"))?;
        let (parts, body) = incoming.into_parts();
        self.jar
            .set_cookies(&mut parts.headers.get_all(header::SET_COOKIE).iter(), &url);
        let mut response = hyper::Response::builder()
            .status(parts.status)
            .version(parts.version)
            .url(url)
            .body(reqwest::Body::wrap(body))
            .map_err(|_| Invalid("Invalid HTTP response"))?;
        *response.headers_mut() = parts.headers;
        Ok(response.into())
    }

    async fn connect_route(
        &self,
        url: Url,
        protocol: Protocol,
        route: Proxy,
        has_fallback: bool,
    ) -> Result<Socket, Error> {
        let connect = self.open_stream(url, protocol, route);
        if has_fallback {
            tokio::time::timeout(super::ROUTE_TIMEOUT, connect)
                .await
                .map_err(|_| Error::Connect)?
        } else {
            connect.await
        }
    }

    async fn open_stream(
        &self,
        url: Url,
        protocol: Protocol,
        route: Proxy,
    ) -> Result<Socket, Error> {
        let target: Uri = url
            .origin()
            .ascii_serialization()
            .parse()
            .map_err(|_| Error::InvalidUrl)?;
        let network = self.network.clone();
        let origin = target.clone();
        let (proxy, outer, inner) = tokio::task::spawn_blocking(move || {
            let proxy = route.intercept(&url, &origin)?;
            let outer = proxy
                .as_ref()
                .filter(|p| p.uri().scheme_str() == Some("https"))
                .map(|_| network.tls(None, Protocol::Http1))
                .transpose()?;
            let inner = (url.scheme() == "https")
                .then(|| network.tls(Some(&url), protocol))
                .transpose()?;
            Ok::<_, Error>((proxy, outer, inner))
        })
        .await
        .map_err(|_| Invalid("Cannot prepare TLS configuration"))??;
        let stream = match proxy {
            Some(proxy) => tunnel(proxy, target.clone(), outer).await?,
            None => dial(target.clone(), None).await?.into_inner(),
        };
        match inner {
            Some(tls) => secure(&target, stream, tls, protocol).await,
            None => Ok(stream),
        }
    }
}

/// Preferences > General with "SSL/TLS Certificate Verification" off: any
/// server certificate and host name is accepted, while the handshake's
/// signatures are still checked.
#[derive(Debug)]
struct AcceptAnyCertificate(Arc<rustls::crypto::CryptoProvider>);

impl rustls::client::danger::ServerCertVerifier for AcceptAnyCertificate {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}
