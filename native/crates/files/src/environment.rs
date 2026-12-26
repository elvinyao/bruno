//! A single collection environment. Runtime inheritance is resolved separately
//! by read_environment, so saving a child never materializes its parent's rows.
use super::*;
use std::collections::HashSet;

mod inheritance;
mod lifecycle;
mod metadata;
mod seed;
mod settings;

pub use seed::EnvironmentSeed;

pub struct EnvironmentDocument {
    path: PathBuf,
    source: String,
    original: scope::Environment,
    parent: Option<String>,
    active_secrets: Vec<String>,
    inherited: Result<Vec<inheritance::InheritedVariable>>,
    // Keep source slots even after deletion. Names are editable and cannot
    // identify which row owns a comment, annotation or typed YAML value.
    slots: Vec<Option<Field>>,
    added: Vec<Field>,
}

fn parse_local(path: &Path, source: &str) -> Result<scope::Environment> {
    let text = strip_bom(source);
    match format(path)? {
        Format::Bru => bru::environment(text, true),
        Format::Yaml => yaml::environment(text, true),
    }
}

fn directory(path: &Path) -> Result<&Path> {
    let dir = path
        .parent()
        .ok_or(Invalid("missing environment directory"))?;
    if !dir.symlink_metadata()?.is_dir() || !crate::paths::same(&crate::paths::canonical(dir)?, dir)
    {
        return Err(Unsupported("linked environment directory"));
    }
    Ok(dir)
}

fn location(root: &Path, filename: &str) -> Result<PathBuf> {
    let path = Path::new(filename);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    if filename.contains(['/', '\\', ':'])
        || filename.chars().any(char::is_control)
        || stem.trim().is_empty()
        || matches!(stem, "." | "..")
        || !matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("bru" | "yml" | "yaml")
        )
    {
        return Err(Invalid("expected a collection environment filename"));
    }
    Ok(crate::paths::canonical(root)?
        .join("environments")
        .join(path))
}

fn stem(path: &Path) -> Result<&str> {
    path.file_stem()
        .and_then(|s| s.to_str())
        .ok_or(Invalid("missing environment name"))
}

fn extension(path: &Path) -> Result<&str> {
    path.extension()
        .and_then(|s| s.to_str())
        .ok_or(Invalid("missing environment extension"))
}

fn validate_destination(path: &Path) -> Result<&str> {
    let name = stem(path)?;
    if matches!(
        name,
        "collection" | "folder" | "opencollection" | "workspace"
    ) || name.trim() != name
        || name.contains(['<', '>', '"', '|', '?', '*'])
    {
        return Err(Invalid("invalid or reserved environment name"));
    }
    Ok(name)
}

impl EnvironmentDocument {
    /// Use the collection root and the filename including its extension.
    pub fn open(root: &Path, filename: &str) -> Result<Self> {
        let path = location(root, filename)?;
        directory(&path)?;
        let source = read(&path)?;
        Self::from_source(path, source)
    }

    fn from_source(path: PathBuf, source: String) -> Result<Self> {
        let original = parse_local(&path, &source)?;
        let slots = original.fields.iter().cloned().map(Some).collect();
        let parent = original.parent.clone();
        let inherited = inheritance::resolve(&path, parent.as_deref());
        let active_secrets = Self::load_secrets(&path, &source, &original)?;
        Ok(Self {
            parent,
            inherited,
            active_secrets,
            path,
            source,
            original,
            slots,
            added: Vec::new(),
        })
    }

