//! Write a Bruno collection (as the importers produce it) to disk as a BRU or
//! OpenCollection (YAML) collection, like Bruno's `renderer:import-collection`.
//! Every file goes through bruno-files, so what is written reads back as
//! written; names are sanitized and every path is checked to stay inside the
//! new collection folder.
use super::js::{self, at, path, truthy};
use super::Issue;
use crate::envio::{EnvVar, ImportedEnv};
use crate::fsops;
use anyhow::{anyhow, bail, Context, Result};
use bruno_files::{
    BinaryFile, CollectionAuth, CollectionSettings, Document, EnvironmentDocument, Field,
    FolderSettings, MultipartField, MultipartValue, Request, Scope,
};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// The file format of the collection an import writes ("File Format").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileFormat {
    /// OpenCollection (YAML), Bruno's default.
    #[default]
    Yml,
    Bru,
}

impl FileFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Yml => "yml",
            Self::Bru => "bru",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Yml => "OpenCollection (YAML)",
            Self::Bru => "BRU Format (.bru)",
        }
    }
}

/// A written collection and what could not be written as it was.
#[derive(Debug)]
pub struct Written {
    pub root: PathBuf,
    pub name: String,
    pub issues: Vec<Issue>,
    /// B15c: a Postman import's package report (`packageReport`), for
    /// the Install packages dialog.
    pub packages: Option<Value>,
}

fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        other => js::string_of(other),
    }
}

fn field(row: &Value) -> Field {
    Field {
        name: text(at(row, "name")),
        value: match at(row, "value") {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            v @ (Value::Object(_) | Value::Array(_)) => js::stringify(v, 0),
            v => js::string_of(v),
        },
        enabled: at(row, "enabled") != &Value::Bool(false),
        description: text(at(row, "description")),
        data_type: bruno_files::stored_data_type(at(row, "dataType").as_str().unwrap_or(""))
            .to_owned(),
    }
}

fn fields(rows: &Value) -> Vec<Field> {
    js::items(rows)
        .into_iter()
        .filter(|r| r.is_object())
        .map(field)
        .collect()
}

fn single_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

/// Bruno's auth object → the active mode's fields, as the editors store them.
fn auth_fields(auth: &Value, issues: &mut Vec<String>) -> (String, Vec<Field>) {
    let mode = at(auth, "mode").as_str().unwrap_or("none").to_owned();
    let f = |name: &str, value: String| Field {
        name: name.into(),
        value,
        ..Default::default()
    };
    let s = |v: &Value| text(v);
    let block = |key: &str| at(auth, key).clone();
    let out: Vec<Field> = match mode.as_str() {
        "none" | "inherit" => vec![],
        "basic" | "digest" | "wsse" => {
            let b = block(&mode);
            vec![
                f("username", s(at(&b, "username"))),
                f("password", s(at(&b, "password"))),
            ]
        }
        "bearer" => vec![f("token", s(path(auth, "bearer.token")))],
        "apikey" => {
            let b = block("apikey");
            let placement = if at(&b, "placement").as_str() == Some("queryparams") {
                "query"
            } else {
                "header"
            };
            vec![
                f("key", s(at(&b, "key"))),
                f("value", s(at(&b, "value"))),
                f("placement", placement.into()),
            ]
        }
        "ntlm" => {
            let b = block("ntlm");
            vec![
                f("username", s(at(&b, "username"))),
                f("password", s(at(&b, "password"))),
                f("domain", s(at(&b, "domain"))),
            ]
        }
        "awsv4" => {
            let b = block("awsv4");
            bruno_files::AWSV4_FIELDS
                .iter()
                .map(|k| f(k, s(at(&b, k))))
                .collect()
        }
        "akamai-edgegrid" => {
            let b = block("akamaiEdgegrid");
            bruno_files::EDGEGRID_FIELDS
                .iter()
                .map(|k| f(k, s(at(&b, k))))
                .collect()
        }
        "oauth1" => {
            let b = block("oauth1");
            bruno_files::OAUTH1_FIELDS
                .iter()
                .map(|k| {
                    let v = at(&b, k);
                    let value = match *k {
                        "includeBodyHash" => truthy(v).to_string(),
                        "signatureMethod" if !truthy(v) => "HMAC-SHA1".into(),
                        "version" if !truthy(v) => "1.0".into(),
                        "placement" if !truthy(v) => "header".into(),
                        "privateKey"
                            if at(&b, "privateKeyType").as_str() == Some("file") && truthy(v) =>
                        {
                            format!("@file({})", s(v))
                        }
                        _ => s(v),
                    };
                    f(k, value)
                })
                .collect()
        }
        "oauth2" => oauth2_fields(&block("oauth2"), issues),
        other => {
            issues.push(format!(
                "authentication mode {other} is not supported and was set to none"
            ));
            return ("none".into(), vec![]);
        }
    };
    (mode, out)
}

