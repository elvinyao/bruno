use std::{
    fs,
    path::Path,
    process::{Command, Output},
    time::{Duration, Instant},
};
use tempfile::TempDir;

mod b10;
mod b10_qa;
mod b21;
mod b21_qa;
mod management;
mod operations;
mod tokens;
mod tokens_qa;

use super::{
    git::{Action, Repo},
    status::{Area, File, Status},
    GitPanel,
};

/// How much slower than a developer machine the test machine may be:
/// `BRUNO_TEST_TIME_SCALE` (default 1). Every upper bound a test puts on
/// elapsed time is multiplied by it, and nothing else; CI sets it for
/// its slower, shared runners.
pub(crate) fn time_scale() -> f64 {
    std::env::var("BRUNO_TEST_TIME_SCALE")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s > 0.)
        .unwrap_or(1.)
}

/// `bound` multiplied by [`time_scale`].
pub(crate) fn scaled(bound: std::time::Duration) -> std::time::Duration {
    bound.mul_f64(time_scale())
}

fn invoke(root: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap()
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = invoke(root, args);
    assert!(output.status.success(), "fixture command failed: {args:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn fixture() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q", "-b", "main"]);
    // Keep fixtures independent of a developer's personal signing setup.
    git(root, &["config", "--local", "user.name", "Fixture"]);
    git(
        root,
        &["config", "--local", "user.email", "fixture@example.invalid"],
    );
    git(root, &["config", "--local", "commit.gpgSign", "false"]);
    git(root, &["config", "--local", "core.hooksPath", ".git/hooks"]);
    // Windows runners check out with CRLF (core.autocrlf=true); the tests
    // compare bytes, so keep them as written.
    git(root, &["config", "--local", "core.autocrlf", "false"]);
    fs::create_dir(root.join("api")).unwrap();
    dir
}

fn file<'a>(s: &'a Status, name: &str, area: Area) -> &'a File {
    s.files
        .iter()
        .find(|f| f.area == area && f.path == name)
        .unwrap()
}

fn toggle(repo: &Repo, s: &Status, name: &str, area: Area) {
    repo.change(s, &Action::Toggle(file(s, name, area).clone()))
        .unwrap();
}

fn record(root: &Path) {
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "fixture"]);
}

fn commit() -> Action {
    Action::Commit("Review\n\nCollection".into())
}

#[test]
fn unborn_branch_and_literal_names() {
    let dir = fixture();
    let root = dir.path();
    let collection = root.join("api");
    let repo = Repo::open(&collection).unwrap();
    fs::write(collection.join("[ab].bru"), "only\n").unwrap();
    fs::write(collection.join("a.bru"), "sibling\n").unwrap();
    fs::write(collection.join("- request.bru"), "hyphen\n").unwrap();
    fs::write(root.join("outside"), "external\n").unwrap();
    let s = repo.status().unwrap();
    assert_eq!(s.files.len(), 3);
    assert_eq!(s.branch, "main");
    let preview = repo.diff(file(&s, "[ab].bru", Area::Working)).unwrap();
    assert!(preview.contains("+only"));
    assert!(!preview.contains("sibling"));
    toggle(&repo, &s, "[ab].bru", Area::Working);
    assert_eq!(
        git(root, &["diff", "--cached", "--name-only"]),
        "api/[ab].bru\n"
    );
    toggle(&repo, &repo.status().unwrap(), "[ab].bru", Area::Staged);
    assert!(git(root, &["diff", "--cached", "--name-only"]).is_empty());
    toggle(
        &repo,
        &repo.status().unwrap(),
        "- request.bru",
        Area::Working,
    );
    let s = repo.status().unwrap();
    assert!(repo.change(&s, &Action::Commit("  ".into())).is_err());
    repo.change(&s, &commit()).unwrap();
    assert_eq!(
        git(root, &["ls-tree", "-r", "--name-only", "HEAD"]),
        "api/- request.bru\n"
    );
}