    /// Atomically create a local environment. Existing files are never replaced.
    pub fn create(root: &Path, filename: &str, fields: Vec<Field>) -> Result<Self> {
        let path = location(root, filename)?;
        let name = validate_destination(&path)?;
        let source = match format(&path)? {
            Format::Bru => "vars {\n}\n".to_owned(),
            Format::Yaml => {
                let name = serde_json::to_string(name).map_err(|_| Invalid("invalid name"))?;
                // The fork omits variables for an empty environment. The
                // first insertion then creates a normal block sequence.
                format!("name: {name}\n")
            }
        };
        let mut draft = Self::from_source(path, source)?;
        draft.added = fields;
        let doc = Self::from_source(draft.path.clone(), draft.render()?)?;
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

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn siblings(&self) -> Result<Vec<PathBuf>> {
        let mut files = Vec::new();
        for entry in fs::read_dir(directory(&self.path)?)? {
            let path = entry?.path();
            if path != self.path && path.extension() == self.path.extension() {
                files.push(path);
            }
        }
        Ok(files)
    }

    pub fn parent_name(&self) -> Option<&str> {
        self.parent.as_deref()
    }

    /// The saved color, such as `#CE4F3B`. A color change is written at once.
    pub fn color(&self) -> Option<&str> {
        self.original.color.as_deref()
    }

    /// The environment name: the file name without its extension.
    pub fn name(&self) -> &str {
        stem(&self.path).unwrap_or_default()
    }

    /// Includes disabled declarations. Secret values are never editable.
    pub fn secret_names(&self) -> &[String] {
        &self.original.secrets
    }

    /// For each of `secret_names`, how many saved variables come before it
    /// in the file, which is where Bruno lists it.
    pub fn secret_slots(&self) -> &[usize] {
        &self.original.secret_slots
    }

    /// Secret declarations that are enabled on disk.
    pub fn active_secret_names(&self) -> &[String] {
        &self.active_secrets
    }

    pub fn variables(&self) -> impl Iterator<Item = &Field> {
        self.slots.iter().flatten().chain(&self.added)
    }

    /// Indices are stable until a removal or successful save.
    pub fn variables_mut(&mut self) -> impl Iterator<Item = (usize, &mut Field)> {
        self.slots
            .iter_mut()
            .flatten()
            .chain(&mut self.added)
            .enumerate()
    }

    pub fn push(&mut self, field: Field) {
        self.added.push(field);
    }

    pub fn remove(&mut self, index: usize) -> Option<Field> {
        let mut remaining = index;
        for row in self.slots.iter_mut().filter(|row| row.is_some()) {
            if remaining == 0 {
                return row.take();
            }
            remaining -= 1;
        }
        (remaining < self.added.len()).then(|| self.added.remove(remaining))
    }

    pub fn is_dirty(&self) -> bool {
        self.parent != self.original.parent || self.fields_changed()
    }

    fn fields_changed(&self) -> bool {
        !self.added.is_empty() || self.variables().ne(&self.original.fields)
    }

    fn render(&self) -> Result<String> {
        if !self.is_dirty() {
            return Ok(self.source.clone());
        }
        let kind = format(&self.path)?;
        let mut names: HashSet<&str> = self.secret_names().iter().map(String::as_str).collect();
        for field in self.variables() {
            let name = field.name.as_str();
            if name.trim().is_empty() || name.trim() != name || name.chars().any(char::is_control) {
                return Err(Invalid(
                    "enter a variable name without surrounding whitespace",
                ));
            }
            if !names.insert(name) {
                return Err(Invalid("duplicate variable or reserved secret name"));
            }
            if matches!(kind, Format::Bru)
                && (name.contains(char::is_whitespace)
                    || name.contains([':', '"', '{', '}'])
                    || name.starts_with(['~', '@', '#'])
                    || name.starts_with("//"))
            {
                return Err(Invalid("invalid Bruno variable name"));
            }
        }
        let text = strip_bom(&self.source);
        let mut out = if self.fields_changed() {
            match kind {
                Format::Bru => bru::edit_environment(text, &self.slots, &self.added)?,
                Format::Yaml => yaml::edit_environment(text, &self.slots, &self.added)?,
            }
        } else {
            text.to_owned()
        };
        if self.parent != self.original.parent {
            out = match kind {
                Format::Bru => metadata::bru_parent(&out, self.parent_name()),
                Format::Yaml => {
                    metadata::yaml_scalar(&out, "extends", self.parent_name(), &["name"])?
                }
            };
        }
        if text != self.source {
            out.insert(0, '\u{feff}');
        }
        let reloaded = parse_local(&self.path, &out)?;
        if self.variables().ne(&reloaded.fields)
            || reloaded.secrets != self.original.secrets
            || reloaded.parent != self.parent
            || reloaded.color != self.original.color
        {
            return Err(Unsupported("environment edit would change other data"));
        }
        Ok(out)
    }

    fn require_resolved(self) -> Result<Self> {
        match self.inherited {
            Ok(_) => Ok(self),
            Err(err) => Err(err),
        }
    }

    pub fn save(&mut self) -> Result<()> {
        let _guard = lifecycle::lock_graph(&self.path)?;
        directory(&self.path).map_err(stale_if_gone)?;
        let mut saved = Self::from_source(self.path.clone(), self.render()?)?;
        // A legacy file with a missing parent may still receive local-only
        // edits. Never introduce a broken reference or lose a resolved chain.
        if self.inherited.is_ok() || self.parent != self.original.parent {
            saved = saved.require_resolved()?;
        }
        replace_checked(&self.path, &self.source, &saved.source)?;
        *self = saved;
        Ok(())
    }
}
