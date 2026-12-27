use super::*;
use crate::git::{Choice, Conflict, StashOp};
use std::sync::Arc;

fn write(root: &Path, value: &str) {
    fs::write(root.join("api/request"), value).unwrap();
}

fn seeded() -> TempDir {
    let dir = fixture();
    write(dir.path(), "base\n");
    record(dir.path());
    dir
}

fn act(repo: &Repo, action: Action) -> crate::git::Result<&'static str> {
    repo.change(&repo.status().unwrap(), &action)
}

fn conflict(repo: &Repo) -> Arc<Conflict> {
    let s = repo.status().unwrap();
    let entry = s.files.iter().find(|f| f.area == Area::Conflict).unwrap();
    Arc::new(repo.conflict(&s, entry).unwrap())
}

fn merging() -> TempDir {
    let dir = seeded();
    let root = dir.path();
    git(root, &["switch", "-c", "incoming"]);
    write(root, "incoming\n");
    record(root);
    git(root, &["switch", "main"]);
    write(root, "current\n");
    record(root);
    assert!(!invoke(root, &["merge", "incoming"]).status.success());
    dir
}

#[test]
fn push_sets_tracking_then_respects_a_renamed_local_branch_and_rejects_non_ff() {
    let bare = tempfile::tempdir().unwrap();
    git(bare.path(), &["init", "--bare", "-b", "main"]);
    let a = seeded();
    let root = a.path();
    let repo = Repo::open(root).unwrap();
    git(
        root,
        &["remote", "add", "fixture", bare.path().to_str().unwrap()],
    );
    act(&repo, Action::Push).unwrap();
    assert_eq!(
        repo.status().unwrap().upstream.as_deref(),
        Some("fixture/main")
    );
    let b = fixture();
    let other = b.path();
    git(
        other,
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    );
    git(other, &["fetch", "origin"]);
    git(other, &["switch", "-c", "peer", "--track", "origin/main"]);
    git(root, &["branch", "-m", "renamed"]);
    write(root, "ahead\n");
    record(root);
    act(&repo, Action::Push).unwrap();
    assert_eq!(git(bare.path(), &["show", "main:api/request"]), "ahead\n");
    write(other, "draft\n");
    let peer = Repo::open(other).unwrap();
    assert!(act(&peer, Action::Pull { rebase: false }).is_err());
    assert_eq!(
        fs::read_to_string(other.join("api/request")).unwrap(),
        "draft\n"
    );
    record(other);
    assert!(act(&peer, Action::Push).is_err());
    assert!(act(&peer, Action::Pull { rebase: false }).is_err());
    let pending = conflict(&peer);
    act(&peer, Action::Resolve(pending, Choice::Incoming)).unwrap();
    act(&peer, Action::Finish { abort: false }).unwrap();
    assert_eq!(git(other, &["show", "HEAD:api/request"]), "ahead\n");
    assert!(!peer.status().unwrap().operation);
}

#[test]
fn scoped_stash_with_untracked_apply_pop_drop_and_index_guard() {
    let dir = seeded();
    let root = dir.path();
    let repo = Repo::open(&root.join("api")).unwrap();
    fs::write(root.join("outside"), "sibling").unwrap();
    git(root, &["add", "outside"]);
    write(root, "staged\n");
    git(root, &["add", "api"]);
    write(root, "draft\n");
    fs::write(root.join("api/[new]"), "new").unwrap();
    let push = || Action::Stash("work".into());
    assert!(act(&repo, push()).is_err());
    git(root, &["reset", "--", "outside"]);
    act(&repo, push()).unwrap();
    assert_eq!(fs::read_to_string(root.join("outside")).unwrap(), "sibling");
    let status = repo.status().unwrap();
    assert!(status.files.is_empty());
    assert_eq!(status.stashes.len(), 1);
    let entry = status.stashes[0].clone();
    assert!(entry.subject.contains("work"));
    act(&repo, Action::Saved(entry.clone(), StashOp::Apply)).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("api/request")).unwrap(),
        "draft\n"
    );
    assert_eq!(fs::read_to_string(root.join("api/[new]")).unwrap(), "new");
    act(&repo, Action::Stash("second".into())).unwrap();
    assert!(act(&repo, Action::Saved(entry, StashOp::Drop)).is_err());
    let items = repo.status().unwrap().stashes;
    assert_eq!(items.len(), 2);
    act(&repo, Action::Saved(items[1].clone(), StashOp::Drop)).unwrap();
    act(&repo, Action::Saved(items[0].clone(), StashOp::Pop)).unwrap();
    assert!(repo.status().unwrap().stashes.is_empty());
    assert_eq!(fs::read_to_string(root.join("api/[new]")).unwrap(), "new");
}

