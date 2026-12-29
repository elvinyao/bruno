//! UTF-8 Bruno v2 and OpenCollection HTTP files. The URL, query rows and
//! path rows are independent, as stored on disk. Save both URL and query
//! rows when the editor synchronizes them. Body and script strings use LF.
//! Reading a file never expands variables or executes scripts.
pub mod atomic;
mod bru;
mod collection_auth;
mod collection_settings;
pub mod convert;
mod environment;
mod example;
mod folder_settings;
mod oauth1;
pub mod paths;
mod scope;
pub mod unicode;
mod yaml;
pub mod yaml_text;

pub use bru::valid_list_item;
pub use collection_auth::CollectionAuth;
pub use collection_settings::CollectionSettings;
pub use environment::{EnvironmentDocument, EnvironmentSeed};
pub use example::{
    add_example, edit_examples, example_block, example_names, example_text, initial_example_name,
    normalized as normalized_example, parse_examples, read_examples, save_examples, Example,
    ExampleBody, ExampleResponse,
};
pub use example::{change_examples, load_examples, StoredExamples};
pub use folder_settings::FolderSettings;
pub use oauth1::OAUTH1_FIELDS;
use std::fs;
#[cfg(unix)]
use std::fs::File;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

pub use scope::{
    dotenv_entries, environment_inputs, parse_dotenv, read_active_dotenv, read_collection,
    read_dotenv, read_environment, read_environment_color, read_environment_with_secrets,
    read_inheritance, read_inheritance_layers, read_scope, valid_dotenv_name, DotenvEntry, Scope,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Open this request in the WebSocket workspace")]
    WebSocket,
    #[error("Open this request in the gRPC workspace")]
    Grpc,
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("the file changed or was removed since opening")]
    Stale,
    #[error("invalid file or input: {0}")]
    Invalid(&'static str),
    #[error("unsupported: {0}")]
    Unsupported(&'static str),
    #[error("invalid YAML at line {line}, column {column}")]
    Yaml { line: usize, column: usize },
}

pub type Result<T> = std::result::Result<T, Error>;
use Error::{Invalid, Unsupported};

fn check_protocol(kind: &str) -> Result<()> {
    match kind {
        "ws" | "websocket" => Err(Error::WebSocket),
        "grpc" => Err(Error::Grpc),
        _ => Ok(()),
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Field {
    /// Bruno description on request fields and local environment variables.
    pub description: String,
    pub name: String,
    pub value: String,
    pub enabled: bool,
    /// Bruno variable data type of pre-request variables: `number`, `boolean`
    /// or `object`. Empty is the implicit `string` and is never written.
    pub data_type: String,
}

impl Default for Field {
    fn default() -> Self {
        Self {
            description: String::new(),
            name: String::new(),
            value: String::new(),
            enabled: true,
            data_type: String::new(),
        }
    }
}

/// Data types that Bruno stores for variables, in its selector order.
pub const DATA_TYPES: [&str; 4] = ["string", "number", "boolean", "object"];

/// The stored form of a data type: `string` and unknown names are implicit.
pub fn stored_data_type(name: &str) -> &str {
    match name {
        "number" | "boolean" | "object" => name,
        _ => "",
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Settings {
    pub encode_url: bool,
    /// None inherits the application timeout (`timeout: inherit`).
    pub timeout_ms: Option<u64>,
    pub follow_redirects: bool,
    pub max_redirects: usize,
    pub forward_authorization: bool,
    /// Bruno's `settings.omitHeaders`: runtime default headers (User-Agent,
    /// Accept, …) not to send, trimmed, in file order.
    pub omit_headers: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            encode_url: false,
            timeout_ms: None,
            follow_redirects: true,
            max_redirects: 5,
            forward_authorization: true,
            omit_headers: Vec::new(),
        }
    }
}

/// Bruno's `normalizeOmitHeaders`: trimmed names, empty ones dropped.
pub fn normalize_omit_headers<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    names
        .into_iter()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

impl Settings {
    /// `present` tells whether the file has a settings block. Bruno reads a
    /// missing timeout inside one as 0 and a missing block as inherited.
    /// Values are read as leniently as bru-lang: flags are `toBool`
    /// (anything but `true` is false), the timeout is `parseInt` (NaN reads
    /// as 0) and an unusable redirect limit keeps the default.
    fn read(present: bool, get: impl Fn(&str) -> Result<String>) -> Result<Self> {
        let mut settings = Self::default();
        for (key, value) in [
            ("encodeUrl", &mut settings.encode_url),
            ("followRedirects", &mut settings.follow_redirects),
            (
                "forwardAuthorizationHeader",
                &mut settings.forward_authorization,
            ),
        ] {
            let text = get(key)?;
            if !text.is_empty() {
                *value = text == "true";
            }
        }
        let timeout = get("timeout")?;
        if timeout == "inherit" {
            settings.timeout_ms = None;
        } else if let Some(ms) = parse_int(&timeout) {
            settings.timeout_ms = Some(ms.max(0) as u64);
        } else if present {
            settings.timeout_ms = Some(0);
        }
        let redirects = get("maxRedirects")?;
        if let Ok(limit) = redirects.trim().parse::<f64>() {
            if limit.is_finite() && limit >= 0.0 && !redirects.trim().is_empty() {
                settings.max_redirects = limit.trunc() as usize;
            }
        }
        Ok(settings)
    }
}

/// JavaScript `parseInt(text, 10)`: optional leading whitespace and sign,
/// then the longest run of ASCII digits; None where JS gives NaN.
pub fn parse_int(text: &str) -> Option<i64> {
    let text = text.trim_start();
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    if end == 0 {
        return None;
    }
    let value = digits[..end].parse::<i64>().unwrap_or(i64::MAX);
    Some(if negative { -value } else { value })
}

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Graphql {
    pub query: String,
    /// JSON template, resolved after pre-request scripts.
    pub variables: String,
    /// Empty means auto-select the sole operation.
    pub operation_name: String,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum MultipartValue {
    Text(String),
    Files(Vec<String>),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MultipartField {
    pub name: String,
    pub value: MultipartValue,
    pub content_type: String,
    pub enabled: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BinaryFile {
    pub file_path: String,
    pub content_type: String,
    pub selected: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Request {
    pub settings: Settings,
    pub name: String,
    pub method: String,
    pub url: String,
    pub headers: Vec<Field>,
    pub params: Vec<Field>,
    pub path_params: Vec<Field>,
    pub assertions: Vec<Field>,
    pub form: Vec<Field>,
    pub graphql: Graphql,
    /// Path strings are references only. Opening a document grants no file access.
    pub multipart: Vec<MultipartField>,
    pub binary: Vec<BinaryFile>,
    /// none, json, xml, text, sparql, formUrlEncoded, multipartForm file or graphql.
    pub body_type: String,
    pub body: String,
    /// The stored text of the other raw modes (json, xml, text, sparql),
    /// as Bruno keeps `body.json`, `body.xml`… apart: switching modes
    /// shows each one's own body. A .bru file keeps every block; a .yml
    /// file only the active body, so there these live for the session.
    pub inactive_bodies: std::collections::BTreeMap<String, String>,
    pub pre_script: String,
    pub post_script: String,
    pub tests: String,
    /// none, inherit, bearer, basic, apikey, oauth1 or a preserved opaque mode.
    pub auth_type: String,
    /// bearer: token. basic: username/password. apikey: key/value/placement
    /// (header or query). Only the active mode is exposed.
    pub auth: Vec<Field>,
    /// Literal pre-request values. Typed data is exposed as text.
    pub vars: Vec<Field>,
    pub post_vars: Vec<Field>,
    /// Markdown documentation (`docs` block / OpenCollection `docs`).
    pub docs: String,
    /// Request tags (`meta.tags` / OpenCollection `info.tags`).
    pub tags: Vec<String>,
    /// OAuth 2.0 Additional Parameters of the request's own oauth2 auth
    /// (`auth:oauth2:additional_params:*` / OpenCollection
    /// `additionalParameters`), in Bruno's order per request kind.
    pub oauth2_params: Vec<OAuth2Param>,
}

/// One OAuth 2.0 additional parameter, as Bruno's AdditionalParams table
/// holds it.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct OAuth2Param {
    /// `authorization`, `token` or `refresh`: which OAuth request gets it.
    pub kind: String,
    /// `headers`, `queryparams` or `body`.
    pub send_in: String,
    pub name: String,
    pub value: String,
    pub enabled: bool,
}

/// The `.bru` blocks of the additional parameters, in jsonToBru's order:
/// block name, request kind and where it is sent.
pub const OAUTH2_PARAM_BLOCKS: [(&str, &str, &str); 8] = [
    (
        "auth:oauth2:additional_params:auth_req:headers",
        "authorization",
        "headers",
    ),
    (
        "auth:oauth2:additional_params:auth_req:queryparams",
        "authorization",
        "queryparams",
    ),
    (
        "auth:oauth2:additional_params:access_token_req:headers",
        "token",
        "headers",
    ),
    (
        "auth:oauth2:additional_params:access_token_req:queryparams",
        "token",
        "queryparams",
    ),
    (
        "auth:oauth2:additional_params:access_token_req:body",
        "token",
        "body",
    ),
    (
        "auth:oauth2:additional_params:refresh_token_req:headers",
        "refresh",
        "headers",
    ),
    (
        "auth:oauth2:additional_params:refresh_token_req:queryparams",
        "refresh",
        "queryparams",
    ),
    (
        "auth:oauth2:additional_params:refresh_token_req:body",
        "refresh",
        "body",
    ),
];

/// The parameters in the order Bruno reads them back (by kind, then by
/// block), with nameless rows left out as jsonToBru leaves them out.
pub fn normalize_oauth2_params(params: &[OAuth2Param]) -> Vec<OAuth2Param> {
    let mut out = Vec::new();
    for kind in ["authorization", "token", "refresh"] {
        for (_, k, send_in) in OAUTH2_PARAM_BLOCKS {
            if k != kind {
                continue;
            }
            out.extend(
                params
                    .iter()
                    .filter(|p| p.kind == kind && p.send_in == send_in && !p.name.is_empty())
                    .cloned(),
            );
        }
    }
    out
}

/// The timeout text Bruno stores for a request setting.
fn timeout_text(timeout: Option<u64>) -> String {
    timeout.map_or_else(|| "inherit".into(), |ms| ms.to_string())
}

impl Default for Request {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            name: String::new(),
            method: "GET".into(),
            url: String::new(),
            body_type: "none".into(),
            auth_type: "none".into(),
            headers: vec![],
            params: vec![],
            path_params: vec![],
            assertions: vec![],
            form: vec![],
            multipart: vec![],
            binary: vec![],
            graphql: Graphql::default(),
            auth: vec![],
            vars: vec![],
            post_vars: vec![],
            body: String::new(),
            inactive_bodies: Default::default(),
            pre_script: String::new(),
            post_script: String::new(),
            tests: String::new(),
            docs: String::new(),
            tags: vec![],
            oauth2_params: vec![],
        }
    }
}

#[derive(Clone)]
pub struct Document {
    pub request: Request,
    path: PathBuf,
    source: String,
    original: Request,
}

#[derive(Clone, Copy)]
enum Format {
    Bru,
    Yaml,
}

fn format(path: &Path) -> Result<Format> {
    match path
        .extension()
        .and_then(|v| v.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("bru") => Ok(Format::Bru),
        Some("yaml" | "yml") => Ok(Format::Yaml),
        _ => Err(Unsupported("expected a .bru, .yml or .yaml file")),
    }
}

fn regular(path: &Path) -> Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(Unsupported("expected a regular file, not a symlink"));
    }
    Ok(meta)
}

fn read(path: &Path) -> Result<String> {
    regular(path)?;
    Ok(fs::read_to_string(path)?)
}

fn strip_bom(s: &str) -> &str {
    s.strip_prefix('\u{feff}').unwrap_or(s)
}

fn parse(path: &Path, source: &str) -> Result<Request> {
    let source = strip_bom(source);
    match format(path)? {
        Format::Bru => bru::request(source),
        Format::Yaml => yaml::request(source),
    }
}

/// Parse request file text as `path`'s format (.bru, .yml or .yaml) without
/// touching the disk, as for a version read from Git.
pub fn parse_request(path: &Path, source: &str) -> Result<Request> {
    parse(path, source)
}

impl Document {
    pub fn open(path: &Path) -> Result<Self> {
        let path = std::path::absolute(path)?;
        let source = read(&path)?;
        let request = parse(&path, &source)?;
        Ok(Self {
            path,
            source,
            original: request.clone(),
            request,
        })
    }

    /// Atomically create a new request without replacing an existing path.
    pub fn create(path: &Path, request: Request) -> Result<Self> {
        Self::create_in_sequence(path, request, 1)
    }

    /// Like [`Document::create`], with an explicit sidebar sequence number.
    pub fn create_in_sequence(path: &Path, request: Request, seq: usize) -> Result<Self> {
        let path = std::path::absolute(path)?;
        let source = match format(&path)? {
            Format::Bru => format!(
                "meta {{\n  name: \n  type: http\n  seq: {seq}\n}}\n\nget {{\n  url: \n  body: none\n  auth: none\n}}\n"
            ),
            Format::Yaml => format!(
                "info:\n  name: ''\n  type: http\n  seq: {seq}\n\nhttp:\n  method: GET\n  url: ''\n"
            ),
        };
        let mut doc = Self {
            path,
            source,
            original: Request::default(),
            request,
        };
        let source = doc.render()?;
        let temp = stage(&doc.path, &source)?;
        temp.persist_noclobber(paths::long(&doc.path))
            .map_err(|e| e.error)?;
        doc.source = source;
        doc.original = doc.request.clone();
        Ok(doc)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The file moved to `path` (a sidebar drag, B19): the document keeps
    /// its text and request, and reads and saves there from now on.
    pub fn relocate(&mut self, path: &Path) {
        self.path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    }

    /// Take the file on disk as the base again after something else
    /// changed parts of it the request does not hold (its examples), so
    /// unsaved request edits still save. Stale when the request changed.
    pub fn rebase(&mut self) -> Result<()> {
        let source = read(&self.path)?;
        self.rebase_text(source)
    }

    /// [`Document::rebase`] with the file's new text already read.
    pub fn rebase_text(&mut self, source: String) -> Result<()> {
        if parse(&self.path, &source)? != self.original {
            return Err(Error::Stale);
        }
        self.source = source;
        Ok(())
    }

    /// Take the file as it is on disk now as the base, whatever changed
    /// in it, so the next save writes this request over it (the user chose
    /// Overwrite). Bytes of the file the request does not hold are kept.
    pub fn take_disk_base(&mut self) -> Result<()> {
        let source = read(&self.path)?;
        self.original = parse(&self.path, &source)?;
        self.source = source;
        Ok(())
    }

    /// The request as last read from or written to the file.
    pub fn saved(&self) -> &Request {
        &self.original
    }
    pub fn is_dirty(&self) -> bool {
        self.original != self.request
    }

    /// Preview changes. Check both the representation and semantic round trip
    /// before allowing any write to the destination.
    pub fn render(&self) -> Result<String> {
        self.render_with(true)
    }

    /// `render` for a file converted as it is (Migrate to YML): an OAuth 2
    /// secret or password the file already holds as plain text is carried
    /// over, as Bruno's converter does, rather than refused by the editor's
    /// use-a-variable rule.
    pub(crate) fn render_as_is(&self) -> Result<String> {
        self.render_with(false)
    }

    fn render_with(&self, secret_rule: bool) -> Result<String> {
        if !self.is_dirty() {
            return Ok(self.source.clone());
        }
        validate(&self.original, &self.request, secret_rule)?;
        let input = strip_bom(&self.source);
        let mut output = match format(&self.path)? {
            Format::Bru => bru::edit(input, &self.original, &self.request)?,
            Format::Yaml => yaml::edit(input, &self.original, &self.request)?,
        };
        if input != self.source {
            output.insert(0, '\u{feff}');
        }
        let mut reloaded = parse(&self.path, &output)?;
        if reloaded.auth_type == "oauth2" {
            // Nested OpenCollection mappings group credentials and placement
            // independently of the order in which the editor added fields.
            reloaded
                .auth
                .sort_by_key(|field| self.request.auth.iter().position(|f| f.name == field.name));
        }
        let mut expected = self.request.clone();
        // Bruno stores additional parameters by kind and placement and
        // leaves nameless rows out; OpenCollection keeps no enabled flag.
        expected.oauth2_params = normalize_oauth2_params(&expected.oauth2_params);
        if matches!(format(&self.path)?, Format::Yaml) {
            for param in &mut expected.oauth2_params {
                param.enabled = true;
            }
        }
        if matches!(format(&self.path)?, Format::Yaml) {
            // OpenCollection keeps only the active body.
            expected
                .inactive_bodies
                .clone_from(&reloaded.inactive_bodies);
        } else {
            // Blocks of modes the request does not hold stay as they are,
            // and an empty text is the same as no block.
            let mut merged = reloaded.inactive_bodies.clone();
            merged.extend(expected.inactive_bodies.clone());
            merged.retain(|_, text| !text.is_empty());
            expected.inactive_bodies = merged;
            reloaded.inactive_bodies.retain(|_, text| !text.is_empty());
        }
        if reloaded != expected && reloaded != assertions_trimmed(&expected) {
            return Err(Unsupported("edit would change the request on reload"));
        }
        Ok(output)
    }

    fn parent(&self) -> &Path {
        self.path.parent().expect("absolute file path")
    }

    /// Compare bytes under a cooperative lock immediately before atomic rename.
    /// A non-cooperating writer can still race the check and rename.
    pub fn save(&mut self) -> Result<()> {
        self.save_rendered(self.render()?)
    }

    /// The file's text as last read or written.
    pub fn source_text(&self) -> &str {
        &self.source
    }

    /// Bruno's File Mode save: write `text` as it is, when it reads as a
    /// request of this file's format; the request becomes what it reads as.
    /// Refused when the file changed on disk since it was read.
    pub fn save_text(&mut self, text: &str) -> Result<()> {
        let request = parse(&self.path, text)?;
        self.request = request;
        self.save_rendered(text.to_owned())
    }

    fn save_rendered(&mut self, output: String) -> Result<()> {
        replace_checked(&self.path, &self.source, &output)?;
        self.source = output;
        self.original = self.request.clone();
        Ok(())
    }
}

/// Set the display name and/or sequence of a request or folder file
/// (`meta` in Bruno files, `info` in OpenCollection YAML). Everything else in
/// the source is preserved. The format is taken from `path`'s extension.
pub fn set_meta(path: &Path, text: &str, name: Option<&str>, seq: Option<usize>) -> Result<String> {
    if name.is_some_and(|n| n.contains(['\n', '\r'])) {
        return Err(Invalid("name must be a single line"));
    }
    let bom = text.starts_with('\u{feff}');
    let input = strip_bom(text);
    let mut output = match format(path)? {
        Format::Bru => bru::set_meta(input, name, seq)?,
        Format::Yaml => yaml::set_meta(input, name, seq)?,
    };
    if bom {
        output.insert(0, '\u{feff}');
    }
    Ok(output)
}

/// Change an OpenCollection YAML mapping document (such as
/// opencollection.yml) semantically and render it with the original
/// formatting, comments and unrelated nodes preserved.
pub fn patch_yaml(text: &str, change: impl FnOnce(&mut serde_yaml_ng::Value)) -> Result<String> {
    let bom = text.starts_with('\u{feff}');
    let mut output = yaml::patch_value(strip_bom(text), |value| {
        change(value);
        Ok(())
    })?;
    if bom && !output.starts_with('\u{feff}') {
        output.insert(0, '\u{feff}');
    }
    Ok(output)
}

/// Write a whole settings file (such as bruno.json) that was read as
/// `previous`: under the folder lock, only while the file on disk is still
/// `previous` and a regular file, so a symlink is never replaced by a copy.
/// With no previous text the file is created; an existing one is kept.
pub fn write_checked(path: &Path, previous: Option<&str>, output: &str) -> Result<()> {
    match previous {
        Some(source) => replace_checked(path, source, output),
        None => collection_auth::create(path, output),
    }
}

fn stage(path: &Path, source: &str) -> Result<NamedTempFile> {
    atomic::stage(path, source.as_bytes(), atomic::Access::Private)
}

fn replace_checked(path: &Path, source: &str, output: &str) -> Result<()> {
    atomic::replace_checked(path, source.as_bytes(), output.as_bytes())
}

fn stale_if_gone(e: Error) -> Error {
    match e {
        Error::Io(ref err) if err.kind() == io::ErrorKind::NotFound => Error::Stale,
        other => other,
    }
}

fn raw(mode: &str) -> bool {
    matches!(mode, "json" | "text" | "xml" | "sparql")
}

/// The raw body modes, each with its own stored text.
pub const RAW_BODY_MODES: [&str; 4] = ["json", "xml", "text", "sparql"];

impl Request {
    /// The stored text of raw mode `mode`: the body when it is active.
    pub fn raw_body(&self, mode: &str) -> Option<&str> {
        if self.body_type == mode {
            Some(&self.body)
        } else {
            self.inactive_bodies.get(mode).map(String::as_str)
        }
    }

    /// Switch the body mode as Bruno's mode menu does: the raw text of the
    /// mode left is kept, and a raw mode shows its own stored text (empty
    /// when it has none). Whether anything changed.
    pub fn switch_body_mode(&mut self, mode: &str) -> bool {
        if self.body_type == mode {
            return false;
        }
        let old = std::mem::replace(&mut self.body_type, mode.to_owned());
        let body = std::mem::take(&mut self.body);
        if raw(&old) {
            self.inactive_bodies.insert(old, body);
        }
        if raw(mode) {
            self.body = self.inactive_bodies.remove(mode).unwrap_or_default();
        }
        true
    }
}

/// AWS Sig v4 fields, in Bruno's file order.
pub const AWSV4_FIELDS: &[&str] = &[
    "accessKeyId",
    "secretAccessKey",
    "sessionToken",
    "service",
    "region",
    "profileName",
];

/// Akamai EdgeGrid fields, in Bruno's file order.
pub const EDGEGRID_FIELDS: &[&str] = &[
    "accessToken",
    "clientToken",
    "clientSecret",
    "nonce",
    "timestamp",
    "baseURL",
    "headersToSign",
    "maxBodySize",
];

/// An OpenCollection (YAML) `auth` mapping of type `oauth2` as the same
/// field names as a `.bru` `auth:oauth2` block (for the gRPC and
/// WebSocket documents, which keep their own YAML).
pub fn oauth2_yaml_fields(node: &serde_yaml_ng::Value) -> Result<Vec<Field>> {
    yaml::oauth2_fields(node)
}

/// Whether an OpenCollection OAuth 2.0 `auth` mapping holds only keys
/// Bruno's OAuth 2.0 fields map to, so switching away from it loses nothing.
pub fn oauth2_yaml_known_only(node: &serde_yaml_ng::Value) -> bool {
    yaml::oauth2_known_only(node)
}

/// Write OAuth 2.0 `new` fields into an OpenCollection `auth` mapping,
/// changing only those that differ from `old`.
pub fn oauth2_yaml_write(
    node: &mut serde_yaml_ng::Value,
    old: &[Field],
    new: &[Field],
) -> Result<()> {
    yaml::oauth2_write(node, old, new)
}

/// The fields Bruno stores for an authentication mode, in file order.
pub fn auth_fields(mode: &str) -> &'static [&'static str] {
    auth_keys(mode)
}

fn auth_keys(mode: &str) -> &'static [&'static str] {
    match mode {
        "oauth1" => OAUTH1_FIELDS,
        "bearer" => &["token"],
        "basic" => &["username", "password"],
        "apikey" => &["key", "value", "placement"],
        "digest" | "wsse" => &["username", "password"],
        "ntlm" => &["username", "password", "domain"],
        "awsv4" => AWSV4_FIELDS,
        "akamai-edgegrid" => EDGEGRID_FIELDS,
        "oauth2" => &[
            "grant_type",
            "authorization_url",
            "access_token_url",
            "refresh_token_url",
            "callback_url",
            "client_id",
            "client_secret",
            "username",
            "password",
            "credentials_placement",
            "scope",
            "state",
            "pkce",
            "credentials_id",
            "token_source",
            "token_placement",
            "token_header_prefix",
            "token_query_key",
            "auto_fetch_token",
            "auto_refresh_token",
        ],
        _ => &[],
    }
}

/// `request` with trailing spaces off its assertion conditions, as both
/// formats read them back: picking `eq` over a unary operator leaves
/// `eq ` (Bruno's `${op} ${value}`), which reloads as `eq`.
fn assertions_trimmed(request: &Request) -> Request {
    let mut request = request.clone();
    for field in &mut request.assertions {
        field.value.truncate(field.value.trim_end().len());
    }
    request
}

fn validate(old: &Request, new: &Request, secret_rule: bool) -> Result<()> {
    // Bruno takes any text the custom method box upper-cases; the file
    // keeps one trimmed line, and lower case would read back upper case.
    if old.method != new.method
        && (new.method.trim().is_empty()
            || new.method.trim() != new.method
            || new
                .method
                .chars()
                .any(|c| c.is_control() || c.is_ascii_lowercase()))
    {
        return Err(Invalid("use an uppercase HTTP method"));
    }
    if old.assertions != new.assertions
        && new
            .assertions
            .iter()
            .any(|field| field.name.trim().is_empty() || field.value.trim().is_empty())
    {
        return Err(Invalid("each assertion needs an expression and condition"));
    }
    if old.body_type != new.body_type
        || old.body != new.body
        || old.form != new.form
        || old.multipart != new.multipart
        || old.binary != new.binary
    {
        for mode in [&old.body_type, &new.body_type] {
            if !raw(mode)
                && !matches!(
                    mode.as_str(),
                    "none" | "formUrlEncoded" | "multipartForm" | "file" | "graphql"
                )
            {
                return Err(Unsupported("editing structured bodies"));
            }
        }
        if new.body_type == "none" && !new.body.is_empty() {
            return Err(Invalid("select a body type first"));
        }
    }
    if old.auth_type != new.auth_type || old.auth != new.auth {
        for mode in [&old.auth_type, &new.auth_type] {
            if auth_keys(mode).is_empty() && mode != "none" && mode != "inherit" {
                return Err(Unsupported("editing this authentication mode"));
            }
        }
        if secret_rule && new.auth_type == "oauth2" {
            for field in &new.auth {
                if !matches!(field.name.as_str(), "client_secret" | "password")
                    || field.value.is_empty()
                    || (old.auth_type == "oauth2" && old.auth.contains(field))
                {
                    continue;
                }
                let variable = field
                    .value
                    .trim()
                    .strip_prefix("{{")
                    .and_then(|s| s.strip_suffix("}}"));
                if !variable
                    .is_some_and(|name| !name.trim().is_empty() && !name.contains(['{', '}']))
                {
                    return Err(Invalid("Use a variable such as {{process.env.SECRET}} to save an OAuth 2 secret or password"));
                }
            }
        }
        // Check the body limit only when it changes, so a value a file
        // already holds never blocks an edit of another field.
        let max_body = |request: &Request| {
            (request.auth_type == "akamai-edgegrid")
                .then(|| request.auth.iter().find(|f| f.name == "maxBodySize"))
                .flatten()
                .map(|f| f.value.clone())
        };
        if let Some(value) = max_body(new).filter(|value| Some(value) != max_body(old).as_ref()) {
            if !value.is_empty() && value.parse::<u64>().map(|n| n.to_string()) != Ok(value.clone())
            {
                return Err(Invalid("Max Body Size must be a number of bytes"));
            }
        }
        let keys = auth_keys(&new.auth_type);
        if new
            .auth
            .iter()
            .any(|f| !f.enabled || !keys.contains(&f.name.as_str()))
        {
            return Err(Invalid("unknown or disabled authentication field"));
        }
    }
    Ok(())
}

fn newline(s: &str) -> &'static str {
    if s.split_once('\n')
        .is_some_and(|(line, _)| line.ends_with('\r'))
    {
        "\r\n"
    } else {
        "\n"
    }
}

