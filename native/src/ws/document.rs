use anyhow::{bail, ensure, Context, Result};
use bruno_files::atomic::Access;
use bruno_files::Field;
use std::{
    fs,
    path::{Path, PathBuf},
};

mod bru;
mod yaml;

pub(crate) use yaml::{docs as yaml_docs, plain_scalar as yaml_scalar, set_docs as set_yaml_docs};

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Payload {
    pub name: String,
    pub kind: String,
    pub data: String,
}

impl Default for Payload {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: "text".into(),
            data: String::new(),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Request {
    pub name: String,
    pub url: String,
    pub headers: Vec<Field>,
    pub vars: Vec<Field>,
    pub auth_type: String,
    pub auth: Vec<Field>,
    pub pre_script: String,
    pub messages: Vec<Payload>,
    pub selected: usize,
    /// `settings.timeout` in milliseconds as typed; `None` when the file
    /// sets none (the preferences' request timeout applies).
    pub timeout: Option<String>,
    /// `settings.keepAliveInterval` in milliseconds as typed; 0 is off.
    pub keep_alive: Option<String>,
    /// The Docs tab's Markdown.
    pub docs: String,
}

impl Default for Request {
    fn default() -> Self {
        Self {
            name: "Untitled WebSocket".into(),
            url: String::new(),
            headers: Vec::new(),
            vars: Vec::new(),
            auth_type: "inherit".into(),
            auth: Vec::new(),
            pre_script: String::new(),
            messages: vec![Payload::default()],
            selected: 0,
            timeout: None,
            keep_alive: None,
            docs: String::new(),
        }
    }
}

pub(crate) fn auth_keys(mode: &str) -> &'static [&'static str] {
    match mode {
        "basic" => &["username", "password"],
        "bearer" => &["token"],
        "apikey" | "apiKey" => &["key", "value", "placement"],
        "oauth2" => bruno_files::auth_fields("oauth2"),
        _ => &[],
    }
}

/// OAuth 2.0 fields in `auth:oauth2` order.
pub(super) fn sort_oauth2(fields: &mut [Field]) {
    let keys = auth_keys("oauth2");
    fields.sort_by_key(|f| keys.iter().position(|&k| k == f.name));
}

