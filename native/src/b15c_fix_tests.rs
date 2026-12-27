//! B15c review fixes: the folder search's ZIP check, the Install packages
//! runner (process group, Cancel, readers, login shell PATH, package
//! names, PATH entries), My computer's skips and the mount table, the
//! folder walk's level cap and Create Collection's rollback. Every test
//! works in its own temp folder (under /tmp on Unix); no test runs npm (a shell script stands in).
use crate::foldersearch as fsearch;
use crate::mounts::{self, MountKind};
use crate::mycomputer::{self as mc, Kind, Location, Platform};
use crate::npminstall as npm;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
// Only the Unix tests (processes, shells, links) use these.
#[cfg(unix)]
use crate::{
    foldersearch::{find_in_folders_with, Skips},
    npminstall::Invocation,
};
#[cfg(unix)]
use std::{
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant},
};

fn tmp() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("fix-b15c-")
        .tempdir_in(if cfg!(unix) {
            PathBuf::from("/tmp")
        } else {
            std::env::temp_dir()
        })
        .unwrap()
}

fn bru(parent: &Path, folder: &str, name: &str) -> PathBuf {
    let root = parent.join(folder);
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("bruno.json"),
        format!(r#"{{"version":"1","name":"{name}","type":"collection"}}"#),
    )
    .unwrap();
    root
}

#[cfg(unix)]
fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

// ------------------------------------------------------------ 1. zip check

/// An archive of `files`, then `patch` applied to the central directory
/// record of each named entry (its offset from the record's start, and
/// the bytes written there).
fn zip_with(files: &[(&str, &[u8])], patch: &[(&str, usize, &[u8])]) -> Vec<u8> {
    let mut writer = crate::transfer::zip::Writer::default();
    for (name, body) in files {
        writer.add(name, body).unwrap();
    }
    let mut bytes = writer.finish();
    for (name, offset, value) in patch {
        let mut found = false;
        for i in 0..bytes.len().saturating_sub(46) {
            if bytes[i..].starts_with(&0x0201_4b50u32.to_le_bytes()) {
                let len = u16::from_le_bytes([bytes[i + 28], bytes[i + 29]]) as usize;
                if bytes.get(i + 46..i + 46 + len) == Some(name.as_bytes()) {
                    bytes[i + offset..i + offset + value.len()].copy_from_slice(value);
                    found = true;
                }
            }
        }
        assert!(found, "{name} in the archive");
    }
    bytes
}