fn oauth2_fields(o: &Value, issues: &mut Vec<String>) -> Vec<Field> {
    let grant = at(o, "grantType")
        .as_str()
        .unwrap_or("client_credentials")
        .to_owned();
    let v = |k: &str| text(at(o, k));
    let mut rows: Vec<(&str, String)> = vec![("grant_type", grant.clone())];
    let common_tail = |rows: &mut Vec<(&str, String)>| {
        let placement = v("tokenPlacement");
        rows.push(("credentials_id", v("credentialsId")));
        rows.push((
            "token_source",
            if truthy(at(o, "tokenSource")) {
                v("tokenSource")
            } else {
                "access_token".into()
            },
        ));
        rows.push(("token_placement", placement.clone()));
        if placement == "header" {
            rows.push(("token_header_prefix", v("tokenHeaderPrefix")));
        } else {
            rows.push(("token_query_key", v("tokenQueryKey")));
        }
        rows.push((
            "auto_fetch_token",
            at(o, "autoFetchToken")
                .as_bool()
                .unwrap_or(true)
                .to_string(),
        ));
    };
    match grant.as_str() {
        "password" => {
            rows.extend([
                ("access_token_url", v("accessTokenUrl")),
                ("refresh_token_url", v("refreshTokenUrl")),
                ("username", v("username")),
                ("password", v("password")),
                ("client_id", v("clientId")),
                ("client_secret", v("clientSecret")),
                ("scope", v("scope")),
                ("credentials_placement", v("credentialsPlacement")),
            ]);
            common_tail(&mut rows);
        }
        "authorization_code" => {
            rows.extend([
                ("callback_url", v("callbackUrl")),
                ("authorization_url", v("authorizationUrl")),
                ("access_token_url", v("accessTokenUrl")),
                ("refresh_token_url", v("refreshTokenUrl")),
                ("client_id", v("clientId")),
                ("client_secret", v("clientSecret")),
                ("scope", v("scope")),
                ("state", v("state")),
                ("pkce", truthy(at(o, "pkce")).to_string()),
                ("credentials_placement", v("credentialsPlacement")),
            ]);
            common_tail(&mut rows);
        }
        "implicit" => {
            rows.extend([
                ("callback_url", v("callbackUrl")),
                ("authorization_url", v("authorizationUrl")),
                ("client_id", v("clientId")),
                ("scope", v("scope")),
                ("state", v("state")),
            ]);
            common_tail(&mut rows);
            return finish_oauth2(rows, issues);
        }
        _ => {
            rows[0].1 = "client_credentials".into();
            rows.extend([
                ("access_token_url", v("accessTokenUrl")),
                ("refresh_token_url", v("refreshTokenUrl")),
                ("client_id", v("clientId")),
                ("client_secret", v("clientSecret")),
                ("scope", v("scope")),
                ("credentials_placement", v("credentialsPlacement")),
            ]);
            common_tail(&mut rows);
        }
    }
    rows.push((
        "auto_refresh_token",
        at(o, "autoRefreshToken")
            .as_bool()
            .unwrap_or(false)
            .to_string(),
    ));
    if at(o, "additionalParameters").is_object() {
        issues.push("OAuth 2 additional parameters were not imported".into());
    }
    finish_oauth2(rows, issues)
}

thread_local! {
    /// Set while a request merged over an existing file is converted: the
    /// import-only rule D5 does not apply to what the file already holds.
    static EXISTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// [`request_of`] for an item merged over a file that is already there (an
/// OpenAPI sync): a literal OAuth 2 secret or password the file holds is
/// kept, as D5 is about imports only.
pub fn request_of_existing(item: &Value, format: FileFormat) -> (Request, Vec<String>) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            EXISTING.with(|e| e.set(false));
        }
    }
    EXISTING.with(|e| e.set(true));
    let _reset = Reset;
    request_of(item, format)
}

/// The native app saves an OAuth 2 secret or password only as a variable
/// reference (D5); a literal one is left out and reported. Not for a file
/// that is already there ([`request_of_existing`]).
fn finish_oauth2(rows: Vec<(&str, String)>, issues: &mut Vec<String>) -> Vec<Field> {
    let existing = EXISTING.with(std::cell::Cell::get);
    rows.into_iter()
        .map(|(name, value)| {
            let secret = !existing && matches!(name, "client_secret" | "password");
            let variable = value
                .trim()
                .strip_prefix("{{")
                .and_then(|s| s.strip_suffix("}}"))
                .is_some_and(|n| !n.trim().is_empty() && !n.contains(['{', '}']));
            let value = if secret && !value.is_empty() && !variable {
                issues.push(format!("the OAuth 2 {} was left out; save it as a variable such as {{{{process.env.SECRET}}}}", name.replace('_', " ")));
                String::new()
            } else {
                value
            };
            Field { name: name.into(), value, ..Default::default() }
        })
        .collect()
}

fn graphql_vars(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => js::stringify(other, 2),
    }
}

