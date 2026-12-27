use super::*;
use crate::{
    git::{clean_url, valid_remote, RemoteEdit},
    ui::Manager,
};

fn change(repo: &Repo, action: Action) {
    repo.change(&repo.status().unwrap(), &action).unwrap();
}

fn track(local: &str) -> Action {
    Action::Track {
        remote: "origin/feature/a".into(),
        local: local.into(),
    }
}

fn upstream() -> TempDir {
    let dir = fixture();
    fs::write(dir.path().join("api/request.bru"), "main").unwrap();
    record(dir.path());
    git(dir.path(), &["switch", "-qc", "feature/a"]);
    fs::write(dir.path().join("api/request.bru"), "feature").unwrap();
    record(dir.path());
    git(dir.path(), &["switch", "-q", "main"]);
    dir
}

fn connected() -> (TempDir, TempDir, Repo) {
    let origin = upstream();
    let dir = fixture();
    let repo = Repo::open(dir.path()).unwrap();
    change(
        &repo,
        Action::Remote(RemoteEdit::Add(
            "origin".into(),
            origin.path().to_str().unwrap().into(),
        )),
    );
    change(&repo, Action::Fetch);
    (origin, dir, repo)
}

#[test]
fn fetch_without_upstream_checks_out_and_reuses_tracking_branch() {
    let (_origin, dir, repo) = connected();
    git(dir.path(), &["remote", "set-head", "origin", "main"]);
    let s = repo.status().unwrap();
    assert!(s.branches.local.is_empty());
    assert_eq!(
        s.branches
            .remote
            .iter()
            .map(|b| b.name.as_str())
            .collect::<Vec<_>>(),
        ["origin/feature/a", "origin/main"]
    );
    change(
        &repo,
        Action::Track {
            remote: "origin/main".into(),
            local: "main".into(),
        },
    );
    change(&repo, track("review"));
    assert_eq!(
        fs::read_to_string(dir.path().join("api/request.bru")).unwrap(),
        "feature"
    );
    git(dir.path(), &["switch", "main"]);
    let s = repo.status().unwrap();
    assert_eq!(s.branches.tracking("origin/feature/a"), ["review"]);
    assert!(repo.change(&s, &track("feature/a")).is_err());
    repo.change(&s, &track("review")).unwrap();
    git(
        dir.path(),
        &["branch", "--track", "second", "origin/feature/a"],
    );
    let s = repo.status().unwrap();
    assert_eq!(
        s.branches.tracking("origin/feature/a"),
        ["review", "second"]
    );
    repo.change(&s, &track("second")).unwrap();
    assert_eq!(repo.status().unwrap().branch, "second");
    assert!(!repo.status().unwrap().branches.exists("feature/a"));
}

#[test]
fn checkout_collision_dirty_files_and_changed_remote_ref() {
    let (origin, dir, repo) = connected();
    change(
        &repo,
        Action::Track {
            remote: "origin/main".into(),
            local: "main".into(),
        },
    );
    git(dir.path(), &["branch", "feature/a"]);
    let before = repo.status().unwrap();
    for name in ["feature/a", "--orphan", "@{-1}", "HEAD", "bad..name"] {
        assert!(repo.change(&before, &track(name)).is_err());
    }
    fs::write(dir.path().join("dirty"), "keep").unwrap();
    assert!(repo.change(&before, &track("other")).is_err());
    fs::remove_file(dir.path().join("dirty")).unwrap();
    git(origin.path(), &["switch", "feature/a"]);
    fs::write(origin.path().join("extra"), "new tip").unwrap();
    record(origin.path());
    change(&repo, Action::Fetch);
    assert!(repo.change(&before, &track("other")).is_err());
    change(&repo, track("other"));
    assert_eq!(
        repo.status().unwrap().upstream.as_deref(),
        Some("origin/feature/a")
    );
    assert_eq!(
        git(dir.path(), &["rev-parse", "feature/a"]),
        git(dir.path(), &["rev-parse", "main"])
    );
}

#[test]
fn deletion_requires_merged_local_tip_and_fresh_branches() {
    let (_origin, dir, repo) = connected();
    change(&repo, track("review"));
    change(
        &repo,
        Action::Track {
            remote: "origin/main".into(),
            local: "main".into(),
        },
    );
    let delete = Action::DeleteBranch {
        name: "review".into(),
        force: false,
    };
    let s = repo.status().unwrap();
    // Upstream contains review, but main does not.
    assert!(repo.change(&s, &delete).is_err());
    assert!(repo
        .change(
            &s,
            &Action::DeleteBranch {
                name: "main".into(),
                force: true,
            }
        )
        .is_err());
    git(dir.path(), &["merge", "--ff-only", "review"]);
    let merged = repo.status().unwrap();
    git(dir.path(), &["branch", "new"]);
    assert!(repo.change(&merged, &delete).is_err());
    change(&repo, delete);
    let after = repo.status().unwrap();
    assert!(!after.branches.exists("review"));
    assert!(after
        .branches
        .remote
        .iter()
        .any(|b| b.name == "origin/feature/a"));
}