type Edit = (Range<usize>, String);

fn apply(input: &str, mut edits: Vec<Edit>) -> Result<String> {
    edits.sort_by_key(|(span, _)| (span.start, span.end));
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    for (span, replacement) in edits {
        output.push_str(
            input
                .get(cursor..span.start)
                .ok_or(Unsupported("overlapping edits"))?,
        );
        output.push_str(&replacement);
        cursor = span.end;
    }
    output.push_str(
        input
            .get(cursor..)
            .ok_or(Unsupported("invalid source span"))?,
    );
    Ok(output)
}

// Keep surviving rows in their original slots when a row is deleted, so
// descriptions, comments and disabled flags stay with the intended entry.
fn align<'a>(old: &[Field], new: &'a [Field]) -> (Vec<Option<&'a Field>>, &'a [Field]) {
    let mut keep = vec![];
    let mut next = 0;
    for (i, item) in old.iter().enumerate() {
        if old.len() - i > new.len() - next
            && new.get(next).is_none_or(|field| {
                field.name != item.name || (field != item && old.get(i + 1) == Some(field))
            })
        {
            keep.push(None);
        } else {
            keep.push(Some(&new[next]));
            next += 1;
        }
    }
    (keep, &new[next..])
}

#[cfg(test)]
mod b21p2_qa_tests;

#[cfg(test)]
mod b22_qa_tests;
