use super::*;

// Serialize the graph check with its write. replace_checked separately locks
// the environments directory on Unix, so use its parent for the graph lock.
#[cfg(unix)]
pub(super) fn lock_graph(path: &Path) -> Result<File> {
    let dir = directory(path).map_err(stale_if_gone)?;
    let root = File::open(dir.parent().ok_or(Invalid("missing collection root"))?)?;
    root.lock()?;
    Ok(root)
}

#[cfg(not(unix))]
pub(super) fn lock_graph(_: &Path) -> Result<std::sync::MutexGuard<'static, ()>> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    Ok(LOCK.lock().unwrap_or_else(|err| err.into_inner()))
}

impl EnvironmentDocument {
    pub(super) fn check_clean_source(&self) -> Result<()> {
        if self.is_dirty() {
            return Err(Invalid("save or discard unsaved changes first"));
        }
        directory(&self.path).map_err(stale_if_gone)?;
        if read(&self.path).map_err(stale_if_gone)? != self.source {
            return Err(Error::Stale);
        }
        Ok(())
    }

    /// Duplicate a clean file into the same directory and format. Preserve
    /// declarations, metadata and comments; only YAML's top-level name changes.
    pub fn duplicate(&self, filename: &str) -> Result<Self> {
        let _guard = lock_graph(&self.path)?;
        self.check_clean_source()?;
        let dir = directory(&self.path)?;
        let root = dir.parent().ok_or(Invalid("missing collection root"))?;
        let path = location(root, filename)?;
        let name = validate_destination(&path)?;
        if path.extension() != self.path.extension() {
            return Err(Invalid("use the same environment extension"));
        }
        let source = match format(&self.path)? {
            Format::Bru => self.source.clone(),
            Format::Yaml => {
                let text = strip_bom(&self.source);
                let mut copy = metadata::yaml_scalar(text, "name", Some(name), &[])?;
                if text != self.source {
                    copy.insert(0, '\u{feff}');
                }
                copy
            }
        };
        let doc = Self::from_source(path, source)?.require_resolved()?;
        let staged = stage(&doc.path, &doc.source)?;
        self.check_clean_source()?;
        staged
            .persist_noclobber(crate::paths::long(&doc.path))
            .map_err(|e| e.error)?;
        Ok(doc)
    }

    /// A direct child is sufficient to block removal of the entire chain.
    /// Refuse deletion if a sibling cannot be safely inspected.
    pub fn dependents(&self) -> Result<Vec<String>> {
        self.check_clean_source()?;
        let mut children = Vec::new();
        for path in self.siblings()? {
            let env = parse_local(&path, &read(&path)?)?;
            if let Some(parent) = env.parent {
                inheritance::validate_name(&parent)?;
                let target = path.with_file_name(format!("{parent}.{}", extension(&path)?));
                if target == self.path
                    || (target.try_exists()?
                        && crate::paths::same(
                            &crate::paths::canonical(&target)?,
                            &crate::paths::canonical(&self.path)?,
                        ))
                {
                    children.push(stem(&path)?.to_owned());
                }
            }
        }
        children.sort();
        Ok(children)
    }

    /// Call only after confirmation. Recheck dependencies and the draft
    /// snapshot even if the UI already checked before showing the dialog.
    pub fn delete(&self) -> Result<()> {
        let _guard = lock_graph(&self.path)?;
        validate_destination(&self.path)?;
        if !self.dependents()?.is_empty() {
            return Err(Invalid("other environments inherit from this environment"));
        }
        self.check_clean_source()?;
        if regular(&self.path)?.permissions().readonly() {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied).into());
        }
        fs::remove_file(&self.path).map_err(|e| stale_if_gone(e.into()))
    }
}
