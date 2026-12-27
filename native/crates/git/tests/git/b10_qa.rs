//! QA for B10: bulk stage/unstage/discard against Bruno's git-panel
//! (simple-git `add -A --`, `reset -q --`, `checkout --` + `clean -f --`),
//! argument injection through file names and clone URLs, force delete,
//! whole-file and visual diff parsing, focus refresh and per-frame cost.
use std::{
    fs,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

use super::{fixture, git, invoke, record, Action, Area, File, GitPanel, Repo, Status};
use crate::git::{
    clone,
    diff::{rows, RowKind},
};

const REQUEST: &str = "meta {\n  name: Users\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://api.example.com/users\n  body: none\n  auth: none\n}\n\nheaders {\n  Accept: application/json\n}\n";
const YML: &str = "info:\n  name: Users\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: https://api.example.com/users\n  headers:\n    - name: Accept\n      value: application/json\n";

fn files(s: &Status, area: Area) -> Vec<File> {
    s.files.iter().filter(|f| f.area == area).cloned().collect()
}

fn paths(s: &Status, area: Area) -> Vec<String> {
    let mut list: Vec<_> = files(s, area).into_iter().map(|f| f.path).collect();
    list.sort();
    list
}

fn drain(panel: &mut GitPanel) {
    let start = Instant::now();
    while panel.job.is_some() {
        panel.poll();
        assert!(start.elapsed() < crate::tests::scaled(Duration::from_secs(60)));
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn frame(ctx: &egui::Context, panel: &mut GitPanel, focused: bool) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1100., 700.),
        )),
        focused,
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| panel.show(ui));
    })
}

/// Names that a Git CLI without `--` would read as options or globs
/// (Windows has no `*` in file names).
#[cfg(unix)]
const HOSTILE: [&str; 6] = [
    "--output=pwned.bru",
    "-rf.bru",
    "a b.bru",
    "用户 登录.bru",
    "[v2] users.bru",
    "*.bru",
];
#[cfg(not(unix))]
const HOSTILE: [&str; 5] = [
    "--output=pwned.bru",
    "-rf.bru",
    "a b.bru",
    "用户 登录.bru",
    "[v2] users.bru",
];

#[test]
fn qa_stage_and_unstage_all_treat_dash_and_glob_names_as_paths() {
    let dir = fixture();
    let root = dir.path();
    let api = root.join("api");
    fs::create_dir(api.join("-dir")).unwrap();
    for name in HOSTILE {
        fs::write(api.join(name), "one\n").unwrap();
    }
    fs::write(api.join("-dir/--force.bru"), "one\n").unwrap();
    fs::write(api.join("v users.bru"), "glob bait\n").unwrap();
    record(root);
    for name in HOSTILE {
        fs::write(api.join(name), "two\n").unwrap();
    }
    fs::write(api.join("-dir/--force.bru"), "two\n").unwrap();
    // Untracked, and deleted, dash names too.
    fs::write(api.join("--new.bru"), "new\n").unwrap();
    fs::remove_file(api.join("v users.bru")).unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    let working = files(&s, Area::Working);
    assert_eq!(working.len(), HOSTILE.len() + 3, "{working:?}");
    assert_eq!(repo.change(&s, &Action::Bulk(working, true)), Ok("Staged"));
    let s = repo.status().unwrap();
    assert!(files(&s, Area::Working).is_empty());
    assert_eq!(files(&s, Area::Staged).len(), HOSTILE.len() + 3);
    // No option was honoured: --output would have written this file.
    assert!(!api.join("pwned.bru").exists() && !root.join("pwned.bru").exists());

    assert_eq!(
        repo.change(&s, &Action::Bulk(files(&s, Area::Staged), false)),
        Ok("Unstaged")
    );
    let s = repo.status().unwrap();
    assert!(files(&s, Area::Staged).is_empty());
    assert_eq!(files(&s, Area::Working).len(), HOSTILE.len() + 3);
    // Unstaging kept the working versions.
    let glob = HOSTILE[HOSTILE.len() - 1];
    assert_eq!(fs::read_to_string(api.join(glob)).unwrap(), "two\n");
    assert!(api.join("--new.bru").exists());
}

#[test]
fn qa_bulk_unstage_on_an_unborn_branch() {
    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("a.bru"), "a\n").unwrap();
    fs::write(api.join("-b.bru"), "b\n").unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    assert_eq!(s.oid, "(initial)");
    assert_eq!(
        repo.change(&s, &Action::Bulk(files(&s, Area::Working), true)),
        Ok("Staged")
    );
    let s = repo.status().unwrap();
    assert_eq!(paths(&s, Area::Staged), ["-b.bru", "a.bru"]);
    assert_eq!(
        repo.change(&s, &Action::Bulk(files(&s, Area::Staged), false)),
        Ok("Unstaged")
    );
    let s = repo.status().unwrap();
    assert_eq!(paths(&s, Area::Working), ["-b.bru", "a.bru"]);
}

#[test]
fn qa_bulk_refuses_mixed_areas_and_conflicts() {
    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("a.bru"), "a\n").unwrap();
    record(dir.path());
    fs::write(api.join("a.bru"), "b\n").unwrap();
    fs::write(api.join("n.bru"), "n\n").unwrap();
    git(&api, &["add", "n.bru"]);
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    // A staged file in a "stage all" list is stale, as is an empty list.
    assert!(repo
        .change(&s, &Action::Bulk(s.files.clone(), true))
        .is_err());
    assert!(repo.change(&s, &Action::Bulk(Vec::new(), true)).is_err());
    let s2 = repo.status().unwrap();
    assert_eq!(s2.files, s.files);
}

