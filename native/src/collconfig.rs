//! The collection settings that Bruno keeps in bruno.json, or in the
//! `config`, `request.settings`, `info` and `extensions.bruno` nodes of
//! opencollection.yml: version, presets, proxy, client certificates,
//! protobuf files and HTTP versions. Saving rewrites only the settings that changed and keeps
//! every other key, comment and line of the file.
use anyhow::{bail, Context, Result};
use serde_json::{json, Map, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Bruno's request types for presets, in the order of its segmented control.
pub const REQUEST_TYPES: [(&str, &str); 4] = [
    ("http", "HTTP"),
    ("graphql", "GraphQL"),
    ("grpc", "gRPC"),
    ("ws", "WebSocket"),
];

/// Collection HTTP version choices. An empty id is Inherit.
pub const HTTP_VERSIONS: [(&str, &str); 3] =
    [("auto", "Auto"), ("http1", "HTTP/1.1"), ("http2", "HTTP/2")];

pub const PROXY_PROTOCOLS: [(&str, &str); 4] = [
    ("http", "HTTP"),
    ("https", "HTTPS"),
    ("socks4", "SOCKS4"),
    ("socks5", "SOCKS5"),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Presets {
    pub request_type: String,
    pub request_url: String,
    /// An environment name, or empty for None.
    pub default_environment: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProxyMode {
    #[default]
    Inherit,
    Custom,
    Off,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Proxy {
    pub mode: ProxyMode,
    pub protocol: String,
    pub hostname: String,
    pub port: String,
    pub auth_enabled: bool,
    pub username: String,
    pub password: String,
    pub bypass: String,
}

impl Default for Proxy {
    fn default() -> Self {
        Self {
            mode: ProxyMode::Inherit,
            protocol: "http".into(),
            hostname: String::new(),
            port: String::new(),
            auth_enabled: true,
            username: String::new(),
            password: String::new(),
            bypass: String::new(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Cert {
    pub domain: String,
    /// True for a PFX (PKCS#12) file, false for a certificate and key.
    pub pfx: bool,
    pub cert_file: String,
    pub key_file: String,
    pub pfx_file: String,
    pub passphrase: String,
    pub enabled: bool,
}

impl Default for Cert {
    fn default() -> Self {
        Self {
            domain: String::new(),
            pfx: false,
            cert_file: String::new(),
            key_file: String::new(),
            pfx_file: String::new(),
            passphrase: String::new(),
            enabled: true,
        }
    }
}

/// Debug output never shows a password or passphrase, only whether one
/// is set and whether it is a dotenv reference.
fn redacted(secret: &str) -> &'static str {
    if secret.is_empty() {
        ""
    } else if crate::network::is_dotenv_reference(secret) {
        "<dotenv reference>"
    } else {
        "<redacted>"
    }
}

impl std::fmt::Debug for Proxy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Proxy")
            .field("mode", &self.mode)
            .field("protocol", &self.protocol)
            .field("hostname", &self.hostname)
            .field("port", &self.port)
            .field("auth_enabled", &self.auth_enabled)
            .field("username", &self.username)
            .field("password", &redacted(&self.password))
            .field("bypass", &self.bypass)
            .finish()
    }
}

impl std::fmt::Debug for Cert {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cert")
            .field("domain", &self.domain)
            .field("pfx", &self.pfx)
            .field("cert_file", &self.cert_file)
            .field("key_file", &self.key_file)
            .field("pfx_file", &self.pfx_file)
            .field("passphrase", &redacted(&self.passphrase))
            .field("enabled", &self.enabled)
            .finish()
    }
}

/// An import directory for proto files, relative to the collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportPath {
    pub path: String,
    pub enabled: bool,
}

/// Bruno's collection Protobuf settings: `.proto` files that gRPC requests
/// pick from, and the directories their imports resolve against.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Protobuf {
    /// Paths relative to the collection, with forward slashes.
    pub proto_files: Vec<String>,
    pub import_paths: Vec<ImportPath>,
}

impl Protobuf {
    /// Add a proto file by its stored path; a path already listed is not
    /// added twice. Returns whether it was added.
    pub fn add_proto_file(&mut self, path: String) -> bool {
        if self.proto_files.contains(&path) {
            return false;
        }
        self.proto_files.push(path);
        true
    }

    /// Add an enabled import path; a listed path is refused, as in Bruno.
    pub fn add_import_path(&mut self, path: String) -> bool {
        if self.import_paths.iter().any(|p| p.path == path) {
            return false;
        }
        self.import_paths.push(ImportPath {
            path,
            enabled: true,
        });
        true
    }

    /// The enabled import directories, resolved against the collection.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn include_dirs(&self, root: &Path) -> Vec<PathBuf> {
        self.import_paths
            .iter()
            .filter(|p| p.enabled)
            .map(|p| root.join(&p.path))
            .collect()
    }
}

/// Whether a stored proto file path names a file, as Bruno checks on load.
pub fn proto_file_exists(root: &Path, path: &str) -> bool {
    // A UNC or device path is never touched (on Windows that alone would
    // reach out to the network).
    !unc_like(path) && root.join(path).is_file()
}

/// Whether a stored import path names a directory.
pub fn import_path_exists(root: &Path, path: &str) -> bool {
    !unc_like(path) && root.join(path).is_dir()
}

fn unc_like(path: &str) -> bool {
    let p = path.trim();
    p.starts_with("\\\\") || p.starts_with("//")
}

/// The file or directory name Bruno shows for a stored path: the last part
/// of the path resolved against the collection.
pub fn resolved_name(root: &Path, path: &str) -> String {
    let mut parts: Vec<std::ffi::OsString> = Vec::new();
    for part in root.join(path).components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                parts.pop();
            }
            other => parts.push(other.as_os_str().to_owned()),
        }
    }
    parts
        .last()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// The collection's own version (bru `collectionVersion`, yml `info.version`).
    pub version: String,
    /// Folders the collection hides (bru `ignore`, yml
    /// `extensions.bruno.ignore`), relative posix paths (B19).
    pub ignore: Vec<String>,
    pub presets: Presets,
    pub proxy: Proxy,
    pub certs: Vec<Cert>,
    /// `requestSettings.http.httpVersion`; empty means Inherit.
    pub http_version: String,
    /// `requestSettings.graphql.httpVersion`; empty means Inherit.
    pub graphql_version: String,
    pub protobuf: Protobuf,
}