#[test]
fn stash_including_sibling_untracked_file_is_blocked_in_subfolder() {
    let dir = seeded();
    let root = dir.path();
    let repo = Repo::open(root).unwrap();
    fs::write(root.join("outside"), "sibling").unwrap();
    act(&repo, Action::Stash(String::new())).unwrap();
    let scoped = Repo::open(&root.join("api")).unwrap();
    let entry = scoped.status().unwrap().stashes[0].clone();
    for op in [StashOp::Apply, StashOp::Pop, StashOp::Drop] {
        assert!(act(&scoped, Action::Saved(entry.clone(), op)).is_err());
    }
    assert_eq!(repo.status().unwrap().stashes.len(), 1);
    assert!(!root.join("outside").exists());
}

#[test]
fn failed_pop_keeps_stash_and_allows_side_selection() {
    let dir = seeded();
    let root = dir.path();
    let repo = Repo::open(root).unwrap();
    write(root, "stashed\n");
    act(&repo, Action::Stash(String::new())).unwrap();
    write(root, "new base\n");
    record(root);
    let entry = repo.status().unwrap().stashes[0].clone();
    assert!(act(&repo, Action::Saved(entry.clone(), StashOp::Pop)).is_err());
    assert_eq!(repo.status().unwrap().stashes, [entry]);
    act(&repo, Action::Resolve(conflict(&repo), Choice::Current)).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("api/request")).unwrap(),
        "new base\n"
    );
}

#[test]
fn manual_resolution_rejects_markers_and_stale_disk_then_preserves_crlf() {
    let dir = merging();
    let root = dir.path();
    let repo = Repo::open(root).unwrap();
    let first = conflict(&repo);
    assert_eq!(first.current.as_deref(), Some(&b"current\n"[..]));
    assert_eq!(first.incoming.as_deref(), Some(&b"incoming\n"[..]));
    assert!(act(&repo, Action::Finish { abort: false }).is_err());
    assert!(act(
        &repo,
        Action::Resolve(first.clone(), Choice::Edited("<<<<<<< HEAD".into()))
    )
    .is_err());
    write(root, "manual\r\n");
    assert!(act(&repo, Action::Resolve(first, Choice::Current)).is_err());
    act(
        &repo,
        Action::Resolve(conflict(&repo), Choice::Edited("merged\n".into())),
    )
    .unwrap();
    assert_eq!(fs::read(root.join("api/request")).unwrap(), b"merged\r\n");
    assert_eq!(repo.status().unwrap().conflicts, 0);
    act(&repo, Action::Finish { abort: false }).unwrap();
    assert!(!repo.status().unwrap().operation);
}

#[test]
fn abort_restores_merge_and_refuses_stale_progress() {
    let dir = merging();
    let repo = Repo::open(dir.path()).unwrap();
    let previous = repo.status().unwrap();
    act(&repo, Action::Resolve(conflict(&repo), Choice::Incoming)).unwrap();
    assert!(repo
        .change(&previous, &Action::Finish { abort: true })
        .is_err());
    act(&repo, Action::Finish { abort: true }).unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("api/request")).unwrap(),
        "current\n"
    );
}

#[test]
fn rebase_same_path_twice_rejects_old_conflict_and_aborts() {
    let upstream = seeded();
    let dir = fixture();
    let root = dir.path();
    git(
        root,
        &["remote", "add", "origin", upstream.path().to_str().unwrap()],
    );
    git(root, &["fetch", "origin"]);
    git(root, &["switch", "-c", "work", "--track", "origin/main"]);
    write(root, "one\n");
    record(root);
    write(root, "two\n");
    record(root);
    write(upstream.path(), "upstream\n");
    record(upstream.path());
    let repo = Repo::open(root).unwrap();
    assert!(act(&repo, Action::Pull { rebase: true }).is_err());
    let old = conflict(&repo);
    assert_eq!(old.current.as_deref(), Some(&b"upstream\n"[..]));
    assert_eq!(old.incoming.as_deref(), Some(&b"one\n"[..]));
    act(
        &repo,
        Action::Resolve(old.clone(), Choice::Edited("combine\n".into())),
    )
    .unwrap();
    let first = repo.status().unwrap();
    assert!(first.progress.as_ref().unwrap().rebase);
    assert!(act(&repo, Action::Finish { abort: false }).is_err());
    let latest = conflict(&repo);
    assert_eq!(latest.incoming.as_deref(), Some(&b"two\n"[..]));
    assert!(act(&repo, Action::Resolve(old, Choice::Incoming)).is_err());
    assert!(repo
        .change(&first, &Action::Finish { abort: true })
        .is_err());
    act(&repo, Action::Finish { abort: true }).unwrap();
    assert_eq!(git(root, &["show", "HEAD:api/request"]), "two\n");
    assert!(!repo.status().unwrap().operation);
}