impl Request {
    pub(super) fn select_auth(&mut self, mode: &str) {
        self.auth_type = mode.into();
        if mode == "oauth2" {
            self.auth = crate::oauth2::defaults();
            sort_oauth2(&mut self.auth);
            return;
        }
        self.auth = auth_keys(mode)
            .iter()
            .map(|&name| Field {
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
}

#[derive(Clone, Default)]
pub(crate) struct Document {
    pub(super) request: Request,
    original: Request,
    pub path: Option<PathBuf>,
    source: String,
}

fn is_yaml(path: &Path) -> Result<bool> {
    match path.extension().and_then(|s| s.to_str()) {
        Some("bru") => Ok(false),
        Some("yml" | "yaml") => Ok(true),
        _ => bail!("Choose a .bru, .yml or .yaml file"),
    }
}

/// A new WebSocket request as Bruno writes it; `None` where its writer
/// would differ (a multi-line value, or no URL in .bru, which drops the
/// block). Bruno's new item has no `selected`: .bru writes none, .yml false.
fn fresh_text(yaml: bool, name: &str, url: &str) -> Option<String> {
    if [name, url].iter().any(|v| v.contains(['\n', '\r'])) {
        return None;
    }
    if !yaml {
        (!url.is_empty()).then(|| {
            format!(
                "meta {{\n  name: {name}\n  type: ws\n  seq: 1\n}}\n\nws {{\n  url: {url}\n  body: ws\n  auth: inherit\n}}\n\nbody:ws {{\n  name: message 1\n  type: json\n  content: '''\n  \n  '''\n}}\n"
            )
        })
    } else {
        let (name, url) = (
            yaml::plain_scalar(name, false),
            yaml::plain_scalar(url, false),
        );
        Some(format!(
            "info:\n  name: {name}\n  type: websocket\n  seq: 1\n\nwebsocket:\n  url: {url}\n  message:\n    - title: message 1\n      selected: false\n      message:\n        type: json\n        data: \"\"\n  auth: inherit\n"
        ))
    }
}

fn parse(path: &Path, source: &str) -> Result<Request> {
    let source = source.trim_start_matches('\u{feff}');
    let mut request = if is_yaml(path)? {
        yaml::parse(source)?
    } else {
        bru::parse(source)?
    };
    if request.messages.is_empty() {
        request.messages.push(Payload::default());
    }
    Ok(request)
}

/// Replace the request file the document was read from, only while it
/// still holds `source`. A stale file is a [`bruno_files::Error::Stale`]
/// in the error's chain, so the app can ask Reload / Overwrite / Cancel.
pub(crate) fn replace_saved(path: &Path, source: &str, output: &str) -> Result<()> {
    bruno_files::atomic::replace_checked(path, source.as_bytes(), output.as_bytes()).map_err(|e| {
        let message = match e {
            bruno_files::Error::Stale => "File changed on disk. Reopen before saving.",
            bruno_files::Error::Unsupported(_) => "Expected a regular request file",
            bruno_files::Error::Io(ref io) if io.kind() == std::io::ErrorKind::PermissionDenied => {
                "File is read-only"
            }
            _ => "Could not save the request",
        };
        anyhow::Error::new(e).context(message)
    })
}

fn regular_file(path: &Path) -> Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(meta.is_file(), "Expected a regular request file");
    Ok(meta)
}

impl Document {
    /// The request's own variables, for the editors' variable colours.
    pub(crate) fn variables(&self) -> Vec<Field> {
        self.request.vars.clone()
    }

    /// Bruno's `newWsRequest`: a new file at `path` (never replacing one)
    /// with the name and URL, inheriting auth, and an empty JSON message.
    pub(crate) fn create_file(path: &Path, name: &str, url: &str) -> Result<()> {
        let mut doc = Self::default();
        doc.request.name = name.into();
        doc.request.url = url.into();
        doc.request.auth_type = "inherit".into();
        doc.request.messages = vec![Payload {
            name: "message 1".into(),
            kind: "json".into(),
            data: String::new(),
        }];
        // Bruno's bytes for a new request (bruno-lang `jsonToBru` /
        // bruno-filestore `stringifyWebsocketRequest`), where they read back
        // as the same request; otherwise the general writer.
        if let Some(text) = fresh_text(is_yaml(path)?, name, url) {
            if parse(path, &text).ok().as_ref() == Some(&doc.request) {
                return crate::fsops::create_new(path, &text);
            }
        }
        doc.save(path)
    }

    pub fn open(path: &Path) -> Result<Self> {
        regular_file(path)?;
        let source = fs::read_to_string(path)?;
        let request = parse(path, &source)?;
        Ok(Self {
            original: request.clone(),
            request,
            path: Some(path.to_owned()),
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
        regular_file(&path)?;
        let source = fs::read_to_string(&path)?;
        if parse(&path, &source)? != self.original {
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
        regular_file(&path)?;
        let source = fs::read_to_string(&path)?;
        self.original = parse(&path, &source)?;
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
        self.original != self.request
    }

    pub fn save(&mut self, path: &Path) -> Result<()> {
        let create = self.path.is_none();
        ensure!(
            create || self.path.as_deref() == Some(path),
            "Request path changed"
        );
        if !create && !self.dirty() {
            return Ok(());
        }
        // Settings are saved as the file will read them back: trimmed in
        // .bru, as Bruno's `Number()` in .yml (`1e3` is 1000, blank is 0).
        let yaml = is_yaml(path)?;
        let mut normal = self.request.clone();
        for value in [&mut normal.timeout, &mut normal.keep_alive]
            .into_iter()
            .flatten()
        {
            *value = if yaml {
                yaml::canonical_setting(value)
            } else {
                value.trim().to_owned()
            };
        }
        // OAuth 2.0 settings are stored in Bruno's field order, the order
        // both formats read them back in.
        if normal.auth_type == "oauth2" {
            sort_oauth2(&mut normal.auth);
        }
        // Bruno's docs block skips empty lines after its brace.
        if !yaml {
            normal.docs = normal.docs.trim_start_matches(['\r', '\n']).to_owned();
        }
        let req = &normal;
        ensure!(!req.name.trim().is_empty(), "Enter a request name");
        ensure!(
            req.headers.iter().all(|h| !h.name.trim().is_empty()),
            "Enter a name for each header"
        );
        let source = self.source.trim_start_matches('\u{feff}');
        let mut output = if yaml {
            yaml::render(source, &self.original, req)?
        } else {
            bru::render(source, &self.original, req)?
        };
        if self.source.starts_with('\u{feff}') {
            output.insert(0, '\u{feff}');
        }
        ensure!(
            parse(path, &output)? == *req,
            "Edit would change the request on reload"
        );

        if create {
            bruno_files::atomic::write_new(path, output.as_bytes(), Access::Private)
                .context("Could not create WebSocket request")?;
        } else {
            replace_saved(path, &self.source, &output)?;
        }
        self.original = normal.clone();
        self.request = normal;
        self.source = output;
        self.path = Some(path.to_owned());
        Ok(())
    }
}

/// B22 "Migrate to YML": the `.yml` text of a WebSocket `.bru` request,
/// written by the YAML writer through a new file at `staging` (a free
/// `.yml` path in a private folder, removed again) and read back. The
/// script passes through `rewrite`. Its variables, post-response script
/// and tests are left out: the migration adds them in Bruno's YML form
/// (`bruno_files::convert::add_protocol_extras`).
pub(crate) fn bru_to_yml(
    bru_text: &str,
    staging: &Path,
    rewrite: impl Fn(&str) -> String,
) -> Result<String> {
    let mut request = parse(Path::new("request.bru"), bru_text)?;
    request.pre_script = rewrite(&request.pre_script);
    request.vars.clear();
    let mut doc = Document {
        original: Request::default(),
        request,
        path: None,
        source: String::new(),
    };
    let saved = doc.save(staging);
    let text = fs::read_to_string(staging);
    let _ = fs::remove_file(staging);
    saved?;
    let text = text?;
    ensure!(
        parse(staging, &text)? == doc.request,
        "The request would change in YML"
    );
    Ok(text)
}
