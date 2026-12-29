//! Source-preserving edits to a folder's folder.bru or folder.yml(.yaml):
//! headers, variables, scripts, tests, docs, authentication and tags, as
//! Bruno's Folder Settings saves them. Unrelated blocks, keys, comments,
//! `meta`/`info` names and sequence numbers stay as they are.
use super::*;
use collection_auth::parse_scope;

const NAMES: [&str; 3] = ["folder.bru", "folder.yml", "folder.yaml"];

#[derive(Clone)]
pub struct FolderSettings {
    path: PathBuf,
    /// None while the folder has no folder file; the first changed save
    /// creates it from `seed`.
    source: Option<String>,
    seed: String,
    original: (Scope, Vec<String>),
    scope: Scope,
    tags: Vec<String>,
}

fn location(dir: &Path) -> Result<Option<PathBuf>> {
    let mut found = None;
    for name in NAMES {
        let path = dir.join(name);
        match regular(&path) {
            Ok(_) if found.is_some() => return Err(Unsupported("ambiguous folder files")),
            Ok(_) => found = Some(path),
            Err(Error::Io(e)) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(found)
}

fn read_tags(path: &Path, text: &str) -> Result<Vec<String>> {
    match format(path)? {
        Format::Bru => bru::folder_tags(strip_bom(text)),
        Format::Yaml => yaml::folder_tags(strip_bom(text)),
    }
}

fn auth_request(scope: &Scope) -> Request {
    Request {
        auth_type: scope.auth_type.clone(),
        auth: scope.auth.clone(),
        ..Default::default()
    }
}

impl FolderSettings {
    /// Open the folder file in `dir`. `seed` is the file name and first
    /// text of a folder file to create on the first changed save, used only
    /// when the folder has none yet.
    pub fn open(dir: &Path, seed: (&str, String)) -> Result<Self> {
        let dir = crate::paths::canonical(dir)?;
        if !NAMES.contains(&seed.0) {
            return Err(Invalid("expected folder.bru or folder.yml"));
        }
        let existing = location(&dir)?;
        let source = existing.as_deref().map(read).transpose()?;
        let path = existing.unwrap_or_else(|| dir.join(seed.0));
        let text = source.as_deref().unwrap_or(&seed.1);
        let scope = parse_scope(&path, text)?;
        let tags = read_tags(&path, text)?;
        Ok(Self {
            path,
            source,
            seed: seed.1,
            original: (scope.clone(), tags.clone()),
            scope,
            tags,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the folder file is on disk.
    pub fn exists(&self) -> bool {
        self.source.is_some()
    }

    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    pub fn scope_mut(&mut self) -> &mut Scope {
        &mut self.scope
    }

    pub fn tags(&self) -> &[String] {
        &self.tags
    }

    pub fn tags_mut(&mut self) -> &mut Vec<String> {
        &mut self.tags
    }

    pub fn is_dirty(&self) -> bool {
        self.original.0 != self.scope || self.original.1 != self.tags
    }

    /// Take `saved`'s file state, a copy of this document saved off the UI
    /// thread, keeping this document's own edits since the copy (B20).
    /// False when `saved` is another folder's.
    pub fn rebase(&mut self, saved: &Self) -> bool {
        if saved.path.parent() != self.path.parent() {
            return false;
        }
        self.path.clone_from(&saved.path);
        self.source.clone_from(&saved.source);
        self.original.clone_from(&saved.original);
        true
    }

    /// The saved authentication, for Discard of the Auth tab alone.
    pub fn saved_scope(&self) -> &Scope {
        &self.original.0
    }

    /// The text this edit renders, without writing it.
    fn render(&self) -> Result<String> {
        let source = self.source.as_deref().unwrap_or(&self.seed);
        let input = strip_bom(source);
        let (old, old_tags) = &self.original;
        let old_auth = auth_request(old);
        let new_auth = auth_request(&self.scope);
        validate(&old_auth, &new_auth, true)?;
        // Settings edits leave authentication to the auth writer below.
        let settings = Scope {
            auth_type: old.auth_type.clone(),
            auth: old.auth.clone(),
            ..self.scope.clone()
        };
        let fmt = format(&self.path)?;
        let mut output = match fmt {
            Format::Bru => bru::edit_collection_settings(input, old, &settings)?,
            Format::Yaml => yaml::edit_collection_settings(input, old, &settings)?,
        };
        if old_auth != new_auth {
            output = match fmt {
                Format::Bru => bru::edit_collection_auth(&output, &old_auth, &new_auth)?,
                Format::Yaml => yaml::edit_collection_auth(&output, &old_auth, &new_auth)?,
            };
        }
        if *old_tags != self.tags {
            output = match fmt {
                Format::Bru => bru::edit_tags(&output, &self.tags)?,
                Format::Yaml => yaml::edit_tags(&output, &self.tags)?,
            };
        }
        if source != input {
            output.insert(0, '\u{feff}');
        }
        let mut check = parse_scope(&self.path, &output)?;
        if check.auth_type == "oauth2" {
            check
                .auth
                .sort_by_key(|field| self.scope.auth.iter().position(|f| f.name == field.name));
        }
        if check != self.scope || read_tags(&self.path, &output)? != self.tags {
            return Err(Unsupported("folder settings would change on reload"));
        }
        Ok(output)
    }

    pub fn save(&mut self) -> Result<()> {
        let dir = self.path.parent().expect("absolute folder path");
        let expected = self.source.as_ref().map(|_| &self.path);
        if location(dir)?.as_ref() != expected {
            return Err(Error::Stale);
        }
        if !self.is_dirty() {
            if let Some(source) = &self.source {
                replace_checked(&self.path, source, source)?;
            }
            return Ok(());
        }
        let output = self.render()?;
        match &self.source {
            Some(previous) => replace_checked(&self.path, previous, &output)?,
            None => collection_auth::create(&self.path, &output)?,
        }
        self.source = Some(output);
        self.original = (self.scope.clone(), self.tags.clone());
        Ok(())
    }
}