/// A request item → bruno-files' request, plus what it could not carry.
pub fn request_of(item: &Value, format: FileFormat) -> (Request, Vec<String>) {
    let req = at(item, "request");
    let mut notes = vec![];
    let mut r = Request {
        name: match single_line(&text(at(item, "name"))) {
            n if n.trim().is_empty() => "Untitled".into(),
            // .bru reads names back trimmed (as Bruno's JS does), so they
            // are written trimmed; YAML keeps the spaces.
            n if format == FileFormat::Bru => n.trim().to_owned(),
            n => n,
        },
        method: match at(req, "method")
            .as_str()
            .map(str::trim)
            .filter(|m| !m.is_empty())
        {
            Some(m) => m.to_uppercase(),
            None => "GET".into(),
        },
        url: single_line(&text(at(req, "url"))),
        docs: text(at(req, "docs")),
        ..Default::default()
    };
    if !r
        .method
        .bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
    {
        notes.push(format!(
            "method {} is not supported and was set to GET",
            r.method
        ));
        r.method = "GET".into();
    }
    for p in js::items(at(req, "params")) {
        let mut f = field(p);
        f.data_type.clear();
        if at(p, "type").as_str() == Some("path") {
            r.path_params.push(f);
        } else {
            r.params.push(f);
        }
    }
    r.headers = fields(at(req, "headers"));
    for h in &mut r.headers {
        h.data_type.clear();
    }
    r.assertions = js::items(at(req, "assertions"))
        .into_iter()
        .map(field)
        .filter(|f| !f.name.trim().is_empty() && !f.value.trim().is_empty())
        .collect();
    r.vars = fields(path(req, "vars.req"));
    r.post_vars = fields(path(req, "vars.res"));
    r.pre_script = text(path(req, "script.req"));
    r.post_script = text(path(req, "script.res"));
    r.tests = text(at(req, "tests"));
    let body = at(req, "body");
    let mode = at(body, "mode").as_str().unwrap_or("none");
    match mode {
        "json" | "text" | "xml" | "sparql" => {
            r.body_type = mode.into();
            r.body = text(at(body, mode));
        }
        "formUrlEncoded" => {
            r.body_type = mode.into();
            r.form = fields(at(body, "formUrlEncoded"));
        }
        "multipartForm" => {
            r.body_type = mode.into();
            r.multipart = js::items(at(body, "multipartForm"))
                .into_iter()
                .map(|p| MultipartField {
                    name: text(at(p, "name")),
                    value: if at(p, "type").as_str() == Some("file") {
                        MultipartValue::Files(match at(p, "value") {
                            Value::Array(a) => a.iter().map(text).collect(),
                            Value::Null => vec![],
                            v => vec![text(v)],
                        })
                    } else {
                        MultipartValue::Text(text(at(p, "value")))
                    },
                    content_type: text(at(p, "contentType")),
                    enabled: at(p, "enabled") != &Value::Bool(false),
                })
                .collect();
        }
        "file" => {
            r.body_type = "file".into();
            r.binary = js::items(at(body, "file"))
                .into_iter()
                .map(|f| BinaryFile {
                    file_path: text(at(f, "filePath")),
                    content_type: text(at(f, "contentType")),
                    selected: at(f, "selected") != &Value::Bool(false),
                })
                .collect();
        }
        "graphql" => {
            r.body_type = "graphql".into();
            r.graphql.query = text(path(body, "graphql.query"));
            r.graphql.variables = graphql_vars(path(body, "graphql.variables"));
        }
        "none" => {}
        other => notes.push(format!("body mode {other} is not supported")),
    }
    if at(item, "type").as_str() == Some("graphql-request") && r.body_type != "graphql" {
        r.body_type = "graphql".into();
    }
    let (mode, auth) = auth_fields(at(req, "auth"), &mut notes);
    r.auth_type = if at(req, "auth").is_null() {
        "inherit".into()
    } else {
        mode
    };
    r.auth = auth;
    let settings = at(item, "settings");
    if let Some(v) = at(settings, "encodeUrl").as_bool() {
        r.settings.encode_url = v;
    }
    if let Some(v) = at(settings, "followRedirects").as_bool() {
        r.settings.follow_redirects = v;
    }
    if let Some(v) = at(settings, "maxRedirects")
        .as_f64()
        .filter(|v| *v >= 0.0 && v.is_finite())
    {
        r.settings.max_redirects = v.trunc().min(usize::MAX as f64) as usize;
    }
    if let Some(v) = at(settings, "forwardAuthorizationHeader").as_bool() {
        r.settings.forward_authorization = v;
    }
    match at(settings, "timeout") {
        Value::Number(n) => {
            r.settings.timeout_ms = n.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64)
        }
        Value::String(s) if s == "inherit" => r.settings.timeout_ms = None,
        _ => {}
    }
    // Bruno's normalizeOmitHeaders: strings only, trimmed.
    if let Some(list) = at(settings, "omitHeaders").as_array() {
        r.settings.omit_headers = bruno_files::normalize_omit_headers(
            list.iter().map(|v| v.as_str().unwrap_or_default()),
        );
        if !bru_names_fit(&r.settings.omit_headers) && format != FileFormat::Yml {
            notes.push("omitted default headers were not imported".into());
            r.settings.omit_headers.clear();
        }
    }
    if at(item, "examples")
        .as_array()
        .is_some_and(|a| !a.is_empty())
    {
        notes.push("response examples were not imported".into());
    }
    let yml = format == FileFormat::Yml;
    r.tags = super::common::sanitize_tags(at(item, "tags"), yml);
    if !yml {
        r.tags.retain(|t| bruno_files::valid_list_item(t));
    }
    (r, notes)
}

/// Whether bru-lang can list these header names (letters, digits, `_`, `-`).
fn bru_names_fit(names: &[String]) -> bool {
    names.iter().all(|n| {
        n.chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    })
}

fn scope_of(request: &Value, docs: &Value, notes: &mut Vec<String>) -> Scope {
    let (auth_type, auth) = if at(request, "auth").is_null() {
        (String::new(), vec![])
    } else {
        auth_fields(at(request, "auth"), notes)
    };
    Scope {
        docs: text(docs),
        vars: fields(path(request, "vars.req")),
        post_vars: fields(path(request, "vars.res")),
        headers: fields(at(request, "headers")),
        auth_type,
        auth,
        pre_script: text(path(request, "script.req")),
        post_script: text(path(request, "script.res")),
        tests: text(at(request, "tests")),
    }
}

/// The longest file or folder name an import writes before its suffix.
const NAME_BYTES: usize = 200;

/// A name made safe for a file or folder, never empty, `.` or `..`, and at
/// most [`NAME_BYTES`] long.
pub fn safe_name(name: &str) -> String {
    // A leading dot would hide the file from the sidebar (dotfiles are
    // skipped), so names like `../x` lose their dots too.
    let mut clean = fsops::sanitize_name(&single_line(name));
    while clean.starts_with('.') {
        clean = fsops::sanitize_name(clean.trim_start_matches('.'));
    }
    // File systems count a name's bytes (255 on most), not its characters:
    // 200 bytes leave room for a " (n)" suffix and the extension.
    let clean = if clean.len() > NAME_BYTES {
        let mut end = NAME_BYTES;
        while !clean.is_char_boundary(end) {
            end -= 1;
        }
        fsops::sanitize_name(&clean[..end])
    } else {
        clean
    };
    if clean.is_empty() || clean == "." || clean == ".." || fsops::name_error(&clean).is_some() {
        "Untitled".into()
    } else {
        clean
    }
}

/// Join `name` to `dir` and check that the result stays directly inside it.
fn child(dir: &Path, name: &str) -> Result<PathBuf> {
    let candidate = Path::new(name);
    let mut parts = candidate.components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(_)), None) => Ok(dir.join(candidate)),
        _ => bail!("unsafe file name {name:?}"),
    }
}

/// `name.ext`, then `name (1).ext`... among names claimed case-insensitively.
fn claim(base: &str, ext: &str, taken: &mut HashSet<String>, dir: &Path) -> String {
    let mut n = 0;
    loop {
        let candidate = if n == 0 {
            format!("{base}{ext}")
        } else {
            format!("{base} ({n}){ext}")
        };
        let key = candidate.to_lowercase();
        if !taken.contains(&key) && fs::symlink_metadata(dir.join(&candidate)).is_err() {
            taken.insert(key);
            return candidate;
        }
        n += 1;
    }
}

