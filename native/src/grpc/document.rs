use anyhow::{bail, ensure, Context, Result};
use bruno_files::atomic::Access;
use serde_yaml_ng::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

mod bru;
mod yaml;

#[derive(Clone, PartialEq, Default)]
pub(super) struct Row {
    pub name: String,
    pub value: String,
    pub disabled: bool,
    // Keep annotations and extension keys with the row when adjacent rows are deleted.
    pub(super) annotation: String,
    pub(super) extra: Value,
}

impl Row {
    pub fn message(number: usize) -> Self {
        Self {
            name: format!("message {number}"),
            value: "{}".into(),
            ..Default::default()
        }
    }
}

#[derive(Clone, PartialEq, Default)]
pub(super) struct Request {
    pub name: String,
    pub url: String,
    pub proto: String,
    pub method: String,
    pub kind: String,
    pub metadata: Vec<Row>,
    pub messages: Vec<Row>,
    pub vars: BTreeMap<String, String>,
    pub auth: String,
    pub auth_fields: Vec<bruno_files::Field>,
    pub scripts: BTreeMap<String, String>,
    /// The Docs tab's Markdown.
    pub docs: String,
}

pub(super) const PHASES: [(&str, &str); 5] = [
    ("grpc:before-call-start", "Before call"),
    ("grpc:before-message-send", "Before message send"),
    ("grpc:after-message-receive", "After message receive"),
    ("grpc:after-call-end", "After call"),
    ("tests", "Tests"),
];

pub(crate) fn auth_keys(mode: &str) -> &'static [&'static str] {
    match mode {
        "basic" => &["username", "password"],
        "bearer" => &["token"],
        "apikey" | "apiKey" => &["key", "value", "placement"],
        "wsse" => &["username", "password"],
        "oauth2" => bruno_files::auth_fields("oauth2"),
        _ => &[],
    }
}

impl Request {
    pub fn set_auth(&mut self, mode: &str) {
        self.auth = mode.into();
        if mode == "oauth2" {
            self.auth_fields = crate::oauth2::defaults();
            self.sort_auth();
            return;
        }
        self.auth_fields = auth_keys(mode)
            .iter()
            .map(|&name| bruno_files::Field {
                data_type: String::new(),
                description: String::new(),
                name: name.into(),
                value: if name == "placement" {
                    "header".into()
                } else {
                    String::new()
                },
                enabled: true,
            })
            .collect();
    }

    pub fn set_auth_field(&mut self, name: &str, value: String) {
        if let Some(field) = self.auth_fields.iter_mut().find(|field| field.name == name) {
            field.value = value;
            field.enabled = true;
        } else {
            self.auth_fields.push(bruno_files::Field {
                data_type: String::new(),
                description: String::new(),
                name: name.into(),
                value,
                enabled: true,
            });
            self.sort_auth();
        }
    }

    fn sort_auth(&mut self) {
        let keys = auth_keys(&self.auth);
        self.auth_fields
            .sort_by_key(|field| keys.iter().position(|&name| name == field.name));
    }

