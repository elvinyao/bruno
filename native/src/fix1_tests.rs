//! Fix round 1: app-wide files that must survive a crash or a bad read.
use crate::workspace::Preferences;
use std::fs;

#[test]
fn unreadable_preferences_are_kept_aside_with_a_message() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    fs::write(&path, b"{\"theme\": \"dark\", oops").unwrap();
    let (prefs, problem) = Preferences::load_from(&path);
    let problem = problem.expect("a message");
    assert!(problem.contains("could not be read"), "{problem}");
    let backup = Preferences::backup_path(&path);
    assert_eq!(fs::read(&backup).unwrap(), b"{\"theme\": \"dark\", oops");
    // Saving the defaults afterwards keeps the copy.
    prefs.save_to(&path).unwrap();
    assert!(backup.is_file());
    assert!(Preferences::load_from(&path).1.is_none());
    // No file is no problem.
    let (_, none) = Preferences::load_from(&dir.path().join("missing.json"));
    assert!(none.is_none());
}

#[test]
fn preferences_are_saved_whole_with_no_temporary_files_left() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    Preferences::default().save_to(&path).unwrap();
    Preferences::default().save_to(&path).unwrap();
    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).is_ok());
}
