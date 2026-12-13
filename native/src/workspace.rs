use anyhow::{bail, Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Default, Serialize, Deserialize)]
pub struct Preferences {
    pub last: Option<PathBuf>,
    #[serde(default)]
    pub selections: BTreeMap<PathBuf, Selection>,
}

#[derive(Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    #[serde(skip)]
    pub modules: bool,
    pub environment: Option<String>,
    pub dotenv: Option<String>,
}

impl Preferences {
    pub(crate) fn path() -> Option<PathBuf> {
        Some(
            ProjectDirs::from("com", "Bruno", "Bruno Native")?
                .config_dir()
                .join("preferences.json"),
        )
    }
    pub fn load() -> Self {
        Self::path()
            .and_then(|p| fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) -> Result<()> {
        let path = Self::path().context("No configuration folder")?;
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(&serde_json::to_vec(self)?)?;
        file.persist(path)?;
        Ok(())
    }
}

#[derive(Default)]
pub struct Tree {
    pub rows: Vec<Row>,
    pub environments: Vec<String>,
    pub dotenv: Vec<String>,
}

pub struct Row {
    pub path: PathBuf,
    pub directory: bool,
    pub name: String,
    pub depth: usize,
    pub search: String,
}

fn is_request(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|s| s.to_str()),
        Some("bru" | "yml" | "yaml")
    ) && !matches!(
        path.file_stem().and_then(|s| s.to_str()),
        Some("collection" | "folder" | "opencollection" | "workspace")
    )
}

impl Tree {
    pub fn scan(root: &Path) -> Result<Self> {
        let mut tree = Self::default();
        tree.visit(root, root, 0)?;
        tree.environments.sort();
        tree.dotenv.sort();
        Ok(tree)
    }
    fn visit(&mut self, root: &Path, dir: &Path, depth: usize) -> Result<()> {
        if depth > 64 {
            bail!("Collection exceeds 64 folder levels")
        }
        let mut items = Vec::new();
        for entry in fs::read_dir(dir).with_context(|| format!("Cannot read {}", dir.display()))? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if depth == 0 && kind.is_file() && (name == ".env" || name.starts_with(".env.")) {
                self.dotenv.push(name);
                continue;
            }
            if name.starts_with('.') || name == "node_modules" || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() && name == "environments" {
                if depth == 0 {
                    for env in fs::read_dir(path)? {
                        let env = env?;
                        if env.file_type()?.is_file() && is_request(&env.path()) {
                            self.environments
                                .push(env.file_name().to_string_lossy().into_owned());
                        }
                    }
                }
                continue;
            }
            if kind.is_dir() || (kind.is_file() && is_request(&path)) {
                items.push((!kind.is_dir(), name, path));
            }
        }
        items.sort();
        for (file, name, path) in items {
            let index = self.rows.len();
            let search = path.strip_prefix(root)?.to_string_lossy().to_lowercase();
            self.rows.push(Row {
                path: path.clone(),
                directory: !file,
                name,
                depth,
                search,
            });
            if !file {
                self.visit(root, &path, depth + 1)?;
                if self.rows.len() == index + 1 {
                    self.rows.pop();
                }
            }
        }
        Ok(())
    }

    pub fn visible(&self, query: &str, closed: &HashSet<PathBuf>) -> Vec<usize> {
        let query = query.to_lowercase();
        let mut hidden = None;
        let mut rows = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            if !query.is_empty() {
                if !row.directory && row.search.contains(&query) {
                    rows.push(i)
                }
                continue;
            }
            if hidden.is_some_and(|depth| row.depth > depth) {
                continue;
            }
            hidden = (row.directory && closed.contains(&row.path)).then_some(row.depth);
            rows.push(i);
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filter_visits_collapsed_requests_and_skips_metadata() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        for dir in ["environments", "api", ".git", "node_modules"] {
            fs::create_dir(root.join(dir))?;
            fs::write(root.join(dir).join("example.bru"), "")?;
        }
        for file in [
            "api/folder.bru",
            "opencollection.yml",
            ".env.alice",
            "collection.bru",
        ] {
            fs::write(root.join(file), "")?;
        }
        let tree = Tree::scan(root)?;
        assert_eq!(tree.rows.len(), 2);
        assert_eq!(tree.environments, ["example.bru"]);
        assert_eq!(tree.dotenv, [".env.alice"]);
        let closed = HashSet::from([root.join("api")]);
        assert_eq!(tree.visible("", &closed), [0]);
        assert_eq!(tree.visible("EXAMPLE", &closed), [1]);
        Ok(())
    }
}
