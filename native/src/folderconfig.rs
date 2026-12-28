//! Folder Settings logic, kept apart from the UI: the tabs and their marks,
//! and where a folder that inherits its authentication takes it from.
use crate::theme::Mark;
use bruno_files::Scope;
use std::path::{Path, PathBuf};

/// Bruno's Folder Settings tabs, in tab-bar order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FolderTab {
    #[default]
    Headers,
    Script,
    Test,
    Vars,
    Auth,
    Docs,
    Settings,
}

pub const FOLDER_TABS: [(FolderTab, &str); 7] = [
    (FolderTab::Headers, "Headers"),
    (FolderTab::Script, "Script"),
    (FolderTab::Test, "Test"),
    (FolderTab::Vars, "Vars"),
    (FolderTab::Auth, "Auth"),
    (FolderTab::Docs, "Docs"),
    (FolderTab::Settings, "Settings"),
];

/// The mark of each tab: enabled header and variable counts, a dot for
/// scripts, tests, effective authentication and tags.
pub fn tab_mark(tab: FolderTab, scope: &Scope, tags: &[String], auth: bool) -> Mark {
    let count = |n: usize| if n > 0 { Mark::Count(n) } else { Mark::None };
    let dot = |on: bool| if on { Mark::Dot } else { Mark::None };
    let enabled = |rows: &[bruno_files::Field]| rows.iter().filter(|f| f.enabled).count();
    match tab {
        FolderTab::Headers => count(enabled(&scope.headers)),
        FolderTab::Script => dot(!scope.pre_script.is_empty() || !scope.post_script.is_empty()),
        FolderTab::Test => dot(!scope.tests.is_empty()),
        FolderTab::Vars => count(enabled(&scope.vars) + enabled(&scope.post_vars)),
        FolderTab::Auth => dot(auth),
        FolderTab::Docs => Mark::None,
        FolderTab::Settings => dot(!tags.is_empty()),
    }
}

/// Where an inheriting folder takes its authentication from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthSource {
    Collection,
    Folder(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inherited {
    pub source: AuthSource,
    /// "Collection", or the folder's name.
    pub name: String,
    pub mode: String,
}

/// A parent folder of the one being edited: its directory, name and auth
/// mode ("" when it has no folder file).
pub struct Ancestor {
    pub dir: PathBuf,
    pub name: String,
    pub mode: String,
}

/// Bruno's getEffectiveAuthSource: the nearest parent folder whose mode is
/// set and is not Inherit, else the collection. `ancestors` run outermost
/// first.
pub fn inherited_auth(collection_mode: &str, ancestors: &[Ancestor]) -> Inherited {
    if let Some(folder) = ancestors
        .iter()
        .rev()
        .find(|a| !matches!(a.mode.as_str(), "" | "inherit"))
    {
        return Inherited {
            source: AuthSource::Folder(folder.dir.clone()),
            name: folder.name.clone(),
            mode: folder.mode.clone(),
        };
    }
    Inherited {
        source: AuthSource::Collection,
        name: "Collection".into(),
        // A collection has no parent: no mode is No Auth.
        mode: match collection_mode {
            "" | "inherit" => "none".into(),
            mode => mode.into(),
        },
    }
}

/// Bruno's hasEffectiveAuth: the folder's own mode, or the inherited one,
/// is some authentication.
pub fn has_effective_auth(own_mode: &str, inherited: &Inherited) -> bool {
    let mode = if own_mode == "inherit" {
        inherited.mode.as_str()
    } else {
        own_mode
    };
    !matches!(mode, "" | "none" | "inherit")
}

/// What an inheriting request takes its authentication from (Bruno's
/// `getEffectiveAuthSource` with the source's auth), for the Auth tab's
/// "Auth inherited from …" line and its read-only fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RequestInherited {
    /// `None` for the collection.
    pub folder: Option<PathBuf>,
    pub mode: String,
    pub auth: Vec<bruno_files::Field>,
}

/// [`RequestInherited`] for the request at `path`: the nearest folder
/// above it whose folder file sets a mode other than Inherit, else the
/// collection. Reads files (the app reads the layers once for this and the
/// editors, see [inherited_from]).
#[cfg(test)]
pub fn request_inherited(root: &Path, path: &Path) -> RequestInherited {
    let layers = bruno_files::read_inheritance_layers(root, path).unwrap_or_default();
    let (dirs, scopes): (Vec<_>, Vec<_>) = layers.into_iter().unzip();
    inherited_from(root, &dirs, &scopes)
}

