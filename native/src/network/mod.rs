//! Shared by single requests and the collection runner. Settings live beside
//! native preferences. A local collection entry overrides the file until reset.
#[cfg(test)]
mod b5_qa_tests;
#[cfg(test)]
mod b9_tests;
mod editor;
pub mod system_proxy;
#[cfg(test)]
mod tests;
pub use editor::{AppDefaults, Editor, Part, PAC_REFETCH};

use crate::workspace::Preferences;
use anyhow::{bail, ensure, Context, Result};
use bruno_http::{Client, ClientCertificate, HttpVersion, IdentityFiles, Network, Proxy};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

type Dotenv = BTreeMap<String, String>;

/// One cookie session per engine: the client for the effective network
/// settings and its variants for other HTTP versions, which share the
/// cookie jar. Everything is replaced when the settings change.
pub struct Session {
    base: Client,
    versions: Vec<Client>,
    warnings: Vec<String>,
}

impl Session {
    /// The session's client, for its cookie jar (shared by every version).
    pub fn cookie_client(&self) -> Client {
        self.base.clone()
    }

    /// Bruno's "Refetch": forget the downloaded PAC script, so the next
    /// request reads it again. False while a download holds the cache.
    pub fn clear_pac(&self) -> bool {
        self.base.clear_pac_cache()
    }

    /// Whether the session keeps a downloaded PAC script.
    #[cfg(test)]
    pub fn pac_cached(&self) -> bool {
        self.base.pac_cached()
    }

    /// A session around `client` (tests).
    #[cfg(test)]
    pub fn with_client(client: Client) -> Self {
        Self {
            base: client,
            versions: Vec::new(),
            warnings: Vec::new(),
        }
    }

    pub fn new() -> Result<Self> {
        Ok(Self {
            base: Client::try_new()?,
            versions: Vec::new(),
            warnings: Vec::new(),
        })
    }
}

/// Called on the engine's blocking worker. Returns the session's client for
/// `version` (built once per version) and the settings that were skipped.
pub fn client(
    cache: &Mutex<Session>,
    root: Option<&Path>,
    dotenv: &Dotenv,
    version: Option<HttpVersion>,
) -> Result<(Client, Vec<String>)> {
    let settings = Settings::read(&settings_path()?)?;
    let (network, warnings) = settings.resolve_with_warnings(root, dotenv)?;
    let mut session = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if session.base.network() != &network {
        // New settings keep the session's cookies.
        *session = Session {
            base: session.base.rebuild(network)?,
            versions: Vec::new(),
            warnings,
        };
    }
    let client = match version {
        None => session.base.clone(),
        Some(version) if session.base.network().http_version == version => session.base.clone(),
        Some(version) => {
            if let Some(found) = session
                .versions
                .iter()
                .find(|c| c.network().http_version == version)
            {
                found.clone()
            } else {
                let built = session.base.with_http_version(version)?;
                session.versions.push(built.clone());
                built
            }
        }
    };
    Ok((client, session.warnings.clone()))
}

/// Snapshot before running collection scripts, just like the HTTP engine.
pub fn interactive(root: Option<&Path>, dotenv: &Dotenv) -> Result<Client> {
    let settings = Settings::read(&settings_path()?)?;
    Ok(Client::with_network(settings.resolve(root, dotenv)?)?)
}

/// Whether this device overrides the collection's network settings.
pub fn has_local_override(root: &Path) -> bool {
    settings_path()
        .and_then(|path| Settings::read(&path))
        .is_ok_and(|settings| settings.collections.contains_key(root))
}

/// A `{{process.env.NAME}}` reference, the only form network secrets take.
pub fn is_dotenv_reference(value: &str) -> bool {
    reference(value).is_some()
}

fn settings_path() -> Result<PathBuf> {
    Ok(Preferences::path()
        .context("No configuration folder")?
        .with_file_name("network.json"))
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    proxy: ProxySettings,
    request: RequestSettings,
    collections: BTreeMap<PathBuf, Collection>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RequestSettings {
    client_certificates: Certificates,
    custom_ca_certificate: Ca,
    #[serde(flatten)]
    general: RequestPrefs,
}

/// Preferences > General > "Use Custom CA Certificate" and its file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Ca {
    pub enabled: bool,
    pub file_path: Option<String>,
}

