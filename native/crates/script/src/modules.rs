//! Collection-local CommonJS. Only the caller can provide a collection root.
//! Module names never map to paths outside that root, including via links.
use rquickjs::{Ctx, Function};
use std::cell::Cell;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_READ: usize = 4 * 1024 * 1024;
const MAX_IMPORTS: usize = 512;

struct Modules {
    root: PathBuf,
    remaining: Cell<usize>,
    imports: Cell<usize>,
}

impl Modules {
    fn read(&self, path: &Path) -> Option<String> {
        let canonical = path.canonicalize().ok()?;
        if !canonical.starts_with(&self.root) || !canonical.is_file() || canonical != path {
            return None;
        }
        let mut text = String::new();
        let limit = self.remaining.get();
        let file = fs::File::open(canonical).ok()?;
        file.take(limit as u64 + 1).read_to_string(&mut text).ok()?;
        self.remaining.set(limit.saturating_sub(text.len()));
        (text.len() <= limit).then_some(text)
    }

    fn source(&self, path: &Path) -> Option<(String, String)> {
        if !matches!(path.extension()?.to_str()?, "js" | "cjs" | "json") {
            return None;
        }
        let name = path
            .strip_prefix(&self.root)
            .ok()?
            .to_str()?
            .replace('\\', "/");
        Some((name, self.read(path)?))
    }

    fn resolve(&self, id: &str, parent: &str) -> Option<(String, String)> {
        self.imports.set(self.imports.get().checked_sub(1)?);
        if id.is_empty() || id.len() + parent.len() > 2048 || id.starts_with('/') {
            return None;
        }
        let mut base = self.root.clone();
        if id.starts_with("./") || id.starts_with("../") {
            if let Some((folder, _)) = parent.rsplit_once('/') {
                append(&mut base, folder, &self.root)?;
            }
        } else {
            base.push("node_modules");
        }
        append(&mut base, id, &self.root)?;
        if let Some(found) = self.source(&base) {
            return Some(found);
        }
        for ext in ["js", "cjs", "json"] {
            if let Some(found) = self.source(&base.with_added_extension(ext)) {
                return Some(found);
            }
        }
        if !base.is_dir() {
            return None;
        }
        if let Some(manifest) = self.read(&base.join("package.json")) {
            let package: serde_json::Value = serde_json::from_str(&manifest).ok()?;
            if let Some(main) = package["main"].as_str() {
                let mut entry = base.clone();
                append(&mut entry, main, &base)?;
                if let Some(found) = self
                    .source(&entry)
                    .or_else(|| self.source(&entry.with_added_extension("js")))
                {
                    return Some(found);
                }
            }
        }
        self.source(&base.join("index.js"))
            .or_else(|| self.source(&base.join("index.cjs")))
    }
}

fn append(path: &mut PathBuf, name: &str, root: &Path) -> Option<()> {
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." if path != root => {
                path.pop();
            }
            part if part.starts_with('.') || part.contains(['\\', ':', '\0']) => return None,
            part => path.push(part),
        }
    }
    Some(())
}

pub fn install(ctx: &Ctx<'_>, root: Option<&Path>) -> rquickjs::Result<()> {
    let modules = root
        .and_then(|path| path.canonicalize().ok())
        .map(|root| Modules {
            root,
            remaining: Cell::new(MAX_READ),
            imports: Cell::new(MAX_IMPORTS),
        });
    let enabled = modules.is_some();
    let load = Function::new(ctx.clone(), move |id: String, parent: String| {
        let (name, source) = modules.as_ref()?.resolve(&id, &parent)?;
        Some(vec![name, source])
    })?;
    let install: Function = crate::eval_named(ctx, include_str!("modules.js"), "modules.js")?;
    install.call((load, enabled))
}
