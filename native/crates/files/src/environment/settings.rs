//! Changes Bruno writes to disk at once, beside any unsaved variable draft:
//! the color, the parent and the name. The draft keeps its source slots,
//! because none of these edits touches a variable row.
use super::*;
use std::collections::BTreeMap;

/// Bruno's color picker writes `#` and hex digits. Refuse anything that
/// could break the line or the YAML scalar it is written into.
pub(super) fn valid_color(color: &str) -> bool {
    color.strip_prefix('#').is_some_and(|hex| {
        matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

impl EnvironmentDocument {
    fn check_disk(&self) -> Result<()> {
        directory(&self.path).map_err(stale_if_gone)?;
        if read(&self.path).map_err(stale_if_gone)? != self.source {
            return Err(Error::Stale);
        }
        Ok(())
    }

    /// Apply a metadata edit to the saved source and write it. Variables and
    /// secrets on disk must not change, so the draft's slots stay valid.
    fn write_metadata(
        &mut self,
        edit: impl FnOnce(&str, Format) -> Result<String>,
    ) -> Result<scope::Environment> {
        self.check_disk()?;
        let text = strip_bom(&self.source);
        let mut out = edit(text, format(&self.path)?)?;
        if text != self.source {
            out.insert(0, '\u{feff}');
        }
        let reloaded = parse_local(&self.path, &out)?;
        if reloaded.fields != self.original.fields || reloaded.secrets != self.original.secrets {
            return Err(Unsupported("environment edit would change other data"));
        }
        replace_checked(&self.path, &self.source, &out)?;
        self.source = out;
        Ok(reloaded)
    }

    /// Write the color, or remove it with None, keeping any unsaved draft.
    pub fn save_color(&mut self, color: Option<&str>) -> Result<()> {
        if color.is_some_and(|c| !valid_color(c)) {
            return Err(Invalid("expected a hex color such as #CE4F3B"));
        }
        if color == self.color() {
            return Ok(());
        }
        let _guard = lifecycle::lock_graph(&self.path)?;
        let reloaded = self.write_metadata(|text, kind| match kind {
            Format::Bru => Ok(metadata::bru_color(text, color)),
            Format::Yaml => metadata::yaml_scalar(text, "color", color, &["name", "extends"]),
        })?;
        if reloaded.color.as_deref() != color || reloaded.parent != self.original.parent {
            return Err(Unsupported("environment edit would change other data"));
        }
        self.original = reloaded;
        Ok(())
    }

    /// Write the parent environment at once, like Bruno's Inherit variables
    /// from menu. The whole chain is checked first; the draft is kept.
    pub fn save_parent(&mut self, parent: Option<&str>) -> Result<()> {
        let _guard = lifecycle::lock_graph(&self.path)?;
        let inherited = inheritance::resolve(&self.path, parent)?;
        let reloaded = self.write_metadata(|text, kind| match kind {
            Format::Bru => Ok(metadata::bru_parent(text, parent)),
            Format::Yaml => metadata::yaml_scalar(text, "extends", parent, &["name"]),
        })?;
        if reloaded.parent.as_deref() != parent || reloaded.color != self.original.color {
            return Err(Unsupported("environment edit would change other data"));
        }
        self.original = reloaded;
        self.parent = parent.map(str::to_owned);
        self.inherited = Ok(inherited);
        Ok(())
    }

    /// Every sibling environment of the same format with its parent, read
    /// once. Unreadable files are left out.
    pub fn sibling_parents(&self) -> Result<BTreeMap<String, Option<String>>> {
        let mut parents = BTreeMap::new();
        for sibling in self.siblings()? {
            if let Ok(env) = read(&sibling).and_then(|s| parse_local(&sibling, &s)) {
                parents.insert(stem(&sibling)?.to_owned(), env.parent);
            }
        }
        Ok(parents)
    }

    /// Rename the file, the YAML `name`, and every direct child's `extends`,
    /// like Bruno's Rename. The unsaved draft is kept. Once the file itself
    /// is renamed the call succeeds; it returns the names of the children
    /// whose `extends` could not be updated.
    pub fn rename(&mut self, name: &str) -> Result<Vec<String>> {
        let _guard = lifecycle::lock_graph(&self.path)?;
        let dir = directory(&self.path)?.to_owned();
        let root = dir.parent().ok_or(Invalid("missing collection root"))?;
        let old = stem(&self.path)?.to_owned();
        let ext = extension(&self.path)?.to_owned();
        let target = location(root, &format!("{name}.{ext}"))?;
        validate_destination(&target)?;
        if target == self.path {
            return Ok(Vec::new());
        }
        self.check_disk()?;
        // A change of case only names the same file on some systems.
        let same_file = target.try_exists()?
            && crate::paths::same(
                &crate::paths::canonical(&target)?,
                &crate::paths::canonical(&self.path)?,
            );
        if !same_file && target.symlink_metadata().is_ok() {
            return Err(Invalid("Environment already exists"));
        }
        let source = match format(&self.path)? {
            Format::Bru => self.source.clone(),
            Format::Yaml => {
                let text = strip_bom(&self.source);
                let mut renamed = metadata::yaml_scalar(text, "name", Some(name), &[])?;
                if text != self.source {
                    renamed.insert(0, '\u{feff}');
                }
                renamed
            }
        };
        let reloaded = parse_local(&target, &source)?;
        // Read the siblings first: once the file has moved, every later
        // failure is a child left pointing at the old name.
        let siblings = self.siblings()?;
        if same_file {
            fs::rename(&self.path, &target)?;
            // The old path no longer exists, even if the content write fails.
            self.path = target.clone();
            replace_checked(&target, &self.source, &source)?;
        } else {
            stage(&target, &source)?
                .persist_noclobber(crate::paths::long(&target))
                .map_err(|e| e.error)?;
            if let Err(err) = fs::remove_file(&self.path) {
                let _ = fs::remove_file(&target);
                return Err(err.into());
            }
        }
        self.path = target;
        self.source = source;
        self.original.fields = reloaded.fields;
        self.original.secrets = reloaded.secrets;
        self.original.secret_slots = reloaded.secret_slots;
        let mut failed = Vec::new();
        for sibling in siblings {
            if repoint(&sibling, &old, name).is_err() {
                failed.push(stem(&sibling)?.to_owned());
            }
        }
        failed.sort();
        Ok(failed)
    }
}

/// Point a sibling that extends `old` at `new`.
fn repoint(path: &Path, old: &str, new: &str) -> Result<()> {
    let source = read(path)?;
    let text = strip_bom(&source);
    let env = parse_local(path, &source)?;
    if env.parent.as_deref() != Some(old) {
        return Ok(());
    }
    let mut out = match format(path)? {
        Format::Bru => metadata::bru_parent(text, Some(new)),
        Format::Yaml => metadata::yaml_scalar(text, "extends", Some(new), &["name"])?,
    };
    if text != source {
        out.insert(0, '\u{feff}');
    }
    let reloaded = parse_local(path, &out)?;
    if reloaded.fields != env.fields
        || reloaded.secrets != env.secrets
        || reloaded.parent.as_deref() != Some(new)
    {
        return Err(Unsupported("environment edit would change other data"));
    }
    replace_checked(path, &source, &out)
}