#[test]
fn subcollection_and_active_operation_refuse_branch_and_remote_writes() {
    let (_origin, dir, repo) = connected();
    change(
        &repo,
        Action::Track {
            remote: "origin/main".into(),
            local: "main".into(),
        },
    );
    git(dir.path(), &["branch", "merged"]);
    let nested = Repo::open(&dir.path().join("api")).unwrap();
    let denied = |r: &Repo| {
        let snapshot = r.status().unwrap();
        for op in [
            track("review"),
            Action::DeleteBranch {
                name: "merged".into(),
                force: true,
            },
            Action::Remote(RemoteEdit::Remove("origin".into())),
        ] {
            assert!(r.change(&snapshot, &op).is_err());
        }
    };
    denied(&nested);
    fs::write(dir.path().join(".git/BISECT_START"), "main").unwrap();
    denied(&repo);
}

#[test]
fn remote_edits_redact_unsafe_urls_and_reject_stale_config() {
    let dir = fixture();
    let root = dir.path();
    let repo = Repo::open(root).unwrap();
    let clean = "https://example.invalid/team/api.git";
    let ssh = "git@example.invalid:team/api.git";
    change(
        &repo,
        Action::Remote(RemoteEdit::Add("origin".into(), clean.into())),
    );
    let first = repo.status().unwrap();
    assert_eq!(first.remotes[0].url.as_deref(), Some(clean));
    change(
        &repo,
        Action::Remote(RemoteEdit::Set("origin".into(), ssh.into())),
    );
    assert_eq!(repo.status().unwrap().remotes[0].url.as_deref(), Some(ssh));
    let remove = Action::Remote(RemoteEdit::Remove("origin".into()));
    assert!(repo.change(&first, &remove).is_err());
    git(
        root,
        &[
            "remote",
            "set-url",
            "origin",
            "https://dummy:sentinel@example.invalid/team/api",
        ],
    );
    let hidden = repo.status().unwrap();
    assert!(!format!("{:?}", hidden.remotes).contains("sentinel"));
    assert!(!hidden.remotes[0].fetchable);
    assert!(hidden.remotes[0].url.is_none());
    git(
        root,
        &[
            "remote",
            "set-url",
            "origin",
            "https://example.invalid/team/api?key=other",
        ],
    );
    let replace = Action::Remote(RemoteEdit::Set("origin".into(), clean.into()));
    assert!(repo.change(&hidden, &replace).is_err());
    change(&repo, replace);
    change(&repo, remove);
    assert!(repo.status().unwrap().remotes.is_empty());
}

#[test]
fn remote_commands_reject_invalid_urls_names_and_custom_mappings() {
    let dir = fixture();
    let repo = Repo::open(dir.path()).unwrap();
    let s = repo.status().unwrap();
    let clean = "https://example.invalid/team/repo";
    for (name, url) in [
        ("-f", clean),
        ("origin", "https://user@example.invalid/team/repo"),
    ] {
        let add = Action::Remote(RemoteEdit::Add(name.into(), url.into()));
        assert!(repo.change(&s, &add).is_err());
    }
    assert!(repo.status().unwrap().remotes.is_empty());
    git(dir.path(), &["remote", "add", "origin", clean]);
    git(
        dir.path(),
        &[
            "config",
            "remote.origin.fetch",
            "+refs/heads/*:refs/heads/*",
        ],
    );
    let custom = repo.status().unwrap();
    assert!(!custom.remotes[0].fetchable);
    assert!(repo
        .change(
            &custom,
            &Action::Remote(RemoteEdit::Remove("origin".into()))
        )
        .is_err());
    assert_eq!(repo.status().unwrap().remotes.len(), 1);
}

#[test]
fn only_clean_remote_inputs_are_accepted() {
    for name in ["", "-f", "bad/name", "bad name", "a..b", "foo.lock"] {
        assert!(!valid_remote(name));
    }
    for url in [
        "https://host/a",
        "ssh://git@host:2222/team/repo",
        "git@host:team/repo",
        "ssh://host/repo",
    ] {
        assert!(clean_url(url));
    }
    for url in [
        "http://host/a",
        "https://user@host/a",
        "ssh://user:pass@host/a",
        "https://host/a?q",
        "https://host/a#frag",
        "https://host/%40",
        "https://host/a\nb",
        "ext::helper",
        "-origin",
        "git@-bad:repo",
        "file://user@host/a",
    ] {
        assert!(!clean_url(url));
    }
}