struct Writer {
    root: PathBuf,
    format: FileFormat,
    issues: Vec<Issue>,
}

/// File stems a reload reads as the collection's, a folder's or a
/// workspace's own settings, never as a request (`workspace::is_request`).
const SETTINGS_STEMS: [&str; 4] = ["collection", "folder", "opencollection", "workspace"];

impl Writer {
    /// Names a request, folder or script may not take in `dir`, in lower
    /// case: settings files, `bruno.json`, the ignored `node_modules` and,
    /// at the root, the environments folder. An item named like one is
    /// written as `name (1)`.
    fn reserved(&self, dir: &Path) -> HashSet<String> {
        let mut taken: HashSet<String> = SETTINGS_STEMS
            .iter()
            .flat_map(|stem| ["bru", "yml", "yaml"].map(|ext| format!("{stem}.{ext}")))
            .collect();
        taken.insert("bruno.json".into());
        taken.insert("node_modules".into());
        if dir == self.root {
            taken.insert("environments".into());
        }
        taken
    }

    fn ext(&self) -> String {
        format!(".{}", self.format.extension())
    }

    fn note(&mut self, item_path: &str, notes: Vec<String>) {
        for n in notes {
            self.issues.push(Issue::warning(item_path, &n));
        }
    }

    fn inside(&self, path: &Path) -> Result<()> {
        let parent = path.parent().ok_or_else(|| anyhow!("no parent"))?;
        let parent = bruno_files::paths::canonical(parent)?;
        if !bruno_files::paths::within(&parent, &self.root) {
            bail!(
                "refusing to write outside the collection: {}",
                path.display()
            );
        }
        Ok(())
    }

    fn folder_seed(&self, name: &str, seq: usize) -> Result<String> {
        Ok(match self.format {
            FileFormat::Bru => {
                let template = format!(
                    "meta {{\n  name: x\n  seq: {seq}\n}}\n\nauth {{\n  mode: inherit\n}}\n"
                );
                bruno_files::set_meta(
                    Path::new("folder.bru"),
                    &template,
                    Some(&single_line(name)),
                    Some(seq),
                )?
            }
            FileFormat::Yml => {
                let mut info = serde_yaml_ng::Mapping::new();
                info.insert("name".into(), single_line(name).into());
                info.insert("type".into(), "folder".into());
                info.insert("seq".into(), (seq as u64).into());
                let mut doc = serde_yaml_ng::Mapping::new();
                doc.insert("info".into(), info.into());
                format!(
                    "{}\nrequest:\n  auth: inherit\n",
                    serde_yaml_ng::to_string(&doc)?
                )
            }
        })
    }

    fn items(&mut self, items: &Value, dir: &Path, parent_path: &str) {
        let mut taken = self.reserved(dir);
        for (index, item) in js::items(items).into_iter().enumerate() {
            let name = text(at(item, "name"));
            let item_path = if parent_path.is_empty() {
                name.clone()
            } else {
                format!("{parent_path} / {name}")
            };
            let seq = at(item, "seq")
                .as_f64()
                .filter(|s| *s >= 1.0)
                .map_or(index + 1, |s| s as usize);
            let kind = at(item, "type").as_str().unwrap_or("");
            let result = match kind {
                "http-request" | "graphql-request" | "http" | "graphql" => {
                    self.request(item, dir, seq, &mut taken, &item_path)
                }
                "folder" => self.folder(item, dir, seq, &mut taken, &item_path),
                "js" => self.script_file(item, dir, &mut taken),
                "grpc-request" | "ws-request" | "grpc" | "ws" => Err(anyhow!(
                    "{} requests are not imported yet",
                    if kind.starts_with("grpc") {
                        "gRPC"
                    } else {
                        "WebSocket"
                    }
                )),
                other => Err(anyhow!("unknown item type {other:?}")),
            };
            if let Err(e) = result {
                self.issues
                    .push(Issue::error(&item_path, &format!("{e:#}")));
            }
        }
    }

    fn request(
        &mut self,
        item: &Value,
        dir: &Path,
        seq: usize,
        taken: &mut HashSet<String>,
        item_path: &str,
    ) -> Result<()> {
        let (request, notes) = request_of(item, self.format);
        self.note(item_path, notes);
        let base = match at(item, "filename").as_str() {
            Some(f) if !f.trim().is_empty() => {
                let f = f.trim();
                f.strip_suffix(".bru")
                    .or_else(|| f.strip_suffix(".yml"))
                    .unwrap_or(f)
                    .to_owned()
            }
            _ => request.name.clone(),
        };
        let file = claim(&safe_name(&base), &self.ext(), taken, dir);
        let target = child(dir, &file)?;
        self.inside(&target)?;
        match Document::create_in_sequence(&target, request.clone(), seq) {
            Ok(_) => Ok(()),
            Err(first) => {
                // Write what the native editors can store, and say what was dropped.
                let mut simpler = request;
                simpler.auth_type = "inherit".into();
                simpler.auth.clear();
                Document::create_in_sequence(&target, simpler, seq)
                    .map(|_| {
                        self.issues.push(Issue::warning(
                            item_path,
                            &format!("authentication was not imported: {first}"),
                        ))
                    })
                    .with_context(|| format!("{first}"))
            }
        }
    }