    pub fn add_script(&mut self, phase: &str, code: &str) {
        if PHASES.iter().any(|&(key, _)| key == phase) && !code.trim().is_empty() {
            let source = self.scripts.entry(phase.to_owned()).or_default();
            if !source.is_empty() {
                source.push('\n');
            }
            source.push_str(code);
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Document {
    pub path: Option<PathBuf>,
    pub(super) request: Request,
    original: Request,
    source: String,
}

fn is_bru(path: &Path) -> Result<bool> {
    match path.extension().and_then(|x| x.to_str()) {
        Some("bru") => Ok(true),
        Some("yml" | "yaml") => Ok(false),
        _ => bail!("Choose a .bru, .yml or .yaml file"),
    }
}

/// A new gRPC request as Bruno writes it; `None` where its writer would
/// differ (a multi-line value, or no URL in .bru, which drops the block).
fn fresh_text(bru: bool, name: &str, url: &str) -> Option<String> {
    if [name, url].iter().any(|v| v.contains(['\n', '\r'])) {
        return None;
    }
    if bru {
        (!url.is_empty()).then(|| {
            format!(
                "meta {{\n  name: {name}\n  type: grpc\n  seq: 1\n}}\n\ngrpc {{\n  url: {url}\n  body: grpc\n  auth: inherit\n}}\n\nbody:grpc {{\n  name: message 1\n  content: '''\n    {{}}\n  '''\n}}\n"
            )
        })
    } else {
        let (name, url) = (
            crate::ws::yaml_scalar(name, false),
            crate::ws::yaml_scalar(url, false),
        );
        Some(format!(
            "info:\n  name: {name}\n  type: grpc\n  seq: 1\n\ngrpc:\n  url: {url}\n  method: \"\"\n  message:\n    - title: message 1\n      message: \"{{}}\"\n  auth: inherit\n"
        ))
    }
}

fn parse(bru: bool, text: &str) -> Result<Request> {
    let text = text.trim_start_matches('\u{feff}');
    if bru {
        bru::parse(text)
    } else {
        yaml::parse(text)
    }
}

impl Document {
    /// The request's own variables, for the editors' variable colours.
    pub(crate) fn variables(&self) -> Vec<bruno_files::Field> {
        self.request
            .vars
            .iter()
            .map(|(name, value)| bruno_files::Field {
                name: name.clone(),
                value: value.clone(),
                enabled: true,
                ..Default::default()
            })
            .collect()
    }

    /// Bruno's `newGrpcRequest`: a new file at `path` (never replacing one)
    /// with the name and URL, inheriting auth, and one `{}` message.
    pub(crate) fn create_file(path: &Path, name: &str, url: &str) -> Result<()> {
        let mut doc = Self::new();
        doc.request.name = name.into();
        doc.request.url = url.into();
        doc.request.kind.clear();
        doc.request.auth = "inherit".into();
        // Bruno's bytes for a new request (bruno-lang `jsonToBru` /
        // bruno-filestore `stringifyGrpcRequest`), where they read back as
        // the same request; otherwise the general writer.
        let bru = is_bru(path)?;
        if let Some(text) = fresh_text(bru, name, url) {
            let mut expected = doc.request.clone();
            expected.sort_auth();
            if parse(bru, &text).ok() == Some(expected) {
                return crate::fsops::create_new(path, &text);
            }
        }
        doc.save(path)
    }

    pub fn new() -> Self {
        let request = Request {
            name: "Untitled".into(),
            url: "grpc://localhost:50051".into(),
            messages: vec![Row::message(1)],
            kind: "unary".into(),
            ..Default::default()
        };
        Self {
            original: request.clone(),
            request,
            ..Default::default()
        }
    }

    pub fn open(path: &Path) -> Result<Self> {
        let bru = is_bru(path)?;
        ensure!(
            path.symlink_metadata()?.is_file(),
            "Expected a regular file"
        );
        let source = fs::read_to_string(path)?;
        let request = parse(bru, &source)?;
        Ok(Self {
            request: request.clone(),
            original: request,
            path: Some(bruno_files::paths::canonical(path)?),
            source,
        })
    }

    /// Whether `other` was read from or saved to the same file with the
    /// same request as this document.
    pub(crate) fn same_base(&self, other: &Self) -> bool {
        self.path == other.path && self.original == other.original
    }

    /// Take the file's bytes as they are now as the base, where the request
    /// in them is the one last read or saved (the app itself rewrote other
    /// parts of the file, such as its sequence), so unsaved edits still
    /// save. [`bruno_files::Error::Stale`] when the request in it changed.
    pub(crate) fn rebase(&mut self) -> Result<()> {
        let path = self.path.clone().context("The request is not saved yet")?;
        ensure!(
            path.symlink_metadata()?.is_file(),
            "Expected a regular file"
        );
        let source = fs::read_to_string(&path)?;
        if parse(is_bru(&path)?, &source)? != self.original {
            return Err(bruno_files::Error::Stale.into());
        }
        self.source = source;
        Ok(())
    }

    /// The base bytes of `other`, a rebased copy of this document.
    pub(crate) fn adopt_base(&mut self, other: Self) {
        self.source = other.source;
    }

    /// Take the file as it is on disk now as the base, whatever changed in
    /// it, so the next save writes this request over it (Overwrite).
    pub(crate) fn take_disk_base(&mut self) -> Result<()> {
        let path = self.path.clone().context("The request is not saved yet")?;
        ensure!(
            path.symlink_metadata()?.is_file(),
            "Expected a regular file"
        );
        let source = fs::read_to_string(&path)?;
        self.original = parse(is_bru(&path)?, &source)?;
        self.source = source;
        Ok(())
    }

    /// The request's URL.
    #[cfg(test)]
    pub(crate) fn url(&self) -> &str {
        &self.request.url
    }

    /// Change the URL, as typing in the URL bar would.
    #[cfg(test)]
    pub(crate) fn edit_url(&mut self, url: &str) {
        self.request.url = url.into();
    }

    /// The request's name.
    pub fn name(&self) -> &str {
        &self.request.name
    }

    pub fn dirty(&self) -> bool {
        self.request != self.original
    }

    pub fn message(&self, index: usize) -> String {
        self.request
            .messages
            .get(index)
            .map(|r| r.value.clone())
            .unwrap_or_else(|| "{}".into())
    }

    pub fn save(&mut self, path: &Path) -> Result<()> {
        let bru = is_bru(path)?;
        let creating = self.path.is_none();
        if !creating {
            let real = bruno_files::paths::canonical(path)?;
            ensure!(
                self.path
                    .as_deref()
                    .is_some_and(|p| bruno_files::paths::same(p, &real)),
                "Save to the original file"
            );
            if !self.dirty() {
                return Ok(());
            }
        }
        let (source, original) = if creating {
            let template = if bru { bru::TEMPLATE } else { yaml::TEMPLATE };
            (template, parse(bru, template)?)
        } else {
            (
                self.source.trim_start_matches('\u{feff}'),
                self.original.clone(),
            )
        };
        let mut desired = self.request.clone();
        desired.scripts.retain(|_, code| !code.trim().is_empty());
        if bru {
            // Bruno's docs block skips empty lines after its brace.
            desired.docs = desired.docs.trim_start_matches(['\r', '\n']).to_owned();
        }
        desired.sort_auth();
        let mut output = if bru {
            bru::edit(source, &original, &desired)?
        } else {
            yaml::edit(source, &original, &desired)?
        };
        if self.source.starts_with('\u{feff}') {
            output.insert(0, '\u{feff}');
        }
        let parsed = parse(bru, &output)?;
        ensure!(parsed == desired, "This edit would change the request on reload. Check fields, scripts and message delimiters.");

        if creating {
            bruno_files::atomic::write_new(path, output.as_bytes(), Access::Private)
                .context("Choose a new filename")?;
        } else {
            crate::ws::replace_saved(path, &self.source, &output)?;
        }
        self.request = desired;
        self.original = parsed;
        self.source = output;
        self.path = Some(bruno_files::paths::canonical(path).unwrap_or_else(|_| path.into()));
        Ok(())
    }
}

/// B22 "Migrate to YML": the `.yml` text of a gRPC `.bru` request, written
/// by the YAML writer through a new file at `staging` (a free path in a
/// private folder, removed again) and read back. Scripts pass through
/// `rewrite`. Its variables and assertions are left out: the migration
/// adds them in Bruno's YML form
/// (`bruno_files::convert::add_protocol_extras`).
pub(crate) fn bru_to_yml(
    bru_text: &str,
    staging: &Path,
    rewrite: impl Fn(&str) -> String,
) -> Result<String> {
    let mut request = parse(true, bru_text)?;
    request.vars.clear();
    for code in request.scripts.values_mut() {
        *code = rewrite(code);
    }
    let mut doc = Document::new();
    doc.request = request;
    let saved = doc.save(staging);
    let text = fs::read_to_string(staging);
    let _ = fs::remove_file(staging);
    saved?;
    let text = text?;
    let mut expected = doc.request.clone();
    expected.scripts.retain(|_, code| !code.trim().is_empty());
    ensure!(
        parse(false, &text)? == expected,
        "The request would change in YML"
    );
    Ok(text)
}

#[cfg(test)]
mod roundtrip;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_edit_reload_and_detect_conflicts() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for ext in ["bru", "yml", "yaml"] {
            let path = dir.path().join(format!("Echo.{ext}"));
            let mut doc = Document::new();
            doc.request.name = "Echo".into();
            doc.request.proto = "apis/hello.proto".into();
            doc.request.url = "{{host}}".into();
            doc.request.method = "/hello.Greeter/Echo".into();
            doc.request.kind = "bidi-streaming".into();
            doc.request.messages.push(Row::message(2));
            doc.request.metadata.push(Row {
                name: "x-id".into(),
                value: "{{id}}".into(),
                ..Default::default()
            });
            doc.save(&path)?;
            assert!(!doc.dirty());
            assert!(Document::new().save(&path).is_err());
            let mut edit = Document::open(&path)?;
            assert!(doc.request == edit.request);
            edit.request.messages[0].value = "{\n  \"id\": \"{{id}}\"\n}".into();
            edit.request.metadata[0].disabled = true;
            edit.save(&path)?;
            assert!(Document::open(&path)?.request == edit.request);
            edit.request.name = "Stale".into();
            fs::write(&path, "external changes")?;
            assert!(edit.save(&path).is_err());
            assert_eq!(fs::read_to_string(&path)?, "external changes");
        }
        Ok(())
    }
}