impl Ca {
    /// The CA bundle requests trust: none until a file is chosen.
    fn bundle(&self) -> Option<PathBuf> {
        self.file_path
            .as_deref()
            .filter(|path| self.enabled && !path.is_empty())
            .map(PathBuf::from)
    }
}

/// Bruno's `request` preferences that Preferences > General edits, kept
/// under the same keys and with the same defaults.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RequestPrefs {
    pub ssl_verification: bool,
    /// `auto`, `http1` or `http2`.
    pub http_version: String,
    pub keep_default_ca_certificates: Toggle,
    pub store_cookies: bool,
    pub send_cookies: bool,
    /// Milliseconds; 0 waits for ever.
    #[serde(deserialize_with = "read_timeout")]
    pub timeout: u64,
    pub oauth2: OAuth2Prefs,
}

impl Default for RequestPrefs {
    fn default() -> Self {
        Self {
            ssl_verification: true,
            http_version: "http1".into(),
            keep_default_ca_certificates: Toggle { enabled: true },
            store_cookies: true,
            send_cookies: true,
            timeout: 0,
            oauth2: OAuth2Prefs::default(),
        }
    }
}

impl RequestPrefs {
    /// The app's HTTP version; an unknown value is HTTP/1.1, as Bruno's
    /// `getHttpVersion` reads it.
    pub fn version(&self) -> HttpVersion {
        match self.http_version.as_str() {
            "auto" => HttpVersion::Auto,
            "http2" => HttpVersion::Http2,
            _ => HttpVersion::Http1,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Toggle {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OAuth2Prefs {
    pub use_system_browser: bool,
}

/// A timeout stored as a number or a numeric string; anything else, or a
/// negative number, waits for ever.
fn read_timeout<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n
            .as_u64()
            .or_else(|| n.as_f64().filter(|f| *f > 0.).map(|f| f as u64))
            .unwrap_or(0),
        Value::String(text) => text.trim().parse::<f64>().map_or(0, |f| f.max(0.) as u64),
        _ => 0,
    })
}

/// The General preferences as last read or saved, for the UI thread and
/// inheriting requests, so neither reads the file each time.
static GENERAL: Mutex<Option<(RequestPrefs, Ca)>> = Mutex::new(None);

/// Preferences > General's request settings and custom CA.
pub fn general() -> (RequestPrefs, Ca) {
    let mut cached = GENERAL.lock().unwrap_or_else(|e| e.into_inner());
    cached
        .get_or_insert_with(|| {
            let settings = settings_path()
                .and_then(|path| Settings::read(&path))
                .unwrap_or_default();
            (
                settings.request.general,
                settings.request.custom_ca_certificate,
            )
        })
        .clone()
}

/// Writes Preferences > General's request settings and custom CA, keeping
/// every other network setting as it is.
pub fn save_general(request: &RequestPrefs, ca: &Ca) -> Result<()> {
    // As every other save: a relative CA bundle would depend on the
    // working folder.
    if let Some(bundle) = ca.bundle() {
        ensure!(
            bundle.is_absolute(),
            "Select an absolute path for the CA bundle"
        );
    }
    let path = settings_path()?;
    let mut settings = Settings::read(&path)?;
    settings.request.general = request.clone();
    settings.request.custom_ca_certificate = ca.clone();
    settings.write(&path)?;
    *GENERAL.lock().unwrap_or_else(|e| e.into_inner()) = Some((request.clone(), ca.clone()));
    Ok(())
}

/// The timeout an inheriting request uses: Preferences > General.
pub fn inherited_timeout_ms() -> u64 {
    general().0.timeout
}

/// The HTTP version an inheriting collection uses: Preferences > General.
pub fn inherited_http_version() -> HttpVersion {
    general().0.version()
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Collection {
    proxy: ProxySettings,
    client_certificates: Certificates,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct ProxySettings {
    disabled: bool,
    inherit: bool,
    source: String,
    pac: Pac,
    config: Endpoint,
}

#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Pac {
    source: String,
}

impl Default for ProxySettings {
    fn default() -> Self {
        Self {
            disabled: false,
            inherit: true,
            source: "inherit".into(),
            pac: Pac::default(),
            config: Endpoint::default(),
        }
    }
}

#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
struct Endpoint {
    protocol: String,
    hostname: String,
    #[serde(deserialize_with = "read_port")]
    port: String,
    auth: Auth,
    bypass_proxy: String,
}

fn read_port<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    match Value::deserialize(d)? {
        Value::Null => Ok(String::new()),
        Value::String(text) => Ok(text),
        Value::Number(n) => Ok(n.to_string()),
        _ => Err(serde::de::Error::custom("Invalid proxy port")),
    }
}

#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Auth {
    disabled: bool,
    username: String,
    #[serde(deserialize_with = "read_reference")]
    password: String,
}