#[test]
fn qa_discard_all_handles_dash_and_glob_names_without_injection() {
    // Every name here is discardable in Bruno (`checkout --`, `clean -f --`)
    // (dash names are covered by qa_discard_all_includes_leading_dash_files).
    let dir = fixture();
    let root = dir.path();
    let api = root.join("api");
    let names = ["a b.bru", "用户 登录.bru", "[v2] users.bru", "*.bru"]
        .into_iter()
        .filter(|name| cfg!(unix) || !name.contains('*'))
        .collect::<Vec<_>>();
    for name in &names {
        fs::write(api.join(name), "one\n").unwrap();
    }
    fs::write(api.join("v users.bru"), "keep\n").unwrap();
    record(root);
    for name in &names {
        fs::write(api.join(name), "two\n").unwrap();
    }
    fs::write(api.join("[v2] new.bru"), "untracked\n").unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    let reviewed = repo.review(&s, &files(&s, Area::Working)).unwrap();
    assert_eq!(
        repo.change(&s, &Action::Discard(reviewed)),
        Ok("Discarded changes")
    );
    for name in &names {
        assert_eq!(fs::read_to_string(api.join(name)).unwrap(), "one\n");
    }
    assert!(!api.join("[v2] new.bru").exists());
    assert_eq!(
        fs::read_to_string(api.join("v users.bru")).unwrap(),
        "keep\n"
    );
    assert!(repo.status().unwrap().files.is_empty());
}

#[test]
fn qa_discard_all_includes_leading_dash_files() {
    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("--output=x.bru"), "one\n").unwrap();
    fs::write(api.join("ok.bru"), "one\n").unwrap();
    record(dir.path());
    fs::write(api.join("--output=x.bru"), "two\n").unwrap();
    fs::write(api.join("ok.bru"), "two\n").unwrap();
    fs::write(api.join("-rf.bru"), "untracked\n").unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    let reviewed = repo
        .review(&s, &files(&s, Area::Working))
        .expect("Bruno reviews and discards every listed change");
    assert!(repo.change(&s, &Action::Discard(reviewed)).is_ok());
    assert_eq!(
        fs::read_to_string(api.join("--output=x.bru")).unwrap(),
        "one\n"
    );
    assert!(!api.join("-rf.bru").exists());
    assert!(!api.join("x.bru").exists());
}

#[cfg(unix)]
#[test]
fn qa_discard_all_with_an_untracked_symlink() {
    let dir = fixture();
    let api = dir.path().join("api");
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("target.txt"), "keep\n").unwrap();
    fs::write(api.join("a.bru"), "one\n").unwrap();
    record(dir.path());
    fs::write(api.join("a.bru"), "two\n").unwrap();
    std::os::unix::fs::symlink(outside.path().join("target.txt"), api.join("link.bru")).unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    let reviewed = repo.review(&s, &files(&s, Area::Working)).unwrap();
    assert!(repo.change(&s, &Action::Discard(reviewed)).is_ok());
    assert_eq!(fs::read_to_string(api.join("a.bru")).unwrap(), "one\n");
    assert!(fs::symlink_metadata(api.join("link.bru")).is_err());
    // Only the link went; its target stays.
    assert_eq!(
        fs::read_to_string(outside.path().join("target.txt")).unwrap(),
        "keep\n"
    );
}

#[cfg(unix)]
#[test]
fn qa_discard_never_follows_a_symlink_out_of_the_collection() {
    let dir = fixture();
    let api = dir.path().join("api");
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("victim.bru"), "keep\n").unwrap();
    fs::write(api.join("a.bru"), "one\n").unwrap();
    record(dir.path());
    std::os::unix::fs::symlink(outside.path(), api.join("linked")).unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    // A forged entry through the link is refused, whether listed or not.
    let forged = File {
        path: "linked/victim.bru".into(),
        area: Area::Working,
        kind: '?',
        index: String::new(),
    };
    assert!(repo.reviewed_file(&forged).is_err());
    let _ = repo.review(&s, &files(&s, Area::Working));
    assert_eq!(
        fs::read_to_string(outside.path().join("victim.bru")).unwrap(),
        "keep\n"
    );
}