/// Which Settings sections are set, for the tab's and the sections' dots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Indicators {
    pub presets: bool,
    pub proxy: bool,
    pub certs: bool,
    pub http: bool,
    pub graphql: bool,
}

impl Indicators {
    pub fn any(self) -> bool {
        self.presets || self.proxy || self.certs || self.http || self.graphql
    }
}

impl Config {
    pub fn indicators(&self) -> Indicators {
        Indicators {
            presets: (!self.presets.request_type.is_empty() && self.presets.request_type != "http")
                || !self.presets.request_url.is_empty(),
            proxy: !self.proxy.hostname.is_empty(),
            certs: !self.certs.is_empty(),
            http: !self.http_version.is_empty(),
            graphql: !self.graphql_version.is_empty(),
        }
    }

    /// The HTTP version an HTTP or GraphQL request of this collection uses
    /// (Bruno's resolveHttpVersion). Inherit and unknown values take the
    /// app preference, which Bruno Native does not have yet, so they get
    /// its default: HTTP/1.1.
    pub fn version_for(&self, graphql: bool) -> bruno_http::HttpVersion {
        let id = if graphql {
            &self.graphql_version
        } else {
            &self.http_version
        };
        match id.as_str() {
            "auto" => bruno_http::HttpVersion::Auto,
            "http2" => bruno_http::HttpVersion::Http2,
            _ => crate::network::inherited_http_version(),
        }
    }
}

/// The Settings tab's sections, in sidebar order.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum SettingsSection {
    #[default]
    Presets,
    Proxy,
    ClientCert,
    Http,
    Graphql,
}

/// Keys that move focus through the Settings sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    Up,
    Down,
    Home,
    End,
}

/// The sidebar groups with their sections and labels.
pub const SETTINGS_GROUPS: [(&str, &[(SettingsSection, &str)]); 2] = [
    (
        "General",
        &[
            (SettingsSection::Presets, "Presets"),
            (SettingsSection::Proxy, "Proxy"),
            (SettingsSection::ClientCert, "Client certificates"),
        ],
    ),
    (
        "Protocols",
        &[
            (SettingsSection::Http, "HTTP"),
            (SettingsSection::Graphql, "GraphQL"),
        ],
    ),
];

impl SettingsSection {
    pub const ALL: [Self; 5] = [
        Self::Presets,
        Self::Proxy,
        Self::ClientCert,
        Self::Http,
        Self::Graphql,
    ];

    /// Bruno's sidebar keys: arrows wrap across groups, Home and End jump.
    pub fn step(self, nav: Nav) -> Self {
        let n = Self::ALL.len();
        let i = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        Self::ALL[match nav {
            Nav::Down => (i + 1) % n,
            Nav::Up => (i + n - 1) % n,
            Nav::Home => 0,
            Nav::End => n - 1,
        }]
    }