#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Certificates {
    certs: Vec<Certificate>,
}

#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
struct Certificate {
    disabled: bool,
    domain: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(alias = "certificateFilePath")]
    cert_file_path: String,
    #[serde(alias = "privateKeyFilePath")]
    key_file_path: String,
    #[serde(alias = "pkcs12FilePath")]
    pfx_file_path: String,
    #[serde(deserialize_with = "read_reference")]
    passphrase: String,
}

// Never echo existing literal secrets in the editor, errors, or a saved copy.
fn read_reference<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let value = Option::<String>::deserialize(d)?.unwrap_or_default();
    if value.is_empty() || reference(&value).is_some() {
        Ok(value)
    } else {
        Ok("<replace with a dotenv reference>".into())
    }
}

fn reference(value: &str) -> Option<&str> {
    let name = value.strip_prefix("{{")?.strip_suffix("}}")?.trim();
    let key = name.strip_prefix("process.env.")?;
    (!key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)))
    .then_some(name)
}

fn secret(text: &str, dotenv: &Dotenv) -> Result<String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let name =
        reference(text).context("Use a dotenv reference for each password and passphrase")?;
    dotenv
        .get(name)
        .cloned()
        .context("Network credential missing from the selected dotenv")
}

impl Collection {
    fn read(root: &Path) -> Result<Self> {
        let mut config = Value::Null;
        for filename in ["bruno.json", "opencollection.yml", "opencollection.yaml"] {
            let path = root.join(filename);
            if !path.try_exists()? {
                continue;
            }
            let file = fs::File::open(path)?;
            config = if filename == "bruno.json" {
                serde_json::from_reader(file).context("Invalid bruno.json")?
            } else {
                let mut doc: Value = serde_yaml_ng::from_reader(file)
                    .map_err(|_| anyhow::anyhow!("Invalid OpenCollection settings"))?;
                doc.get_mut("config").map(Value::take).unwrap_or_default()
            };
            break;
        }
        if config.is_null() {
            return Ok(Self::default());
        }
        if config["clientCertificates"].is_array() {
            config["clientCertificates"] =
                serde_json::json!({"certs": config["clientCertificates"].take()});
        }
        if !config["proxy"]["enabled"].is_null() {
            // Legacy Bruno used a flat object and enabled = true / false / "global".
            let mut proxy = config["proxy"].take();
            let enabled = proxy["enabled"].take();
            if let Some(auth) = proxy["auth"]["enabled"].as_bool() {
                proxy["auth"]["disabled"] = (!auth).into();
            }
            config["proxy"] = serde_json::json!({
                "inherit": enabled == "global", "disabled": enabled == false, "config": proxy
            });
        }
        serde_json::from_value(config)
            .map_err(|_| anyhow::anyhow!("Invalid collection network settings"))
    }
}

