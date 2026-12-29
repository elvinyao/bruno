//! Collection authentication uses the same field model, validation, and
//! compare-before-replace policy as the request editor.
use super::*;

pub struct CollectionAuth {
    doc: Document,
    exists: bool,
}

pub(super) fn location(root: &Path) -> Result<Option<PathBuf>> {
    let mut found = None;
    for name in [
        "collection.bru",
        "opencollection.yml",
        "opencollection.yaml",
    ] {
        let path = root.join(name);
        match regular(&path) {
            Ok(_) if found.is_some() => return Err(Unsupported("ambiguous scope files")),
            Ok(_) => found = Some(path),
            Err(Error::Io(e)) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(found)
}

pub(super) fn create(path: &Path, output: &str) -> Result<()> {
    stage(path, output)?
        .persist_noclobber(crate::paths::long(path))
        .map_err(|e| {
            if e.error.kind() == io::ErrorKind::AlreadyExists {
                Error::Stale
            } else {
                Error::Io(e.error)
            }
        })?;
    Ok(())
}

pub(super) fn parse_scope(path: &Path, text: &str) -> Result<Scope> {
    match format(path)? {
        Format::Bru => bru::scope(strip_bom(text)),
        Format::Yaml => yaml::scope(strip_bom(text)),
    }
}

fn projection(path: &Path, text: &str) -> Result<Request> {
    let scope = parse_scope(path, text)?;
    // A collection has no parent from which to inherit.
    let mode = match scope.auth_type.as_str() {
        "" | "inherit" => "none".into(),
        _ => scope.auth_type,
    };
    Ok(Request {
        auth_type: mode,
        auth: scope.auth,
        ..Default::default()
    })
}

impl CollectionAuth {
    /// An absent Bruno collection file is created only on the first edit.
    pub fn open(root: &Path) -> Result<Self> {
        let root = crate::paths::canonical(root)?;
        let existing = location(&root)?;
        let exists = existing.is_some();
        let path = existing.unwrap_or_else(|| root.join("collection.bru"));
        let source = if exists { read(&path)? } else { String::new() };
        let request = projection(&path, &source)?;
        Ok(Self {
            doc: Document {
                path,
                source,
                original: request.clone(),
                request,
            },
            exists,
        })
    }

    /// Only auth_type and auth are editable. Other changes fail the round trip.
    pub fn request_mut(&mut self) -> &mut Request {
        &mut self.doc.request
    }

    pub fn is_dirty(&self) -> bool {
        self.doc.is_dirty()
    }

    pub fn save(&mut self) -> Result<()> {
        let doc = &mut self.doc;
        let expected_path = self.exists.then_some(&doc.path);
        if location(doc.parent())?.as_ref() != expected_path {
            return Err(Error::Stale);
        }
        if !doc.is_dirty() {
            return if self.exists {
                doc.save_rendered(doc.source.clone())
            } else {
                Ok(())
            };
        }
        validate(&doc.original, &doc.request, true)?;
        let input = strip_bom(&doc.source);
        let mut output = match format(&doc.path)? {
            Format::Bru => bru::edit_collection_auth(input, &doc.original, &doc.request)?,
            Format::Yaml => yaml::edit_collection_auth(input, &doc.original, &doc.request)?,
        };
        if input != doc.source {
            output.insert(0, '\u{feff}');
        }
        let mut check = projection(&doc.path, &output)?;
        if check.auth_type == "oauth2" {
            check
                .auth
                .sort_by_key(|field| doc.request.auth.iter().position(|f| f.name == field.name));
        }
        if check != doc.request {
            return Err(Unsupported(
                "collection authentication would change on reload",
            ));
        }
        if self.exists {
            return doc.save_rendered(output);
        }
        create(&doc.path, &output)?;
        self.exists = true;
        doc.source = output;
        doc.original = doc.request.clone();
        Ok(())
    }
}