    pub fn set(self, flags: Indicators) -> bool {
        match self {
            Self::Presets => flags.presets,
            Self::Proxy => flags.proxy,
            Self::ClientCert => flags.certs,
            Self::Http => flags.http,
            Self::Graphql => flags.graphql,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Json,
    Yaml,
}

/// A collection's settings file, read once and written back in place.
pub struct ConfigFile {
    path: PathBuf,
    format: Format,
    source: Option<String>,
    original: Config,
    pub config: Config,
}

fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

/// The settings file of a collection: opencollection.yml(.yaml) or bruno.json.
fn locate(root: &Path) -> (PathBuf, Format) {
    for name in ["opencollection.yml", "opencollection.yaml"] {
        let path = root.join(name);
        if path.is_file() {
            return (path, Format::Yaml);
        }
    }
    (root.join("bruno.json"), Format::Json)
}

/// Bruno's `renderer:ignore-folder`: add `folder` (relative to the
/// collection, posix separators) to the collection's ignore list, once.
/// Returns the list as written.
pub fn ignore_folder(root: &Path, folder: &Path) -> Result<Vec<String>> {
    let relative = relative_posix(root, folder).context("The folder is outside the collection")?;
    if relative.is_empty() {
        bail!("The collection itself cannot be ignored");
    }
    let mut file = ConfigFile::open(root)?;
    if !file.config.ignore.contains(&relative) {
        file.config.ignore.push(relative);
        file.save()?;
    }
    Ok(file.config.ignore.clone())
}

/// `path` relative to the collection at `root`, with posix separators
/// (the form of the ignore list's entries). `None` outside the collection.
pub fn relative_posix(root: &Path, path: &Path) -> Option<String> {
    Some(
        path.strip_prefix(root)
            .ok()?
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

/// The collection's ignore list; empty when its config can't be read.
pub fn ignore_list(root: &Path) -> Vec<String> {
    read(root).map(|config| config.ignore).unwrap_or_default()
}

/// Whether `path`, inside the collection at `root`, is hidden by `ignore`.
pub fn is_ignored_path(root: &Path, ignore: &[String], path: &Path) -> bool {
    !ignore.is_empty()
        && relative_posix(root, path).is_some_and(|relative| is_ignored(ignore, &relative))
}

/// Whether `relative` (posix, from the collection) is hidden by one of the
/// collection's ignore entries, as Bruno's watcher matches them: the entry
/// itself or anything below it.
pub fn is_ignored(ignore: &[String], relative: &str) -> bool {
    ignore.iter().any(|pattern| {
        let pattern = pattern.replace('\\', "/");
        !pattern.is_empty()
            && (relative == pattern
                || relative
                    .strip_prefix(pattern.as_str())
                    .is_some_and(|rest| rest.starts_with('/')))
    })
}

/// Read the settings of the collection at `root`. A missing bruno.json reads
/// as defaults and is created on the first save.
pub fn read(root: &Path) -> Result<Config> {
    Ok(ConfigFile::open(root)?.config)
}

impl ConfigFile {
    pub fn open(root: &Path) -> Result<Self> {
        let (path, format) = locate(root);
        let source = match fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e).with_context(|| format!("Could not read {}", path.display())),
        };
        let config = match &source {
            Some(text) => parse(text, format)?,
            None => Config::default(),
        };
        Ok(Self {
            path,
            format,
            source,
            original: config.clone(),
            config,
        })
    }

    pub fn is_dirty(&self) -> bool {
        self.original != self.config
    }

    pub fn file_name(&self) -> &str {
        match self.format {
            Format::Json => "bruno.json",
            Format::Yaml => self
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("opencollection.yml"),
        }
    }

    /// The key a version change updates, as Bruno's dialog names it.
    pub fn version_key(&self) -> &str {
        match self.format {
            Format::Json => "collectionVersion",
            Format::Yaml => "info.version",
        }
    }

    pub fn discard(&mut self) {
        self.config = self.original.clone();
    }

    pub fn save(&mut self) -> Result<()> {
        if !self.is_dirty() {
            return Ok(());
        }
        if self.config.proxy != self.original.proxy {
            self.config.proxy.port = canonical_port(&self.config.proxy.port);
        }
        let output = render(
            self.source.as_deref(),
            self.format,
            &self.original,
            &self.config,
        )?;
        if parse(&output, self.format)? != self.config {
            bail!("The settings would change on reload");
        }
        bruno_files::write_checked(&self.path, self.source.as_deref(), &output).map_err(
            |error| match error {
                bruno_files::Error::Stale => anyhow::anyhow!(
                    "{} changed on disk. Reload and try again.",
                    self.file_name()
                ),
                other => anyhow::Error::new(other)
                    .context(format!("Could not save {}", self.file_name())),
            },
        )?;
        self.source = Some(output);
        self.original = self.config.clone();
        Ok(())
    }
}

fn parse(source: &str, format: Format) -> Result<Config> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    match format {
        Format::Json => {
            let value: Value = serde_json::from_str(source).context("Invalid bruno.json")?;
            if !value.is_object() {
                bail!("bruno.json is not a JSON object");
            }
            Ok(from_json(&value))
        }
        Format::Yaml => {
            let value: Value = serde_yaml_ng::from_str(source)
                .map_err(|e| anyhow::anyhow!("Invalid OpenCollection file: {e}"))?;
            Ok(from_yaml(&value))
        }
    }
}

fn proxy_from(value: &Value) -> Proxy {
    let mut proxy = Proxy::default();
    if !value.is_object() {
        return proxy;
    }
    // Bruno's legacy flat proxy: enabled = true / false / "global".
    let (config, mode) = if !value["enabled"].is_null() {
        let mode = match &value["enabled"] {
            Value::Bool(true) => ProxyMode::Custom,
            Value::Bool(false) => ProxyMode::Off,
            _ => ProxyMode::Inherit,
        };
        (value, mode)
    } else {
        let mode = if value["disabled"] == true {
            ProxyMode::Off
        } else if value["inherit"] == false {
            ProxyMode::Custom
        } else {
            ProxyMode::Inherit
        };
        (&value["config"], mode)
    };
    proxy.mode = mode;
    if let Some(protocol) = config["protocol"].as_str().filter(|p| !p.is_empty()) {
        protocol.clone_into(&mut proxy.protocol);
    }
    proxy.hostname = text(&config["hostname"]);
    proxy.port = text(&config["port"]);
    let auth = &config["auth"];
    proxy.auth_enabled = if auth["enabled"].is_boolean() {
        auth["enabled"] == true
    } else {
        auth["disabled"] != true
    };
    proxy.username = text(&auth["username"]);
    proxy.password = text(&auth["password"]);
    proxy.bypass = text(&config["bypassProxy"]);
    proxy
}

fn from_json(value: &Value) -> Config {
    let presets = &value["presets"];
    let certs = value["clientCertificates"]["certs"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter(|row| row.is_object())
                .map(|row| Cert {
                    domain: text(&row["domain"]),
                    pfx: row["type"] == "pfx",
                    cert_file: text(&row["certFilePath"]),
                    key_file: text(&row["keyFilePath"]),
                    pfx_file: text(&row["pfxFilePath"]),
                    passphrase: text(&row["passphrase"]),
                    enabled: row["disabled"] != true,
                })
                .collect()
        })
        .unwrap_or_default();
    Config {
        version: text(&value["collectionVersion"]),
        ignore: strings(&value["ignore"]),
        presets: Presets {
            request_type: text(&presets["requestType"]),
            request_url: text(&presets["requestUrl"]),
            default_environment: text(&presets["defaultEnvironment"]),
        },
        proxy: proxy_from(&value["proxy"]),
        certs,
        http_version: text(&value["requestSettings"]["http"]["httpVersion"]),
        graphql_version: text(&value["requestSettings"]["graphql"]["httpVersion"]),
        // A bruno.json import path is used only with `enabled: true`.
        protobuf: protobuf_from(&value["protobuf"], |row| row["enabled"] == true),
    }
}