    fn folder(
        &mut self,
        item: &Value,
        dir: &Path,
        seq: usize,
        taken: &mut HashSet<String>,
        item_path: &str,
    ) -> Result<()> {
        let name = text(at(item, "name"));
        let base = match at(item, "filename").as_str() {
            Some(f) if !f.trim().is_empty() => f.to_owned(),
            _ => name.clone(),
        };
        let dirname = claim(&safe_name(&base), "", taken, dir);
        let folder = child(dir, &dirname)?;
        self.inside(&folder)?;
        fs::create_dir(&folder).with_context(|| format!("create {}", folder.display()))?;
        let root = at(item, "root");
        let file = format!("folder.{}", self.format.extension());
        let seed = self.folder_seed(if name.is_empty() { &dirname } else { &name }, seq)?;
        let folder_path = child(&folder, &file)?;
        write_new(&folder_path, &seed)?;
        let mut notes = vec![];
        let scope = scope_of(at(root, "request"), at(root, "docs"), &mut notes);
        let mut settings = FolderSettings::open(&folder, (&file, seed))?;
        let tags =
            super::common::sanitize_tags(path(root, "meta.tags"), self.format == FileFormat::Yml);
        let auth_backup = (scope.auth_type.clone(), scope.auth.clone());
        let mut wanted = scope;
        if wanted.auth_type.is_empty() {
            wanted.auth_type = settings.scope().auth_type.clone();
        }
        *settings.scope_mut() = wanted;
        *settings.tags_mut() = tags
            .into_iter()
            .filter(|t| self.format == FileFormat::Yml || bruno_files::valid_list_item(t))
            .collect();
        if let Err(e) = settings.save() {
            settings.scope_mut().auth_type = "inherit".into();
            settings.scope_mut().auth.clear();
            settings
                .save()
                .with_context(|| format!("folder settings: {e}"))?;
            notes.push(format!(
                "folder authentication {} was not imported: {e}",
                auth_backup.0
            ));
        }
        self.note(item_path, notes);
        self.items(at(item, "items"), &folder, item_path);
        Ok(())
    }

    fn script_file(&mut self, item: &Value, dir: &Path, taken: &mut HashSet<String>) -> Result<()> {
        let name = match at(item, "filename").as_str() {
            Some(f) if !f.trim().is_empty() => f.to_owned(),
            _ => format!("{}.js", text(at(item, "name"))),
        };
        let safe = safe_name(&name);
        let base = safe.strip_suffix(".js").unwrap_or(&safe);
        let file = claim(base, ".js", taken, dir);
        let target = child(dir, &file)?;
        self.inside(&target)?;
        write_new(&target, &text(at(item, "fileContent")))?;
        Ok(())
    }

    fn environments(&mut self, envs: &Value) {
        let mut taken: HashSet<String> = HashSet::new();
        for env in js::items(envs) {
            let name = text(at(env, "name"));
            let imported = ImportedEnv {
                name: name.clone(),
                variables: js::items(at(env, "variables"))
                    .into_iter()
                    .map(|v| EnvVar {
                        name: text(at(v, "name")),
                        value: match at(v, "value") {
                            Value::String(s) => s.clone(),
                            Value::Null => String::new(),
                            other => js::string_of(other),
                        },
                        enabled: at(v, "enabled") != &Value::Bool(false),
                        secret: truthy(at(v, "secret")),
                        data_type: bruno_files::stored_data_type(
                            at(v, "dataType").as_str().unwrap_or(""),
                        )
                        .to_owned(),
                        description: text(at(v, "description")),
                    })
                    .collect(),
                color: at(env, "color").as_str().map(str::to_owned),
                parent: None,
                file_name: String::new(),
            };
            let envs_dir = self.root.join("environments");
            let file = claim(&safe_name(&name), &self.ext(), &mut taken, &envs_dir);
            if let Err(e) = EnvironmentDocument::create_seeded(&self.root, &file, &imported.seed())
            {
                self.issues
                    .push(Issue::error(&format!("Environment {name}"), &e.to_string()));
            } else if imported
                .variables
                .iter()
                .any(|v| v.secret && !v.value.is_empty())
            {
                self.issues.push(Issue::warning(
                    &format!("Environment {name}"),
                    "secret values were not imported; set them in a .env file or as system environment variables",
                ));
            }
        }
    }
}

fn bruno_json(collection: &Value, name: &str) -> Value {
    let mut config = match at(collection, "brunoConfig") {
        Value::Object(m) => Value::Object(m.clone()),
        _ => json!({"type": "collection", "ignore": ["node_modules", ".git"]}),
    };
    let version = config.get("version").cloned();
    config["name"] = name.into();
    config["version"] = "1".into();
    if let Some(v) = version.filter(|v| v != "1" && truthy(v)) {
        config["collectionVersion"] = v;
    }
    config
}

fn opencollection_yml(collection: &Value, name: &str) -> Result<String> {
    let config = at(collection, "brunoConfig");
    let ignore: Vec<String> = match at(config, "ignore").as_array() {
        Some(a) => a.iter().map(text).collect(),
        None => vec!["node_modules".into(), ".git".into()],
    };
    let mut doc = serde_yaml_ng::Mapping::new();
    doc.insert("opencollection".into(), "1.0.0".into());
    let mut info = serde_yaml_ng::Mapping::new();
    info.insert("name".into(), single_line(name).into());
    if let Some(v) = at(config, "version").as_str().filter(|v| !v.is_empty()) {
        info.insert("version".into(), v.into());
    }
    doc.insert("info".into(), info.into());
    doc.insert("bundled".into(), false.into());
    let openapi = at(config, "openapi").clone();
    if !ignore.is_empty() || openapi.is_array() {
        let mut bruno = serde_yaml_ng::Mapping::new();
        bruno.insert(
            "ignore".into(),
            ignore
                .into_iter()
                .map(serde_yaml_ng::Value::from)
                .collect::<Vec<_>>()
                .into(),
        );
        if openapi.is_array() {
            bruno.insert("openapi".into(), serde_yaml_ng::to_value(&openapi)?);
        }
        let mut ext = serde_yaml_ng::Mapping::new();
        ext.insert("bruno".into(), bruno.into());
        doc.insert("extensions".into(), ext.into());
    }
    Ok(serde_yaml_ng::to_string(&doc)?)
}

