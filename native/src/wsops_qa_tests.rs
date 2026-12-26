//! QA B15b: data safety of the workspace file operations (trash, import,
//! export, move into workspace). Every test works in its own temp folder.
#![cfg_attr(not(unix), allow(dead_code, unused_imports))]
use super::*;
use crate::transfer::zip::Writer;
#[cfg(unix)]
use std::os::unix::fs::{symlink, PermissionsExt};

fn tmp() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("qa-b15b-")
        .tempdir_in(if cfg!(unix) {
            PathBuf::from("/tmp")
        } else {
            std::env::temp_dir()
        })
        .unwrap()
}

fn workspace(dir: &Path, name: &str) -> PathBuf {
    wsm::create(name, &crate::fsops::sanitize_name(name), dir).unwrap()
}

fn collection(dir: &Path, name: &str) -> PathBuf {
    let root = dir.join(name);
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("bruno.json"),
        format!(r#"{{"version":"1","name":"{name}","type":"collection"}}"#),
    )
    .unwrap();
    root
}

fn listing(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return vec![];
    };
    let mut out: Vec<String> = entries
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// Every path below `dir` (links not followed), relative, sorted.
fn tree(dir: &Path) -> Vec<String> {
    let mut out = vec![];
    let mut stack = vec![dir.to_owned()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let e = e.unwrap();
            let p = e.path();
            let relative = p.strip_prefix(dir).unwrap().to_string_lossy().into_owned();
            out.push(if cfg!(windows) {
                relative.replace('\\', "/")
            } else {
                relative
            });
            if fs::symlink_metadata(&p).unwrap().is_dir() {
                stack.push(p);
            }
        }
    }
    out.sort();
    out
}

const YML: &str = "opencollection: 1.0.0\ninfo:\n  name: \"Team\"\n  type: workspace\n\ncollections:\n\nspecs:\n\ndocs: ''\n";

fn yml(name: &str) -> String {
    YML.replace("\"Team\"", &format!("\"{name}\""))
}

/// A stored (uncompressed) ZIP with full control of each entry's name,
/// declared size and Unix mode.
/// (name, body, declared size, Unix mode)
type RawEntry<'a> = (&'a [u8], &'a [u8], Option<u32>, Option<u32>);

fn raw_zip(entries: &[RawEntry]) -> Vec<u8> {
    let mut data = vec![];
    let mut central = vec![];
    for (name, body, declared, mode) in entries {
        let offset = data.len() as u32;
        let crc = crc32fast::hash(body);
        let size = declared.unwrap_or(body.len() as u32);
        data.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        data.extend_from_slice(&20u16.to_le_bytes());
        data.extend_from_slice(&0x0800u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&[0; 4]);
        data.extend_from_slice(&crc.to_le_bytes());
        data.extend_from_slice(&(body.len() as u32).to_le_bytes());
        data.extend_from_slice(&size.to_le_bytes());
        data.extend_from_slice(&(name.len() as u16).to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(name);
        data.extend_from_slice(body);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&(0x0300u16 | 20).to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&[0; 4]);
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(body.len() as u32).to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0; 8]);
        central.extend_from_slice(&(mode.unwrap_or(0o100644) << 16).to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name);
    }
    let start = data.len() as u32;
    let count = entries.len() as u16;
    data.extend_from_slice(&central);
    data.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    data.extend_from_slice(&[0; 4]);
    data.extend_from_slice(&count.to_le_bytes());
    data.extend_from_slice(&count.to_le_bytes());
    data.extend_from_slice(&(central.len() as u32).to_le_bytes());
    data.extend_from_slice(&start.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data
}

fn zip_of(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut w = Writer::default();
    for (name, text) in entries {
        w.add(name, text.as_bytes()).unwrap();
    }
    w.finish()
}

// ---------------------------------------------------------------- trash