fn protobuf_from(value: &Value, enabled: fn(&Value) -> bool) -> Protobuf {
    let rows = |key: &str| {
        value[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|row| row["path"].is_string())
            .cloned()
            .collect::<Vec<_>>()
    };
    Protobuf {
        proto_files: rows("protoFiles")
            .iter()
            .map(|r| text(&r["path"]))
            .collect(),
        import_paths: rows("importPaths")
            .iter()
            .map(|r| ImportPath {
                path: text(&r["path"]),
                enabled: enabled(r),
            })
            .collect(),
    }
}

fn from_yaml(value: &Value) -> Config {
    let presets = &value["extensions"]["bruno"]["presets"];
    let certs = value["config"]["clientCertificates"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter(|row| row["type"] == "pem" || row["type"] == "pkcs12")
                .map(|row| Cert {
                    domain: text(&row["domain"]),
                    pfx: row["type"] == "pkcs12",
                    cert_file: text(&row["certificateFilePath"]),
                    key_file: text(&row["privateKeyFilePath"]),
                    pfx_file: text(&row["pkcs12FilePath"]),
                    passphrase: text(&row["passphrase"]),
                    enabled: row["disabled"] != true,
                })
                .collect()
        })
        .unwrap_or_default();
    let settings = &value["request"]["settings"];
    Config {
        version: text(&value["info"]["version"]),
        ignore: strings(&value["extensions"]["bruno"]["ignore"]),
        presets: Presets {
            request_type: text(&presets["request"]["type"]),
            request_url: text(&presets["request"]["url"]),
            default_environment: text(&presets["defaultEnvironment"]),
        },
        proxy: proxy_from(&value["config"]["proxy"]),
        certs,
        http_version: text(&settings["http"]["httpVersion"]),
        graphql_version: text(&settings["graphql"]["httpVersion"]),
        // OpenCollection marks a turned-off import path `disabled: true`.
        protobuf: protobuf_from(&value["config"]["protobuf"], |row| row["disabled"] != true),
    }
}

/// The strings of an array (other values skipped).
fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// An object member, created as an empty object when missing or not an object.
fn object<'a>(parent: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    let entry = parent.entry(key).or_insert_with(|| json!({}));
    if !entry.is_object() {
        *entry = json!({});
    }
    entry.as_object_mut().expect("object")
}