#[test]
fn staged_and_working_diff_stay_separate_across_commit() {
    let dir = fixture();
    let root = dir.path();
    let repo = Repo::open(&root.join("api")).unwrap();
    let path = root.join("api/login.bru");
    fs::write(&path, "old\n").unwrap();
    fs::write(root.join("sibling"), "old\n").unwrap();
    record(root);
    fs::write(&path, "staged\n").unwrap();
    git(root, &["add", "api/login.bru"]);
    fs::write(&path, "draft\n").unwrap();
    fs::write(root.join("sibling"), "outside\n").unwrap();
    let s = repo.status().unwrap();
    assert_eq!(s.files.len(), 2);
    let index = repo.diff(file(&s, "login.bru", Area::Staged)).unwrap();
    let working = repo.diff(file(&s, "login.bru", Area::Working)).unwrap();
    assert!(index.contains("-old\n+staged") && !index.contains("draft"));
    assert!(working.contains("-staged\n+draft") && !working.contains("outside"));
    repo.change(&s, &commit()).unwrap();
    assert_eq!(git(root, &["show", "HEAD:api/login.bru"]), "staged\n");
    assert_eq!(git(root, &["show", "HEAD:sibling"]), "old\n");
    assert_eq!(fs::read_to_string(path).unwrap(), "draft\n");
    assert!(git(root, &["diff", "--cached"]).is_empty());
}

#[test]
fn cross_boundary_moves_and_stale_indexes_block_commit() {
    let dir = fixture();
    let root = dir.path();
    let repo = Repo::open(&root.join("api")).unwrap();
    fs::create_dir(root.join("api-two")).unwrap();
    fs::write(root.join("api-two/source"), "move\n").unwrap();
    record(root);
    git(root, &["mv", "api-two/source", "api/target"]);
    let s = repo.status().unwrap();
    assert_eq!((s.files.len(), s.outside), (1, 1));
    assert!(repo.change(&s, &commit()).is_err());
    git(root, &["reset", "-q", "--", "api-two/source"]);
    let s = repo.status().unwrap();
    assert!(s.commit_guard().is_none());
    fs::write(root.join("api/target"), "new\n").unwrap();
    git(root, &["add", "api/target"]);
    assert!(repo.change(&s, &commit()).is_err());
    let s = repo.status().unwrap();
    git(root, &["add", "-u", "api-two"]);
    assert!(repo.change(&s, &commit()).is_err());
    assert_eq!(git(root, &["rev-list", "--count", "HEAD"]), "1\n");
}

#[cfg(unix)]
#[test]
fn concurrent_staging_in_real_index_is_excluded_and_preserved() {
    use std::os::unix::fs::PermissionsExt;
    let dir = fixture();
    let root = dir.path();
    fs::write(root.join("api/main"), "initial").unwrap();
    record(root);
    fs::write(root.join("api/main"), "change").unwrap();
    fs::write(root.join("sibling"), "outside").unwrap();
    git(root, &["add", "api/main"]);
    // Simulate an independent process writing to the normal index during commit.
    let hook = root.join(".git/hooks/pre-commit");
    fs::write(
        &hook,
        "#!/bin/sh\nunset GIT_INDEX_FILE\ngit add -- sibling\n",
    )
    .unwrap();
    fs::set_permissions(hook, fs::Permissions::from_mode(0o755)).unwrap();
    let repo = Repo::open(&root.join("api")).unwrap();
    repo.change(&repo.status().unwrap(), &commit()).unwrap();
    assert_eq!(
        git(root, &["diff", "--name-only", "HEAD^", "HEAD"]),
        "api/main\n"
    );
    assert_eq!(git(root, &["diff", "--name-only", "--cached"]), "sibling\n");
}

#[test]
fn conflict_outside_collection_and_resolved_merge_block_commit() {
    let dir = fixture();
    let root = dir.path();
    let repo = Repo::open(&root.join("api")).unwrap();
    fs::write(root.join("outside"), "base").unwrap();
    record(root);
    git(root, &["switch", "-c", "other"]);
    fs::write(root.join("outside"), "remote").unwrap();
    record(root);
    git(root, &["switch", "main"]);
    fs::write(root.join("outside"), "main").unwrap();
    record(root);
    assert!(!invoke(root, &["merge", "other"]).status.success());
    fs::write(root.join("api/request"), "new").unwrap();
    git(root, &["add", "api/request"]);
    let s = repo.status().unwrap();
    assert_eq!((s.conflicts, s.files.len()), (1, 1));
    assert!(repo.change(&s, &commit()).is_err());
    fs::write(root.join("outside"), "main").unwrap();
    git(root, &["add", "outside"]);
    let s = repo.status().unwrap();
    assert_eq!((s.conflicts, s.outside), (0, 0));
    assert!(s.operation);
    assert!(repo.change(&s, &commit()).is_err());
}

