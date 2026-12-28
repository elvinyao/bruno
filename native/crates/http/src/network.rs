mod socket;
use super::{Client, Error};
use crate::cookies::Jar;
use hyper_util::client::proxy::matcher::Matcher;
use p12_keystore::{KeyStore, Pkcs12ImportPolicy};
use pem_rfc7468::{encode_string, LineEnding};
use reqwest::{ClientBuilder, Identity, Url};
pub use socket::{Protocol, Socket};
use std::{fs, path::PathBuf, sync::Arc};
use zeroize::Zeroizing;

use Error::Network as Invalid;

// Leave time for the next PAC route within the caller's overall deadline.
const ROUTE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(4);

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Network {
    pub proxy: Proxy,
    /// Additional trusted PEM roots. Built-in roots and hostname checks stay enabled.
    pub ca_bundle: Option<PathBuf>,
    /// First matching rule wins. Only HTTPS destinations use an identity.
    pub certificates: Vec<ClientCertificate>,
    pub http_version: HttpVersion,
    /// Why [`Proxy::Direct`] was chosen, for Bruno's "Proxy mode: off
    /// (…)" timeline line: the collection's or the app's proxy is disabled.
    pub proxy_off_reason: Option<&'static str>,
    pub tls: TlsPolicy,
    pub cookies: CookiePolicy,
}

/// Preferences > General > Certificates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TlsPolicy {
    /// "SSL/TLS Certificate Verification". Off accepts any server
    /// certificate and host name.
    pub verify: bool,
    /// "Keep Default CA Certificates": trust the bundled roots beside a
    /// custom CA bundle. Without a bundle the defaults are always kept.
    pub builtin_roots: bool,
}

impl Default for TlsPolicy {
    fn default() -> Self {
        Self {
            verify: true,
            builtin_roots: true,
        }
    }
}

impl TlsPolicy {
    /// Whether the bundled roots are trusted with `ca_bundle` configured.
    pub fn keeps_builtin_roots(&self, ca_bundle: Option<&std::path::Path>) -> bool {
        self.builtin_roots || ca_bundle.is_none()
    }
}

/// Preferences > General > "Store Cookies automatically" and "Send
/// Cookies automatically".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CookiePolicy {
    pub store: bool,
    pub send: bool,
}

impl Default for CookiePolicy {
    fn default() -> Self {
        Self {
            store: true,
            send: true,
        }
    }
}

/// A session's cookie jar behind its cookie policy: responses only add
/// cookies while storing is on, and requests only carry them while sending
/// is on. Scripts reach the jar itself.
pub(crate) struct Cookies {
    pub(crate) jar: Jar,
    store: std::sync::atomic::AtomicBool,
    send: std::sync::atomic::AtomicBool,
}

impl Default for Cookies {
    fn default() -> Self {
        Self::new(CookiePolicy::default())
    }
}

impl Cookies {
    pub(crate) fn new(policy: CookiePolicy) -> Self {
        Self {
            jar: Jar::default(),
            store: policy.store.into(),
            send: policy.send.into(),
        }
    }

    fn set_policy(&self, policy: CookiePolicy) {
        use std::sync::atomic::Ordering::Relaxed;
        self.store.store(policy.store, Relaxed);
        self.send.store(policy.send, Relaxed);
    }
}

impl reqwest::cookie::CookieStore for Cookies {
    fn set_cookies(
        &self,
        headers: &mut dyn Iterator<Item = &reqwest::header::HeaderValue>,
        url: &Url,
    ) {
        if self.store.load(std::sync::atomic::Ordering::Relaxed) {
            self.jar.set_cookies(headers, url);
        }
    }

    fn cookies(&self, url: &Url) -> Option<reqwest::header::HeaderValue> {
        if self.send.load(std::sync::atomic::Ordering::Relaxed) {
            self.jar.cookies(url)
        } else {
            None
        }
    }
}

/// Bruno's HTTP version modes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HttpVersion {
    /// Offer HTTP/2 and HTTP/1.1 in TLS negotiation.
    #[default]
    Auto,
    Http1,
    /// HTTP/2 only, with prior knowledge on plain HTTP.
    Http2,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub enum Proxy {
    #[default]
    System,
    Direct,
    Manual(ManualProxy),
    Pac(Url),
}