/// Set a key in place, so an existing key keeps its position.
fn set(map: &mut Map<String, Value>, key: &str, value: Value) {
    match map.get_mut(key) {
        Some(slot) => *slot = value,
        None => {
            map.insert(key.into(), value);
        }
    }
}

/// Bruno's port input stores `Number(value)`: "1e3" is saved as 1000.
fn port_value(port: &str) -> Value {
    match port.trim().parse::<f64>() {
        Ok(n) if n.is_finite() && n.fract() == 0. && (0. ..=u64::MAX as f64).contains(&n) => {
            (n as u64).into()
        }
        Ok(n) if n.is_finite() => {
            serde_json::Number::from_f64(n).map_or(port.into(), Value::Number)
        }
        _ => port.into(),
    }
}

/// The port as it reads back once saved.
fn canonical_port(port: &str) -> String {
    match port_value(port) {
        Value::Number(n) if !port.trim().is_empty() => n.to_string(),
        _ => port.to_owned(),
    }
}

/// Write the proxy in Bruno's current shape: inherit, config and an
/// optional disabled flag.
fn write_proxy(map: &mut Map<String, Value>, proxy: &Proxy, yaml: bool) {
    let legacy = map.get("enabled").is_some() || !map.get("config").is_some_and(Value::is_object);
    if legacy {
        map.clear();
    }
    set(map, "inherit", (proxy.mode == ProxyMode::Inherit).into());
    let config = object(map, "config");
    set(config, "protocol", proxy.protocol.clone().into());
    set(config, "hostname", proxy.hostname.clone().into());
    set(
        config,
        "port",
        if yaml {
            port_value(&proxy.port)
        } else if proxy.port.is_empty() {
            "".into()
        } else {
            port_value(&proxy.port)
        },
    );
    let auth = object(config, "auth");
    set(auth, "username", proxy.username.clone().into());
    set(auth, "password", proxy.password.clone().into());
    auth.remove("enabled");
    if proxy.auth_enabled {
        auth.remove("disabled");
    } else {
        set(auth, "disabled", true.into());
    }
    set(config, "bypassProxy", proxy.bypass.clone().into());
    if proxy.mode == ProxyMode::Off {
        set(map, "disabled", true.into());
    } else {
        map.remove("disabled");
    }
}

fn cert_json(cert: &Cert) -> Value {
    let mut row = Map::new();
    row.insert("domain".into(), cert.domain.clone().into());
    if cert.pfx {
        row.insert("type".into(), "pfx".into());
        row.insert("pfxFilePath".into(), cert.pfx_file.clone().into());
    } else {
        row.insert("type".into(), "cert".into());
        row.insert("certFilePath".into(), cert.cert_file.clone().into());
        row.insert("keyFilePath".into(), cert.key_file.clone().into());
    }
    row.insert("passphrase".into(), cert.passphrase.clone().into());
    if !cert.enabled {
        row.insert("disabled".into(), true.into());
    }
    Value::Object(row)
}

fn cert_yaml(cert: &Cert) -> Value {
    let mut row = Map::new();
    row.insert("domain".into(), cert.domain.clone().into());
    if cert.pfx {
        row.insert("type".into(), "pkcs12".into());
        row.insert("pkcs12FilePath".into(), cert.pfx_file.clone().into());
    } else {
        row.insert("type".into(), "pem".into());
        row.insert("certificateFilePath".into(), cert.cert_file.clone().into());
        row.insert("privateKeyFilePath".into(), cert.key_file.clone().into());
    }
    if !cert.passphrase.is_empty() {
        row.insert("passphrase".into(), cert.passphrase.clone().into());
    }
    if !cert.enabled {
        row.insert("disabled".into(), true.into());
    }
    Value::Object(row)
}

/// The certificate rows to write: an unchanged certificate keeps its
/// original object, so keys Bruno Native does not know survive.
fn cert_rows(
    existing: &[Value],
    old: &[Cert],
    new: &[Cert],
    build: fn(&Cert) -> Value,
) -> Vec<Value> {
    let mut originals: Vec<Option<(&Cert, &Value)>> = old
        .iter()
        .zip(existing.iter().filter(|row| row.is_object()))
        .map(Some)
        .collect();
    new.iter()
        .map(|cert| {
            originals
                .iter_mut()
                .find(|slot| slot.is_some_and(|(o, _)| o == cert))
                .and_then(Option::take)
                .map_or_else(|| build(cert), |(_, row)| row.clone())
        })
        .collect()
}