#[test]
fn qa_discard_in_a_subfolder_collection_leaves_siblings_alone() {
    let dir = fixture();
    let root = dir.path();
    let api = root.join("api");
    let sibling = root.join("api2");
    fs::create_dir(&sibling).unwrap();
    fs::write(api.join("a.bru"), "a\n").unwrap();
    fs::write(sibling.join("a.bru"), "a\n").unwrap();
    fs::write(root.join("api.bru"), "a\n").unwrap();
    record(root);
    for path in [
        api.join("a.bru"),
        sibling.join("a.bru"),
        root.join("api.bru"),
    ] {
        fs::write(path, "changed\n").unwrap();
    }
    fs::write(sibling.join("new.bru"), "new\n").unwrap();
    fs::write(root.join("new.bru"), "new\n").unwrap();
    fs::write(api.join("new.bru"), "new\n").unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    assert_eq!(paths(&s, Area::Working), ["a.bru", "new.bru"]);
    let reviewed = repo.review(&s, &files(&s, Area::Working)).unwrap();
    assert!(repo.change(&s, &Action::Discard(reviewed)).is_ok());
    assert_eq!(fs::read_to_string(api.join("a.bru")).unwrap(), "a\n");
    assert!(!api.join("new.bru").exists());
    for path in [sibling.join("a.bru"), root.join("api.bru")] {
        assert_eq!(fs::read_to_string(path).unwrap(), "changed\n");
    }
    assert!(sibling.join("new.bru").exists() && root.join("new.bru").exists());

    // A forged path cannot climb out either.
    let forged = File {
        path: "../api2/new.bru".into(),
        area: Area::Working,
        kind: '?',
        index: String::new(),
    };
    let s = repo.status().unwrap();
    assert!(repo.reviewed_file(&forged).is_err() || repo.review(&s, &[forged]).is_err());
    assert!(sibling.join("new.bru").exists());

    // Stage all in the collection does not stage its siblings.
    fs::write(api.join("b.bru"), "b\n").unwrap();
    let s = repo.status().unwrap();
    assert!(repo
        .change(&s, &Action::Bulk(files(&s, Area::Working), true))
        .is_ok());
    let staged = git(root, &["diff", "--cached", "--name-only"]);
    assert_eq!(staged, "api/b.bru\n");
}

#[test]
fn qa_renames_and_moves_out_of_the_collection() {
    let dir = fixture();
    let root = dir.path();
    let api = root.join("api");
    fs::create_dir(root.join("other")).unwrap();
    fs::write(api.join("a.bru"), REQUEST).unwrap();
    fs::write(api.join("m.bru"), "move\n").unwrap();
    record(root);
    fs::rename(api.join("a.bru"), api.join("renamed a.bru")).unwrap();
    fs::rename(api.join("m.bru"), root.join("other/m.bru")).unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    let working = files(&s, Area::Working);
    let kinds: Vec<_> = working.iter().map(|f| (f.path.as_str(), f.kind)).collect();
    assert_eq!(
        kinds,
        [("a.bru", 'D'), ("m.bru", 'D'), ("renamed a.bru", '?')]
    );
    // Stage all then unstage all, both sides of the rename.
    assert!(repo.change(&s, &Action::Bulk(working, true)).is_ok());
    let s = repo.status().unwrap();
    assert_eq!(paths(&s, Area::Staged), ["a.bru", "m.bru", "renamed a.bru"]);
    assert!(git(root, &["diff", "--cached", "--name-only"])
        .lines()
        .all(|l| l.starts_with("api/")));
    assert!(repo
        .change(&s, &Action::Bulk(files(&s, Area::Staged), false))
        .is_ok());
    // Discard all brings the old names back and deletes the new one; the
    // copy moved outside the collection stays.
    let s = repo.status().unwrap();
    let reviewed = repo.review(&s, &files(&s, Area::Working)).unwrap();
    assert!(repo.change(&s, &Action::Discard(reviewed)).is_ok());
    assert_eq!(fs::read_to_string(api.join("a.bru")).unwrap(), REQUEST);
    assert!(api.join("m.bru").exists());
    assert!(!api.join("renamed a.bru").exists());
    assert!(root.join("other/m.bru").exists());

    // A staged `git mv` shows as a removal and an addition; the visual diff
    // still reads each side.
    git(root, &["mv", "api/a.bru", "api/b.bru"]);
    let s = repo.status().unwrap();
    let removed = super::file(&s, "a.bru", Area::Staged).clone();
    let added = super::file(&s, "b.bru", Area::Staged).clone();
    let sides = repo.visual(&removed).unwrap();
    assert!(sides.old.is_some() && sides.new.is_none());
    let sides = repo.visual(&added).unwrap();
    assert!(sides.old.is_none() && sides.new.is_some());
}

#[test]
fn qa_force_delete_refuses_the_current_branch_and_other_worktrees() {
    let dir = fixture();
    let root = dir.path();
    fs::write(root.join("api/a.bru"), "a\n").unwrap();
    record(root);
    git(root, &["update-ref", "refs/heads/-dash", "HEAD"]);
    git(root, &["switch", "-q", "-c", "topic"]);
    fs::write(root.join("api/a.bru"), "topic\n").unwrap();
    record(root);
    let repo = Repo::open(root).unwrap();
    let s = repo.status().unwrap();
    for force in [false, true] {
        let action = Action::DeleteBranch {
            name: "topic".into(),
            force,
        };
        assert!(repo.change(&s, &action).is_err(), "force={force}");
        assert!(repo.status().unwrap().branches.exists("topic"));
    }

    // A branch checked out in another worktree survives -D too.
    git(root, &["switch", "-q", "main"]);
    let other = tempfile::tempdir().unwrap();
    let wt = other.path().join("wt");
    git(
        root,
        &["worktree", "add", "-q", wt.to_str().unwrap(), "topic"],
    );
    let s = repo.status().unwrap();
    let action = Action::DeleteBranch {
        name: "topic".into(),
        force: true,
    };
    // Git's own reason is reported, not a guess.
    let error = repo.change(&s, &action).unwrap_err();
    assert!(
        error.starts_with("error:") && error.contains("topic") && error.contains("worktree"),
        "{error}"
    );
    assert!(repo.status().unwrap().branches.exists("topic"));
    git(
        root,
        &["worktree", "remove", "--force", wt.to_str().unwrap()],
    );

    // Force on an unmerged branch deletes it; nothing else goes.
    let s = repo.status().unwrap();
    assert_eq!(repo.change(&s, &action), Ok("Deleted local branch"));
    let s = repo.status().unwrap();
    assert!(!s.branches.exists("topic"));
    assert!(s.branches.exists("main"));
    // A branch named like an option is refused or deleted literally, never
    // read as a flag.
    let dash = Action::DeleteBranch {
        name: "-dash".into(),
        force: true,
    };
    let _ = repo.change(&s, &dash);
    assert!(repo.status().unwrap().branches.exists("main"));
}