#[derive(Clone, PartialEq, Eq)]
pub struct ManualProxy {
    endpoint: Url,
    bypass: Vec<HostRule>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ClientCertificate {
    target: CertTarget,
    files: IdentityFiles,
    passphrase: Zeroizing<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum IdentityFiles {
    Pem {
        certificate: PathBuf,
        key: PathBuf,
    },
    Pkcs12(PathBuf),
    /// Delay a configuration error until this identity is actually selected.
    Unavailable(&'static str),
}

#[derive(Clone, PartialEq, Eq)]
struct HostRule {
    host: String,
    suffix: bool,
    port: Option<u16>,
}

impl HostRule {
    fn parse(input: &str, bypass: bool) -> Result<Self, Error> {
        let text = input.trim().to_ascii_lowercase();
        let text = text.strip_prefix("https://").unwrap_or(&text);
        let (host, port) = match text.rsplit_once(':') {
            Some((host, port)) if !text.ends_with(']') => {
                let port = port
                    .parse::<u16>()
                    .ok()
                    .filter(|p| *p != 0)
                    .ok_or(Invalid("Expected a port from 1 to 65535"))?;
                (host, Some(port))
            }
            _ => (text, None),
        };
        let (host, suffix) = if let Some(suffix) = host.strip_prefix("*.") {
            if !valid_host(suffix) {
                return Err(Invalid("Invalid wildcard domain"));
            }
            (&host[1..], true)
        } else if bypass && host.starts_with(['.', '*']) {
            let suffix = host.strip_prefix('*').unwrap_or(host);
            if !suffix.is_empty() && !valid_host(suffix.trim_start_matches('.')) {
                return Err(Invalid("Invalid proxy bypass domain"));
            }
            (suffix, true)
        } else if valid_host(host) {
            (host, false)
        } else {
            return Err(Invalid("Expected a host or *.domain with an optional port"));
        };
        Ok(Self {
            host: host.to_owned(),
            suffix,
            port,
        })
    }

    fn matches(&self, url: &Url) -> bool {
        if self.port.is_some() && self.port != url.port_or_known_default() {
            return false;
        }
        let Some(host) = url.host_str() else {
            return false;
        };
        if self.suffix {
            host.ends_with(&self.host)
        } else {
            host == self.host
        }
    }
}

/// Where a client certificate applies, as Bruno's cert-utils matches it:
/// an optional `https://`, `grpcs://` or `wss://` (or plain `grpc://`,
/// `ws://`) prefix that limits the scheme, a host in which `*` stands for
/// any text, and an optional port (`*` for any). Unlike Bruno's unanchored
/// regex, the whole host must match.
#[derive(Clone, PartialEq, Eq)]
struct CertTarget {
    scheme: Option<String>,
    host: String,
    port: Option<u16>,
}

impl CertTarget {
    fn parse(input: &str) -> Result<Self, Error> {
        let text = input.trim().to_ascii_lowercase();
        let (scheme, rest) = match text.split_once("://") {
            Some((scheme, rest)) => {
                if !matches!(scheme, "https" | "grpcs" | "wss" | "grpc" | "ws") {
                    return Err(Invalid(
                        "Certificate domains start with https://, grpcs:// or wss://",
                    ));
                }
                (Some(scheme.to_owned()), rest)
            }
            None => (None, text.as_str()),
        };
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, "*")) if !rest.ends_with(']') => (host, None),
            Some((host, port)) if !rest.ends_with(']') => {
                let port = port
                    .parse::<u16>()
                    .ok()
                    .filter(|p| *p != 0)
                    .ok_or(Invalid("Expected a port from 1 to 65535"))?;
                (host, Some(port))
            }
            _ => (rest, None),
        };
        if !valid_host(&host.replace('*', "a")) {
            return Err(Invalid(
                "Expected a host, with * for any text, and an optional port",
            ));
        }
        Ok(Self {
            scheme,
            host: host.to_owned(),
            port,
        })
    }

    /// `scheme` is the request's own scheme: https, wss or grpcs.
    fn matches(&self, url: &Url, scheme: &str) -> bool {
        if self.scheme.as_deref().is_some_and(|s| s != scheme) {
            return false;
        }
        if self.port.is_some() && self.port != url.port_or_known_default() {
            return false;
        }
        url.host_str()
            .is_some_and(|host| glob(self.host.as_bytes(), host.as_bytes()))
    }
}