/// The proto file and import path rows to write. A row whose path is
/// unchanged keeps its original object, so unknown keys survive.
fn protobuf_rows(existing: &Value, new: &Protobuf, yaml: bool) -> (Vec<Value>, Vec<Value>) {
    fn originals(existing: &Value, key: &str) -> Vec<Option<Value>> {
        existing[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|row| row["path"].is_string())
            .cloned()
            .map(Some)
            .collect()
    }
    fn take(slots: &mut [Option<Value>], path: &str) -> Option<Map<String, Value>> {
        slots
            .iter_mut()
            .find(|slot| slot.as_ref().is_some_and(|row| row["path"] == path))
            .and_then(Option::take)
            .and_then(|row| match row {
                Value::Object(map) => Some(map),
                _ => None,
            })
    }
    let mut files = originals(existing, "protoFiles");
    let proto_files = new
        .proto_files
        .iter()
        .map(|path| {
            let mut row = take(&mut files, path).unwrap_or_else(|| {
                let mut row = Map::new();
                if yaml {
                    row.insert("type".into(), "file".into());
                }
                row.insert("path".into(), path.clone().into());
                if !yaml {
                    row.insert("type".into(), "file".into());
                }
                row
            });
            row.remove("exists");
            Value::Object(row)
        })
        .collect();
    let mut dirs = originals(existing, "importPaths");
    let import_paths = new
        .import_paths
        .iter()
        .map(|import| {
            let mut row = take(&mut dirs, &import.path).unwrap_or_else(|| {
                let mut row = Map::new();
                row.insert("path".into(), import.path.clone().into());
                row
            });
            row.remove("exists");
            if yaml {
                row.remove("enabled");
                if import.enabled {
                    row.remove("disabled");
                } else {
                    set(&mut row, "disabled", true.into());
                }
            } else {
                set(&mut row, "enabled", import.enabled.into());
            }
            Value::Object(row)
        })
        .collect();
    (proto_files, import_paths)
}

/// Remove the emptied objects along `path`, deepest first.
fn prune(map: &mut Map<String, Value>, path: &[&str]) {
    let Some((first, rest)) = path.split_first() else {
        return;
    };
    let Some(child) = map.get_mut(*first).and_then(Value::as_object_mut) else {
        return;
    };
    prune(child, rest);
    if child.is_empty() {
        map.remove(*first);
    }
}

fn set_version(map: &mut Map<String, Value>, slot: &str, version: &str) {
    if version.is_empty() {
        if let Some(slot) = map.get_mut(slot).and_then(Value::as_object_mut) {
            slot.remove("httpVersion");
        }
        prune(map, &[slot]);
    } else {
        set(object(map, slot), "httpVersion", version.into());
    }
}

fn render(source: Option<&str>, format: Format, old: &Config, new: &Config) -> Result<String> {
    match format {
        Format::Json => render_json(source, old, new),
        Format::Yaml => {
            let source = source.context("Missing OpenCollection file")?;
            render_yaml(source, old, new)
        }
    }
}