#[cfg(unix)]
#[test]
fn qa_trashinfo_is_the_freedesktop_format_with_escaped_path() {
    let t = tmp();
    let victim = t.path().join("a b%東京#?");
    fs::create_dir(&victim).unwrap();
    fs::write(victim.join("x.bru"), "x").unwrap();
    let trash = t.path().join("share/Trash");
    let moved = freedesktop_trash(&victim, &trash, 1_700_000_000_000).unwrap();
    assert_eq!(moved, trash.join("files/a b%東京#?"));
    assert!(!victim.exists());
    assert_eq!(fs::read_to_string(moved.join("x.bru")).unwrap(), "x");
    let info = fs::read_to_string(trash.join("info/a b%東京#?.trashinfo")).unwrap();
    let prefix = trash_info_path(t.path());
    assert_eq!(
        info,
        format!(
            "[Trash Info]\nPath={prefix}/a%20b%25%E6%9D%B1%E4%BA%AC%23%3F\nDeletionDate=2023-11-14T22:13:20\n"
        )
    );
    // Path is absolute, as the spec asks for the home trash.
    assert!(info.contains("Path=/"));
    // The trash folders are private (0700).
    for d in [&trash, &trash.join("files"), &trash.join("info")] {
        let mode = fs::metadata(d).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "{}", d.display());
    }
}

#[cfg(unix)]
#[test]
fn qa_trash_info_path_escapes_non_utf8_and_reserved_bytes() {
    use std::os::unix::ffi::OsStrExt;
    let p = Path::new(std::ffi::OsStr::from_bytes(b"/t/\xff\x00 ;=&+"));
    assert_eq!(trash_info_path(p), "/t/%FF%00%20%3B%3D%26%2B");
    assert_eq!(trash_info_path(Path::new("/a-b_c.d~e/F")), "/a-b_c.d~e/F");
}

#[test]
fn qa_trash_date_edges() {
    assert_eq!(trash_date(0, 0), "1970-01-01T00:00:00");
    // 2024-02-29 23:59:59.999 UTC (leap day, millis dropped).
    assert_eq!(trash_date(1_709_251_199_999, 0), "2024-02-29T23:59:59");
    assert_eq!(trash_date(1_709_251_200_000, 0), "2024-03-01T00:00:00");
}

#[cfg(unix)]
#[test]
fn qa_trash_name_collisions_never_overwrite() {
    let t = tmp();
    let trash = t.path().join("Trash");
    fs::create_dir_all(trash.join("files/team")).unwrap();
    fs::write(trash.join("files/team/old.txt"), "old").unwrap();
    fs::create_dir_all(trash.join("info")).unwrap();
    // A stray info file without its files entry also takes the name.
    fs::write(trash.join("info/team.2.trashinfo"), "stray").unwrap();
    let mut moved = vec![];
    for round in 0..3 {
        let victim = t.path().join(format!("r{round}/team"));
        fs::create_dir_all(&victim).unwrap();
        fs::write(victim.join("n"), round.to_string()).unwrap();
        moved.push(freedesktop_trash(&victim, &trash, 0).unwrap());
        assert!(!victim.exists());
    }
    let names: Vec<String> = moved
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["team.3", "team.4", "team.5"]);
    assert_eq!(
        fs::read_to_string(trash.join("files/team/old.txt")).unwrap(),
        "old"
    );
    assert_eq!(
        fs::read_to_string(trash.join("info/team.2.trashinfo")).unwrap(),
        "stray"
    );
    for (i, name) in names.iter().enumerate() {
        assert_eq!(
            fs::read_to_string(trash.join("files").join(name).join("n")).unwrap(),
            i.to_string()
        );
        let info = fs::read_to_string(trash.join(format!("info/{name}.trashinfo"))).unwrap();
        assert!(info.contains(&format!("/r{i}/team\n")), "{info}");
    }
}