#[test]
fn zip_detection_reads_only_entry_names_like_adm_zip() {
    let dir = tmp();
    let big = vec![b'x'; 200_000];
    // The second entry uses a compression method nothing can unpack and
    // claims to be 4 GiB: unpacking every entry fails, the names alone do
    // not.
    let bytes = zip_with(
        &[
            ("api/bruno.json", br#"{"name":"a"}"#),
            ("api/blob.bin", &big),
        ],
        &[
            ("api/blob.bin", 10, &99u16.to_le_bytes()),
            ("api/blob.bin", 24, &u32::MAX.to_le_bytes()),
        ],
    );
    assert!(crate::transfer::zip::read(&bytes).is_err());
    let path = dir.path().join("export.zip");
    fs::write(&path, &bytes).unwrap();
    assert_eq!(fsearch::detect_format(&path, "export.zip"), Some("zip"));
    // An unsafe name beside it is not unpacked either (adm-zip lists it).
    let bytes = zip_with(
        &[
            ("c/opencollection.yml", b"info:\n  name: c\n"),
            ("c/xx/e", b"1"),
        ],
        &[("c/xx/e", 48, b"..")],
    );
    assert!(crate::transfer::zip::read(&bytes).is_err());
    let path = dir.path().join("unsafe.zip");
    fs::write(&path, &bytes).unwrap();
    assert_eq!(fsearch::detect_format(&path, "unsafe.zip"), Some("zip"));
    // Nothing that names a collection or a workspace: not importable.
    let path = dir.path().join("other.zip");
    fs::write(&path, zip_with(&[("a/readme.md", b"hi")], &[])).unwrap();
    assert_eq!(fsearch::detect_format(&path, "other.zip"), None);
}

#[test]
fn zip_workspace_detection_unpacks_only_workspace_yml() {
    let dir = tmp();
    let yml: &[u8] = b"opencollection: 1.0.0\ninfo:\n  name: \"Team\"\n  type: workspace\n\ncollections:\n\nspecs:\n\ndocs: ''\n";
    let bytes = zip_with(
        &[("Team/workspace.yml", yml), ("Team/huge.bin", b"zzzz")],
        &[("Team/huge.bin", 10, &77u16.to_le_bytes())],
    );
    assert!(crate::transfer::zip::read(&bytes).is_err());
    assert!(crate::wsops::is_workspace_zip(&bytes));
    let path = dir.path().join("team.zip");
    fs::write(&path, &bytes).unwrap();
    assert_eq!(fsearch::detect_format(&path, "team.zip"), Some("zip"));
    // A workspace.yml past 1 MiB is not unpacked (Bruno's size check).
    let bytes = zip_with(
        &[("Team/workspace.yml", yml)],
        &[("Team/workspace.yml", 24, &(2u32 << 20).to_le_bytes())],
    );
    assert!(!crate::wsops::is_workspace_zip(&bytes));
    // `.git` entries do not count as the archive's top folder.
    let bytes = zip_with(&[(".git/HEAD", b"ref"), ("workspace.yml", yml)], &[]);
    assert!(crate::wsops::is_workspace_zip(&bytes));
}

// -------------------------------------------------------- 2. npm process

#[cfg(unix)]
fn fake_node(dir: &Path, cli_body: &str) -> Invocation {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("bin");
    fs::create_dir_all(bin.join("node_modules/npm/bin")).unwrap();
    let node = bin.join("node");
    fs::write(&node, "#!/bin/sh\nexec /bin/sh \"$@\"\n").unwrap();
    fs::set_permissions(&node, fs::Permissions::from_mode(0o755)).unwrap();
    let cli = bin.join("node_modules/npm/bin/npm-cli.js");
    fs::write(&cli, cli_body).unwrap();
    Invocation { node, cli }
}

#[cfg(unix)]
fn alive(pid: &str) -> bool {
    std::process::Command::new("kill")
        .args(["-0", pid.trim()])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

/// Wait for a pid file a fake npm writes.
#[cfg(unix)]
fn read_pid(path: &Path) -> String {
    let start = Instant::now();
    loop {
        if let Ok(text) = fs::read_to_string(path) {
            if text.ends_with('\n') {
                return text;
            }
        }
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)),
            "no {path:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Wait until `pid` is gone (a killed process may take a moment).
#[cfg(unix)]
fn gone(pid: &str) -> bool {
    let start = Instant::now();
    while alive(pid) {
        if start.elapsed() > crate::test_time::scaled(Duration::from_secs(3)) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

#[cfg(unix)]
#[test]
fn a_timeout_kills_npm_and_everything_it_started() {
    let scripts = tmp();
    let collection = tmp();
    let pids = scripts.path().join("pids");
    let fake = fake_node(
        scripts.path(),
        &format!(
            "sleep 30 & echo $! > '{p}.child'; echo $$ > '{p}'; wait\n",
            p = pids.display()
        ),
    );
    let outcome = npm::run(
        Some(&fake),
        collection.path(),
        &names(&["x"]),
        Duration::from_millis(400),
        npm::MAX_OUTPUT,
    );
    assert_eq!(outcome.error_code, Some("TIMEOUT"));
    let child = read_pid(&scripts.path().join("pids.child"));
    assert!(gone(&read_pid(&pids)), "npm itself");
    assert!(gone(&child), "npm's own child (its process group)");
}

#[cfg(unix)]
#[test]
fn cancel_ends_the_install_and_its_children_at_once() {
    let scripts = tmp();
    let collection = tmp();
    let pids = scripts.path().join("pids");
    let fake = fake_node(
        scripts.path(),
        &format!(
            "echo started; sleep 30 & echo $! > '{p}.child'; echo $$ > '{p}'; wait\n",
            p = pids.display()
        ),
    );
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let dir = collection.path().to_owned();
    let handle = std::thread::spawn(move || {
        npm::run_with(
            Some(&fake),
            &dir,
            &names(&["x"]),
            npm::TIMEOUT,
            npm::MAX_OUTPUT,
            &flag,
        )
    });
    let child = read_pid(&scripts.path().join("pids.child"));
    let npm_pid = read_pid(&pids);
    let start = Instant::now();
    cancel.store(true, Ordering::Relaxed);
    let outcome = handle.join().unwrap();
    assert!(
        start.elapsed() < crate::test_time::scaled(Duration::from_secs(3)),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(outcome.error_code, Some("CANCELLED"));
    assert!(!outcome.success);
    assert_eq!(
        outcome.failure_message(),
        "npm install was cancelled. Install again or run the command manually."
    );
    assert!(outcome.stdout.contains("started"), "{outcome:?}");
    assert!(gone(&npm_pid) && gone(&child));
    // A cancel set before the start runs nothing.
    let marker = scripts.path().join("ran");
    let fake = fake_node(scripts.path(), &format!("touch '{}'\n", marker.display()));
    let outcome = npm::run_with(
        Some(&fake),
        collection.path(),
        &names(&["x"]),
        npm::TIMEOUT,
        64,
        &AtomicBool::new(true),
    );
    assert_eq!(outcome.error_code, Some("CANCELLED"));
    assert!(!marker.exists());
}

#[cfg(unix)]
#[test]
fn a_process_that_left_the_group_cannot_hold_the_install_open() {
    let Some(setsid) = ["/usr/bin/setsid", "/bin/setsid"]
        .into_iter()
        .find(|p| Path::new(p).is_file())
    else {
        return;
    };
    let scripts = tmp();
    let collection = tmp();
    let pid = scripts.path().join("escaped");
    // The escaped process keeps npm's stdout and stderr open for 20s.
    let fake = fake_node(
        scripts.path(),
        &format!(
            "{setsid} /bin/sh -c 'echo $$ > \"{p}\"; exec sleep 20' & sleep 30\n",
            p = pid.display()
        ),
    );
    let start = Instant::now();
    let outcome = npm::run(
        Some(&fake),
        collection.path(),
        &names(&["x"]),
        Duration::from_millis(300),
        npm::MAX_OUTPUT,
    );
    assert!(
        start.elapsed() < crate::test_time::scaled(Duration::from_secs(4)),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(outcome.error_code, Some("TIMEOUT"));
    // Clean up the escaped sleep (it is outside npm's group by design).
    let escaped = read_pid(&pid);
    let _ = std::process::Command::new("kill")
        .arg(escaped.trim())
        .status();
}

// ------------------------------------------------------ 3. package names

#[test]
fn package_names_are_ascii_only_like_js() {
    for good in ["lodash", "@Scope/Pkg_1.x", "a-b", "UUID"] {
        assert!(npm::valid_name(good), "{good}");
    }
    for bad in [
        "\u{212a}oa",
        "lodash\u{0301}",
        "ǅx",
        "a\u{00a0}b",
        "x\u{ff3f}",
    ] {
        assert!(!npm::valid_name(bad), "{bad:?}");
    }
}

// ------------------------------------------------- NIT: PATH entries

#[cfg(unix)]
#[test]
fn node_is_never_found_in_a_relative_path_entry() {
    let dir = tmp();
    let rel = dir.path().join("rel");
    fs::create_dir_all(&rel).unwrap();
    fs::write(rel.join("node"), "").unwrap();
    // The working folder holding a `node` is not on PATH by "", "." or a
    // relative name.
    let here = std::env::current_dir().unwrap();
    let relative = pathdiff(&rel, &here);
    for path in ["", ".", ":", relative.as_str()] {
        assert_eq!(npm::resolve_node(Some(path), &[]), None, "{path:?}");
    }
    let path = format!("rel:{}", rel.display());
    assert_eq!(npm::resolve_node(Some(&path), &[]), Some(rel.join("node")));
}

/// `to` relative to `from` (both absolute), with `..` parts.
#[cfg(unix)]
fn pathdiff(to: &Path, from: &Path) -> String {
    let ups = from.components().count() - 1;
    let mut out = "../".repeat(ups);
    out.push_str(to.strip_prefix("/").unwrap().to_str().unwrap());
    out
}

// --------------------------------------------- 5. login shell's PATH

#[cfg(unix)]
fn fake_shell(dir: &Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let shell = dir.join("fake-shell");
    fs::write(&shell, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&shell, fs::Permissions::from_mode(0o755)).unwrap();
    shell
}

#[cfg(unix)]
#[test]
fn the_login_shell_s_path_is_read_with_a_fixed_script() {
    let dir = tmp();
    let args = dir.path().join("args");
    // A shell whose profile prints a banner, then runs the script it got.
    let shell = fake_shell(
        dir.path(),
        &format!(
            "for a in \"$@\"; do echo \"[$a]\" >> '{a}'; done\n\
             echo 'Welcome!'\n\
             PATH=/opt/homebrew/bin:/usr/bin NVM_BIN=/nvm/bin FNM_MULTISHELL_PATH= /bin/sh -c \"$3\"",
            a = args.display()
        ),
    );
    let env = npm::shell_env(shell.to_str(), Duration::from_secs(5)).unwrap();
    assert_eq!(env.path, "/opt/homebrew/bin:/usr/bin");
    assert_eq!(env.shims, [Some("/nvm/bin".into()), None]);
    let logged = fs::read_to_string(&args).unwrap();
    assert!(logged.starts_with("[-l]\n[-c]\n[printf "), "{logged}");
    // Bruno's order: the shell's PATH first.
    assert_eq!(
        npm::merged_path(Some(&env), Some("/usr/local/bin")).as_deref(),
        Some("/opt/homebrew/bin:/usr/bin:/usr/local/bin")
    );
    assert_eq!(
        npm::merged_path(None, Some("/bin")).as_deref(),
        Some("/bin")
    );
}

#[cfg(unix)]
#[test]
fn a_slow_missing_or_relative_shell_gives_no_path() {
    let dir = tmp();
    let slow = fake_shell(dir.path(), "exec sleep 20");
    let start = Instant::now();
    assert_eq!(
        npm::shell_env(slow.to_str(), Duration::from_millis(300)),
        None
    );
    assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(3)));
    let failing = fake_shell(dir.path(), "exit 3");
    assert_eq!(
        npm::shell_env(failing.to_str(), Duration::from_secs(2)),
        None
    );
    for shell in [None, Some(""), Some("sh"), Some("/nope/shell")] {
        assert_eq!(
            npm::shell_env(shell, Duration::from_secs(2)),
            None,
            "{shell:?}"
        );
    }
}

// --------------------------------------------- 4. mounts and cloud folders

const MOUNTINFO: &str = "\
22 1 8:1 / / rw,relatime shared:1 - ext4 /dev/sda1 rw
30 22 0:40 / /home/u/nfs rw,relatime - nfs4 srv:/x rw
31 22 0:41 / /home/u/My\\040Drive rw - fuse.rclone gd: rw
32 22 8:17 / /mnt/usb rw - ext4 /dev/sdb1 rw
33 22 0:42 / /home/u/ssh rw - fuse.sshfs h: rw
34 22 0:43 / /tmp rw - tmpfs tmpfs rw
35 22 0:44 / /proc rw - proc proc rw
36 22 8:2 / /data rw - xfs /dev/sda2 rw
37 22 0:45 / /home/u/vault rw - fuse.gocryptfs v rw
bad line
";

#[test]
fn the_linux_mount_table_reads_like_bruno() {
    let mounts = mounts::parse_linux(MOUNTINFO);
    let kind = |p: &str| mounts.iter().find(|m| m.path == p).map(|m| m.kind);
    assert_eq!(kind("/"), Some(MountKind::Local));
    assert_eq!(kind("/home/u/nfs"), Some(MountKind::Network));
    assert_eq!(kind("/home/u/My Drive"), Some(MountKind::Cloud));
    assert_eq!(kind("/mnt/usb"), Some(MountKind::Removable));
    assert_eq!(kind("/home/u/ssh"), Some(MountKind::Network));
    assert_eq!(kind("/tmp"), Some(MountKind::Local));
    assert_eq!(kind("/proc"), Some(MountKind::System));
    assert_eq!(kind("/home/u/vault"), Some(MountKind::Local));
    assert_eq!(mounts.len(), 9);
    if cfg!(target_os = "macos") {
        return;
    }
    let mut choose = mounts::skipped_points(&mounts, false);
    choose.sort();
    assert_eq!(
        choose,
        [
            "/home/u/My Drive",
            "/home/u/nfs",
            "/home/u/ssh",
            "/home/u/vault",
            "/mnt/usb"
        ]
    );
    // My computer keeps a local FUSE mount (Bruno's kind !== 'local').
    let mut mine = mounts::skipped_points(&mounts, true);
    mine.sort();
    assert_eq!(
        mine,
        ["/home/u/My Drive", "/home/u/nfs", "/home/u/ssh", "/mnt/usb"]
    );
}

#[test]
fn the_mac_mount_table_reads_like_bruno() {
    let mounts = mounts::parse_mac(
        "/dev/disk3s1s1 on / (apfs, sealed, local, read-only, journaled)\n\
         //u@nas/share on /Volumes/share (smbfs, nodev, nosuid, mounted by u)\n\
         /dev/disk4s1 on /Volumes/USB Stick (msdos, local, nodev, nosuid, noowners)\n\
         /dev/disk3s6 on /System/Volumes/VM (apfs, local, noexec, journaled, nobrowse)\n\
         map auto_home on /System/Volumes/Data/home (autofs, automounted, nobrowse)\n\
         garbage\n",
    );
    let kind = |p: &str| mounts.iter().find(|m| m.path == p).map(|m| m.kind);
    assert_eq!(kind("/"), Some(MountKind::Local));
    assert_eq!(kind("/Volumes/share"), Some(MountKind::Network));
    assert_eq!(kind("/Volumes/USB Stick"), Some(MountKind::Removable));
    assert_eq!(kind("/System/Volumes/VM"), Some(MountKind::System));
    assert_eq!(kind("/System/Volumes/Data/home"), Some(MountKind::Network));
    assert_eq!(mounts.len(), 5);
}

#[test]
fn cloud_folders_are_found_like_bruno() {
    let home = tmp();
    fs::create_dir_all(home.path().join(".dropbox")).unwrap();
    fs::write(
        home.path().join(".dropbox/info.json"),
        r#"{"personal":{"path":"/data/Dropbox"},"business":{"path":""}}"#,
    )
    .unwrap();
    let none = |_: &str| None;
    assert_eq!(
        mc::cloud_folders(Platform::Linux, home.path(), &none),
        [PathBuf::from("/data/Dropbox")]
    );
    assert_eq!(
        mc::cloud_folders(Platform::Mac, home.path(), &none),
        [
            home.path().join("Library/Mobile Documents"),
            home.path().join("Library/CloudStorage"),
            PathBuf::from("/data/Dropbox"),
        ]
    );
    let appdata = tmp();
    fs::create_dir_all(appdata.path().join("Dropbox")).unwrap();
    fs::write(
        appdata.path().join("Dropbox/info.json"),
        r#"{"business":{"path":"D:/Work Dropbox"}}"#,
    )
    .unwrap();
    let app = appdata.path().to_string_lossy().into_owned();
    let env = move |k: &str| match k {
        "OneDrive" => Some("C:/Users/u/OneDrive".to_owned()),
        "OneDriveConsumer" => Some("c:/users/u/onedrive/".to_owned()),
        "USERPROFILE" => Some("C:/Users/u".to_owned()),
        "APPDATA" => Some(app.clone()),
        _ => None,
    };
    assert_eq!(
        mc::cloud_folders(Platform::Windows, home.path(), &env),
        [
            PathBuf::from("C:/Users/u/OneDrive"),
            PathBuf::from("D:/Work Dropbox")
        ],
        "one folder per key, case and trailing slashes ignored"
    );
    assert!(mc::cloud_folders(Platform::Other, home.path(), &none).is_empty());
}

fn location(path: &Path) -> Location {
    Location {
        id: path.to_string_lossy().into_owned(),
        path: path.to_owned(),
        kind: Kind::User,
    }
}

#[test]
fn my_computer_skips_cloud_mount_and_package_folders() {
    let home = tmp();
    let h = home.path();
    fs::create_dir_all(h.join(".dropbox")).unwrap();
    let dropbox = h.join("Dropbox");
    fs::write(
        h.join(".dropbox/info.json"),
        format!(
            r#"{{"personal":{{"path":{}}}}}"#,
            serde_json::to_string(&dropbox).unwrap()
        ),
    )
    .unwrap();
    bru(&dropbox, "synced", "In Dropbox");
    bru(&h.join("go/pkg/mod"), "dep", "Go module");
    bru(&h.join("lib/site-packages"), "pkg", "Python package");
    bru(&h.join("net"), "remote", "On a network drive");
    let kept = bru(h, "work/api", "Mine");
    let table = mounts::parse_linux(&format!(
        "30 22 0:40 / {} rw - nfs srv:/x rw\n",
        h.join("net").display()
    ));
    let skips = mc::skips(&table, Platform::Linux, Some(h), &|_| None);
    let scanned = mc::scan_with(&[location(h)], &AtomicBool::new(false), &skips).unwrap();
    let found: Vec<&str> = scanned.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(found, ["Mine"], "{scanned:?}");
    assert_eq!(scanned.rows[0].path, kept);
    // A cloud folder picked as a location of its own is still scanned.
    let scanned = mc::scan_with(&[location(&dropbox)], &AtomicBool::new(false), &skips).unwrap();
    assert_eq!(scanned.rows.len(), 1);
}

/// The home folder spelled through a link (as Windows' 8.3 short names
/// spell a folder otherwise than its real path): its package folders and
/// mounts are still skipped, as the walk compares real paths.
#[cfg(unix)]
#[test]
fn my_computer_skips_package_folders_under_a_linked_home() {
    let top = tmp();
    let real = top.path().join("real");
    fs::create_dir(&real).unwrap();
    let h = top.path().join("link");
    std::os::unix::fs::symlink(&real, &h).unwrap();
    bru(&h.join("go/pkg/mod"), "dep", "Go module");
    bru(&h.join("net"), "remote", "On a network drive");
    bru(&h, "work/api", "Mine");
    let table = mounts::parse_linux(&format!(
        "30 22 0:40 / {} rw - nfs srv:/x rw\n",
        h.join("net").display()
    ));
    let skips = mc::skips(&table, Platform::Linux, Some(&h), &|_| None);
    let scanned = mc::scan_with(&[location(&h)], &AtomicBool::new(false), &skips).unwrap();
    let found: Vec<&str> = scanned.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(found, ["Mine"], "{scanned:?}");
}

#[cfg(unix)]
#[test]
fn a_link_into_a_skipped_folder_is_not_listed() {
    let dir = tmp();
    let mount = dir.path().join("mnt");
    bru(&mount, "remote", "Remote");
    let picked = dir.path().join("picked");
    fs::create_dir_all(&picked).unwrap();
    std::os::unix::fs::symlink(mount.join("remote"), picked.join("link")).unwrap();
    let skips = Skips {
        keys: [fsearch::key_of(&fs::canonicalize(&mount).unwrap())].into(),
        ..Skips::default()
    };
    let found = find_in_folders_with(&[picked], &AtomicBool::new(false), 100, &skips).unwrap();
    assert!(found.collections.is_empty(), "{found:?}");
}

#[test]
fn my_computer_stops_at_bruno_s_depth_limit() {
    let dir = tmp();
    let real = bruno_files::paths::canonical(dir.path()).unwrap();
    let base_depth = real
        .components()
        .filter(|c| matches!(c, std::path::Component::Normal(_)))
        .count();
    let mut at_limit = real.clone();
    for _ in base_depth..mc::MAX_FOLDER_DEPTH - 1 {
        at_limit.push("d");
    }
    // A collection 32 levels down is found; one 33 levels down is not.
    bru(&at_limit, "found", "Found");
    bru(&at_limit.join("deeper"), "hidden", "Too deep");
    let skips = mc::skips(&[], Platform::Other, None, &|_| None);
    let scanned = mc::scan_with(&[location(&real)], &AtomicBool::new(false), &skips).unwrap();
    let found: Vec<&str> = scanned.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(found, ["Found"]);
    // The Choose folder search has no such limit.
    let found = fsearch::find_in_folders(&[real], &AtomicBool::new(false), 1000).unwrap();
    assert_eq!(found.collections.len(), 2);
}

#[test]
fn the_skips_text_names_only_what_is_skipped() {
    assert_eq!(
        mc::SKIPS_TEXT,
        "Bruno skips system and hidden folders, dependency caches, network drives and cloud folders like iCloud Drive, OneDrive and Dropbox."
    );
}

// ------------------------------------------------ NIT: per-level growth

#[test]
fn a_wide_level_never_holds_more_than_the_budget() {
    let dir = tmp();
    // 3 folders at the first level, 2 under each: a budget of 4 reads the
    // root and 3 folders and stops early, the rest never queued.
    for i in 0..3 {
        for j in 0..2 {
            fs::create_dir_all(dir.path().join(format!("{i}/{j}"))).unwrap();
        }
    }
    bru(dir.path(), "2/1/c", "Far");
    let found =
        fsearch::find_in_folders(&[dir.path().to_owned()], &AtomicBool::new(false), 4).unwrap();
    assert!(found.stopped_early);
    assert!(found.collections.is_empty());
    // A budget that fits finds it and does not stop early.
    let found =
        fsearch::find_in_folders(&[dir.path().to_owned()], &AtomicBool::new(false), 11).unwrap();
    assert!(!found.stopped_early);
    assert_eq!(found.collections.len(), 1);
    // A budget one short of the deepest level still stops early.
    let found =
        fsearch::find_in_folders(&[dir.path().to_owned()], &AtomicBool::new(false), 10).unwrap();
    assert!(found.stopped_early);
}

// ---------------------------------------------- NIT: create's rollback

#[test]
fn a_failed_create_removes_only_its_own_files() {
    let dir = tmp();
    let target = dir.path().join("coll");
    fs::create_dir(&target).unwrap();
    // Another program's file lands in the folder meanwhile.
    fs::write(target.join("theirs.txt"), "keep").unwrap();
    let files = [
        (target.join("bruno.json"), "{}".to_owned()),
        (target.join("missing/.gitignore"), "x".to_owned()),
    ];
    assert!(crate::collnew::write_new_files(&target, true, &files).is_err());
    assert!(!target.join("bruno.json").exists(), "its own file is gone");
    assert_eq!(
        fs::read_to_string(target.join("theirs.txt")).unwrap(),
        "keep"
    );
    // An existing file of the same name is never removed.
    fs::write(target.join("bruno.json"), "mine").unwrap();
    let files = [(target.join("bruno.json"), "{}".to_owned())];
    assert!(crate::collnew::write_new_files(&target, false, &files).is_err());
    assert_eq!(
        fs::read_to_string(target.join("bruno.json")).unwrap(),
        "mine"
    );
    // A folder this call made goes when it is empty again.
    let made = dir.path().join("made");
    fs::create_dir(&made).unwrap();
    let files = [
        (made.join("a"), String::new()),
        (made.join("x/b"), String::new()),
    ];
    assert!(crate::collnew::write_new_files(&made, true, &files).is_err());
    assert!(!made.exists());
}
