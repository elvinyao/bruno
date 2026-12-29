//! A single collection environment. Runtime inheritance is resolved separately
//! by read_environment, so saving a child never materializes its parent's rows.
use super::*;
use std::collections::HashSet;

mod inheritance;
mod lifecycle;
mod metadata;
mod seed;
mod settings;

pub(crate) use seed::seeded_text;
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
    /// The rows in the order shown, after a drag reorder; None while it is
    /// the source order (slots, then added rows).
    order: Option<Vec<Pos>>,
}

/// Where a shown row lives: a source slot or an added row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pos {
    Slot(usize),
    Added(usize),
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
            order: None,
        })
    }

    /// Atomically create a local environment. Existing files are never replaced.
    pub fn create(root: &Path, filename: &str, fields: Vec<Field>) -> Result<Self> {
        let path = location(root, filename)?;
        let name = validate_destination(&path)?;
        let source = match format(&path)? {
            Format::Bru => "vars {\n}\n".to_owned(),
            Format::Yaml => {
                let name = crate::yaml_text::inline(name, false);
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

    /// The rows in source order: present slots, then added rows.
    fn natural(&self) -> Vec<Pos> {
        let slots = self
            .slots
            .iter()
            .enumerate()
            .filter(|(_, f)| f.is_some())
            .map(|(i, _)| Pos::Slot(i));
        slots.chain((0..self.added.len()).map(Pos::Added)).collect()
    }

    /// The rows in the order shown.
    fn positions(&self) -> Vec<Pos> {
        self.order.clone().unwrap_or_else(|| self.natural())
    }

    fn at(&self, pos: Pos) -> Option<&Field> {
        match pos {
            Pos::Slot(i) => self.slots.get(i)?.as_ref(),
            Pos::Added(i) => self.added.get(i),
        }
    }

    pub fn variables(&self) -> impl Iterator<Item = &Field> {
        self.positions()
            .into_iter()
            .filter_map(move |pos| self.at(pos))
    }

    /// Indices are stable until a removal, a move or a successful save.
    pub fn variables_mut(&mut self) -> impl Iterator<Item = (usize, &mut Field)> {
        let positions = self.positions();
        let count = self.slots.len();
        let mut rows: Vec<Option<&mut Field>> = self
            .slots
            .iter_mut()
            .map(Option::as_mut)
            .chain(self.added.iter_mut().map(Some))
            .collect();
        let ordered: Vec<&mut Field> = positions
            .into_iter()
            .filter_map(|pos| match pos {
                Pos::Slot(i) => rows.get_mut(i)?.take(),
                Pos::Added(i) => rows.get_mut(count + i)?.take(),
            })
            .collect();
        ordered.into_iter().enumerate()
    }

    pub fn push(&mut self, field: Field) {
        self.added.push(field);
        if let Some(order) = &mut self.order {
            order.push(Pos::Added(self.added.len() - 1));
        }
    }

    /// Move the variable at `from` to `to` (Bruno's drag reorder). Each
    /// row moves whole when saved: a .bru row with its annotations and the
    /// comments above it, a YAML item with all its keys and comments.
    /// False when nothing moved.
    pub fn move_variable(&mut self, from: usize, to: usize) -> bool {
        let mut order = self.positions();
        if from == to || from >= order.len() || to >= order.len() {
            return false;
        }
        let pos = order.remove(from);
        order.insert(to, pos);
        self.order = (order != self.natural()).then_some(order);
        true
    }

    pub fn remove(&mut self, index: usize) -> Option<Field> {
        let mut order = self.positions();
        if index >= order.len() {
            return None;
        }
        let removed = match order.remove(index) {
            Pos::Slot(i) => self.slots.get_mut(i)?.take(),
            Pos::Added(i) => {
                for pos in &mut order {
                    if let Pos::Added(j) = pos {
                        if *j > i {
                            *j -= 1;
                        }
                    }
                }
                Some(self.added.remove(i))
            }
        };
        if self.order.is_some() {
            self.order = (order != self.natural()).then_some(order);
        }
        removed
    }

    /// Where each shown row stands among the rows in source order: the
    /// permutation a writer applies after editing rows in place.
    fn permutation(&self) -> Option<Vec<usize>> {
        let order = self.order.as_ref()?;
        let natural = self.natural();
        order
            .iter()
            .map(|pos| natural.iter().position(|p| p == pos))
            .collect()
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
        let secrets: HashSet<&str> = self.secret_names().iter().map(String::as_str).collect();
        // A disabled row may share its name with an enabled one, as
        // Bruno's resolveOrCreateEnabledVariable adds beside `~name`.
        let mut enabled = HashSet::new();
        for field in self.variables() {
            let name = field.name.as_str();
            if name.trim().is_empty() || name.trim() != name || name.chars().any(char::is_control) {
                return Err(Invalid(
                    "enter a variable name without surrounding whitespace",
                ));
            }
            if secrets.contains(name) || (field.enabled && !enabled.insert(name)) {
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
        if let Some(perm) = self.permutation() {
            out = match kind {
                Format::Bru => bru::reorder_rows(&out, "vars", &perm)?,
                Format::Yaml => yaml::reorder_environment(&out, &perm)?,
            };
        }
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