#[test]
fn qa_clone_url_validation_refuses_transports_and_credentials() {
    let scratch = tempfile::tempdir().unwrap();
    let marker = scratch.path().join("pwn");
    let marker_text = marker.to_string_lossy().into_owned();
    let refused = [
        String::new(),
        "   ".into(),
        "http://example.com/org/repo.git".into(),
        "git://example.com/org/repo.git".into(),
        format!("ext::sh -c touch% {marker_text}"),
        format!("ext::touch {marker_text}"),
        "fd::0,1".into(),
        format!("file::{marker_text}"),
        "rsync://example.com/repo.git".into(),
        format!("--upload-pack=touch {marker_text}"),
        format!("-u touch {marker_text}"),
        "--config=core.sshCommand=touch".into(),
        "https://user:ghp_secret@github.com/org/repo.git".into(),
        "https://ghp_secret@github.com/org/repo.git".into(),
        "https://user@github.com/org/repo.git".into(),
        "https://github.com/org/repo.git?token=1".into(),
        "https://github.com/org/repo.git#frag".into(),
        "https://github.com/org/%2e%2e".into(),
        "https://github.com:0/org/repo".into(),
        "https://github.com:99999/org/repo".into(),
        "https://-oProxyCommand=x/org/repo".into(),
        "https://github.com/-u".into(),
        "ssh://-oProxyCommand=touch/org/repo".into(),
        "git@-oProxyCommand=touch:org/repo".into(),
        "git@github.com:-u".into(),
        "git@github.com".into(),
        "github.com/org/repo".into(),
        "https://github.com/org/re po".into(),
        "https://github.com/org/repo\n--upload-pack=x".into(),
        "https://github.com\\org\\repo".into(),
        "file://example.com/repo.git".into(),
        "//server/share/repo.git".into(),
    ];
    for url in &refused {
        assert!(!clone::valid_url(url), "accepted {url:?}");
        assert!(clone::list_branches(url).is_err(), "listed {url:?}");
        let target = scratch.path().join("out");
        let error = clone::clone(url, &target, "", &clone::Progress::default()).unwrap_err();
        assert_eq!(error, "Please enter a valid git repository URL", "{url:?}");
        assert!(!target.exists());
    }
    for url in [
        "https://github.com/org/repo.git",
        "https://github.com/org/repo",
        "https://git.example.com:8443/team/collection.git",
        "ssh://git@github.com/org/repo.git",
        "ssh://git@github.com:2222/org/repo.git",
        "git@github.com:org/repo.git",
        #[cfg(unix)]
        "file:///srv/git/repo.git",
        #[cfg(unix)]
        "/srv/git/repo.git",
        #[cfg(windows)]
        "file:///C:/srv/git/repo.git",
        #[cfg(windows)]
        "C:/srv/git/repo.git",
        #[cfg(windows)]
        "C:\\srv\\git\\repo.git",
    ] {
        assert!(clone::valid_url(url), "refused {url:?}");
    }
    // A branch that reads as an option never reaches Git as one.
    let error = clone::clone(
        "https://github.com/org/repo.git",
        &scratch.path().join("out"),
        &format!("--upload-pack=touch {marker_text}"),
        &clone::Progress::default(),
    )
    .unwrap_err();
    assert_eq!(error, "Invalid branch name.");
    assert!(!marker.exists());
}

fn origin(dir: &Path) -> std::path::PathBuf {
    let work = dir.join("work");
    fs::create_dir_all(work.join("col")).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    git(&work, &["config", "user.name", "Fixture"]);
    git(&work, &["config", "user.email", "fixture@example.invalid"]);
    git(&work, &["config", "commit.gpgSign", "false"]);
    git(&work, &["config", "core.autocrlf", "false"]);
    fs::write(
        work.join("col/bruno.json"),
        r#"{"version":"1","name":"Col","type":"collection"}"#,
    )
    .unwrap();
    // Enough objects for Git to print counting/receiving progress.
    for i in 0..200 {
        fs::write(work.join(format!("col/r{i}.bru")), format!("{i}\n")).unwrap();
    }
    git(&work, &["add", "."]);
    git(&work, &["commit", "-qm", "init"]);
    let bare = dir.join("origin repo.git");
    git(dir, &["clone", "-q", "--bare", "work", "origin repo.git"]);
    bare
}