#[test]
fn branch_changes_require_clean_repository_root() {
    let dir = fixture();
    let root = dir.path();
    fs::write(root.join("api/a"), "data").unwrap();
    record(root);
    let collection = Repo::open(&root.join("api")).unwrap();
    let create = Action::Switch {
        name: "test/one".into(),
        create: true,
    };
    assert!(collection
        .change(&collection.status().unwrap(), &create)
        .is_err());
    let repo = Repo::open(root).unwrap();
    repo.change(&repo.status().unwrap(), &create).unwrap();
    assert_eq!(repo.status().unwrap().branch, "test/one");
    let switch = Action::Switch {
        name: "main".into(),
        create: false,
    };
    fs::write(root.join("draft"), "draft").unwrap();
    assert!(repo.change(&repo.status().unwrap(), &switch).is_err());
    record(root);
    repo.change(&repo.status().unwrap(), &switch).unwrap();
    assert_eq!(repo.status().unwrap().branch, "main");
}

#[test]
fn fetch_updates_tracking_ref_only_from_local_fixture() {
    let source = fixture();
    fs::write(source.path().join("api/a"), "initial").unwrap();
    record(source.path());
    let checkout = tempfile::tempdir().unwrap();
    let local = checkout.path();
    git(
        local,
        &["clone", "--no-local", source.path().to_str().unwrap(), "."],
    );
    let repo = Repo::open(&local.join("api")).unwrap();
    let s = repo.status().unwrap();
    assert_eq!(s.upstream.as_deref(), Some("origin/main"));
    fs::write(source.path().join("api/a"), "changed").unwrap();
    record(source.path());
    repo.change(&s, &Action::Fetch).unwrap();
    let head = repo.status().unwrap();
    assert_eq!(head.oid, s.oid);
    assert_eq!(head.divergence.as_deref(), Some("+0 -1"));
    assert_eq!(fs::read_to_string(local.join("api/a")).unwrap(), "initial");
}

#[test]
fn large_previews_are_bounded() {
    let dir = fixture();
    fs::write(dir.path().join("api/large"), "line\n".repeat(120_000)).unwrap();
    let repo = Repo::open(&dir.path().join("api")).unwrap();
    let s = repo.status().unwrap();
    let diff = repo.diff(&s.files[0]).unwrap();
    assert!(diff.len() < 513 * 1024);
    assert!(diff.ends_with("512 KiB."));
}

#[test]
fn deleting_and_unstaging_do_not_restore_the_working_file() {
    let dir = fixture();
    let root = dir.path();
    let path = root.join("api/deleted");
    let repo = Repo::open(&root.join("api")).unwrap();
    fs::write(&path, "before").unwrap();
    record(root);
    fs::remove_file(&path).unwrap();
    let s = repo.status().unwrap();
    assert_eq!(file(&s, "deleted", Area::Working).kind, 'D');
    toggle(&repo, &s, "deleted", Area::Working);
    let staged = repo.status().unwrap();
    assert!(repo
        .diff(file(&staged, "deleted", Area::Staged))
        .unwrap()
        .contains("-before"));
    toggle(&repo, &staged, "deleted", Area::Staged);
    assert!(!path.exists());
    assert!(git(root, &["diff", "--cached"]).is_empty());
}

#[cfg(unix)]
#[test]
fn untracked_symlink_is_not_followed() {
    let dir = fixture();
    let root = dir.path();
    fs::write(root.join("outside"), "external content").unwrap();
    std::os::unix::fs::symlink("../outside", root.join("api/link")).unwrap();
    let repo = Repo::open(&root.join("api")).unwrap();
    let s = repo.status().unwrap();
    let diff = repo.diff(file(&s, "link", Area::Working)).unwrap();
    assert!(diff.contains("../outside"));
    assert!(!diff.contains("external content"));
}