/// `*` matches any run of bytes, everything else itself.
fn glob(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && pattern[p] == b'*' {
            star = Some((p, t));
            p += 1;
        } else if p < pattern.len() && pattern[p] == text[t] {
            p += 1;
            t += 1;
        } else if let Some((sp, st)) = star {
            p = sp + 1;
            t = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|b| *b == b'*')
}

fn valid_host(host: &str) -> bool {
    if host.starts_with('[') && host.ends_with(']') {
        return host[1..host.len() - 1]
            .parse::<std::net::Ipv6Addr>()
            .is_ok();
    }
    !host.is_empty()
        && host.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

impl Proxy {
    /// Bruno bypass entries use exact hosts, suffixes (.example.org or *.example.org),
    /// bracketed IPv6 and optional effective ports, separated by comma, space or ';'.
    pub fn manual(
        protocol: &str,
        hostname: &str,
        port: Option<u16>,
        auth: Option<(&str, &str)>,
        bypass: &str,
    ) -> Result<Self, Error> {
        if !matches!(protocol, "http" | "https" | "socks4" | "socks5" | "socks5h")
            || !valid_host(hostname)
            || port == Some(0)
        {
            return Err(Invalid("Invalid proxy protocol, host or port"));
        }
        let invalid = || Invalid("Invalid proxy endpoint");
        let mut endpoint =
            Url::parse(&format!("{protocol}://{hostname}")).map_err(|_| invalid())?;
        let port = port.or_else(|| protocol.starts_with("socks").then_some(1080));
        endpoint.set_port(port).map_err(|_| invalid())?;
        if let Some((user, password)) = auth {
            if protocol == "socks4" || user.is_empty() || user.contains(':') {
                return Err(Invalid(
                    "Proxy authentication needs a username and HTTP(S) or SOCKS5",
                ));
            }
            // The URL setters preserve percent escapes. Hyper decodes them
            // once, so protect literal '%' characters in raw credentials.
            endpoint
                .set_username(&user.replace('%', "%25"))
                .map_err(|_| invalid())?;
            endpoint
                .set_password(Some(&password.replace('%', "%25")))
                .map_err(|_| invalid())?;
        }
        // Like Bruno's shouldUseProxy, an entry that is not a host, a
        // suffix or `*` (such as `192.168.*`, `<local>` or a CIDR range)
        // never matches and never fails the request.
        let bypass = bypass
            .split(|ch: char| ch == ',' || ch == ';' || ch.is_whitespace())
            .filter(|entry| !entry.is_empty())
            .filter_map(|entry| HostRule::parse(entry, true).ok())
            .collect();
        Ok(Self::Manual(ManualProxy { endpoint, bypass }))
    }

    /// Bruno's "Proxy mode: …" timeline line. Proxy credentials never
    /// appear: only the protocol, host and port, as Bruno logs them.
    pub(crate) fn describe(&self, off_reason: Option<&str>) -> String {
        let without_credentials = |url: &Url| {
            let mut shown = format!("{}://{}", url.scheme(), url.host_str().unwrap_or_default());
            if let Some(port) = url.port_or_known_default() {
                shown.push_str(&format!(":{port}"));
            }
            shown
        };
        match self {
            Proxy::System => "Proxy mode: system".into(),
            Proxy::Direct => match off_reason {
                Some(reason) => format!("Proxy mode: off ({reason})"),
                None => "Proxy mode: off".into(),
            },
            Proxy::Manual(manual) => {
                format!("Proxy mode: on | {}", without_credentials(&manual.endpoint))
            }
            Proxy::Pac(source) => {
                let mut shown = source.clone();
                let _ = shown.set_username("");
                let _ = shown.set_password(None);
                format!("Proxy mode: pac | PAC URL: {shown}")
            }
        }
    }

    fn apply(&self, builder: ClientBuilder, mtls: Option<&Url>) -> Result<ClientBuilder, Error> {
        // reqwest 0.12 clones the target TLS config for the outer HTTPS proxy.
        // Never offer a destination identity to that proxy. Freeze the system
        // decision for this hop too, including NO_PROXY and proxy authentication.
        let tls_proxy = Invalid("mTLS through an HTTPS proxy needs a separate proxy TLS context. Use HTTP CONNECT, SOCKS or a bypass rule");
        match self {
            Self::Direct | Self::Pac(_) => Ok(builder.no_proxy()),
            Self::System => {
                let Some(target) = mtls else {
                    return Ok(builder);
                };
                let uri = target
                    .origin()
                    .ascii_serialization()
                    .parse()
                    .map_err(|_| Error::InvalidUrl)?;
                let Some(route) = Matcher::from_system().intercept(&uri) else {
                    return Ok(builder.no_proxy());
                };
                if route.uri().scheme_str() == Some("https") {
                    return Err(tls_proxy);
                }
                let mut proxy = reqwest::Proxy::all(route.uri().to_string())?;
                if let Some(header) = route.basic_auth() {
                    proxy = proxy.custom_http_auth(header.clone());
                } else if let Some((user, password)) = route.raw_auth() {
                    proxy = proxy.basic_auth(user, password);
                }
                Ok(builder.proxy(proxy))
            }
            Self::Manual(ManualProxy { endpoint, bypass }) => {
                if let Some(target) = mtls {
                    if bypass.iter().any(|rule| rule.matches(target)) {
                        return Ok(builder.no_proxy());
                    }
                    if endpoint.scheme() == "https" {
                        return Err(tls_proxy);
                    }
                }
                let endpoint = endpoint.clone();
                let bypass = bypass.clone();
                Ok(builder.proxy(reqwest::Proxy::custom(move |url| {
                    (!bypass.iter().any(|rule| rule.matches(url))).then(|| endpoint.clone())
                })))
            }
        }
    }
}

impl ClientCertificate {
    pub fn validate_domain(domain: &str) -> Result<(), Error> {
        CertTarget::parse(domain).map(|_| ())
    }

    pub fn new(domain: &str, files: IdentityFiles, passphrase: String) -> Result<Self, Error> {
        Ok(Self {
            target: CertTarget::parse(domain)?,
            files,
            passphrase: Zeroizing::new(passphrase),
        })
    }

    fn pem(&self) -> Result<Zeroizing<Vec<u8>>, Error> {
        let bad_key = || Invalid("Invalid private key, certificate or passphrase");
        let mut pem = Zeroizing::new(Vec::new());
        match &self.files {
            IdentityFiles::Unavailable(reason) => return Err(Invalid(reason)),
            IdentityFiles::Pem { certificate, key } => {
                *pem =
                    fs::read(certificate).map_err(|_| Invalid("Cannot read client certificate"))?;
                pem.push(b'\n');
                let key = Zeroizing::new(
                    fs::read(key).map_err(|_| Invalid("Cannot read client private key"))?,
                );
                if key.starts_with(b"-----BEGIN ENCRYPTED PRIVATE KEY-----") {
                    let (_, data) = pem_rfc7468::decode_vec(&key).map_err(|_| bad_key())?;
                    let encrypted = pkcs8::EncryptedPrivateKeyInfoRef::try_from(data.as_slice())
                        .map_err(|_| bad_key())?;
                    let private = encrypted
                        .decrypt(self.passphrase.as_bytes())
                        .map_err(|_| bad_key())?;
                    append_private_key(&mut pem, private.as_bytes())?;
                } else {
                    pem.extend_from_slice(&key);
                }
            }
            IdentityFiles::Pkcs12(path) => {
                let data = Zeroizing::new(
                    fs::read(path).map_err(|_| Invalid("Cannot read PKCS#12 file"))?,
                );
                let store =
                    KeyStore::from_pkcs12(&data, &self.passphrase, Pkcs12ImportPolicy::Strict)
                        .map_err(|_| bad_key())?;
                let (_, chain) = store.private_key_chain().ok_or_else(bad_key)?;
                for cert in chain.certs() {
                    let text = encode_string("CERTIFICATE", LineEnding::LF, cert.as_der())
                        .map_err(|_| bad_key())?;
                    pem.extend_from_slice(text.as_bytes());
                }
                append_private_key(&mut pem, chain.key().as_der())?;
            }
        }
        Ok(pem)
    }
}

fn append_private_key(buf: &mut Vec<u8>, der: &[u8]) -> Result<(), Error> {
    let key = Zeroizing::new(
        encode_string("PRIVATE KEY", LineEnding::LF, der)
            .map_err(|_| Invalid("Invalid private key"))?,
    );
    buf.extend_from_slice(key.as_bytes());
    Ok(())
}

impl Network {
    pub(crate) fn build(
        &self,
        jar: Arc<Cookies>,
        mtls: Option<(&Url, &ClientCertificate)>,
        has_fallback: bool,
    ) -> Result<reqwest::Client, Error> {
        let mut builder = reqwest::Client::builder()
            .use_rustls_tls()
            .cookie_provider(jar)
            .redirect(reqwest::redirect::Policy::none());
        if !self.tls.verify {
            builder = builder.danger_accept_invalid_certs(true);
        }
        if !self.tls.keeps_builtin_roots(self.ca_bundle.as_deref()) {
            builder = builder.tls_built_in_root_certs(false);
        }
        if has_fallback {
            builder = builder.connect_timeout(ROUTE_TIMEOUT);
        }
        builder = match self.http_version {
            HttpVersion::Auto => builder,
            HttpVersion::Http1 => builder.http1_only(),
            HttpVersion::Http2 => builder.http2_prior_knowledge(),
        };
        builder = self.proxy.apply(builder, mtls.map(|(url, _)| url))?;
        if let Some(path) = &self.ca_bundle {
            let bytes = fs::read(path).map_err(|_| Invalid("Cannot read CA bundle"))?;
            let roots = reqwest::Certificate::from_pem_bundle(&bytes)?;
            if roots.is_empty() {
                return Err(Invalid("CA bundle contains no PEM certificates"));
            }
            for root in roots {
                builder = builder.add_root_certificate(root);
            }
        }
        if let Some((_, cert)) = mtls {
            builder = builder.identity(
                Identity::from_pem(&cert.pem()?)
                    .map_err(|_| Invalid("Invalid private key, certificate or passphrase"))?,
            );
        }
        Ok(builder.build()?)
    }
}

impl Client {
    /// Start a fresh cookie session. Reads optional CA roots synchronously.
    pub fn with_network(network: Network) -> Result<Self, Error> {
        let jar = Arc::new(Cookies::new(network.cookies));
        let inner = network.build(jar.clone(), None, false)?;
        Ok(Self {
            inner,
            network: Arc::new(network),
            pac: Arc::default(),
            jar,
        })
    }

    /// This session's cookies under other network settings, whose cookie
    /// policy then applies to every client of the session. Reads optional
    /// CA roots synchronously.
    pub fn rebuild(&self, network: Network) -> Result<Self, Error> {
        let inner = network.build(self.jar.clone(), None, false)?;
        self.jar.set_policy(network.cookies);
        Ok(Self {
            inner,
            network: Arc::new(network),
            pac: Arc::default(),
            jar: self.jar.clone(),
        })
    }

    /// Forget the session's downloaded PAC script (Bruno's "Refetch"):
    /// the next request downloads it again. False while a download runs.
    pub fn clear_pac_cache(&self) -> bool {
        self.pac.clear()
    }

    /// Whether the session keeps a downloaded PAC script.
    pub fn pac_cached(&self) -> bool {
        self.pac.cached()
    }

    /// Whether two clients belong to one cookie session.
    pub fn shares_cookies_with(&self, other: &Client) -> bool {
        Arc::ptr_eq(&self.jar, &other.jar)
    }

    /// The same session (cookies, proxy, trust roots and identities) with
    /// another HTTP version. Reads optional CA roots synchronously.
    pub fn with_http_version(&self, version: HttpVersion) -> Result<Self, Error> {
        if self.network.http_version == version {
            return Ok(self.clone());
        }
        let mut network = (*self.network).clone();
        network.http_version = version;
        Ok(Self {
            inner: network.build(self.jar.clone(), None, false)?,
            network: Arc::new(network),
            pac: self.pac.clone(),
            jar: self.jar.clone(),
        })
    }

    /// The same session on a fresh HTTP/1.1-only connection pool.
    pub(crate) async fn http1_session(&self) -> Result<Self, Error> {
        let mut network = (*self.network).clone();
        network.http_version = HttpVersion::Http1;
        let jar = self.jar.clone();
        let built = network.clone();
        let inner = tokio::task::spawn_blocking(move || built.build(jar, None, false))
            .await
            .map_err(|_| Invalid("Could not prepare the network route"))??;
        Ok(Self {
            inner,
            network: Arc::new(network),
            pac: self.pac.clone(),
            jar: self.jar.clone(),
        })
    }

    /// Configured reqwest 0.12 session for other transports. Shares cookies,
    /// proxy and trust roots. Redirects are disabled. Use for_url for mTLS and PAC routes.
    pub fn inner(&self) -> &reqwest::Client {
        &self.inner
    }

    pub fn network(&self) -> &Network {
        &self.network
    }

    /// Select a transport for one origin after URL interpolation. An identity-
    /// bearing client must only be used for this destination. Re-select on each
    /// redirect, as execute does. External transports own timeout/cancellation.
    pub async fn for_url(&self, url: &Url) -> Result<reqwest::Client, Error> {
        let route = self
            .routes(url)
            .await?
            .into_iter()
            .next()
            .ok_or(Invalid("Missing network route"))?;
        self.transport(url, route, false).await
    }

    async fn routes(&self, url: &Url) -> Result<Vec<Proxy>, Error> {
        let Proxy::Pac(source) = &self.network.proxy else {
            return Ok(vec![self.network.proxy.clone()]);
        };
        let script = self
            .pac
            .load(source, self.network.ca_bundle.as_deref(), self.network.tls)
            .await?;
        let target = url.clone();
        tokio::task::spawn_blocking(move || crate::pac::routes(&script, &target))
            .await
            .map_err(|_| Invalid("PAC evaluation failed"))?
    }

    fn certificate(&self, url: &Url) -> Option<&ClientCertificate> {
        self.network
            .certificates
            .iter()
            .find(|cert| url.scheme() == "https" && cert.target.matches(url, "https"))
    }

    async fn transport(
        &self,
        url: &Url,
        route: Proxy,
        has_fallback: bool,
    ) -> Result<reqwest::Client, Error> {
        let cert = self.certificate(url);
        if cert.is_none() && route == self.network.proxy {
            return Ok(self.inner.clone());
        }
        let cert = cert.cloned();
        let mut network = self.network.clone();
        let url = url.clone();
        let jar = self.jar.clone();
        tokio::task::spawn_blocking(move || {
            Arc::make_mut(&mut network).proxy = route;
            network.build(jar, cert.as_ref().map(|cert| (&url, cert)), has_fallback)
        })
        .await
        .map_err(|_| Invalid("Could not prepare the network route"))?
    }

    /// A transport for an NTLM handshake to `url`'s origin: one that sends
    /// each hop on the connection the server last answered on. A client
    /// identity through an HTTPS proxy goes over the nested stream, as
    /// `dispatch` sends it. Takes the first route; PAC fallbacks are not
    /// tried here.
    pub(crate) async fn pin(&self, url: &Url) -> Result<Pinned, Error> {
        let route = self
            .routes(url)
            .await?
            .into_iter()
            .next()
            .ok_or(Invalid("Missing network route"))?;
        if self.certificate(url).is_some() && route.https_proxy(url)? {
            let send = self
                .nested_connect(url.clone(), route.clone(), false)
                .await?;
            return Ok(Pinned::Nested(Box::new(NestedRoute {
                url: url.clone(),
                route,
                send,
            })));
        }
        Ok(Pinned::Pool(self.transport(url, route, false).await?))
    }

    /// Send one hop on a pinned transport. A nested connection that the
    /// server closed is opened again, as reqwest's pool would.
    pub(crate) async fn send_pinned(
        &self,
        pinned: &mut Pinned,
        request: reqwest::Request,
    ) -> Result<reqwest::Response, Error> {
        match pinned {
            Pinned::Pool(client) => Ok(client.execute(request).await?),
            Pinned::Nested(nested) => {
                let NestedRoute { url, route, send } = &mut **nested;
                if send.ready().await.is_err() {
                    *send = self
                        .nested_connect(url.clone(), route.clone(), false)
                        .await?;
                }
                self.nested_send(send, request).await
            }
        }
    }

    /// Execute a single hop. Never replay a request after a response or an
    /// ambiguous send failure, including for a non-idempotent upload.
    pub async fn dispatch(&self, request: reqwest::Request) -> Result<reqwest::Response, Error> {
        let url = request.url();
        if self.certificate(url).is_none() && !matches!(self.network.proxy, Proxy::Pac(_)) {
            return Ok(self.inner.execute(request).await?);
        }
        let mut routes = self.routes(url).await?.into_iter().peekable();
        while let Some(route) = routes.next() {
            let encrypted_proxy = self.certificate(url).is_some() && route.https_proxy(url)?;
            let has_fallback = routes.peek().is_some();
            let next = request.try_clone().ok_or(Error::CannotReplay)?;
            let result = if encrypted_proxy {
                self.nested_https(next, route, has_fallback).await
            } else {
                self.transport(url, route, has_fallback)
                    .await?
                    .execute(next)
                    .await
                    .map_err(|error| {
                        if has_fallback && error.is_connect() && error.is_timeout() {
                            Error::Connect
                        } else {
                            Error::from(error)
                        }
                    })
            };
            if has_fallback && result.as_ref().is_err_and(Error::can_fail_over) {
                continue;
            }
            return result;
        }
        Err(Invalid("Missing network route"))
    }
}

/// The transport an NTLM handshake keeps for one origin.
pub(crate) enum Pinned {
    /// A reqwest client with its own HTTP/1.1 pool.
    Pool(reqwest::Client),
    /// One connection over a nested HTTPS-proxy stream.
    Nested(Box<NestedRoute>),
}

/// Where a nested connection goes, to open it again once it is closed.
pub(crate) struct NestedRoute {
    url: Url,
    route: Proxy,
    send: socket::Nested,
}

impl Error {
    fn can_fail_over(&self) -> bool {
        match self {
            Error::Connect => true,
            Error::Http(err) if err.is_connect() => {
                // Proxy authentication and certificate errors must surface.
                let mut cause = std::error::Error::source(err);
                while let Some(error) = cause {
                    if let Some(io) = error.downcast_ref::<std::io::Error>() {
                        return matches!(
                            io.kind(),
                            std::io::ErrorKind::ConnectionRefused
                                | std::io::ErrorKind::NetworkUnreachable
                                | std::io::ErrorKind::HostUnreachable
                                | std::io::ErrorKind::TimedOut
                        );
                    }
                    cause = error.source();
                }
                false
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn the_cookie_policy_gates_storing_and_sending() {
        use reqwest::cookie::CookieStore;
        let header = reqwest::header::HeaderValue::from_static("sid=1; Path=/");
        let site = url("https://example.com/");
        let off = Cookies::new(CookiePolicy {
            store: false,
            send: true,
        });
        off.set_cookies(&mut std::iter::once(&header), &site);
        assert!(off.cookies(&site).is_none());
        // Cookies already in the jar (as scripts set them) stay unsent
        // while sending is off.
        let quiet = Cookies::new(CookiePolicy {
            store: true,
            send: false,
        });
        quiet.set_cookies(&mut std::iter::once(&header), &site);
        assert!(quiet.cookies(&site).is_none());
        assert!(quiet.jar.cookies(&site).is_some());
        quiet.set_policy(CookiePolicy::default());
        assert_eq!(quiet.cookies(&site).unwrap(), "sid=1");
    }

    #[test]
    fn tls_policy_keeps_bundled_roots_unless_a_custom_ca_replaces_them() {
        let policy = TlsPolicy {
            verify: true,
            builtin_roots: false,
        };
        assert!(policy.keeps_builtin_roots(None));
        assert!(!policy.keeps_builtin_roots(Some(std::path::Path::new("/ca.pem"))));
        assert!(TlsPolicy::default().keeps_builtin_roots(Some(std::path::Path::new("/ca.pem"))));
        assert!(TlsPolicy::default().verify);
        assert!(CookiePolicy::default().store && CookiePolicy::default().send);
    }

    #[test]
    fn a_rebuilt_client_keeps_its_cookies_under_the_new_policy() {
        use reqwest::cookie::CookieStore;
        let client = Client::with_network(Network::default()).unwrap();
        let site = url("https://example.com/");
        let header = reqwest::header::HeaderValue::from_static("sid=2; Path=/");
        client.jar.set_cookies(&mut std::iter::once(&header), &site);
        let quiet = client
            .rebuild(Network {
                cookies: CookiePolicy {
                    store: true,
                    send: false,
                },
                tls: TlsPolicy {
                    verify: false,
                    builtin_roots: true,
                },
                ..Default::default()
            })
            .unwrap();
        assert!(quiet.shares_cookies_with(&client));
        assert!(quiet.jar.cookies(&site).is_none());
        assert!(!quiet.network().tls.verify);
    }

    #[test]
    fn a_disabled_proxy_logs_its_reason() {
        assert_eq!(Proxy::Direct.describe(None), "Proxy mode: off");
        assert_eq!(
            Proxy::Direct.describe(Some("App-level proxy is disabled")),
            "Proxy mode: off (App-level proxy is disabled)"
        );
    }

    #[test]
    fn rules_match_only_the_host_and_effective_port() {
        let cases = [
            ("example.org", "https://example.org.bad/", false),
            ("example.org", "https://bad.org/?example.org", false),
            ("*.example.org", "https://example.org", false),
            ("*.example.org", "https://foo.example.org", true),
            ("EXAMPLE.ORG:443", "https://example.org", true),
            ("[::1]:8443", "https://[::1]:8443", true),
            ("[::1]:8443", "https://[::1]:8444", false),
        ];
        for (pattern, url, expected) in cases {
            let url = Url::parse(url).unwrap();
            assert_eq!(
                HostRule::parse(pattern, true).unwrap().matches(&url),
                expected
            );
            assert_eq!(
                CertTarget::parse(pattern).unwrap().matches(&url, "https"),
                expected
            );
        }
        assert!(HostRule::parse("*", true)
            .unwrap()
            .matches(&Url::parse("http://localhost").unwrap()));
        assert!(CertTarget::parse("example.org/path").is_err());
    }

    /// Bruno's cert-utils regex: optional scheme prefix, `*` for any text.
    #[test]
    fn certificate_domains_follow_brunos_patterns() {
        let cases = [
            (
                "api-*.example.org",
                "https://api-v2.example.org",
                "https",
                true,
            ),
            (
                "api-*.example.org",
                "https://web.example.org",
                "https",
                false,
            ),
            ("wss://example.org", "https://example.org", "wss", true),
            ("wss://example.org", "https://example.org", "https", false),
            (
                "grpcs://example.org:50051",
                "https://example.org:50051",
                "grpcs",
                true,
            ),
            ("https://example.org/", "https://example.org", "https", true),
            ("localhost:*", "https://localhost:8443", "https", true),
            ("*", "https://any.where", "https", true),
        ];
        for (pattern, url, scheme, expected) in cases {
            assert_eq!(
                CertTarget::parse(pattern)
                    .unwrap()
                    .matches(&Url::parse(url).unwrap(), scheme),
                expected,
                "{pattern} {url} {scheme}"
            );
        }
        for bad in ["ftp://example.org", "a b", "(x).org", ""] {
            assert!(CertTarget::parse(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn http_version_modes_select_the_wire_protocol() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        tokio::spawn(async move {
            loop {
                let (mut conn, _) = listener.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let n = conn.read(&mut buf).await.unwrap_or(0);
                    if buf[..n].starts_with(b"GET / HTTP/1.1") {
                        let _ = conn
                            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
                            .await;
                    }
                });
            }
        });
        let client = Client::with_network(Network::default()).unwrap();
        let http1 = client.with_http_version(HttpVersion::Http1).unwrap();
        assert_eq!(http1.network().http_version, HttpVersion::Http1);
        let status = http1
            .inner()
            .get(url.clone())
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(status, 200);
        // HTTP/2 with prior knowledge sends the h2 preface, which an
        // HTTP/1.1-only server does not answer.
        let http2 = client.with_http_version(HttpVersion::Http2).unwrap();
        assert!(http2.inner().get(url).send().await.is_err());
        assert!(Arc::ptr_eq(&http2.jar, &client.jar));
    }

    #[tokio::test]
    async fn prevent_identity_on_outer_proxy_tls() {
        let client = Client::with_network(Network {
            proxy: Proxy::manual("https", "localhost", None, None, "").unwrap(),
            certificates: vec![ClientCertificate::new(
                "localhost",
                IdentityFiles::Unavailable("should not load"),
                String::new(),
            )
            .unwrap()],
            ..Default::default()
        })
        .unwrap();
        let err = client
            .for_url(&Url::parse("https://localhost").unwrap())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("HTTPS proxy"));
    }
}