fn render_json(source: Option<&str>, old: &Config, new: &Config) -> Result<String> {
    let text = source.map(|s| s.strip_prefix('\u{feff}').unwrap_or(s));
    let mut value: Value = match text {
        Some(text) => serde_json::from_str(text).context("Invalid bruno.json")?,
        None => json!({ "version": "1" }),
    };
    let map = value
        .as_object_mut()
        .context("bruno.json is not a JSON object")?;
    if old.version != new.version {
        if new.version.is_empty() {
            map.remove("collectionVersion");
        } else {
            set(map, "collectionVersion", new.version.clone().into());
        }
    }
    if old.ignore != new.ignore {
        set(map, "ignore", new.ignore.clone().into());
    }
    if old.presets != new.presets {
        let presets = object(map, "presets");
        set(
            presets,
            "requestType",
            new.presets.request_type.clone().into(),
        );
        set(
            presets,
            "requestUrl",
            new.presets.request_url.clone().into(),
        );
        if new.presets.default_environment.is_empty() {
            presets.remove("defaultEnvironment");
        } else {
            set(
                presets,
                "defaultEnvironment",
                new.presets.default_environment.clone().into(),
            );
        }
    }
    if old.proxy != new.proxy {
        write_proxy(object(map, "proxy"), &new.proxy, false);
    }
    if old.certs != new.certs {
        let certificates = object(map, "clientCertificates");
        let existing = certificates
            .get("certs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let rows = cert_rows(&existing, &old.certs, &new.certs, cert_json);
        set(certificates, "enabled", true.into());
        set(certificates, "certs", rows.into());
    }
    if old.protobuf != new.protobuf {
        let existing = map.get("protobuf").cloned().unwrap_or_default();
        let (files, dirs) = protobuf_rows(&existing, &new.protobuf, false);
        let protobuf = object(map, "protobuf");
        set(protobuf, "protoFiles", files.into());
        set(protobuf, "importPaths", dirs.into());
    }
    if old.http_version != new.http_version || old.graphql_version != new.graphql_version {
        let settings = object(map, "requestSettings");
        set_version(settings, "http", &new.http_version);
        set_version(settings, "graphql", &new.graphql_version);
        prune(map, &["requestSettings"]);
    }
    let mut output = serde_json::to_string_pretty(&value)?;
    if source.is_none_or(|s| s.ends_with('\n')) {
        output.push('\n');
    }
    if source.is_some_and(|s| s.starts_with('\u{feff}')) {
        output.insert(0, '\u{feff}');
    }
    Ok(output)
}

/// A JSON value as YAML.
fn to_yaml(value: Value) -> serde_yaml_ng::Value {
    serde_yaml_ng::to_value(value).unwrap_or_default()
}

fn render_yaml(source: &str, old: &Config, new: &Config) -> Result<String> {
    use serde_yaml_ng::{Mapping, Value as Y};
    fn mapping<'a>(parent: &'a mut Y, key: &str) -> &'a mut Y {
        if !parent[key].is_mapping() {
            parent[key] = Y::Mapping(Mapping::new());
        }
        &mut parent[key]
    }
    fn remove(parent: &mut Y, key: &str) {
        if let Some(map) = parent.as_mapping_mut() {
            map.remove(key);
        }
    }
    fn empty(value: &Y) -> bool {
        value.as_mapping().is_some_and(Mapping::is_empty)
    }
    let output = bruno_files::patch_yaml(source, |doc| {
        if old.version != new.version {
            if new.version.is_empty() {
                remove(mapping(doc, "info"), "version");
            } else {
                mapping(doc, "info")["version"] = new.version.clone().into();
            }
        }
        if old.ignore != new.ignore {
            mapping(mapping(doc, "extensions"), "bruno")["ignore"] =
                to_yaml(Value::from(new.ignore.clone()));
        }
        if old.presets != new.presets {
            let presets = mapping(mapping(mapping(doc, "extensions"), "bruno"), "presets");
            let request = mapping(presets, "request");
            for (key, value) in [
                ("type", &new.presets.request_type),
                ("url", &new.presets.request_url),
            ] {
                if value.is_empty() {
                    remove(request, key);
                } else {
                    request[key] = value.clone().into();
                }
            }
            if empty(request) {
                remove(presets, "request");
            }
            if new.presets.default_environment.is_empty() {
                remove(presets, "defaultEnvironment");
            } else {
                presets["defaultEnvironment"] = new.presets.default_environment.clone().into();
            }
            // Bruno writes the presets only when one is set.
            if empty(presets) {
                let bruno = mapping(mapping(doc, "extensions"), "bruno");
                remove(bruno, "presets");
                if empty(bruno) {
                    remove(mapping(doc, "extensions"), "bruno");
                }
                if doc.get("extensions").is_some_and(empty) {
                    remove(doc, "extensions");
                }
            }
        }
        if old.proxy != new.proxy {
            let config = mapping(doc, "config");
            let mut proxy: Value = serde_json::to_value(&config["proxy"]).unwrap_or_default();
            if !proxy.is_object() {
                proxy = json!({});
            }
            write_proxy(proxy.as_object_mut().expect("object"), &new.proxy, true);
            config["proxy"] = to_yaml(proxy);
        }
        if old.certs != new.certs {
            let config = mapping(doc, "config");
            // Rows of a type Bruno Native does not edit stay untouched in
            // their places; edited certificates fill the other slots.
            let known = |row: &Value| row["type"] == "pem" || row["type"] == "pkcs12";
            let all: Vec<Value> = serde_json::to_value(&config["clientCertificates"])
                .ok()
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default();
            let existing: Vec<Value> = all.iter().filter(|r| known(r)).cloned().collect();
            let mut edited = cert_rows(&existing, &old.certs, &new.certs, cert_yaml).into_iter();
            let mut rows = Vec::new();
            for row in all {
                if !known(&row) {
                    rows.push(row);
                } else if let Some(next) = edited.next() {
                    rows.push(next);
                }
            }
            rows.extend(edited);
            if rows.is_empty() {
                remove(config, "clientCertificates");
            } else {
                config["clientCertificates"] = to_yaml(Value::Array(rows));
            }
        }
        if old.http_version != new.http_version || old.graphql_version != new.graphql_version {
            let request = mapping(doc, "request");
            let settings = mapping(request, "settings");
            for (slot, version) in [
                ("http", &new.http_version),
                ("graphql", &new.graphql_version),
            ] {
                if version.is_empty() {
                    remove(settings, slot);
                } else {
                    mapping(settings, slot)["httpVersion"] = version.clone().into();
                }
            }
            if empty(settings) {
                remove(request, "settings");
            }
            if empty(request) {
                remove(doc, "request");
            }
        }
        if old.protobuf != new.protobuf {
            let config = mapping(doc, "config");
            let existing: Value = serde_json::to_value(&config["protobuf"]).unwrap_or_default();
            let (files, dirs) = protobuf_rows(&existing, &new.protobuf, true);
            let protobuf = mapping(config, "protobuf");
            for (key, rows) in [("protoFiles", files), ("importPaths", dirs)] {
                if rows.is_empty() {
                    remove(protobuf, key);
                } else {
                    protobuf[key] = to_yaml(Value::Array(rows));
                }
            }
            if empty(protobuf) {
                remove(config, "protobuf");
            }
        }
        if doc.get("config").is_some_and(empty) {
            remove(doc, "config");
        }
    });
    Ok(output?)
}