/// [`RequestInherited`] from the layers a send reads
/// ([bruno_files::read_inheritance_layers]), split into their folders and
/// scopes; the source is the one [crate::editor::auth_source] picks.
pub fn inherited_from(
    root: &Path,
    dirs: &[PathBuf],
    scopes: &[bruno_files::Scope],
) -> RequestInherited {
    match crate::editor::auth_source(scopes) {
        Some(i) => RequestInherited {
            folder: dirs.get(i).filter(|dir| dir.as_path() != root).cloned(),
            mode: scopes[i].auth_type.clone(),
            auth: scopes[i].auth.clone(),
        },
        None => RequestInherited {
            folder: None,
            mode: "none".into(),
            // A collection set to Inherit keeps its fields.
            auth: dirs
                .iter()
                .position(|dir| dir.as_path() == root)
                .map(|i| scopes[i].auth.clone())
                .unwrap_or_default(),
        },
    }
}

/// The folders between the collection root and `dir`, outermost first,
/// excluding both.
pub fn parent_dirs(root: &Path, dir: &Path) -> Vec<PathBuf> {
    let Ok(relative) = dir.strip_prefix(root) else {
        return Vec::new();
    };
    let mut current = root.to_path_buf();
    let mut dirs = Vec::new();
    let parts: Vec<_> = relative.components().collect();
    for part in parts.iter().take(parts.len().saturating_sub(1)) {
        current.push(part);
        dirs.push(current.clone());
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;
    use bruno_files::Field;

    fn ancestor(dir: &str, mode: &str) -> Ancestor {
        Ancestor {
            dir: dir.into(),
            name: dir.to_uppercase(),
            mode: mode.into(),
        }
    }

    #[test]
    fn marks_follow_brunos_tab_bar() {
        let mut scope = Scope::default();
        let tags: Vec<String> = vec![];
        for (tab, _) in FOLDER_TABS {
            assert_eq!(tab_mark(tab, &scope, &tags, false), Mark::None);
        }
        scope.headers = vec![
            Field {
                name: "a".into(),
                ..Field::default()
            },
            Field {
                name: "b".into(),
                enabled: false,
                ..Field::default()
            },
        ];
        scope.vars = scope.headers.clone();
        scope.post_vars = scope.headers.clone();
        scope.post_script = "x".into();
        scope.tests = "t".into();
        let tags = vec!["smoke".to_string()];
        assert_eq!(
            tab_mark(FolderTab::Headers, &scope, &tags, true),
            Mark::Count(1)
        );
        assert_eq!(
            tab_mark(FolderTab::Vars, &scope, &tags, true),
            Mark::Count(2)
        );
        for tab in [
            FolderTab::Script,
            FolderTab::Test,
            FolderTab::Auth,
            FolderTab::Settings,
        ] {
            assert_eq!(tab_mark(tab, &scope, &tags, true), Mark::Dot);
        }
        assert_eq!(tab_mark(FolderTab::Docs, &scope, &tags, true), Mark::None);
    }

    #[test]
    fn nearest_set_parent_folder_wins_over_the_collection() {
        let none = inherited_auth("", &[]);
        assert_eq!(none.source, AuthSource::Collection);
        assert_eq!(none.name, "Collection");
        assert_eq!(none.mode, "none");
        let chain = [
            ancestor("a", "basic"),
            ancestor("a/b", "inherit"),
            ancestor("a/b/c", ""),
        ];
        let found = inherited_auth("bearer", &chain);
        assert_eq!(found.source, AuthSource::Folder("a".into()));
        assert_eq!(found.name, "A");
        assert_eq!(found.mode, "basic");
        let chain = [ancestor("a", "basic"), ancestor("a/b", "none")];
        assert_eq!(inherited_auth("bearer", &chain).mode, "none");
        let chain = [ancestor("a", "inherit")];
        let collection = inherited_auth("bearer", &chain);
        assert_eq!(collection.source, AuthSource::Collection);
        assert_eq!(collection.mode, "bearer");
    }

    #[test]
    fn effective_auth_resolves_inherit() {
        let bearer = inherited_auth("bearer", &[]);
        let none = inherited_auth("none", &[]);
        assert!(has_effective_auth("inherit", &bearer));
        assert!(!has_effective_auth("inherit", &none));
        assert!(has_effective_auth("basic", &none));
        assert!(!has_effective_auth("none", &bearer));
    }

    #[test]
    fn parents_between_root_and_folder() {
        let root = Path::new("/c");
        assert!(parent_dirs(root, Path::new("/c/a")).is_empty());
        assert_eq!(
            parent_dirs(root, Path::new("/c/a/b/d")),
            [PathBuf::from("/c/a"), PathBuf::from("/c/a/b")]
        );
        assert!(parent_dirs(root, Path::new("/elsewhere/a")).is_empty());
    }
}

#[cfg(test)]
#[path = "folderconfig_qa_tests.rs"]
mod qa_tests;