#[test]
fn switch_refuses_to_overwrite_an_ignored_file() {
    let dir = fixture();
    let root = dir.path();
    fs::write(root.join("api/a"), "tracked").unwrap();
    record(root);
    git(root, &["switch", "-c", "other"]);
    fs::write(root.join("api/local"), "tracked on other").unwrap();
    record(root);
    git(root, &["switch", "main"]);
    fs::write(root.join(".gitignore"), "api/local\n").unwrap();
    record(root);
    fs::write(root.join("api/local"), "local only").unwrap();
    let repo = Repo::open(root).unwrap();
    let s = repo.status().unwrap();
    assert!(s.files.is_empty());
    assert!(repo
        .change(
            &s,
            &Action::Switch {
                name: "other".into(),
                create: false
            }
        )
        .is_err());
    assert_eq!(
        fs::read_to_string(root.join("api/local")).unwrap(),
        "local only"
    );
}

#[test]
fn refresh_coalesces_and_headless_layout_renders() {
    let dir = fixture();
    let root = dir.path();
    fs::write(root.join("api/file"), "hello").unwrap();
    let mut panel = GitPanel::new(root.to_path_buf());
    panel.refresh();
    panel.refresh();
    assert!(panel.refresh_pending);
    let ctx = egui::Context::default();
    let render = |panel: &mut GitPanel, width| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 540.),
            )),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| panel.show(ui));
        });
        let visible = |label: &str| {
            output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.text() == label && shape.clip_rect.intersects(text.visual_bounding_rect()))
        })
        };
        assert!(visible("Refresh"));
        if panel.selection.is_some() {
            assert!(visible("hello"));
            assert!(visible("Stage"));
        }
        if width > 620. || panel.selection.is_none() {
            assert!(visible("api/file"));
            assert!(visible("Commit"));
        }
    };
    let drain = |panel: &mut GitPanel| {
        let start = Instant::now();
        while panel.job.is_some() {
            panel.poll();
            assert!(start.elapsed() < crate::tests::scaled(Duration::from_secs(10)));
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    drain(&mut panel);
    let entry = panel.status.as_ref().unwrap().files[0].clone();
    render(&mut panel, 360.);
    panel.start(Action::Preview(entry));
    drain(&mut panel);
    assert!(panel
        .preview
        .as_ref()
        .unwrap()
        .iter()
        .any(|row| row.text == "hello" && row.kind == crate::git::diff::RowKind::Added));
    render(&mut panel, 360.);
    render(&mut panel, 1040.);
}

#[test]
fn discard_matches_the_reviewed_version_and_preserves_staging() {
    let dir = fixture();
    let collection = dir.path().join("api");
    let repo = Repo::open(&collection).unwrap();
    let path = collection.join("[a].bru");
    fs::write(&path, "original").unwrap();
    record(dir.path());
    fs::write(&path, "staged").unwrap();
    git(&collection, &["add", "."]);
    fs::write(&path, "draft1").unwrap();
    let review = |s: &Status| {
        Action::Discard(vec![repo
            .reviewed_file(file(s, "[a].bru", Area::Working))
            .unwrap()])
    };
    let before = repo.status().unwrap();
    let action = review(&before);
    fs::write(&path, "draft2").unwrap();
    assert!(repo.change(&before, &action).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "draft2");
    repo.change(&before, &review(&before)).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "staged");
    assert_eq!(git(&collection, &["show", ":api/[a].bru"]), "staged");
    fs::remove_file(&path).unwrap();
    let deleted = repo.status().unwrap();
    repo.change(&deleted, &review(&deleted)).unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "staged");
}

#[test]
fn discard_untracked_is_literal_and_rejects_stale_preview() {
    let dir = fixture();
    let collection = dir.path().join("api");
    let repo = Repo::open(&collection).unwrap();
    let path = collection.join("[a].bru");
    let sibling = collection.join("a.bru");
    fs::write(&path, "one").unwrap();
    fs::write(&sibling, "other").unwrap();
    let current = std::sync::Arc::new(repo.status().unwrap());
    let entry = file(&current, "[a].bru", Area::Working);
    let report = super::Report::work(
        &collection,
        Action::Review(vec![entry.clone()]),
        Some(current.clone()),
        None,
    );
    let action = Action::Discard(report.review.unwrap().unwrap());
    fs::write(&path, "two").unwrap();
    assert!(repo.change(&current, &action).is_err());
    assert!(path.is_file());
    let action = Action::Discard(vec![repo.reviewed_file(entry).unwrap()]);
    repo.change(&current, &action).unwrap();
    assert!(!path.exists());
    assert_eq!(fs::read_to_string(sibling).unwrap(), "other");
}