/// Bruno's proxy field checks, run as the user types; each failure is a toast.
pub fn proxy_port_error(port: &str) -> Option<&'static str> {
    let port = port.trim();
    if port.is_empty() {
        return None;
    }
    match port.parse::<f64>() {
        Err(_) => Some("Port must be a valid number"),
        Ok(n) if !(1. ..=65535.).contains(&n) => Some("Port must be between 1 and 65535"),
        Ok(_) => None,
    }
}

/// Bruno limits proxy text fields to 1024 characters.
pub fn proxy_length_error(field: &str, value: &str) -> Option<String> {
    (value.chars().count() > 1024).then(|| format!("{field} must be less than 1024 characters"))
}

/// The Add Client Certificate form's errors, keyed by field.
pub fn cert_errors(cert: &Cert) -> Vec<(&'static str, &'static str)> {
    let mut errors = Vec::new();
    if cert.domain.trim().is_empty() {
        errors.push(("domain", "Domain is required"));
    }
    if cert.pfx {
        if cert.pfx_file.is_empty() {
            errors.push(("pfxFilePath", "pfxFilePath is a required field"));
        }
    } else {
        if cert.cert_file.is_empty() {
            errors.push(("certFilePath", "certFilePath is a required field"));
        }
        if cert.key_file.is_empty() {
            errors.push(("keyFilePath", "keyFilePath is a required field"));
        }
    }
    errors
}

/// A chosen file as Bruno stores it: relative to the collection, with
/// forward slashes.
pub fn relative_path(root: &Path, file: &Path) -> String {
    // Compare real paths, so a symlinked or differently spelled root still
    // gives the short relative path. Either both sides or neither.
    let canonical = bruno_files::paths::canonical;
    let key = bruno_files::paths::key;
    let (root, file) = match (canonical(root), canonical(file)) {
        // Compared without any verbatim prefix, which a deep path keeps.
        (Ok(root), Ok(file)) => (key(&root), key(&file)),
        _ => (root.to_owned(), file.to_owned()),
    };
    let root: Vec<_> = root.components().collect();
    let file: Vec<_> = file.components().collect();
    let common = root.iter().zip(&file).take_while(|(a, b)| a == b).count();
    if common == 0 {
        return file_string(file.iter().collect::<PathBuf>());
    }
    if common == root.len() && common == file.len() {
        return ".".into();
    }
    let mut parts: Vec<String> = vec!["..".into(); root.len() - common];
    parts.extend(
        file[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    parts.join("/")
}

/// Whether a stored certificate path leads outside the collection (after
/// symlinks), where the request engine does not read it: Bruno Native uses
/// such a key only from a local network override.
pub fn outside_collection(root: &Path, stored: &str) -> bool {
    if stored.is_empty() || stored.contains("{{") {
        return false;
    }
    let canonical = bruno_files::paths::canonical;
    let Ok(root) = canonical(root) else {
        return false;
    };
    match canonical(&root.join(stored)) {
        Ok(file) => !bruno_files::paths::within(&file, &root),
        Err(_) => {
            let path = Path::new(stored);
            path.is_absolute()
                || path
                    .components()
                    .any(|c| c == std::path::Component::ParentDir)
        }
    }
}

fn file_string(path: PathBuf) -> String {
    path.to_string_lossy().into_owned()
}

/// The file name shown for a stored certificate path.
pub fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The collection's preset as a new request's type and URL.
pub fn new_request_preset(root: &Path) -> (String, String) {
    read(root)
        .map(|c| (c.presets.request_type, c.presets.request_url))
        .unwrap_or_default()
}

/// The environment file to select when a collection is first opened: the
/// presets' Default Environment, matched by name.
pub fn default_environment(root: &Path, files: &[String]) -> Option<String> {
    let name = read(root).ok()?.presets.default_environment;
    if name.is_empty() {
        return None;
    }
    files
        .iter()
        .find(|file| {
            Path::new(file.as_str())
                .file_stem()
                .is_some_and(|stem| stem == name.as_str())
        })
        .cloned()
}

#[cfg(test)]
#[path = "collconfig_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "collconfig_qa_tests.rs"]
mod qa_tests;

/// B22 "Migrate to YML": `seed` (an opencollection.yml text) with the
/// settings of `bruno_json` (bruno.json text) written in by the settings
/// writer, checked by reading it back.
pub fn yaml_from_bruno_json(seed: &str, bruno_json: &str) -> Result<String> {
    let config = parse(bruno_json, Format::Json)?;
    let old = parse(seed, Format::Yaml)?;
    let output = render(Some(seed), Format::Yaml, &old, &config)?;
    if parse(&output, Format::Yaml)? != config {
        bail!("The collection settings would change in YML");
    }
    Ok(output)
}
