//! Whole environments written from imported data: Bruno's Import creates a
//! file with variables, secret declarations, a color and a parent, and its
//! Replace rewrites an existing file the same way.
use super::*;

/// The contents of an imported environment. Secret values are never
/// written to the file; only their names are declared.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EnvironmentSeed {
    pub fields: Vec<Field>,
    /// Secret names and whether each is enabled.
    pub secrets: Vec<(String, bool)>,
    pub color: Option<String>,
    pub parent: Option<String>,
}

/// A value as Bruno's `stringifyEnvironment` (the `yaml` package) writes it.
fn quoted(text: &str) -> Result<String> {
    Ok(crate::yaml_text::inline(text, false))
}

fn template(path: &Path, name: &str, seed: &EnvironmentSeed) -> Result<String> {
    if let Some(color) = &seed.color {
        if !settings::valid_color(color) {
            return Err(Invalid("expected a hex color such as #CE4F3B"));
        }
    }
    if let Some(parent) = &seed.parent {
        inheritance::validate_name(parent)?;
    }
    for (secret, _) in &seed.secrets {
        if secret.trim().is_empty()
            || secret.trim() != secret
            || secret.chars().any(char::is_control)
            || secret.contains([',', '[', ']', '{', '}', ':', '"'])
            || secret.starts_with(['~', '@', '#'])
        {
            return Err(Invalid("invalid secret name"));
        }
    }
    Ok(match format(path)? {
        Format::Bru => {
            // bru-lang's jsonToEnv: the rows are written here, and an empty
            // `vars` block only when there is nothing else.
            let mut text = String::new();
            if let Some(parent) = &seed.parent {
                text.push_str(&format!("extends: {parent}\n"));
            }
            if !seed.fields.is_empty() {
                text.push_str(&bru::env_vars_block(&seed.fields)?);
            } else if seed.secrets.is_empty() {
                text.push_str("vars {\n}\n");
            }
            if !seed.secrets.is_empty() {
                let rows: Vec<String> = seed
                    .secrets
                    .iter()
                    .map(|(name, on)| format!("  {}{name}", if *on { "" } else { "~" }))
                    .collect();
                text.push_str(&format!("vars:secret [\n{}\n]\n", rows.join(",\n")));
            }
            if let Some(color) = &seed.color {
                text.push_str(&format!("color: {color}\n"));
            }
            text
        }
        Format::Yaml => {
            let mut text = format!("name: {}\n", quoted(name)?);
            if let Some(parent) = &seed.parent {
                text.push_str(&format!("extends: {}\n", quoted(parent)?));
            }
            if let Some(color) = &seed.color {
                text.push_str(&format!("color: {}\n", quoted(color)?));
            }
            if !seed.secrets.is_empty() {
                text.push_str("variables:\n");
                for (secret, on) in &seed.secrets {
                    text.push_str(&format!(
                        "  - name: {}\n    secret: true\n",
                        quoted(secret)?
                    ));
                    if !on {
                        text.push_str("    disabled: true\n");
                    }
                }
            }
            text
        }
    })
}

impl EnvironmentDocument {
    /// The source an import writes at `path`, checked by parsing it back.
    fn seeded(path: PathBuf, name: &str, seed: &EnvironmentSeed) -> Result<Self> {
        let source = template(&path, name, seed)?;
        let doc = match format(&path)? {
            Format::Bru => Self::from_source(path, source)?,
            Format::Yaml => {
                let mut draft = Self::from_source(path, source)?;
                draft.added = seed.fields.clone();
                Self::from_source(draft.path.clone(), draft.render()?)?
            }
        };
        let secrets: Vec<&str> = seed.secrets.iter().map(|(n, _)| n.as_str()).collect();
        let plain = |f: &Field| Field {
            data_type: if f.data_type == "string" {
                String::new()
            } else {
                f.data_type.clone()
            },
            ..f.clone()
        };
        if doc.variables().map(plain).ne(seed.fields.iter().map(plain))
            || doc.original.secrets.iter().map(String::as_str).ne(secrets)
            || doc.original.color != seed.color
            || doc.parent != seed.parent
        {
            return Err(Unsupported("environment import would change other data"));
        }
        Ok(doc)
    }

    /// Atomically create an environment from imported data. Existing files
    /// are never replaced. The parent need not exist yet.
    pub fn create_seeded(root: &Path, filename: &str, seed: &EnvironmentSeed) -> Result<Self> {
        let path = location(root, filename)?;
        let name = validate_destination(&path)?.to_owned();
        let doc = Self::seeded(path, &name, seed)?;
        let dir = doc
            .path
            .parent()
            .ok_or(Invalid("missing environment directory"))?;
        match fs::create_dir(dir) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e.into()),
            _ => {}
        }
        directory(&doc.path)?;
        stage(&doc.path, &doc.source)?
            .persist_noclobber(crate::paths::long(&doc.path))
            .map_err(|e| e.error)?;
        Ok(doc)
    }

    /// Replace a clean environment's variables, secrets, color and parent
    /// with imported data, as Bruno's Import "Replace" does. The name stays.
    pub fn replace_seeded(&self, seed: &EnvironmentSeed) -> Result<Self> {
        let _guard = lifecycle::lock_graph(&self.path)?;
        self.check_clean_source()?;
        let name = stem(&self.path)?.to_owned();
        let doc = Self::seeded(self.path.clone(), &name, seed)?;
        replace_checked(&self.path, &self.source, &doc.source)?;
        Ok(doc)
    }
}

/// The text an environment written from `seed` at `path` holds, checked by
/// parsing it back, without touching the disk (B22 migration). Secret
/// declarations come after the plain variables, as Bruno lists them.
pub(crate) fn seeded_text(path: &Path, name: &str, seed: &EnvironmentSeed) -> Result<String> {
    let doc = EnvironmentDocument::seeded(path.to_owned(), name, seed)?;
    let text = match format(path)? {
        Format::Bru => doc.source,
        Format::Yaml => yaml::secrets_last(&doc.source)?,
    };
    let back = parse_local(path, &text)?;
    if back.fields != doc.original.fields
        || back.secrets != doc.original.secrets
        || back.color != doc.original.color
        || back.parent != doc.original.parent
    {
        return Err(Unsupported("environment would change in YML"));
    }
    Ok(text)
}
