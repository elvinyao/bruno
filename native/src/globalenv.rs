//! Global environments, stored as Bruno stores them: one YAML file each in
//! the workspace's `environments` folder. A collection that no Bruno
//! workspace lists uses the default workspace in the app's config folder.
//! Which one is active is a local choice per workspace, kept in the
//! preferences and never written to the workspace.
use directories::ProjectDirs;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

/// The default workspace folder, created on the first write.
pub fn default_root() -> Option<PathBuf> {
    Some(
        ProjectDirs::from("com", "Bruno", "Bruno Native")?
            .config_dir()
            .join("default-workspace"),
    )
}

/// The workspace whose global environments apply to `collection`.
pub fn root_for(collection: Option<&Path>) -> Option<PathBuf> {
    collection
        .and_then(crate::workspace::workspace_dir)
        .or_else(default_root)
}

/// Whether `root` is a Bruno workspace rather than the default one.
pub fn is_workspace(root: &Path) -> bool {
    default_root().as_deref() != Some(root)
}

/// The `.yml` environment files of a workspace, in the list's order, with
/// their colors. Links and files that cannot be read or parsed are left
/// out, as Bruno leaves out a global environment it cannot parse.
pub fn scan(root: &Path) -> (Vec<String>, HashMap<String, String>) {
    let mut files = Vec::new();
    let mut colors = HashMap::new();
    let dir = root.join("environments");
    if dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let regular = entry.file_type().is_ok_and(|t| t.is_file());
            if !regular || !name.ends_with(".yml") || name.len() == 4 {
                continue;
            }
            match bruno_files::read_environment_color(&entry.path()) {
                Ok(Some(color)) => {
                    colors.insert(name.clone(), color);
                }
                Ok(None) => {}
                Err(_) => continue,
            }
            files.push(name);
        }
    }
    // readdir order in node (libuv sorts with strcmp), not the locale order
    // of collection environments.
    files.sort();
    (files, colors)
}

/// The file of the active global environment, if it is a plain name.
pub fn active_path(root: &Path, file: &str) -> Option<PathBuf> {
    (Path::new(file).file_name() == Some(file.as_ref()) && file.ends_with(".yml"))
        .then(|| root.join("environments").join(file))
}

/// Make the default workspace's folder before its first environment.
pub fn ensure(root: &Path) -> std::io::Result<()> {
    if is_workspace(root) {
        Ok(())
    } else {
        fs::create_dir_all(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_yaml_files_with_colors() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(scan(root.path()).0, Vec::<String>::new());
        let dir = root.path().join("environments");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("b.yml"), "name: b\ncolor: \"#CE4F3B\"\n").unwrap();
        fs::write(dir.join("a.yml"), "name: a\n").unwrap();
        fs::write(dir.join("c.bru"), "vars {\n}\n").unwrap();
        fs::create_dir(dir.join("d.yml")).unwrap();
        let (files, colors) = scan(root.path());
        assert_eq!(files, ["a.yml", "b.yml"]);
        assert_eq!(colors.get("b.yml").map(String::as_str), Some("#CE4F3B"));
        assert!(active_path(root.path(), "../a.yml").is_none());
        assert!(active_path(root.path(), "a.bru").is_none());
        assert_eq!(
            active_path(root.path(), "a.yml").unwrap(),
            dir.join("a.yml")
        );
    }
}

#[cfg(test)]
#[path = "globalenv_qa_tests.rs"]
mod qa_tests;