#[test]
fn qa_clone_progress_failures_and_targets() {
    let dir = tempfile::tempdir().unwrap();
    let bare = origin(dir.path());
    let url = format!("file://{}", bare.display());
    // "file://" + a path with a space is still a local repository.
    let out = dir.path().join("out");
    fs::create_dir(&out).unwrap();
    let progress = clone::Progress::default();
    let target = out.join(clone::repo_name(&url).unwrap());
    assert!(target.ends_with("origin repo"));
    clone::clone(&url, &target, "", &progress).unwrap();
    let last = progress.lock().unwrap().clone();
    assert!(
        last.contains("done") || last.contains("objects") || last.starts_with("remote:"),
        "progress {last:?}"
    );
    assert!(target.join("col/r199.bru").exists());

    // A missing branch fails with Git's own text and leaves no folder.
    let missing = out.join("missing");
    let error = clone::clone(&url, &missing, "nope", &progress).unwrap_err();
    assert!(error.contains("nope"), "{error}");
    assert!(
        error.starts_with("fatal:") || error.starts_with("warning:"),
        "{error}"
    );
    assert!(!missing.exists());

    // An existing empty folder is refused, as Bruno's createDirectory does.
    let empty = out.join("empty");
    fs::create_dir(&empty).unwrap();
    assert!(clone::clone(&url, &empty, "", &progress)
        .unwrap_err()
        .contains("already exists"));
    // A location that does not exist is refused before Git runs.
    assert_eq!(
        clone::clone(&url, &out.join("no/such/target"), "", &progress).unwrap_err(),
        "The location does not exist."
    );
    // The listing of a local repository works without a remote.
    let (branches, default) = clone::list_branches(&url).unwrap();
    assert_eq!(branches, ["main"]);
    assert_eq!(default.as_deref(), Some("main"));
}

#[test]
fn qa_progress_and_errors_never_echo_a_credential() {
    // Credentials are refused before Git runs, so neither the error nor the
    // progress can carry them.
    let progress = clone::Progress::default();
    let dir = tempfile::tempdir().unwrap();
    let error = clone::clone(
        "https://user:ghp_hunter2@example.invalid/org/repo.git",
        &dir.path().join("repo"),
        "",
        &progress,
    )
    .unwrap_err();
    assert!(!error.contains("hunter2"));
    assert!(progress.lock().unwrap().is_empty());
}