#[cfg(unix)]
#[test]
fn refuses_conflict_symlinks() {
    let dir = merging();
    let root = dir.path();
    let repo = Repo::open(root).unwrap();
    let old = conflict(&repo);
    fs::write(root.join("outside"), "preserve").unwrap();
    fs::remove_file(root.join("api/request")).unwrap();
    std::os::unix::fs::symlink("../outside", root.join("api/request")).unwrap();
    assert!(act(&repo, Action::Resolve(old, Choice::Edited("no".into()))).is_err());
    assert_eq!(
        fs::read_to_string(root.join("outside")).unwrap(),
        "preserve"
    );
}

#[test]
fn deletion_choice_and_dirty_abort_guard() {
    let dir = seeded();
    let root = dir.path();
    git(root, &["switch", "-c", "remove"]);
    fs::remove_file(root.join("api/request")).unwrap();
    record(root);
    git(root, &["switch", "main"]);
    write(root, "changed\n");
    record(root);
    assert!(!invoke(root, &["merge", "remove"]).status.success());
    let repo = Repo::open(root).unwrap();
    let before = repo.status().unwrap();
    write(root, "external unsaved progress\n");
    assert!(repo
        .change(&before, &Action::Finish { abort: true })
        .is_err());
    let pending = conflict(&repo);
    assert!(pending.incoming.is_none());
    act(&repo, Action::Resolve(pending, Choice::Incoming)).unwrap();
    assert!(!root.join("api/request").exists());
    assert_eq!(repo.status().unwrap().conflicts, 0);
}

#[test]
fn binary_conflict_can_take_a_side_but_cannot_be_edited_as_text() {
    let dir = seeded();
    let root = dir.path();
    git(root, &["switch", "-c", "other"]);
    write(root, "incoming\0data");
    record(root);
    git(root, &["switch", "main"]);
    write(root, "current\0data");
    record(root);
    assert!(!invoke(root, &["merge", "other"]).status.success());
    let repo = Repo::open(root).unwrap();
    let pending = conflict(&repo);
    assert!(pending.binary());
    assert!(act(
        &repo,
        Action::Resolve(pending.clone(), Choice::Edited("text".into()))
    )
    .is_err());
    act(&repo, Action::Resolve(pending, Choice::Incoming)).unwrap();
    assert_eq!(
        fs::read(root.join("api/request")).unwrap(),
        b"incoming\0data"
    );
}

#[test]
fn fast_forward_and_stopped_pull_signal_host_reload() {
    let upstream = seeded();
    let dir = fixture();
    let root = dir.path();
    git(
        root,
        &["remote", "add", "origin", upstream.path().to_str().unwrap()],
    );
    git(root, &["fetch", "origin"]);
    git(root, &["switch", "-c", "work", "--track", "origin/main"]);
    write(upstream.path(), "new\n");
    record(upstream.path());
    let repo = Repo::open(root).unwrap();
    let pull = || {
        crate::Report::work(
            root,
            Action::Pull { rebase: false },
            Some(Arc::new(repo.status().unwrap())),
            None,
        )
    };
    let success = pull();
    assert!(success.notice.unwrap().is_ok() && success.switched);
    assert_eq!(
        fs::read_to_string(root.join("api/request")).unwrap(),
        "new\n"
    );
    write(root, "local\n");
    let blocked = pull();
    assert!(blocked.notice.unwrap().is_err() && !blocked.switched);
    record(root);
    write(upstream.path(), "conflicts\n");
    record(upstream.path());
    let stopped = pull();
    assert!(stopped.notice.unwrap().is_err() && stopped.switched);
    assert_eq!(stopped.status.unwrap().conflicts, 1);
}

