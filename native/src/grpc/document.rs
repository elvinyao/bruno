use anyhow::{bail, ensure, Context, Result};
use serde_yaml_ng::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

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

pub(super) fn auth_keys(mode: &str) -> &'static [&'static str] {
    match mode {
        "basic" => &["username", "password"],
        "bearer" => &["token"],
        "apikey" | "apiKey" => &["key", "value", "placement"],
        "wsse" => &["username", "password"],
        _ => &[],
    }
}

impl Request {
    pub fn set_auth(&mut self, mode: &str) {
        self.auth = mode.into();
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
            path: Some(path.canonicalize()?),
            source,
        })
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
            ensure!(
                self.path.as_ref() == Some(&path.canonicalize()?),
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

        let parent = path.parent().context("No request directory")?;
        let mut temp = NamedTempFile::new_in(parent)?;
        temp.write_all(output.as_bytes())?;
        temp.as_file().sync_all()?;
        if creating {
            temp.persist_noclobber(path)
                .context("Choose a new filename")?;
        } else {
            let meta = path.symlink_metadata()?;
            ensure!(
                meta.is_file() && !meta.permissions().readonly(),
                "Cannot update this file"
            );
            temp.as_file().set_permissions(meta.permissions())?;
            ensure!(
                fs::read(path)? == self.source.as_bytes(),
                "File changed on disk. Reopen before saving."
            );
            temp.persist(path)?;
        }
        self.request = desired;
        self.original = parsed;
        self.source = output;
        self.path = Some(path.canonicalize().unwrap_or_else(|_| path.into()));
        Ok(())
    }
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