/// A local server that accepts connections and never answers.
fn silent_server() -> (u16, std::thread::JoinHandle<()>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let mut held = Vec::new();
        let start = Instant::now();
        listener.set_nonblocking(true).unwrap();
        while start.elapsed() < crate::tests::scaled(Duration::from_secs(40)) {
            if let Ok((socket, _)) = listener.accept() {
                held.push(socket);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    (port, handle)
}

#[test]
fn qa_branch_listing_gives_up_on_a_silent_server() {
    let (port, _server) = silent_server();
    let url = format!("https://127.0.0.1:{port}/org/repo.git");
    assert!(clone::valid_url(&url));
    let start = Instant::now();
    assert!(clone::list_branches(&url).is_err());
    // Bruno's REMOTE_BRANCH_LISTING_TIMEOUT_MS is 10 s.
    assert!(
        start.elapsed() < crate::tests::scaled(Duration::from_secs(15)),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn qa_clone_gives_up_on_a_silent_server() {
    let (port, _server) = silent_server();
    let url = format!("https://127.0.0.1:{port}/org/repo.git");
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("repo");
    let (sender, receiver) = mpsc::channel();
    let cloned = target.clone();
    std::thread::spawn(move || {
        // The app gives up after clone::STALL (60 s) of silence; a short
        // stall keeps this test quick.
        let _ = sender.send(clone::clone_with(
            &url,
            &cloned,
            "",
            &clone::Progress::default(),
            &clone::Cancel::default(),
            Duration::from_secs(3),
        ));
    });
    let result = receiver.recv_timeout(Duration::from_secs(20));
    assert!(
        matches!(&result, Ok(Err(e)) if e.contains("sent nothing")),
        "clone still running after 20 s: {result:?}"
    );
    assert!(!target.exists());
}

#[test]
fn qa_clone_cancel_stops_git_at_once() {
    let (port, _server) = silent_server();
    let url = format!("https://127.0.0.1:{port}/org/repo.git");
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("repo");
    let cancel = clone::Cancel::default();
    let (sender, receiver) = mpsc::channel();
    {
        let (cancel, target) = (cancel.clone(), target.clone());
        std::thread::spawn(move || {
            let _ = sender.send(clone::clone_with(
                &url,
                &target,
                "",
                &clone::Progress::default(),
                &cancel,
                clone::STALL,
            ));
        });
    }
    std::thread::sleep(Duration::from_millis(500));
    let start = Instant::now();
    cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    let result = receiver.recv_timeout(Duration::from_secs(5));
    assert_eq!(result, Ok(Err(clone::CANCELLED.to_owned())));
    assert!(
        start.elapsed() < crate::tests::scaled(Duration::from_secs(2)),
        "{:?}",
        start.elapsed()
    );
    assert!(!target.exists());
}

#[test]
fn qa_clone_does_not_prompt_or_read_stdin() {
    // A credential prompt would block on the terminal; the environment
    // turns it into a failure. An HTTPS server that closes at once stands
    // in for one that wants a password.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for socket in listener.incoming().take(4) {
            drop(socket);
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let start = Instant::now();
    let error = clone::clone(
        &format!("https://127.0.0.1:{port}/org/repo.git"),
        &dir.path().join("repo"),
        "",
        &clone::Progress::default(),
    )
    .unwrap_err();
    assert!(!error.is_empty());
    assert!(start.elapsed() < crate::tests::scaled(Duration::from_secs(15)));
    assert!(!dir.path().join("repo").exists());
}

// ---- whole-file diff rows ----

fn diff_rows(repo: &Repo, s: &Status, path: &str, area: Area) -> Vec<(RowKind, String)> {
    let text = repo.diff(super::file(s, path, area)).unwrap();
    rows(&text).into_iter().map(|r| (r.kind, r.text)).collect()
}

#[test]
fn qa_whole_file_rows_edge_cases() {
    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("eof.bru"), "a\nb").unwrap();
    fs::write(api.join("crlf.bru"), "one\r\ntwo\r\n").unwrap();
    fs::write(api.join("gone.bru"), "x\ny\n").unwrap();
    fs::write(api.join("cjk.bru"), "名前\n").unwrap();
    fs::write(api.join("-dash.bru"), "old\n").unwrap();
    record(dir.path());
    fs::write(api.join("eof.bru"), "a\nb\n").unwrap();
    fs::write(api.join("crlf.bru"), "one\r\nTWO\r\n").unwrap();
    fs::remove_file(api.join("gone.bru")).unwrap();
    let long: String = "名".repeat(3000);
    fs::write(api.join("cjk.bru"), format!("名前\n{long}\n")).unwrap();
    fs::write(api.join("-dash.bru"), "new\n").unwrap();
    fs::write(api.join("empty.bru"), "").unwrap();
    fs::write(api.join("-- new.bru"), "+x\n-y\n@@ z\n\\ w\n").unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    use RowKind::*;
    // No newline at end of file: the marker line itself is not a row.
    assert_eq!(
        diff_rows(&repo, &s, "eof.bru", Area::Working),
        [
            (Same, "a".into()),
            (Removed, "b".into()),
            (Added, "b".into())
        ]
    );
    assert_eq!(
        diff_rows(&repo, &s, "crlf.bru", Area::Working),
        [
            (Same, "one".into()),
            (Removed, "two".into()),
            (Added, "TWO".into())
        ]
    );
    assert_eq!(
        diff_rows(&repo, &s, "gone.bru", Area::Working),
        [(Removed, "x".into()), (Removed, "y".into())]
    );
    let cjk = diff_rows(&repo, &s, "cjk.bru", Area::Working);
    assert_eq!(cjk[0], (Same, "名前".into()));
    assert_eq!(cjk[1].0, Added);
    // Long lines are shortened on a character boundary.
    assert!(cjk[1].1.ends_with(" …") && cjk[1].1.chars().count() == 1026);
    assert_eq!(
        diff_rows(&repo, &s, "-dash.bru", Area::Working),
        [(Removed, "old".into()), (Added, "new".into())]
    );
    // Content that looks like diff syntax stays content.
    assert_eq!(
        diff_rows(&repo, &s, "-- new.bru", Area::Working),
        [
            (Added, "+x".into()),
            (Added, "-y".into()),
            (Added, "@@ z".into()),
            (Added, "\\ w".into())
        ]
    );
    // An empty new file has no rows, and no error.
    assert!(diff_rows(&repo, &s, "empty.bru", Area::Working).is_empty());
}

#[test]
fn qa_rows_parser_edge_cases() {
    use RowKind::*;
    let kinds = |text: &str| -> Vec<(RowKind, String)> {
        rows(text).into_iter().map(|r| (r.kind, r.text)).collect()
    };
    // Mode-only change: headers, no hunk, no rows.
    assert!(kinds("diff --git a/x b/x\nold mode 100644\nnew mode 100755\n").is_empty());
    // Binary added or changed.
    assert_eq!(
        kinds("diff --git a/x b/x\nindex 1..2\nBinary files a/x and b/x differ\n"),
        [(Note, "Binary file changed".into())]
    );
    assert_eq!(
        kinds("diff --git a/x b/x\nnew file mode 100644\nBinary files /dev/null and b/x differ\n"),
        [(Note, "Binary file changed".into())]
    );
    // A clipped preview ends mid-hunk with the note.
    assert_eq!(
        kinds("@@ -1 +1 @@\n-a\n+b\n… Preview limited to 512 KiB."),
        [
            (Removed, "a".into()),
            (Added, "b".into()),
            (Note, "… Preview limited to 512 KiB.".into())
        ]
    );
    // A trailing CR on a header or marker line does not leak in.
    assert_eq!(
        kinds("@@ -1 +1 @@\r\n-a\r\n\\ No newline at end of file\r\n+b\r\n"),
        [(Removed, "a".into()), (Added, "b".into())]
    );
    // Empty input.
    assert!(kinds("").is_empty());
}

// ---- visual diff ----

#[test]
fn qa_visual_diff_for_yml_bru_added_removed_binary_and_large() {
    let dir = fixture();
    let api = dir.path().join("api");
    // Windows has no `:` in file names (it would name a data stream).
    let colon = if cfg!(unix) {
        "-sub/a:b.bru"
    } else {
        "-sub/a=b.bru"
    };
    fs::create_dir(api.join("-sub")).unwrap();
    fs::write(api.join("users.yml"), YML).unwrap();
    fs::write(api.join(colon), REQUEST).unwrap();
    fs::write(api.join("gone.bru"), REQUEST).unwrap();
    fs::write(api.join("folder.bru"), "meta {\n  name: f\n}\n").unwrap();
    record(dir.path());
    fs::write(
        api.join("users.yml"),
        YML.replace("users\n", "people\n")
            .replace("method: GET", "method: POST"),
    )
    .unwrap();
    fs::write(
        api.join(colon),
        REQUEST.replace("Accept: application/json", "Accept: text/plain"),
    )
    .unwrap();
    git(&api, &["rm", "-q", "gone.bru"]);
    fs::write(api.join("added.bru"), REQUEST).unwrap();
    fs::write(api.join("binary.bru"), [0xff_u8, 0xfe, 0, 1, 2]).unwrap();
    let big = format!(
        "{REQUEST}\nbody:json {{\n{}\n}}\n",
        "  \"k\": 1,\n".repeat(60_000)
    );
    assert!(big.len() > 512 * 1024);
    fs::write(api.join("big.bru"), big).unwrap();
    fs::write(api.join("folder.bru"), "meta {\n  name: g\n}\n").unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();

    let yml = repo
        .visual(super::file(&s, "users.yml", Area::Working))
        .expect("yml request parses");
    assert_eq!(yml.old.as_ref().unwrap().method, "GET");
    assert_eq!(yml.new.as_ref().unwrap().method, "POST");
    assert_eq!(
        yml.new.as_ref().unwrap().url,
        "https://api.example.com/people"
    );
    let sections = crate::ui::visual::sections(&yml);
    assert!(sections.iter().any(|s| s.title == "URL" && s.changed));

    let colon = repo
        .visual(super::file(&s, colon, Area::Working))
        .expect("colon and dash paths read from the index");
    assert_ne!(colon.old, colon.new);

    let gone = repo
        .visual(super::file(&s, "gone.bru", Area::Staged))
        .unwrap();
    assert!(gone.old.is_some() && gone.new.is_none());
    let added = repo
        .visual(super::file(&s, "added.bru", Area::Working))
        .unwrap();
    assert!(added.old.is_none() && added.new.is_some());
    assert!(repo
        .visual(super::file(&s, "binary.bru", Area::Working))
        .is_none());
    assert!(repo
        .visual(super::file(&s, "big.bru", Area::Working))
        .is_none());
    assert!(repo
        .visual(super::file(&s, "folder.bru", Area::Working))
        .is_none());
    // The text diff of a binary file says so.
    let text = repo
        .diff(super::file(&s, "binary.bru", Area::Working))
        .unwrap();
    assert_eq!(
        rows(&text).iter().map(|r| r.kind).collect::<Vec<_>>(),
        [RowKind::Note]
    );
    // The text diff of the large file is clipped with the note.
    let text = repo
        .diff(super::file(&s, "big.bru", Area::Working))
        .unwrap();
    assert!(rows(&text).last().unwrap().kind == RowKind::Note);
}

/// Bruno's parseContentForVisualDiff returns null for empty content.
#[test]
fn qa_empty_request_file_has_no_visual_diff() {
    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("keep.bru"), "x\n").unwrap();
    record(dir.path());
    fs::write(api.join("empty.bru"), "").unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    assert!(repo
        .visual(super::file(&s, "empty.bru", Area::Working))
        .is_none());
}

// ---- focus refresh and per-frame cost ----

#[test]
fn qa_focus_refresh_runs_once_per_regain_and_coalesces() {
    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("a.bru"), "a\n").unwrap();
    let mut panel = GitPanel::new(api.clone());
    drain(&mut panel);
    let ctx = egui::Context::default();
    // Steady focus: no Git at all, frame after frame.
    for _ in 0..50 {
        frame(&ctx, &mut panel, true);
        assert!(panel.job.is_none());
    }
    // Steady lack of focus: none either.
    for _ in 0..20 {
        frame(&ctx, &mut panel, false);
        assert!(panel.job.is_none());
    }
    frame(&ctx, &mut panel, true);
    assert!(panel.job.is_some());
    // Another regain while that refresh runs is coalesced, not a second job.
    frame(&ctx, &mut panel, false);
    frame(&ctx, &mut panel, true);
    assert!(panel.refresh_pending);
    drain(&mut panel);
    // The pending refresh ran once after the first.
    assert!(panel.job.is_some() || !panel.refresh_pending);
    drain(&mut panel);
    for _ in 0..10 {
        frame(&ctx, &mut panel, true);
        assert!(panel.job.is_none());
    }
}

fn many_changes(api: &Path, count: usize) {
    for i in 0..count {
        fs::write(api.join(format!("r{i:05}.bru")), format!("{i}\n")).unwrap();
    }
}

#[test]
fn qa_five_thousand_changes_status_and_frame_cost() {
    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("seed.bru"), "x\n").unwrap();
    record(dir.path());
    many_changes(&api, 5000);
    let repo = Repo::open(&api).unwrap();
    let start = Instant::now();
    let s = repo.status().unwrap();
    let status_time = start.elapsed();
    assert_eq!(files(&s, Area::Working).len(), 5000);

    let mut panel = GitPanel::new(api.clone());
    drain(&mut panel);
    let ctx = egui::Context::default();
    frame(&ctx, &mut panel, true);
    let start = Instant::now();
    for _ in 0..30 {
        frame(&ctx, &mut panel, true);
    }
    let per_frame = start.elapsed() / 30;
    eprintln!("QA B10 5k: status {status_time:?}, frame {per_frame:?}");
    assert!(panel.job.is_none());
    assert!(
        status_time < crate::tests::scaled(Duration::from_secs(10)),
        "{status_time:?}"
    );
    // Rows are virtualised: the list costs about the same as a short one.
    assert!(
        per_frame < crate::tests::scaled(Duration::from_millis(50)),
        "{per_frame:?}"
    );

    // Stage all and unstage all in batches.
    let start = Instant::now();
    assert!(repo
        .change(&s, &Action::Bulk(files(&s, Area::Working), true))
        .is_ok());
    let s = repo.status().unwrap();
    assert!(repo
        .change(&s, &Action::Bulk(files(&s, Area::Staged), false))
        .is_ok());
    let bulk = start.elapsed();
    // The same two steps by Git alone in a twin repository: on Windows Git
    // itself takes most of the time (`add` writes 5000 loose objects, each
    // a file the virus scanner opens; about 50 s on a CI runner), so the
    // limit allows Git's own time and bounds only what the app adds (a
    // status read before each step, the per-file checks, one process each).
    let twin = fixture();
    let twin_api = twin.path().join("api");
    fs::write(twin_api.join("seed.bru"), "x\n").unwrap();
    record(twin.path());
    many_changes(&twin_api, 5000);
    let start = Instant::now();
    git(&twin_api, &["add", "-A", "--", "."]);
    git(&twin_api, &["reset", "-q", "--", "."]);
    let raw = start.elapsed();
    eprintln!("QA B10 5k: stage all + unstage all {bulk:?} (git alone {raw:?})");
    // Windows CI measured 97 s against Git's own 36 s: 5000 literal pathspecs
    // cost Git more than `-A .`. Bound it loosely there; elsewhere keep 2x.
    let factor = if cfg!(windows) { 4 } else { 2 };
    let limit =
        crate::tests::scaled(Duration::from_secs(30).max(raw * factor + Duration::from_secs(10)));
    assert!(bulk < limit, "{bulk:?} (git alone {raw:?})");
}