/// The folder name an import of `name` takes in `location`: `name`, then
/// `name - 1`, `name - 2`... (Bruno's `findUniqueFolderName`).
pub fn collection_folder(location: &Path, name: &str) -> (String, String) {
    let base = safe_name(name);
    let mut counter = 0;
    loop {
        let display = if counter == 0 {
            name.to_owned()
        } else {
            format!("{name} - {counter}")
        };
        let mut folder = safe_name(&display);
        if counter > 0 && folder == base {
            // The suffix fell past the length cap: put it after the capped name.
            folder = format!("{base} - {counter}");
        }
        if fs::symlink_metadata(location.join(&folder)).is_err() {
            return (display, folder);
        }
        counter += 1;
    }
}

/// Make the new collection folder for `requested` in `location`, fill it,
/// and remove it again when filling fails, so a failed import leaves
/// nothing behind.
fn into_new_folder(
    location: &Path,
    requested: &str,
    fill: impl FnOnce(&Path, &str) -> Result<Vec<Issue>>,
) -> Result<Written> {
    let location = bruno_files::paths::canonical(location)
        .with_context(|| format!("The location {} does not exist", location.display()))?;
    if !location.is_dir() {
        bail!("The location {} is not a folder", location.display());
    }
    let requested = match requested.trim() {
        "" => "Untitled Collection".to_owned(),
        n => single_line(n),
    };
    let (name, folder) = collection_folder(&location, &requested);
    let root = child(&location, &folder)?;
    fs::create_dir(&root).with_context(|| format!("create {}", root.display()))?;
    let result = bruno_files::paths::canonical(&root)
        .map_err(anyhow::Error::from)
        .and_then(|root| Ok((fill(&root, &name)?, root)));
    match result {
        Ok((issues, root)) => Ok(Written {
            root,
            name,
            issues,
            packages: None,
        }),
        Err(e) => {
            let _ = fs::remove_dir_all(&root);
            Err(e)
        }
    }
}

/// Write `collection` into a new folder in `location`.
pub fn write_collection(
    collection: &Value,
    location: &Path,
    format: FileFormat,
) -> Result<Written> {
    into_new_folder(location, &text(at(collection, "name")), |root, name| {
        fill(collection, root, name, format)
    })
}

/// Store the collection-level scope (and its auth in its own file) of a
/// new collection. Settings are written when `always` or when the scope
/// holds anything; auth the editors cannot store becomes a note.
fn collection_scope(
    root: &Path,
    scope: &Scope,
    always: bool,
    notes: &mut Vec<String>,
) -> Result<()> {
    let has_settings = !scope.docs.is_empty()
        || !scope.vars.is_empty()
        || !scope.post_vars.is_empty()
        || !scope.headers.is_empty()
        || !scope.pre_script.is_empty()
        || !scope.post_script.is_empty()
        || !scope.tests.is_empty();
    if always || has_settings {
        let mut settings = CollectionSettings::open(root)?;
        let current = settings.scope().clone();
        *settings.scope_mut() = Scope {
            auth_type: current.auth_type,
            auth: current.auth,
            ..scope.clone()
        };
        settings.save().context("collection settings")?;
    }
    if !matches!(scope.auth_type.as_str(), "" | "none" | "inherit") {
        let mut auth = CollectionAuth::open(root)?;
        auth.request_mut().auth_type = scope.auth_type.clone();
        auth.request_mut().auth = scope.auth.clone();
        if let Err(e) = auth.save() {
            notes.push(format!("collection authentication was not imported: {e}"));
        }
    }
    Ok(())
}

fn fill(collection: &Value, root: &Path, name: &str, format: FileFormat) -> Result<Vec<Issue>> {
    match format {
        FileFormat::Bru => {
            let text = serde_json::to_string_pretty(&bruno_json(collection, name))?;
            write_new(&root.join("bruno.json"), &text)?;
        }
        FileFormat::Yml => write_new(
            &root.join("opencollection.yml"),
            &opencollection_yml(collection, name)?,
        )?,
    }
    let mut writer = Writer {
        root: root.to_owned(),
        format,
        issues: vec![],
    };
    let croot = at(collection, "root");
    let mut notes = vec![];
    let scope = scope_of(at(croot, "request"), at(croot, "docs"), &mut notes);
    collection_scope(root, &scope, false, &mut notes)?;
    writer.note("Collection", notes);
    writer.items(at(collection, "items"), root, "");
    writer.environments(at(collection, "environments"));
    Ok(writer.issues)
}

// ---------------------------------------------------------------------------
// OpenCollection single files and Bruno ZIP archives

fn yaml_of(v: &Value) -> Result<String> {
    Ok(serde_yaml_ng::to_string(v)?)
}

fn without(v: &Value, keys: &[&str]) -> Value {
    let mut out = v.clone();
    if let Some(m) = out.as_object_mut() {
        for k in keys {
            m.shift_remove(*k);
        }
    }
    out
}

/// Read a scope from OpenCollection YAML text by way of a scratch file.
fn scope_from_yaml(text: &str, file: &str) -> Result<(Scope, Vec<String>)> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(file);
    fs::write(&path, text)?;
    let scope = if file == "opencollection.yml" {
        bruno_files::read_collection(dir.path())?
    } else {
        bruno_files::read_scope(&path)?
    };
    let tags = if file == "folder.yml" {
        let mut settings = FolderSettings::open(dir.path(), ("folder.yml", text.to_owned()))?;
        settings.tags_mut().clone()
    } else {
        vec![]
    };
    Ok((scope, tags))
}