impl Endpoint {
    fn build(&self, dotenv: &Dotenv) -> Result<Proxy> {
        let expand = |text: &str| bruno_http::interpolate(text, dotenv);
        let port = if self.port.is_empty() {
            None
        } else {
            Some(
                expand(&self.port)
                    .parse::<u16>()
                    .context("Invalid proxy port")?,
            )
        };
        let username = expand(&self.auth.username);
        let password;
        let auth = if self.auth.disabled
            || (self.auth.username.is_empty() && self.auth.password.is_empty())
        {
            None
        } else {
            ensure!(!username.contains("{{"), "Missing proxy username variable");
            password = secret(&self.auth.password, dotenv)?;
            Some((username.as_str(), password.as_str()))
        };
        let protocol = if self.protocol.is_empty() {
            "http"
        } else {
            &self.protocol
        };
        Ok(Proxy::manual(
            protocol,
            &expand(&self.hostname),
            port,
            auth,
            &expand(&self.bypass_proxy),
        )?)
    }
}

impl Certificate {
    fn resolve(
        &self,
        root: Option<&Path>,
        local: bool,
        dotenv: &Dotenv,
    ) -> Result<ClientCertificate> {
        let path = |text: &str| -> Option<PathBuf> {
            if text.is_empty() {
                return None;
            }
            let mut file = PathBuf::from(bruno_http::interpolate(text, dotenv));
            if file.is_relative() {
                file = root?.join(file);
            }
            if local {
                return Some(file);
            }
            // A checked-out collection must not select a key outside its tree.
            let file = bruno_files::paths::canonical(&file).ok()?;
            let root = bruno_files::paths::canonical(root?).ok()?;
            bruno_files::paths::within(&file, &root).then_some(file)
        };
        let files = match self.kind.as_str() {
            "cert" | "pem" | "" => path(&self.cert_file_path)
                .zip(path(&self.key_file_path))
                .map(|(certificate, key)| IdentityFiles::Pem { certificate, key }),
            "pfx" | "pkcs12" => path(&self.pfx_file_path).map(IdentityFiles::Pkcs12),
            _ => Some(IdentityFiles::Unavailable(
                "Unsupported client certificate format",
            )),
        };
        let mut files = files.unwrap_or(IdentityFiles::Unavailable(
            "Missing certificate file or path outside collection. Use a local override for external keys"));
        let passphrase = secret(&self.passphrase, dotenv).unwrap_or_else(|_| {
            files = IdentityFiles::Unavailable(
                "Set the certificate passphrase via the selected dotenv",
            );
            String::new()
        });
        let domain = bruno_http::interpolate(&self.domain, dotenv);
        Ok(ClientCertificate::new(&domain, files, passphrase)?)
    }
}

impl Settings {
    fn read(path: &Path) -> Result<Self> {
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        serde_json::from_reader(fs::File::open(path)?)
            .map_err(|_| anyhow::anyhow!("Invalid local network settings"))
    }

    fn save(&self, path: &Path) -> Result<()> {
        if let Some(bundle) = self.request.custom_ca_certificate.bundle() {
            ensure!(
                bundle.is_absolute(),
                "Select an absolute path for the CA bundle"
            );
        }
        for (global, proxy, certificates) in
            std::iter::once((true, &self.proxy, &self.request.client_certificates)).chain(
                self.collections
                    .values()
                    .map(|c| (false, &c.proxy, &c.client_certificates)),
            )
        {
            for value in std::iter::once(&proxy.config.auth.password)
                .chain(certificates.certs.iter().map(|cert| &cert.passphrase))
            {
                ensure!(value.is_empty() || reference(value).is_some(),
                    "Passwords and passphrases must use references like {{{{process.env.PASSWORD}}}}");
            }
            ensure!(
                !proxy.config.hostname.contains('@'),
                "Enter a hostname without credentials"
            );
            if global && !proxy.disabled && proxy.source == "pac" {
                Proxy::pac(&proxy.pac.source)?;
            }
            let manual = if global {
                proxy.source == "manual"
            } else {
                !proxy.inherit
            };
            if manual && !proxy.disabled {
                let mut endpoint = proxy.config.clone();
                endpoint.auth.password.clear();
                if ![
                    &endpoint.hostname,
                    &endpoint.port,
                    &endpoint.bypass_proxy,
                    &endpoint.auth.username,
                ]
                .iter()
                .any(|s| s.contains("{{"))
                {
                    endpoint.build(&Dotenv::new())?;
                }
            }
            for cert in certificates.certs.iter().filter(|cert| !cert.disabled) {
                if !cert.domain.contains("{{") {
                    ClientCertificate::validate_domain(&cert.domain)?;
                }
                let paths = if matches!(cert.kind.as_str(), "pfx" | "pkcs12") {
                    vec![&cert.pfx_file_path]
                } else {
                    vec![&cert.cert_file_path, &cert.key_file_path]
                };
                for file in paths {
                    ensure!(
                        !file.is_empty(),
                        "Select the required client certificate files"
                    );
                    ensure!(
                        !global || file.contains("{{") || Path::new(file).is_absolute(),
                        "Select absolute paths for app certificates"
                    );
                }
            }
        }
        self.write(path)?;
        *GENERAL.lock().unwrap_or_else(|e| e.into_inner()) = Some((
            self.request.general.clone(),
            self.request.custom_ca_certificate.clone(),
        ));
        Ok(())
    }

