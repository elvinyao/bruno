//! QA B5: Folder Settings marks and inherited authentication against
//! Bruno's FolderSettings tab bar and utils/auth (getEffectiveAuthSource,
//! hasEffectiveAuth).
use super::*;
use bruno_files::Field;

fn ancestor(dir: &str, name: &str, mode: &str) -> Ancestor {
    Ancestor {
        dir: dir.into(),
        name: name.into(),
        mode: mode.into(),
    }
}

/// getEffectiveAuthSource skips folders without a mode or with Inherit and
/// stops at the nearest other one, "none" included; its name is shown as
/// "Auth inherited from {name}".
#[test]
fn effective_auth_source_matches_bruno() {
    let chain = [
        ancestor("/c/a", "Accounts", "apikey"),
        ancestor("/c/a/b", "Billing", "none"),
        ancestor("/c/a/b/d", "Drafts", ""),
        ancestor("/c/a/b/d/e", "Edits", "inherit"),
    ];
    let source = inherited_auth("bearer", &chain);
    assert_eq!(source.source, AuthSource::Folder("/c/a/b".into()));
    assert_eq!(source.name, "Billing");
    assert_eq!(source.mode, "none");
    // The folder being edited has "inherit": no auth applies (mode none).
    assert!(!has_effective_auth("inherit", &source));
    let source = inherited_auth("oauth2", &chain[2..]);
    assert_eq!(source.source, AuthSource::Collection);
    assert_eq!(source.name, "Collection");
    assert!(has_effective_auth("inherit", &source));
    // A folder file without an auth block has no mode: hasEffectiveAuth is false.
    assert!(!has_effective_auth("", &source));
    // A collection that itself says inherit has nothing to inherit.
    assert_eq!(inherited_auth("inherit", &[]).mode, "none");
}

/// FolderSettings tab bar: counts are of enabled rows only; a script or
/// test made of whitespace is still truthy in JS and shows a dot.
#[test]
fn tab_marks_match_folder_settings_index() {
    let off = Field {
        name: "x".into(),
        enabled: false,
        ..Field::default()
    };
    let scope = Scope {
        headers: vec![off.clone()],
        vars: vec![off.clone()],
        post_vars: vec![off],
        pre_script: " ".into(),
        tests: "\n".into(),
        docs: "docs".into(),
        ..Scope::default()
    };
    assert_eq!(tab_mark(FolderTab::Headers, &scope, &[], false), Mark::None);
    assert_eq!(tab_mark(FolderTab::Vars, &scope, &[], false), Mark::None);
    assert_eq!(tab_mark(FolderTab::Script, &scope, &[], false), Mark::Dot);
    assert_eq!(tab_mark(FolderTab::Test, &scope, &[], false), Mark::Dot);
    assert_eq!(tab_mark(FolderTab::Docs, &scope, &[], false), Mark::None);
    let labels: Vec<_> = FOLDER_TABS.iter().map(|(_, l)| *l).collect();
    assert_eq!(
        labels,
        ["Headers", "Script", "Test", "Vars", "Auth", "Docs", "Settings"]
    );
}

#[test]
fn parent_dirs_handles_odd_paths() {
    let root = Path::new("/c");
    assert!(parent_dirs(root, root).is_empty());
    assert!(parent_dirs(root, Path::new("/cx/a/b")).is_empty());
    assert_eq!(
        parent_dirs(Path::new("/c/"), Path::new("/c/a/b")),
        [PathBuf::from("/c/a")]
    );
}