impl Writer {
    fn oc_items(&mut self, items: &Value, dir: &Path, parent_path: &str) {
        let mut taken = self.reserved(dir);
        for (index, item) in js::items(items).into_iter().enumerate() {
            let info = at(item, "info");
            let name = text(at(info, "name"));
            let item_path = if parent_path.is_empty() {
                name.clone()
            } else {
                format!("{parent_path} / {name}")
            };
            let seq = at(info, "seq")
                .as_f64()
                .filter(|s| *s >= 1.0)
                .map_or(index + 1, |s| s as usize);
            let kind = match at(info, "type").as_str() {
                Some(k) => k.to_owned(),
                None if item.get("items").is_some() => "folder".into(),
                None if item.get("http").is_some() => "http".into(),
                None if item.get("graphql").is_some() => "graphql".into(),
                None if item.get("grpc").is_some() => "grpc".into(),
                None if item.get("websocket").is_some() => "websocket".into(),
                None if item.get("script").is_some() => "script".into(),
                None => String::new(),
            };
            let result = match kind.as_str() {
                "folder" => self.oc_folder(item, dir, seq, &mut taken, &item_path),
                "http" | "graphql" | "grpc" | "websocket" | "ws" => {
                    self.oc_request(item, &kind, dir, seq, &mut taken)
                }
                "script" => {
                    let js_item =
                        json!({"type": "js", "name": name, "fileContent": at(item, "script")});
                    self.script_file(&js_item, dir, &mut taken)
                }
                other => Err(anyhow!("unknown item type {other:?}")),
            };
            if let Err(e) = result {
                self.issues
                    .push(Issue::error(&item_path, &format!("{e:#}")));
            }
        }
    }

    fn oc_request(
        &mut self,
        item: &Value,
        kind: &str,
        dir: &Path,
        seq: usize,
        taken: &mut HashSet<String>,
    ) -> Result<()> {
        let name = text(path(item, "info.name"));
        let mut item = item.clone();
        item["info"]["seq"] = json!(seq);
        let yaml = yaml_of(&item)?;
        let file = claim(&safe_name(&name), &self.ext(), taken, dir);
        let target = child(dir, &file)?;
        self.inside(&target)?;
        match (self.format, kind) {
            (FileFormat::Yml, "http" | "graphql") => {
                // Check that it reads, then keep everything it holds.
                bruno_files::parse_request(&target, &yaml)?;
                write_new(&target, &yaml)
            }
            (FileFormat::Yml, _) => write_new(&target, &yaml),
            (FileFormat::Bru, "http" | "graphql") => {
                let mut request = bruno_files::parse_request(Path::new("item.yml"), &yaml)?;
                if !request.name.trim().is_empty() {
                    request.name = request.name.trim().to_owned();
                }
                Document::create_in_sequence(&target, request, seq)?;
                Ok(())
            }
            (FileFormat::Bru, _) => {
                bail!("{kind} requests can be imported into OpenCollection (YAML) collections only")
            }
        }
    }

    fn oc_folder(
        &mut self,
        item: &Value,
        dir: &Path,
        seq: usize,
        taken: &mut HashSet<String>,
        item_path: &str,
    ) -> Result<()> {
        let name = text(path(item, "info.name"));
        let dirname = claim(&safe_name(&name), "", taken, dir);
        let folder = child(dir, &dirname)?;
        self.inside(&folder)?;
        fs::create_dir(&folder)?;
        let mut meta = without(item, &["items"]);
        meta["info"]["seq"] = json!(seq);
        meta["info"]["type"] = "folder".into();
        let yaml = yaml_of(&meta)?;
        match self.format {
            FileFormat::Yml => {
                let file = folder.join("folder.yml");
                write_new(&file, &yaml)?;
                bruno_files::read_scope(&file)?;
            }
            FileFormat::Bru => {
                let (scope, tags) = scope_from_yaml(&yaml, "folder.yml")?;
                let seed = self.folder_seed(&name, seq)?;
                write_new(&folder.join("folder.bru"), &seed)?;
                let mut settings = FolderSettings::open(&folder, ("folder.bru", seed))?;
                *settings.scope_mut() = scope;
                *settings.tags_mut() = tags
                    .into_iter()
                    .filter(|t| bruno_files::valid_list_item(t))
                    .collect();
                settings.save()?;
            }
        }
        self.oc_items(at(item, "items"), &folder, item_path);
        Ok(())
    }
}

fn write_new(path: &Path, text: &str) -> Result<()> {
    crate::fsops::create_file(path, text)?;
    Ok(())
}

fn oc_environments(bundle: &Value) -> Value {
    Value::Array(
        js::items(path(bundle, "config.environments"))
            .into_iter()
            .map(|env| {
                json!({
                    "name": at(env, "name"),
                    "color": at(env, "color"),
                    "variables": js::items(at(env, "variables")).into_iter().map(|v| {
                        let value = match at(v, "value") {
                            Value::Object(m) => m.get("data").cloned().unwrap_or(Value::Null),
                            other => other.clone(),
                        };
                        json!({
                            "name": at(v, "name"), "value": value,
                            "enabled": at(v, "disabled") != &Value::Bool(true),
                            "secret": truthy(at(v, "secret")),
                            "description": match at(v, "description") {
                                Value::Object(m) => m.get("content").cloned().unwrap_or(Value::Null),
                                other => other.clone(),
                            }
                        })
                    }).collect::<Vec<_>>()
                })
            })
            .collect(),
    )
}

/// Write a single-file OpenCollection (YAML) export as a collection.
pub fn write_opencollection(
    bundle: &Value,
    location: &Path,
    format: FileFormat,
) -> Result<Written> {
    into_new_folder(location, &text(path(bundle, "info.name")), |root, name| {
        let mut top = without(bundle, &["items", "bundled"]);
        top["info"]["name"] = name.into();
        top["bundled"] = false.into();
        if let Some(config) = top.get_mut("config").and_then(Value::as_object_mut) {
            config.shift_remove("environments");
            if config.is_empty() {
                top.as_object_mut().expect("object").shift_remove("config");
            }
        }
        let top_yaml = yaml_of(&top)?;
        let mut writer = Writer {
            root: root.to_owned(),
            format,
            issues: vec![],
        };
        match format {
            FileFormat::Yml => {
                write_new(&root.join("opencollection.yml"), &top_yaml)?;
                bruno_files::read_collection(root)?;
            }
            FileFormat::Bru => {
                let config = json!({"version": "1", "name": name, "type": "collection", "ignore": path(&top, "extensions.bruno.ignore").as_array().cloned().unwrap_or_else(|| vec!["node_modules".into(), ".git".into()])});
                write_new(
                    &root.join("bruno.json"),
                    &serde_json::to_string_pretty(&config)?,
                )?;
                let (scope, _) = scope_from_yaml(&top_yaml, "opencollection.yml")?;
                let mut notes = vec![];
                collection_scope(root, &scope, true, &mut notes)?;
                writer.note("Collection", notes);
            }
        }
        writer.oc_items(at(bundle, "items"), root, "");
        writer.environments(&oc_environments(bundle));
        Ok(writer.issues)
    })
}