#[test]
fn init_refuses_new_parent_repo_or_broken_gitfile() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("collection");
    fs::create_dir(&folder).unwrap();
    let repo = Repo::open(&folder).unwrap();
    assert!(repo.can_init());
    assert!(repo.init(parent.path()).is_err());
    fs::write(folder.join(".git"), "broken").unwrap();
    assert!(!repo.can_init());
    fs::remove_file(folder.join(".git")).unwrap();
    git(parent.path(), &["init", "-b", "main"]);
    assert!(repo.init(&folder).is_err());
    assert!(!folder.join(".git").exists());
}

fn drain(panel: &mut GitPanel) {
    let start = Instant::now();
    while panel.busy() {
        panel.poll();
        assert!(start.elapsed() < crate::tests::scaled(Duration::from_secs(10)));
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn render(panel: &mut GitPanel, label: &str) {
    let ctx = egui::Context::default();
    for _ in 0..4 {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(920., 640.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| panel.show(ui));
            },
        );
        if output.shapes.iter().any(|s| {
            matches!(&s.shape,egui::Shape::Text(t)
            if t.galley.text()==label && s.clip_rect.intersects(t.visual_bounding_rect()))
        }) {
            return;
        }
    }
    panic!("missing {label}");
}

#[test]
fn panel_init_preserves_files_and_refreshes_unborn_main() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("keep"), "unchanged").unwrap();
    let mut panel = GitPanel::new(dir.path().to_owned());
    drain(&mut panel);
    render(&mut panel, "Initialize repository");
    let path = panel.init_root.clone().unwrap();
    panel.manager = Some(Manager::Init(path.clone()));
    render(
        &mut panel,
        "Create a Git repository on branch main in this folder?",
    );
    panel.manager = None;
    panel.start(Action::Init(path));
    drain(&mut panel);
    let s = panel.status.unwrap();
    assert_eq!(s.branch, "main");
    assert_eq!(s.oid, "(initial)");
    assert_eq!(s.files.len(), 1);
    assert_eq!(
        fs::read_to_string(dir.path().join("keep")).unwrap(),
        "unchanged"
    );
}

#[test]
fn branch_remote_modals_and_checkout_draft_guard() {
    let (_origin, dir, _repo) = connected();
    let mut panel = GitPanel::new(dir.path().to_owned());
    drain(&mut panel);
    panel.manager = Some(Manager::Branches);
    assert!(panel.dialog_open());
    render(&mut panel, "Check out");
    panel.manager = Some(Manager::remotes(panel.status.as_ref().unwrap()));
    render(&mut panel, "ADD A REMOTE");
    panel.has_drafts = true;
    panel.start(track("review"));
    assert!(!panel.busy());
    panel.has_drafts = false;
    panel.start(track("review"));
    assert!(panel.switching());
    drain(&mut panel);
    assert!(panel.switched);
    assert!(!panel.dialog_open());
}

#[test]
fn stash_and_switch_requires_confirmation_and_preserves_work_for_pop() {
    let dir = upstream();
    let repo = Repo::open(dir.path()).unwrap();
    let request = dir.path().join("api/request.bru");
    let extra = dir.path().join("api/extra.bru");
    fs::write(&request, "local").unwrap();
    let switch = || Action::Switch {
        name: "feature/a".into(),
        create: false,
    };
    let before = repo.status().unwrap();
    assert!(repo.change(&before, &switch()).is_err());
    let confirmed = Action::StashAndSwitch(Box::new(switch()));
    fs::write(&extra, "extra").unwrap();
    assert!(repo.change(&before, &confirmed).is_err());
    assert!(repo.status().unwrap().stashes.is_empty());
    change(&repo, confirmed);
    assert_eq!(fs::read_to_string(&request).unwrap(), "feature");
    assert!(!extra.exists());
    change(
        &repo,
        Action::Switch {
            name: "main".into(),
            create: false,
        },
    );
    let status = repo.status().unwrap();
    assert_eq!(status.stashes.len(), 1);
    change(
        &repo,
        Action::Saved(status.stashes[0].clone(), crate::git::StashOp::Pop),
    );
    assert_eq!(fs::read_to_string(request).unwrap(), "local");
    assert_eq!(fs::read_to_string(extra).unwrap(), "extra");
}