    fn write(&self, path: &Path) -> Result<()> {
        let dir = path.parent().context("Missing preferences directory")?;
        fs::create_dir_all(dir)?;
        bruno_files::atomic::replace(
            path,
            &serde_json::to_vec_pretty(self)?,
            bruno_files::atomic::Access::Private,
        )?;
        Ok(())
    }

    fn resolve(&self, root: Option<&Path>, dotenv: &Dotenv) -> Result<Network> {
        Ok(self.resolve_with_warnings(root, dotenv)?.0)
    }

    /// The network settings, and a note for each client certificate that
    /// was skipped because Bruno Native cannot use its domain. Like Bruno,
    /// one unusable certificate never fails every request.
    fn resolve_with_warnings(
        &self,
        root: Option<&Path>,
        dotenv: &Dotenv,
    ) -> Result<(Network, Vec<String>)> {
        let local = root.and_then(|root| self.collections.get(root));
        let file;
        let collection = if let Some(settings) = local {
            settings
        } else {
            file = root.map(Collection::read).transpose()?.unwrap_or_default();
            &file
        };
        // Bruno's reasons for "Proxy mode: off" (cert-utils.js).
        let mut proxy_off_reason = None;
        let proxy = if collection.proxy.disabled {
            proxy_off_reason = Some("Collection-level proxy is disabled");
            Proxy::Direct
        } else if !collection.proxy.inherit {
            collection.proxy.config.build(dotenv)?
        } else if self.proxy.disabled {
            proxy_off_reason = Some("App-level proxy is disabled");
            Proxy::Direct
        } else {
            match self.proxy.source.as_str() {
                "manual" => self.proxy.config.build(dotenv)?,
                "pac" => Proxy::pac(&self.proxy.pac.source)?,
                "inherit" => Proxy::System,
                _ => bail!("Unsupported global proxy source"),
            }
        };
        let ca_bundle = self.request.custom_ca_certificate.bundle();
        if let Some(path) = &ca_bundle {
            ensure!(
                path.is_absolute(),
                "Select an absolute path for the CA bundle"
            );
        }
        let general = &self.request.general;
        let mut certificates = Vec::new();
        let mut warnings = Vec::new();
        let collection_certs = collection
            .client_certificates
            .certs
            .iter()
            .filter(|c| !c.disabled)
            .map(|cert| (cert, root, local.is_some()));
        let app_certs = self
            .request
            .client_certificates
            .certs
            .iter()
            .filter(|c| !c.disabled)
            .map(|cert| (cert, None, true));
        for (cert, root, local) in collection_certs.chain(app_certs) {
            match cert.resolve(root, local, dotenv) {
                Ok(cert) => certificates.push(cert),
                Err(error) => warnings.push(format!(
                    "Client certificate for {} skipped: {error}",
                    cert.domain
                )),
            }
        }
        Ok((
            Network {
                proxy,
                ca_bundle,
                certificates,
                proxy_off_reason,
                http_version: general.version(),
                tls: bruno_http::TlsPolicy {
                    verify: general.ssl_verification,
                    builtin_roots: general.keep_default_ca_certificates.enabled,
                },
                cookies: bruno_http::CookiePolicy {
                    store: general.store_cookies,
                    send: general.send_cookies,
                },
            },
            warnings,
        ))
    }
}