#[test]
fn qa_discard_all_five_thousand_changes_is_bounded() {
    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("seed.bru"), "x\n").unwrap();
    record(dir.path());
    many_changes(&api, 5000);
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    let start = Instant::now();
    let reviewed = repo.review(&s, &files(&s, Area::Working)).unwrap();
    let review = start.elapsed();
    assert!(repo.change(&s, &Action::Discard(reviewed)).is_ok());
    let total = start.elapsed();
    eprintln!("QA B10 5k discard: review {review:?}, total {total:?}");
    assert!(
        total < crate::tests::scaled(Duration::from_secs(5)),
        "{total:?}"
    );
}

#[test]
fn qa_visual_sections_are_cheap_enough_per_frame() {
    // A 1,990-line JSON body where every line changed: the LCS table is
    // 1,992 x 1,992, just inside the 4M-cell cap, for each side.
    let request = |marker: &str| {
        let mut request = bruno_files::parse_request(Path::new("a.bru"), REQUEST).unwrap();
        let lines: Vec<String> = (0..1990)
            .map(|i| format!("  \"k{i}\": \"{marker}{i}\","))
            .collect();
        request.body_type = "json".into();
        request.body = format!("{{\n{}\n}}", lines.join("\n"));
        request
    };
    let old = request("a");
    let new = request("b");
    assert!(old.body.lines().count() > 1900);
    let sides = crate::git::diff::Sides {
        old: Some(old),
        new: Some(new),
    };
    // The worker builds the sections once per diff.
    let diff = crate::ui::visual::Visual::new(sides);
    let body = diff.sections.iter().find(|s| s.title == "Body").unwrap();
    assert!(body.changed);
    let ctx = egui::Context::default();
    let mut folded = std::collections::HashMap::new();
    let mut draw = || {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100., 700.),
            )),
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    crate::ui::visual::show(ui, &diff, ("Old", "New"), &mut folded);
                });
            });
        })
    };
    draw();
    let start = Instant::now();
    for _ in 0..5 {
        draw();
    }
    let each = start.elapsed() / 5;
    eprintln!("QA B10 visual frame with a 2k-line body: {each:?}");
    // The body section is open, and only its visible lines are laid out.
    assert_eq!(folded.get("Body"), Some(&false));
    // One 60 Hz frame budget.
    assert!(
        each < crate::tests::scaled(Duration::from_millis(16)),
        "{each:?}"
    );
}

#[test]
fn qa_preview_of_a_file_deleted_since_status() {
    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("a.bru"), REQUEST).unwrap();
    record(dir.path());
    fs::write(api.join("a.bru"), REQUEST.replace("Users", "People")).unwrap();
    fs::write(api.join("new.bru"), REQUEST).unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    // Files change between the status read and the click: no panic, and a
    // vanished untracked file is an error rather than an empty diff.
    fs::remove_file(api.join("new.bru")).unwrap();
    fs::remove_file(api.join("a.bru")).unwrap();
    let new = super::file(&s, "new.bru", Area::Working);
    assert!(repo.diff(new).is_err());
    let _ = repo.visual(new);
    let a = super::file(&s, "a.bru", Area::Working);
    let _ = repo.diff(a);
    let sides = repo.visual(a).unwrap();
    assert!(sides.new.is_none());
    // Bulk staging of the stale list is refused as a whole.
    assert!(repo
        .change(&s, &Action::Bulk(files(&s, Area::Working), true))
        .is_err());
    assert_eq!(
        invoke(dir.path(), &["diff", "--cached", "--quiet"])
            .status
            .code(),
        Some(0)
    );
}