#[test]
fn two_checkouts_converge_after_resolving_a_divergent_pull() {
    for rebase in [false, true] {
        let bare = tempfile::tempdir().unwrap();
        git(bare.path(), &["init", "--bare", "-b", "main"]);
        let a = seeded();
        let b = fixture();
        for checkout in [a.path(), b.path()] {
            git(
                checkout,
                &["remote", "add", "origin", bare.path().to_str().unwrap()],
            );
        }
        let first = Repo::open(a.path()).unwrap();
        let second = Repo::open(b.path()).unwrap();
        act(&first, Action::Push).unwrap();
        git(b.path(), &["fetch", "origin"]);
        git(
            b.path(),
            &["switch", "-c", "peer", "--track", "origin/main"],
        );
        write(a.path(), "from A\n");
        record(a.path());
        write(b.path(), "from B\n");
        record(b.path());
        act(&first, Action::Push).unwrap();
        assert!(act(&second, Action::Pull { rebase }).is_err());
        let snapshot = conflict(&second);
        let expected = if rebase { b"from A\n" } else { b"from B\n" };
        assert_eq!(snapshot.current.as_deref(), Some(expected.as_slice()));
        let combined = "from A\nfrom B\n";
        act(
            &second,
            Action::Resolve(snapshot, Choice::Edited(combined.into())),
        )
        .unwrap();
        act(&second, Action::Finish { abort: false }).unwrap();
        assert!(!second.status().unwrap().operation);
        act(&second, Action::Push).unwrap();
        act(&first, Action::Pull { rebase }).unwrap();
        assert_eq!(first.status().unwrap().oid, second.status().unwrap().oid);
        assert_eq!(
            fs::read_to_string(a.path().join("api/request")).unwrap(),
            combined
        );
    }
}

#[test]
fn nested_scope_rejects_tracked_outside_stash_and_branch_writes() {
    let dir = seeded();
    let root = dir.path();
    fs::write(root.join("outside"), "original").unwrap();
    record(root);
    fs::write(root.join("outside"), "modified").unwrap();
    let repo = Repo::open(root).unwrap();
    act(&repo, Action::Stash("outside".into())).unwrap();
    let scoped = Repo::open(&root.join("api")).unwrap();
    let entry = scoped.status().unwrap().stashes[0].clone();
    assert!(act(&scoped, Action::Saved(entry, StashOp::Apply)).is_err());
    assert!(act(&scoped, Action::Push).is_err());
    assert!(act(&scoped, Action::Pull { rebase: false }).is_err());
    assert_eq!(
        fs::read_to_string(root.join("outside")).unwrap(),
        "original"
    );
}

#[test]
fn conflict_panel_renders_sides_operation_controls_and_manual_editor() {
    let dir = merging();
    let mut panel = GitPanel::new(dir.path().to_path_buf());
    let wait = |panel: &mut GitPanel| {
        let started = Instant::now();
        while panel.job.is_some() {
            panel.poll();
            assert!(started.elapsed() < crate::tests::scaled(Duration::from_secs(10)));
            std::thread::sleep(Duration::from_millis(3));
        }
    };
    wait(&mut panel);
    let selected = panel.status.as_ref().unwrap().files[0].clone();
    panel.start(Action::Preview(selected));
    wait(&mut panel);
    let ctx = egui::Context::default();
    let render = |panel: &mut GitPanel| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(960., 620.),
            )),
            ..Default::default()
        };
        let frame = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| panel.show(ui));
        });
        frame
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) if s.clip_rect.intersects(t.visual_bounding_rect()) => {
                    Some(t.galley.text().to_owned())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let controls = render(&mut panel);
    for text in [
        "Continue",
        "Abort…",
        "Use Current…",
        "Use Incoming…",
        "Edit & stage…",
    ] {
        assert!(controls.iter().any(|label| label == text), "{text}");
    }
    panel.editing = Some((panel.conflict.clone().unwrap(), "merged".into()));
    render(&mut panel);
    assert!(render(&mut panel)
        .iter()
        .any(|label| label == "Save & stage"));
}

#[test]
fn draft_guard_applies_to_mutating_jobs() {
    let dir = seeded();
    let mut panel = GitPanel::new(dir.path().to_owned());
    while panel.job.is_some() {
        panel.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    panel.has_drafts = true;
    for action in [
        Action::Pull { rebase: false },
        Action::Stash("draft".into()),
        Action::Finish { abort: true },
    ] {
        panel.start(action);
        assert!(panel.job.is_none() && panel.notice.unwrap().is_err());
    }
}
