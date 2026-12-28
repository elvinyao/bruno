//! Source-preserving edits to the collection layer, independent of authentication.
use super::*;
use collection_auth::parse_scope;

#[derive(Clone)]
pub struct CollectionSettings {
    path: PathBuf,
    // None and an existing empty file have different stale-write semantics.
    source: Option<String>,
    original: Scope,
    scope: Scope,
}

impl CollectionSettings {
    /// Missing collections get a collection.bru on the first changed save.
    pub fn open(root: &Path) -> Result<Self> {
        let root = crate::paths::canonical(root)?;
        let existing = collection_auth::location(&root)?;
        let source = existing.as_deref().map(read).transpose()?;
        let path = existing.unwrap_or_else(|| root.join("collection.bru"));
        let scope = parse_scope(&path, source.as_deref().unwrap_or_default())?;
        Ok(Self {
            path,
            source,
            original: scope.clone(),
            scope,
        })
    }

    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    /// Edit headers, pre-request variables, scripts, tests and docs. Use
    /// CollectionAuth separately for auth_type and auth.
    pub fn scope_mut(&mut self) -> &mut Scope {
        &mut self.scope
    }

    pub fn is_dirty(&self) -> bool {
        self.original != self.scope
    }

    /// Take `saved`'s file state, a copy of this document saved off the UI
    /// thread, keeping this document's own edits since the copy (B20).
    /// False when `saved` is another collection's.
    pub fn rebase(&mut self, saved: &Self) -> bool {
        if saved.path.parent() != self.path.parent() {
            return false;
        }
        self.path.clone_from(&saved.path);
        self.source.clone_from(&saved.source);
        self.original.clone_from(&saved.original);
        true
    }

    pub fn save(&mut self) -> Result<()> {
        let root = self.path.parent().expect("absolute collection path");
        let expected = self.source.as_ref().map(|_| &self.path);
        if collection_auth::location(root)?.as_ref() != expected {
            return Err(Error::Stale);
        }
        if !self.is_dirty() {
            if let Some(source) = &self.source {
                replace_checked(&self.path, source, source)?;
            }
            return Ok(());
        }
        if self.original.auth_type != self.scope.auth_type || self.original.auth != self.scope.auth
        {
            return Err(Unsupported(
                "edit collection authentication with CollectionAuth",
            ));
        }
        let source = self.source.as_deref().unwrap_or_default();
        let input = strip_bom(source);
        let mut output = match format(&self.path)? {
            Format::Bru => bru::edit_collection_settings(input, &self.original, &self.scope)?,
            Format::Yaml => yaml::edit_collection_settings(input, &self.original, &self.scope)?,
        };
        if source != input {
            output.insert(0, '\u{feff}');
        }
        if parse_scope(&self.path, &output)? != self.scope {
            return Err(Unsupported("collection settings would change on reload"));
        }
        match &self.source {
            Some(previous) => replace_checked(&self.path, previous, &output)?,
            None => collection_auth::create(&self.path, &output)?,
        }
        self.source = Some(output);
        self.original = self.scope.clone();
        Ok(())
    }
}