#[cfg(unix)]
#[test]
fn qa_trash_moves_a_symlink_itself_never_its_target() {
    let t = tmp();
    let target = collection(t.path(), "real");
    let link = t.path().join("link");
    symlink(&target, &link).unwrap();
    let trash = t.path().join("Trash");
    let moved = freedesktop_trash(&link, &trash, 0).unwrap();
    assert!(fs::symlink_metadata(&moved)
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(fs::symlink_metadata(&link).is_err());
    assert!(
        target.join("bruno.json").is_file(),
        "the link's target was trashed"
    );
    // A folder holding a link to outside: the outside folder stays.
    let outside = collection(t.path(), "outside");
    let ws = t.path().join("ws");
    fs::create_dir(&ws).unwrap();
    symlink(&outside, ws.join("linked")).unwrap();
    freedesktop_trash(&ws, &trash, 0).unwrap();
    assert!(outside.join("bruno.json").is_file());
    // Same with the macOS-style folder trash.
    let link2 = t.path().join("link2");
    symlink(&target, &link2).unwrap();
    let moved = folder_trash(&link2, &t.path().join(".Trash")).unwrap();
    assert!(fs::symlink_metadata(&moved)
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(target.join("bruno.json").is_file());
}

#[cfg(unix)]
#[test]
fn qa_trash_failures_leave_the_folder_and_no_info_behind() {
    let t = tmp();
    // The trash inside the folder being trashed: rename into itself fails.
    let ws = t.path().join("share");
    fs::create_dir_all(ws.join("keep")).unwrap();
    fs::write(ws.join("keep/f"), "f").unwrap();
    let trash = ws.join("Trash");
    assert!(freedesktop_trash(&ws, &trash, 0).is_err());
    assert_eq!(fs::read_to_string(ws.join("keep/f")).unwrap(), "f");
    assert!(listing(&trash.join("info")).is_empty());
    assert!(listing(&trash.join("files")).is_empty());
    // A folder that does not exist.
    let trash = t.path().join("Trash");
    assert!(freedesktop_trash(&t.path().join("gone"), &trash, 0).is_err());
    assert!(listing(&trash.join("info")).is_empty());
    // A 250-byte name: its .trashinfo name is too long for the file system.
    let long = t.path().join("é".repeat(125));
    fs::create_dir(&long).unwrap();
    fs::write(long.join("f"), "f").unwrap();
    match freedesktop_trash(&long, &trash, 0) {
        Ok(moved) => assert_eq!(fs::read_to_string(moved.join("f")).unwrap(), "f"),
        Err(_) => {
            assert_eq!(fs::read_to_string(long.join("f")).unwrap(), "f");
            assert!(listing(&trash.join("info")).is_empty());
        }
    }
    // An unwritable info folder: nothing moves.
    let locked = t.path().join("LockedTrash");
    fs::create_dir_all(locked.join("files")).unwrap();
    fs::create_dir_all(locked.join("info")).unwrap();
    fs::set_permissions(locked.join("info"), fs::Permissions::from_mode(0o500)).unwrap();
    let victim = collection(t.path(), "victim");
    let result = freedesktop_trash(&victim, &locked, 0);
    fs::set_permissions(locked.join("info"), fs::Permissions::from_mode(0o700)).unwrap();
    // Root ignores permissions; only check when it was refused.
    if result.is_err() {
        assert!(victim.join("bruno.json").is_file());
        assert!(listing(&locked.join("files")).is_empty());
    }
}

#[cfg(unix)]
#[test]
fn qa_same_device_and_cross_device_error_mapping() {
    let t = tmp();
    let a = collection(t.path(), "a");
    // A trash not made yet: the nearest existing parent stands in.
    assert!(same_device(&a, &t.path().join("x/y/z/Trash")));
    assert!(crosses_devices(&std::io::Error::from_raw_os_error(18)));
    assert!(!crosses_devices(&std::io::Error::from_raw_os_error(2)));
    // A missing source is never "same device".
    assert!(!same_device(&t.path().join("missing"), t.path()));
}

#[cfg(unix)]
#[test]
fn qa_delete_check_guards() {
    let t = tmp();
    let default = workspace(t.path(), "Default");
    let ws = workspace(t.path(), "Team");
    // The default workspace reached through a link is still refused.
    let link = t.path().join("default-link");
    symlink(&default, &link).unwrap();
    let open = vec![ws.clone(), link.clone()];
    assert!(delete_check(&link, &open, &default, None).is_err());
    // A workspace reached through a link resolves to its real folder (as
    // Bruno's realpath): that folder is what goes to the trash.
    let ws_link = t.path().join("team-link");
    symlink(&ws, &ws_link).unwrap();
    let real = delete_check(&ws_link, std::slice::from_ref(&ws_link), &default, None).unwrap();
    assert_eq!(real, bruno_files::paths::canonical(&ws).unwrap());
    // A folder that holds the home folder.
    let home = ws.join("home/me");
    fs::create_dir_all(&home).unwrap();
    assert!(delete_check(&ws, &open, &default, Some(&home)).is_err());
    // Not open: refused even though it is a workspace.
    let other = workspace(t.path(), "Other");
    assert!(delete_check(&other, &open, &default, None).is_err());
    // workspace.yml gone: refused.
    fs::remove_file(other.join(wsm::FILE)).unwrap();
    assert!(delete_check(&other, std::slice::from_ref(&other), &default, None).is_err());
    // A sibling whose name starts with the workspace's is not "inside".
    let team2 = workspace(t.path(), "Team2");
    assert!(delete_check(&ws, &[ws.clone(), team2], &default, None).is_ok());
}

#[cfg(unix)]
#[test]
fn qa_collection_delete_check_guards() {
    let t = tmp();
    let ws = workspace(t.path(), "Team");
    let default = workspace(t.path(), "Default");
    // A plain folder is not a collection.
    let plain = t.path().join("plain");
    fs::create_dir(&plain).unwrap();
    assert!(collection_delete_check(&plain, &ws, &default, None, &[]).is_err());
    // A collection folder that holds the workspace.
    fs::write(
        t.path().join("bruno.json"),
        r#"{"version":"1","name":"x","type":"collection"}"#,
    )
    .unwrap();
    assert!(collection_delete_check(t.path(), &ws, &default, None, &[]).is_err());
    // A link to the home folder posing as a collection.
    let home = collection(t.path(), "home");
    let link = t.path().join("homelink");
    symlink(&home, &link).unwrap();
    assert!(collection_delete_check(&link, &ws, &default, Some(&home), &[]).is_err());
    let api = collection(&ws.join("collections"), "api");
    assert!(collection_delete_check(&api, &ws, &default, None, &[]).is_ok());
}

// --------------------------------------------------------------- import

fn import_refused(bytes: &[u8]) {
    let t = tmp();
    let loc = t.path().join("loc");
    fs::create_dir(&loc).unwrap();
    let outside = t.path().join("evil");
    assert!(import(bytes, &loc, 7).is_err(), "import should be refused");
    assert!(listing(&loc).is_empty(), "left behind: {:?}", tree(&loc));
    assert!(!outside.exists(), "wrote outside the location");
    assert_eq!(listing(t.path()), ["loc"]);
}

#[test]
fn qa_import_refuses_zip_slip_before_writing() {
    let y = yml("Team");
    for bad in [
        "../evil/x.txt",
        "ws/../../evil/x.txt",
        "/tmp/evil/x.txt",
        "..\\evil\\x.txt",
        "C:/evil/x.txt",
        "C:\\evil\\x.txt",
        "ws/CON/x.txt",
        "ws/a\0b",
    ] {
        let bytes = raw_zip(&[
            (b"ws/workspace.yml", y.as_bytes(), None, None),
            (bad.as_bytes(), b"x", None, None),
        ]);
        import_refused(&bytes);
    }
}

#[test]
fn qa_import_refuses_links_and_huge_entries() {
    let y = yml("Team");
    // A symlink entry (Unix mode 0120777) pointing outside.
    import_refused(&raw_zip(&[
        (b"ws/workspace.yml", y.as_bytes(), None, None),
        (b"ws/link", b"/etc", None, Some(0o120777)),
    ]));
    // An entry that says it expands to 4 GiB.
    import_refused(&raw_zip(&[
        (b"ws/workspace.yml", y.as_bytes(), None, None),
        (b"ws/big", b"x", Some(u32::MAX), None),
    ]));
    // Many entries adding up past the limit.
    let half = Some((crate::transfer::zip::MAX_EXPANDED / 2 + 1) as u32);
    import_refused(&raw_zip(&[
        (b"ws/workspace.yml", y.as_bytes(), None, None),
        (b"ws/a", b"x", half, None),
        (b"ws/b", b"x", half, None),
    ]));
    // A deflate bomb that says it is small.
    let mut w = Writer::default();
    w.add("ws/workspace.yml", y.as_bytes()).unwrap();
    w.add("ws/zeros", &vec![0u8; 8 * 1024 * 1024]).unwrap();
    let mut bytes = w.finish();
    // Make the central directory claim 10 bytes for "ws/zeros".
    let name = b"ws/zeros";
    let at = bytes.windows(name.len()).rposition(|w| w == name).unwrap() - 46;
    bytes[at + 24..at + 28].copy_from_slice(&10u32.to_le_bytes());
    import_refused(&bytes);
    // Duplicate entries: the second never replaces the first.
    import_refused(&zip_of(&[
        ("ws/workspace.yml", &y),
        ("ws/a.bru", "one"),
        ("ws/a.bru", "two"),
    ]));
}

#[test]
fn qa_import_refuses_invalid_workspace_yml_before_writing() {
    for text in [
        "info:\n  name: X\n  type: collection\n",
        "info:\n  type: workspace\n",
        "info:\n  name: ''\n  type: workspace\n",
        "info:\n  name: 123\n  type: workspace\n",
        "info:\n  name: [a]\n  type: workspace\n",
        "- a\n- b\n",
        "info: [\n",
        "",
        "name: Legacy\ntype: workspace\n",
    ] {
        import_refused(&zip_of(&[("ws/workspace.yml", text), ("ws/a.bru", "a")]));
    }
    // No workspace.yml at the root of the one folder.
    import_refused(&zip_of(&[
        ("ws/sub/workspace.yml", &yml("X")),
        ("ws/a.bru", "a"),
    ]));
    // workspace.yml only inside .git.
    import_refused(&zip_of(&[
        (".git/workspace.yml", &yml("X")),
        ("a.bru", "a"),
    ]));
}

#[test]
fn qa_import_names_stay_inside_the_location() {
    let t = tmp();
    let loc = t.path().join("loc");
    fs::create_dir(&loc).unwrap();
    for (name, folder) in [
        ("../../evil", "..-..-evil"),
        ("a/b\\c", "a-b-c"),
        ("..", IMPORTED_NAME),
        (".", IMPORTED_NAME),
        ("CON", IMPORTED_NAME),
        ("   ", IMPORTED_NAME),
        ("東京 チーム", "東京 チーム"),
    ] {
        let text = format!("info:\n  name: {name:?}\n  type: workspace\n");
        let dir = import(&zip_of(&[("workspace.yml", &text)]), &loc, 1).unwrap();
        assert_eq!(
            dir.parent().unwrap(),
            bruno_files::paths::canonical(&loc).unwrap()
        );
        let got = dir.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            got == folder || got.starts_with(&format!("{folder} (")),
            "{name:?} → {got}"
        );
    }
    assert_eq!(listing(t.path()), ["loc"]);
    assert!(!listing(&loc).iter().any(|n| n.starts_with("_bruno_temp_")));
}

#[cfg(unix)]
#[test]
fn qa_import_does_not_follow_a_dangling_link_at_the_target() {
    let t = tmp();
    let loc = t.path().join("loc");
    fs::create_dir(&loc).unwrap();
    let elsewhere = t.path().join("elsewhere");
    symlink(&elsewhere, loc.join("Team")).unwrap();
    let dir = import(&zip_of(&[("workspace.yml", &yml("Team"))]), &loc, 1).unwrap();
    assert_eq!(dir.file_name().unwrap(), "Team (1)");
    assert!(!elsewhere.exists());
    assert!(fs::symlink_metadata(loc.join("Team"))
        .unwrap()
        .file_type()
        .is_symlink());
}

#[test]
fn qa_import_accepts_a_windows_style_export_and_drops_nested_git() {
    let t = tmp();
    let y = yml("Win");
    let bytes = zip_of(&[
        ("workspace.yml", &y),
        ("collections\\api\\bruno.json", "{}"),
        ("collections\\api\\.git\\HEAD", "ref"),
        ("collections\\api\\.GIT\\config", "x"),
        ("collections\\api\\.gitignore", "node_modules"),
    ]);
    let dir = import(&bytes, t.path(), 1).unwrap();
    assert_eq!(
        tree(&dir),
        [
            "collections",
            "collections/api",
            "collections/api/.gitignore",
            "collections/api/bruno.json",
            "workspace.yml"
        ]
    );
    assert_eq!(fs::read_to_string(dir.join(wsm::FILE)).unwrap(), y);
}

#[test]
fn qa_detection_matches_bruno_limits() {
    let y = yml("Team");
    assert!(is_workspace_zip(&zip_of(&[("workspace.yml", &y)])));
    assert!(is_workspace_zip(&zip_of(&[
        ("ws/workspace.yml", &y),
        ("ws/a", "a")
    ])));
    // A workspace.yml over 1 MiB does not make a workspace export.
    let big = format!("{y}# {}\n", "x".repeat(MAX_ARCHIVED_FILE));
    assert!(!is_workspace_zip(&zip_of(&[("workspace.yml", &big)])));
    // Two top-level folders: workspace.yml must be at the root.
    assert!(!is_workspace_zip(&zip_of(&[
        ("a/workspace.yml", &y),
        ("b/x", "x")
    ])));
    // A .git folder beside the one folder does not count.
    assert!(is_workspace_zip(&zip_of(&[
        ("ws/workspace.yml", &y),
        (".git/HEAD", "x")
    ])));
}

// --------------------------------------------------------------- export

#[cfg(unix)]
#[test]
fn qa_export_round_trip_keeps_bytes_and_drops_env_and_links() {
    let t = tmp();
    let ws = workspace(t.path(), "Round 東京");
    let api = ws.join("collections/api");
    fs::create_dir_all(api.join("sub")).unwrap();
    fs::write(api.join("bruno.json"), "{}").unwrap();
    fs::write(api.join("sub/r.bru"), "get {\n  url: x\n}\n").unwrap();
    fs::write(api.join(".env"), "SECRET=1").unwrap();
    fs::write(api.join(".env.production"), "SECRET=2").unwrap();
    fs::write(api.join("sub/.env"), "SECRET=3").unwrap();
    fs::write(api.join("env.txt"), "kept").unwrap();
    fs::write(api.join(".envrc"), "kept").unwrap();
    fs::write(ws.join(".env"), "SECRET=4").unwrap();
    let outside = t.path().join("outside.txt");
    fs::write(&outside, "outside secret").unwrap();
    symlink(&outside, api.join("link.txt")).unwrap();
    let bytes = export(&ws).unwrap();
    let files = zip::read(&bytes).unwrap();
    let names: Vec<String> = files
        .iter()
        .map(|f| f.path.to_string_lossy().into_owned())
        .collect();
    for n in &names {
        assert!(!n.contains(".env") || n.ends_with(".envrc"), "{n}");
        assert!(!n.contains("link.txt"), "{n}");
    }
    assert!(!files
        .iter()
        .any(|f| f.contents.windows(6).any(|w| w == b"SECRET")));
    let back = import(&bytes, &t.path().join("."), 2).unwrap();
    assert_eq!(back.file_name().unwrap(), "Round 東京 (1)");
    assert_eq!(
        fs::read(back.join(wsm::FILE)).unwrap(),
        fs::read(ws.join(wsm::FILE)).unwrap()
    );
    assert_eq!(
        fs::read_to_string(back.join("collections/api/sub/r.bru")).unwrap(),
        "get {\n  url: x\n}\n"
    );
    assert!(back.join("collections/api/env.txt").is_file());
    assert!(back.join("collections/api/.envrc").is_file());
    assert!(!back.join("collections/api/.env").exists());
}

#[test]
fn qa_export_skips_dotenv_in_any_case() {
    let t = tmp();
    let ws = workspace(t.path(), "Case");
    fs::write(ws.join(".ENV"), "SECRET=1").unwrap();
    fs::write(ws.join(".Env.Local"), "SECRET=2").unwrap();
    let files = zip::read(&export(&ws).unwrap()).unwrap();
    let names: Vec<String> = files
        .iter()
        .map(|f| f.path.to_string_lossy().into_owned())
        .collect();
    assert!(
        !names.iter().any(|n| n.to_lowercase().starts_with(".env")),
        "{names:?}"
    );
}

#[cfg(unix)]
#[test]
#[ignore = "D24: the ZIP export skips symlinked files; JS packs the content a link points to, which can carry files from outside the collection"]
fn qa_export_includes_symlinked_files_like_js() {
    let t = tmp();
    let ws = workspace(t.path(), "Links");
    let outside = t.path().join("shared.bru");
    fs::write(&outside, "shared").unwrap();
    symlink(&outside, ws.join("shared.bru")).unwrap();
    let files = zip::read(&export(&ws).unwrap()).unwrap();
    assert!(files
        .iter()
        .any(|f| f.path == Path::new("shared.bru") && f.contents == b"shared"));
}

// ----------------------------------------------------------------- move

#[test]
fn qa_move_numbers_on_collision_and_keeps_git() {
    let t = tmp();
    let ws = workspace(t.path(), "Team");
    fs::create_dir_all(ws.join("collections/api")).unwrap();
    fs::write(ws.join("collections/api/keep"), "keep").unwrap();
    fs::create_dir_all(ws.join("collections/api - 1")).unwrap();
    let a = collection(&t.path().join("x"), "api");
    fs::create_dir_all(a.join(".git/objects/ab")).unwrap();
    fs::write(a.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(a.join(".git/objects/ab/cd"), [0u8, 1, 2, 255]).unwrap();
    fs::write(a.join(".env"), "S=1").unwrap();
    let before = tree(&a);
    let moved = move_collection(&ws, &a).unwrap();
    assert_eq!(
        moved,
        bruno_files::paths::canonical(&ws.join("collections/api - 2")).unwrap()
    );
    assert_eq!(tree(&moved), before);
    assert_eq!(
        fs::read(moved.join(".git/objects/ab/cd")).unwrap(),
        [0u8, 1, 2, 255]
    );
    assert_eq!(
        fs::read_to_string(ws.join("collections/api/keep")).unwrap(),
        "keep"
    );
    assert!(!a.exists());
    // A file (not a folder) named like the target also counts as taken.
    fs::write(ws.join("collections/api - 3"), "file").unwrap();
    let b = collection(&t.path().join("y"), "api");
    let moved = move_collection(&ws, &b).unwrap();
    assert_eq!(moved.file_name().unwrap(), "api - 4");
    assert_eq!(
        fs::read_to_string(ws.join("collections/api - 3")).unwrap(),
        "file"
    );
}

#[test]
fn qa_move_refusals_move_nothing() {
    let t = tmp();
    let ws = workspace(t.path(), "Team");
    let inside = collection(&ws.join("collections"), "in");
    assert!(move_collection(&ws, &inside).is_err());
    assert!(inside.join("bruno.json").is_file());
    // The workspace folder itself, or a folder holding it.
    assert!(move_collection(&ws, &ws).is_err());
    assert!(move_collection(&ws, t.path()).is_err());
    assert!(ws.join(wsm::FILE).is_file());
    // Without workspace.yml at the destination.
    let plain = t.path().join("plain");
    fs::create_dir(&plain).unwrap();
    let c = collection(&t.path().join("z"), "c");
    assert!(move_collection(&plain, &c).is_err());
    assert!(c.join("bruno.json").is_file());
    assert!(!plain.join("collections").exists());
    // A name that sanitizes to nothing.
    let odd = collection(t.path(), "---");
    assert!(move_collection(&ws, &odd).is_err());
    assert!(odd.join("bruno.json").is_file());
    // A missing collection.
    assert!(move_collection(&ws, &t.path().join("missing")).is_err());
}

#[cfg(unix)]
#[test]
fn qa_move_refuses_a_symlinked_collection_like_js() {
    let t = tmp();
    let ws = workspace(t.path(), "Team");
    collection(t.path(), "real");
    let link = t.path().join("link");
    symlink("real", &link).unwrap();
    let result = move_collection(&ws, &link);
    let moved_link = ws.join("collections/link");
    let dangling = fs::symlink_metadata(&moved_link).is_ok() && !moved_link.exists();
    assert!(result.is_err(), "moved to {result:?}, dangling: {dangling}");
}

#[test]
fn qa_recents_follow_without_duplicates() {
    let t = tmp();
    let a = collection(t.path(), "a");
    let b = collection(t.path(), "b");
    let row = |p: &Path| wsm::Recent {
        path: p.to_owned(),
        name: None,
        folder_name: p.file_name().unwrap().to_string_lossy().into_owned(),
        updated_at: 1,
    };
    let mut list = vec![row(&a), row(&b)];
    // Moving a onto b's place (b already listed): one row is left.
    fs::remove_dir_all(&b).unwrap();
    fs::rename(&a, &b).unwrap();
    assert!(move_recent(&mut list, &a, &b));
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].folder_name, "b");
    assert!(!move_recent(&mut list, &t.path().join("none"), &a));
}