/// Extract a Bruno collection ZIP into a new folder of `location`
/// (`renderer:import-collection-zip`); `.git` is left out.
pub fn write_zip(bytes: &[u8], fallback_name: &str, location: &Path) -> Result<Written> {
    let location = bruno_files::paths::canonical(location)
        .with_context(|| format!("The location {} does not exist", location.display()))?;
    let files = super::zip::read(bytes)?;
    let tops: HashSet<String> = files
        .iter()
        .filter_map(|f| {
            f.path
                .components()
                .next()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
        })
        .collect();
    let single = tops.len() == 1 && files.iter().all(|f| f.path.components().count() > 1);
    let strip = |p: &Path| -> PathBuf {
        if single {
            p.components().skip(1).collect()
        } else {
            p.to_owned()
        }
    };
    let files: Vec<super::zip::File> = files
        .into_iter()
        .map(|f| super::zip::File {
            path: strip(&f.path),
            contents: f.contents,
        })
        .filter(|f| {
            !f.path
                .components()
                .any(|c| super::zip::is_git_name(&c.as_os_str().to_string_lossy()))
        })
        .collect();
    let find = |name: &str| files.iter().find(|f| f.path == Path::new(name));
    let name = if let Some(f) = find("opencollection.yml") {
        serde_yaml_ng::from_slice::<Value>(&f.contents)
            .ok()
            .and_then(|v| path(&v, "info.name").as_str().map(str::to_owned))
    } else if let Some(f) = find("bruno.json") {
        serde_json::from_slice::<Value>(&f.contents)
            .ok()
            .and_then(|v| at(&v, "name").as_str().map(str::to_owned))
    } else {
        bail!(
            "Invalid collection: Neither bruno.json nor opencollection.yml found in the ZIP file"
        );
    };
    let name = name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| {
        if fallback_name.is_empty() {
            "Imported Collection".into()
        } else {
            fallback_name.to_owned()
        }
    });
    into_new_folder(&location, &name, |root, _| {
        super::zip::extract(&files, root)?;
        Ok(vec![])
    })
}

/// Import a recognized source into `location`.
pub fn import(
    source: &super::detect::Source,
    options: &super::detect::ImportOptions,
    location: &Path,
) -> Result<Written> {
    use super::detect::Kind;
    match source.kind {
        Kind::BrunoZip => {
            let bytes = source
                .zip
                .as_ref()
                .ok_or_else(|| anyhow!("missing archive"))?;
            write_zip(bytes, &source.zip_name, location)
        }
        Kind::OpenCollection => write_opencollection(&source.data, location, options.format),
        _ => {
            let (collection, mut issues) = super::detect::convert(source, options)?;
            let mut written = write_collection(&collection, location, options.format)?;
            if source.kind == Kind::OpenApi && at(&collection["brunoConfig"], "openapi").is_array()
            {
                // B18: the synced spec and its sync metadata, as Bruno
                // stores them after an import with Check for Spec Updates.
                let content = source.raw.as_deref().map_or_else(
                    || crate::openapi_sync::merge::js_json(&source.data, 2),
                    str::to_owned,
                );
                let specs = crate::openapi_sync::store::default_specs_dir()
                    .map(crate::openapi_sync::store::Specs::new);
                if let Err(e) = crate::openapi_sync::engine::after_import(
                    specs.as_ref(),
                    &written.root,
                    &content,
                ) {
                    issues.push(Issue::warning("", &format!("OpenAPI sync: {e:#}")));
                }
            }
            issues.append(&mut written.issues);
            written.issues = issues;
            written.packages = collection.get("packageReport").cloned();
            Ok(written)
        }
    }
}

#[cfg(test)]
mod b21_tests {
    use super::*;

    #[test]
    fn imported_omit_headers_are_kept() {
        let item = serde_json::json!({
            "type": "http-request",
            "name": "r",
            "request": {"method": "GET", "url": "https://x.test"},
            "settings": {"omitHeaders": [" User-Agent ", "", 7, "Accept"]}
        });
        let (request, notes) = request_of(&item, FileFormat::Bru);
        assert_eq!(request.settings.omit_headers, ["User-Agent", "Accept"]);
        assert!(!notes.iter().any(|n| n.contains("omitted default headers")));
        // A name bru-lang cannot list is left out of a .bru file, with a note.
        let item = serde_json::json!({
            "type": "http-request",
            "name": "r",
            "request": {"method": "GET", "url": "https://x.test"},
            "settings": {"omitHeaders": ["X Odd"]}
        });
        let (request, notes) = request_of(&item, FileFormat::Bru);
        assert!(request.settings.omit_headers.is_empty());
        assert!(notes.iter().any(|n| n.contains("omitted default headers")));
        let (request, _) = request_of(&item, FileFormat::Yml);
        assert_eq!(request.settings.omit_headers, ["X Odd"]);
    }

    /// An imported request with omitted headers and no other settings is
    /// written with the whole settings block, and reads back the same.
    #[test]
    fn imported_omit_headers_reach_the_bru_file() {
        let item = serde_json::json!({
            "type": "http-request",
            "name": "r",
            "request": {"method": "GET", "url": "https://x.test"},
            "settings": {"omitHeaders": ["User-Agent"]}
        });
        let (request, _) = request_of(&item, FileFormat::Bru);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("r.bru");
        Document::create_in_sequence(&path, request.clone(), 1).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("settings {\n  encodeUrl: false\n  timeout: inherit\n  omitHeaders: [\n    User-Agent\n  ]\n}"),
            "{text}"
        );
        assert_eq!(Document::open(&path).unwrap().request, request);
    }
}
