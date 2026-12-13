use super::*;
use std::collections::BTreeMap;

pub struct InheritedVariable {
    pub source: String,
    pub field: Field,
    /// Only the name of a secret is available.
    pub secret: bool,
}

pub(super) fn validate_name(name: &str) -> Result<()> {
    if name.is_empty()
        || matches!(name, "." | "..")
        || name.contains(['/', '\\', ':'])
        || name.trim() != name
        || name.chars().any(char::is_control)
    {
        return Err(Invalid("invalid parent environment name"));
    }
    Ok(())
}

// The runtime resolves names as sibling stems with the child's exact extension.
// Include the child itself in the runtime's 64-layer limit.
fn walk(
    path: &Path,
    mut parent: Option<String>,
    mut visit: impl FnMut(&str) -> Result<Option<String>>,
) -> Result<()> {
    let mut seen = HashSet::from([stem(path)?.to_owned()]);
    while let Some(name) = parent {
        validate_name(&name)?;
        if !seen.insert(name.clone()) || seen.len() > 64 {
            return Err(Invalid(
                "cyclic or excessively deep environment inheritance",
            ));
        }
        parent = visit(&name)?;
    }
    Ok(())
}

fn active_secrets(path: &Path, source: &str) -> Result<Vec<String>> {
    let text = strip_bom(source);
    Ok(match format(path)? {
        Format::Bru => bru::environment(text, false)?,
        Format::Yaml => yaml::environment(text, false)?,
    }
    .secrets)
}

pub(super) fn resolve(path: &Path, parent: Option<&str>) -> Result<Vec<InheritedVariable>> {
    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    let extension = extension(path)?;
    walk(path, parent.map(str::to_owned), |name| {
        let sibling = path.with_file_name(format!("{name}.{extension}"));
        directory(&sibling)?;
        let source = read(&sibling).map_err(|err| match err {
            Error::Io(e) if e.kind() == io::ErrorKind::NotFound => {
                Invalid("parent environment is missing")
            }
            err => err,
        })?;
        // Catch aliases to the child on case-insensitive filesystems.
        if path.try_exists()? && sibling.canonicalize()? == path.canonicalize()? {
            return Err(Invalid("cyclic environment inheritance"));
        }
        let env = parse_local(&sibling, &source)?;
        for key in EnvironmentDocument::load_secrets(&sibling, &source, &env)? {
            if seen.insert(key.clone()) {
                rows.push(InheritedVariable {
                    source: name.to_owned(),
                    field: Field {
                        name: key,
                        ..Default::default()
                    },
                    secret: true,
                });
            }
        }
        for field in env.fields {
            if field.enabled && seen.insert(field.name.clone()) {
                rows.push(InheritedVariable {
                    source: name.to_owned(),
                    field,
                    secret: false,
                });
            }
        }
        Ok(env.parent)
    })?;
    Ok(rows)
}

impl EnvironmentDocument {
    /// Read the sibling graph once per picker refresh. Broken chains and
    /// descendants are omitted. Save checks the chosen chain again on disk.
    pub fn parent_candidates(&self) -> Result<Vec<String>> {
        let mut parents = BTreeMap::new();
        for sibling in self.siblings()? {
            if let Ok(env) = read(&sibling).and_then(|s| parse_local(&sibling, &s)) {
                parents.insert(stem(&sibling)?.to_owned(), env.parent);
            }
        }
        Ok(parents
            .keys()
            .filter(|name| {
                walk(&self.path, Some((*name).clone()), |key| {
                    parents
                        .get(key)
                        .cloned()
                        .ok_or(Invalid("parent environment is missing"))
                })
                .is_ok()
            })
            .cloned()
            .collect())
    }

    /// Update the draft only after validating every ancestor. A broken
    /// on-disk chain can always be repaired by clearing the parent.
    pub fn set_parent(&mut self, parent: Option<&str>) -> Result<()> {
        let inherited = resolve(&self.path, parent)?;
        self.parent = parent.map(str::to_owned);
        self.inherited = Ok(inherited);
        Ok(())
    }

    /// Filter against the live local draft, including unsaved toggles.
    pub fn inherited_variables(
        &self,
    ) -> std::result::Result<impl Iterator<Item = &InheritedVariable>, &Error> {
        let rows = self.inherited.as_ref()?;
        let local: HashSet<_> = self
            .variables()
            .filter(|f| f.enabled)
            .map(|f| &f.name)
            .chain(&self.active_secrets)
            .collect();
        Ok(rows
            .iter()
            .filter(move |row| !local.contains(&row.field.name)))
    }

    pub(super) fn load_secrets(
        path: &Path,
        source: &str,
        original: &scope::Environment,
    ) -> Result<Vec<String>> {
        if original.secrets.is_empty() {
            return Ok(Vec::new());
        }
        active_secrets(path, source)
    }
}
