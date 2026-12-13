use super::{Client, Error};
use hyper_util::client::proxy::matcher::Matcher;
use p12_keystore::{KeyStore, Pkcs12ImportPolicy};
use pem_rfc7468::{encode_string, LineEnding};
use reqwest::{cookie::Jar, ClientBuilder, Identity, Url};
use std::{fs, path::PathBuf, sync::Arc};
use zeroize::Zeroizing;

use Error::Network as Invalid;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Network {
    pub proxy: Proxy,
    /// Additional trusted PEM roots. Built-in roots and hostname checks stay enabled.
    pub ca_bundle: Option<PathBuf>,
    /// First matching rule wins. Only HTTPS destinations use an identity.
    pub certificates: Vec<ClientCertificate>,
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
    target: HostRule,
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
        let bypass = bypass
            .split(|ch: char| ch == ',' || ch == ';' || ch.is_whitespace())
            .filter(|entry| !entry.is_empty())
            .map(|entry| HostRule::parse(entry, true))
            .collect::<Result<_, _>>()?;
        Ok(Self::Manual(ManualProxy { endpoint, bypass }))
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
        HostRule::parse(domain, false).map(|_| ())
    }

    pub fn new(domain: &str, files: IdentityFiles, passphrase: String) -> Result<Self, Error> {
        Ok(Self {
            target: HostRule::parse(domain, false)?,
            files,
            passphrase: Zeroizing::new(passphrase),
        })
    }

    fn identity(&self) -> Result<Identity, Error> {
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
        Identity::from_pem(&pem).map_err(|_| bad_key())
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
        jar: Arc<Jar>,
        mtls: Option<(&Url, &ClientCertificate)>,
    ) -> Result<reqwest::Client, Error> {
        let mut builder = reqwest::Client::builder()
            .use_rustls_tls()
            .cookie_provider(jar)
            .redirect(reqwest::redirect::Policy::none());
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
            builder = builder.identity(cert.identity()?);
        }
        Ok(builder.build()?)
    }
}

impl Client {
    /// Start a fresh cookie session. Reads optional CA roots synchronously.
    pub fn with_network(network: Network) -> Result<Self, Error> {
        let jar = Arc::new(Jar::default());
        let inner = network.build(jar.clone(), None)?;
        Ok(Self {
            inner,
            network: Arc::new(network),
            pac: Arc::default(),
            jar,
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
        let cert = self
            .network
            .certificates
            .iter()
            .find(|cert| url.scheme() == "https" && cert.target.matches(url));
        let pac = if let Proxy::Pac(source) = &self.network.proxy {
            Some(
                self.pac
                    .load(source, self.network.ca_bundle.as_deref())
                    .await?,
            )
        } else {
            None
        };
        if cert.is_none() && pac.is_none() {
            return Ok(self.inner.clone());
        }
        let cert = cert.cloned();
        let mut network = self.network.clone();
        let url = url.clone();
        let jar = self.jar.clone();
        tokio::task::spawn_blocking(move || {
            if let Some(script) = pac {
                Arc::make_mut(&mut network).proxy = crate::pac::route(&script, &url)?;
            }
            network.build(jar, cert.as_ref().map(|cert| (&url, cert)))
        })
        .await
        .map_err(|_| Invalid("Could not prepare the network route"))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            for bypass in [false, true] {
                assert_eq!(
                    HostRule::parse(pattern, bypass)
                        .unwrap()
                        .matches(&Url::parse(url).unwrap()),
                    expected
                );
            }
        }
        assert!(HostRule::parse("*", true)
            .unwrap()
            .matches(&Url::parse("http://localhost").unwrap()));
        assert!(HostRule::parse("*", false).is_err());
        assert!(HostRule::parse("example.org/path", false).is_err());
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
