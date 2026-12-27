//! B10: bulk stage/unstage/discard, force delete, whole-file and visual
//! diffs, clone, focus refresh and the headless drawing of each.
use std::{fs, path::Path, sync::Arc};

use super::{fixture, git, record, Action, Area, File, GitPanel, Repo, Status};
use crate::{
    git::{
        clone,
        diff::{rows, supports_visual, Row, RowKind},
        UNMERGED,
    },
    ui::CloneDialog,
    Report,
};

const REQUEST: &str = "meta {\n  name: Users\n  type: http\n  seq: 1\n}\n\nget {\n  url: https://api.example.com/users\n  body: none\n  auth: none\n}\n\nheaders {\n  Accept: application/json\n}\n";

fn files(s: &Status, area: Area) -> Vec<File> {
    s.files.iter().filter(|f| f.area == area).cloned().collect()
}

fn drain(panel: &mut GitPanel) {
    let start = std::time::Instant::now();
    while panel.job.is_some() {
        panel.poll();
        assert!(start.elapsed() < crate::tests::scaled(std::time::Duration::from_secs(20)));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Run one frame of `panel` and return the visible text labels.
fn frame(ctx: &egui::Context, panel: &mut GitPanel, width: f32, focused: bool) -> Vec<String> {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, 640.),
        )),
        focused,
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| panel.show(ui));
    });
    texts(&output)
}

fn texts(output: &egui::FullOutput) -> Vec<String> {
    output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

#[test]
fn stage_all_unstage_all_and_discard_all_with_cjk_paths() {
    let dir = fixture();
    let root = dir.path();
    let api = root.join("api");
    fs::write(api.join("a.bru"), "a\n").unwrap();
    fs::write(api.join("b.bru"), "b\n").unwrap();
    fs::write(root.join("outside"), "x\n").unwrap();
    record(root);
    fs::write(api.join("a.bru"), "a2\n").unwrap();
    fs::remove_file(api.join("b.bru")).unwrap();
    fs::write(api.join("用户 登录.bru"), "new\n").unwrap();
    fs::write(root.join("outside"), "changed\n").unwrap();
    let repo = Repo::open(&api).unwrap();

    let s = repo.status().unwrap();
    let working = files(&s, Area::Working);
    assert_eq!(working.len(), 3);
    assert!(working
        .iter()
        .any(|f| f.path == "用户 登录.bru" && f.kind == '?'));
    assert_eq!(repo.change(&s, &Action::Bulk(working, true)), Ok("Staged"));
    let s = repo.status().unwrap();
    assert!(files(&s, Area::Working).is_empty());
    let staged = files(&s, Area::Staged);
    assert_eq!(staged.len(), 3);
    // Only the collection's files were staged.
    assert_eq!(
        git(root, &["diff", "--cached", "--name-only", "-z"])
            .split('\0')
            .filter(|p| !p.is_empty())
            .count(),
        3
    );
    // A file that is no longer staged makes the whole request stale.
    let stale = repo.status().unwrap();
    assert_eq!(
        repo.change(&s, &Action::Bulk(staged.clone(), false)),
        Ok("Unstaged")
    );
    assert!(repo.change(&stale, &Action::Bulk(staged, false)).is_err());
    let s = repo.status().unwrap();
    assert!(files(&s, Area::Staged).is_empty());
    assert!(repo
        .change(&s, &Action::Bulk(files(&s, Area::Working), false))
        .is_err());

    // Discard all: a change after the review stops every file.
    let working = files(&s, Area::Working);
    let reviewed = repo.review(&s, &working).unwrap();
    fs::write(api.join("a.bru"), "a3\n").unwrap();
    assert!(repo.change(&s, &Action::Discard(reviewed)).is_err());
    assert!(api.join("用户 登录.bru").exists());
    let s = repo.status().unwrap();
    let reviewed = repo.review(&s, &files(&s, Area::Working)).unwrap();
    assert_eq!(
        repo.change(&s, &Action::Discard(reviewed)),
        Ok("Discarded changes")
    );
    assert_eq!(fs::read_to_string(api.join("a.bru")).unwrap(), "a\n");
    assert_eq!(fs::read_to_string(api.join("b.bru")).unwrap(), "b\n");
    assert!(!api.join("用户 登录.bru").exists());
    // Outside the collection is untouched.
    assert_eq!(
        fs::read_to_string(root.join("outside")).unwrap(),
        "changed\n"
    );
    assert!(repo.status().unwrap().files.is_empty());
}

#[test]
fn discard_all_keeps_staged_versions() {
    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("a.bru"), "one\n").unwrap();
    record(dir.path());
    fs::write(api.join("a.bru"), "staged\n").unwrap();
    git(&api, &["add", "a.bru"]);
    fs::write(api.join("a.bru"), "draft\n").unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    let reviewed = repo.review(&s, &files(&s, Area::Working)).unwrap();
    assert_eq!(
        repo.change(&s, &Action::Discard(reviewed)),
        Ok("Discarded unstaged changes")
    );
    assert_eq!(fs::read_to_string(api.join("a.bru")).unwrap(), "staged\n");
    assert_eq!(git(&api, &["show", ":api/a.bru"]), "staged\n");
}

#[test]
fn review_report_opens_the_discard_confirmation() {
    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("a.bru"), "one\n").unwrap();
    fs::write(api.join("b.bru"), "two\n").unwrap();
    let mut panel = GitPanel::new(api.clone());
    drain(&mut panel);
    let working = files(panel.status.as_ref().unwrap(), Area::Working);
    panel.start(Action::Review(working));
    drain(&mut panel);
    let confirm = panel.confirm.as_ref().expect("discard confirmation");
    assert_eq!(confirm.title.as_deref(), Some("Discard changes?"));
    assert_eq!(
        confirm.message,
        "Discard changes to 2 files? Untracked files are deleted. This cannot be undone."
    );
    assert_eq!(confirm.label, "Discard");
    assert!(confirm.danger);
    assert!(Arc::ptr_eq(&confirm.status, panel.status.as_ref().unwrap()));
    let ctx = egui::Context::default();
    frame(&ctx, &mut panel, 1000., true);
    let shown = frame(&ctx, &mut panel, 1000., true);
    assert!(shown.iter().any(|t| t == "Discard changes?"));
    assert!(shown.iter().any(|t| t == "Discard"));
    // Discarding is refused while the host has unsaved edits.
    let action = panel.confirm.take().unwrap().action;
    panel.has_drafts = true;
    panel.start(action);
    assert!(panel.job.is_none());
    assert!(api.join("a.bru").exists());
}

#[test]
fn unmerged_branch_needs_delete_anyway() {
    let dir = fixture();
    let root = dir.path();
    fs::write(root.join("api/a.bru"), "a\n").unwrap();
    record(root);
    git(root, &["switch", "-q", "-c", "topic"]);
    fs::write(root.join("api/a.bru"), "topic\n").unwrap();
    record(root);
    git(root, &["switch", "-q", "main"]);
    let repo = Repo::open(root).unwrap();
    let s = repo.status().unwrap();
    let delete = |force| Action::DeleteBranch {
        name: "topic".into(),
        force,
    };
    assert_eq!(repo.change(&s, &delete(false)), Err(UNMERGED));
    assert!(repo.status().unwrap().branches.exists("topic"));

    // The panel turns the refusal into Bruno's second prompt.
    let report = Report::work(root, delete(false), Some(Arc::new(s)), None);
    assert_eq!(report.unmerged.as_deref(), Some("topic"));
    let mut panel = GitPanel::new(root.to_path_buf());
    drain(&mut panel);
    panel.start(delete(false));
    drain(&mut panel);
    let confirm = panel.confirm.as_ref().expect("force delete prompt");
    assert_eq!(confirm.title.as_deref(), Some("topic is not merged"));
    assert_eq!(
        confirm.message,
        "Its commits are not on any other branch. Deleting it may lose them."
    );
    assert_eq!(confirm.label, "Delete anyway");
    assert!(matches!(
        confirm.action,
        Action::DeleteBranch { force: true, .. }
    ));

    let s = repo.status().unwrap();
    assert_eq!(repo.change(&s, &delete(true)), Ok("Deleted local branch"));
    assert!(!repo.status().unwrap().branches.exists("topic"));
    // The current branch is never deleted, forced or not.
    let s = repo.status().unwrap();
    assert!(repo
        .change(
            &s,
            &Action::DeleteBranch {
                name: "main".into(),
                force: true
            }
        )
        .is_err());
}

fn kinds(rows: &[Row]) -> Vec<(RowKind, &str)> {
    rows.iter().map(|r| (r.kind, r.text.as_str())).collect()
}

#[test]
fn whole_file_rows_for_text_crlf_binary_and_cjk() {
    let dir = fixture();
    let api = dir.path().join("api");
    let lines: String = (1..=20).map(|n| format!("line {n}\r\n")).collect();
    fs::write(api.join("请求.bru"), &lines).unwrap();
    fs::write(api.join("blob.bin"), [0u8, 1, 2, 3, 0, 255]).unwrap();
    fs::write(api.join("tail"), "a\nb").unwrap();
    record(dir.path());
    fs::write(
        api.join("请求.bru"),
        lines.replace("line 10\r\n", "line ten\r\n"),
    )
    .unwrap();
    fs::write(api.join("blob.bin"), [0u8, 9, 9, 0]).unwrap();
    fs::write(api.join("tail"), "a\nc").unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();

    let text = rows(
        &repo
            .diff(super::file(&s, "请求.bru", Area::Working))
            .unwrap(),
    );
    // Every line of the file, not only three lines of context.
    assert_eq!(text.len(), 21);
    assert_eq!(
        text[0],
        Row {
            kind: RowKind::Same,
            text: "line 1".into()
        }
    );
    assert_eq!(
        kinds(&text[9..11]),
        [(RowKind::Removed, "line 10"), (RowKind::Added, "line ten")]
    );
    assert!(text.iter().all(|r| !r.text.ends_with('\r')));

    let binary = rows(
        &repo
            .diff(super::file(&s, "blob.bin", Area::Working))
            .unwrap(),
    );
    assert_eq!(kinds(&binary), [(RowKind::Note, "Binary file changed")]);

    let tail = rows(&repo.diff(super::file(&s, "tail", Area::Working)).unwrap());
    assert_eq!(
        kinds(&tail),
        [
            (RowKind::Same, "a"),
            (RowKind::Removed, "b"),
            (RowKind::Added, "c")
        ]
    );
}

#[test]
fn rename_headers_and_clipped_previews_parse() {
    let dir = fixture();
    let root = dir.path();
    fs::write(root.join("api/old name.bru"), "x\ny\nz\n").unwrap();
    record(root);
    git(root, &["mv", "api/old name.bru", "api/new 名.bru"]);
    fs::write(root.join("api/new 名.bru"), "x\ny\nz2\n").unwrap();
    git(root, &["add", "-A"]);
    // Rename detection on: the parser skips similarity and rename headers.
    let diff = git(root, &["diff", "--cached", "-M", "--unified=100"]);
    assert!(diff.contains("rename from"));
    assert_eq!(
        kinds(&rows(&diff)),
        [
            (RowKind::Same, "x"),
            (RowKind::Same, "y"),
            (RowKind::Removed, "z"),
            (RowKind::Added, "z2")
        ]
    );
    let clipped = "diff --git a/f b/f\n@@ -1 +1 @@\n+one\n… Preview limited to 512 KiB.";
    assert_eq!(
        kinds(&rows(clipped)),
        [
            (RowKind::Added, "one"),
            (RowKind::Note, "… Preview limited to 512 KiB.")
        ]
    );
}

#[test]
fn visual_diff_sections_for_request_files() {
    use crate::ui::visual::{line_diff, sections, word_diff, Block, Mark, Side};
    assert!(supports_visual("api/users.bru") && supports_visual("users.yml"));
    assert!(!supports_visual("folder.bru") && !supports_visual("api/collection.bru"));
    assert!(!supports_visual("bruno.json"));

    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("users.bru"), REQUEST).unwrap();
    record(dir.path());
    let edited = REQUEST
        .replace(
            "https://api.example.com/users",
            "https://api.example.com/users/{{id}}",
        )
        .replace(
            "Accept: application/json",
            "Accept: text/plain\n  X-Trace: 1",
        );
    fs::write(api.join("users.bru"), edited).unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    let working = super::file(&s, "users.bru", Area::Working).clone();
    let sides = repo.visual(&working).expect("both sides parse");
    let old = sides.old.as_ref().unwrap();
    assert_eq!(old.url, "https://api.example.com/users");
    let list = sections(&sides);
    let titles: Vec<_> = list.iter().map(|s| (s.title, s.changed)).collect();
    assert_eq!(titles, [("URL", true), ("Headers", true)]);
    let Some(Block::Table { rows, .. }) = list[1].new.as_ref().unwrap().first() else {
        panic!("headers table");
    };
    let marks: Vec<_> = rows.iter().map(|r| (r.key.as_str(), r.mark)).collect();
    assert_eq!(
        marks,
        [("Accept", Mark::Modified), ("X-Trace", Mark::Added)]
    );
    let Some(Block::Url { parts, method, .. }) = list[0].new.as_ref().unwrap().first() else {
        panic!("url bar");
    };
    assert_eq!(method, "GET");
    assert!(parts
        .iter()
        .any(|(t, m)| t.contains("{{id}}") && *m == Mark::Added));

    // Staged: HEAD against the index; nothing staged yet means equal sides.
    git(&api, &["add", "users.bru"]);
    let s = repo.status().unwrap();
    let staged = super::file(&s, "users.bru", Area::Staged).clone();
    let sides = repo.visual(&staged).unwrap();
    assert_eq!(sides.new.as_ref().unwrap().headers.len(), 2);
    // A non-request file has no visual diff.
    fs::write(api.join("notes.txt"), "x").unwrap();
    let s = repo.status().unwrap();
    assert!(repo
        .visual(super::file(&s, "notes.txt", Area::Working))
        .is_none());

    assert_eq!(
        word_diff("a/b/c", "a/x/c", Side::Old),
        [
            ("a/".into(), Mark::Same),
            ("b".into(), Mark::Deleted),
            ("/c".into(), Mark::Same)
        ]
    );
    assert_eq!(word_diff("", "x", Side::Old), []);
    assert_eq!(
        line_diff("{\n  \"a\": 2\n}", "{\n  \"a\": 1\n}", Side::New)[1],
        ("  \"a\": 2".into(), Mark::Added)
    );
}

#[test]
fn panel_draws_bulk_buttons_visual_switch_and_refreshes_on_focus() {
    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("users.bru"), REQUEST).unwrap();
    fs::write(api.join("staged.bru"), "x\n").unwrap();
    record(dir.path());
    fs::write(
        api.join("users.bru"),
        REQUEST.replace("users\n", "people\n"),
    )
    .unwrap();
    fs::write(api.join("staged.bru"), "y\n").unwrap();
    git(&api, &["add", "staged.bru"]);
    let mut panel = GitPanel::new(api.clone());
    drain(&mut panel);
    let ctx = egui::Context::default();
    let shown = frame(&ctx, &mut panel, 1100., true);
    for label in [
        "Staged changes   1",
        "Changes   1",
        "Commit 1 staged file",
        "Select a file to see its changes.",
    ] {
        assert!(shown.iter().any(|t| t == label), "{label} in {shown:?}");
    }
    let entry = super::file(panel.status.as_ref().unwrap(), "users.bru", Area::Working).clone();
    panel.start(Action::Preview(entry));
    drain(&mut panel);
    assert!(panel.visual.is_some());
    let shown = frame(&ctx, &mut panel, 1100., true);
    for label in ["Visual", "Text", "Staged or HEAD", "Working tree", "▾  URL"] {
        assert!(shown.iter().any(|t| t == label), "{label} in {shown:?}");
    }
    assert!(shown
        .iter()
        .any(|t| t == "Scripts, tests, variables and docs are compared in the Text view."));
    panel.diff_view = crate::DiffView::Text;
    let shown = frame(&ctx, &mut panel, 1100., true);
    assert!(shown.iter().any(|t| t == "  name: Users"));

    // Losing and regaining window focus re-reads the repository.
    frame(&ctx, &mut panel, 1100., false);
    assert!(panel.job.is_none());
    frame(&ctx, &mut panel, 1100., true);
    assert!(panel.job.is_some(), "focus starts a refresh");
    drain(&mut panel);
    // Not while a confirmation is open: it would lapse.
    panel.start(Action::Review(files(
        panel.status.as_ref().unwrap(),
        Area::Working,
    )));
    drain(&mut panel);
    assert!(panel.confirm.is_some());
    frame(&ctx, &mut panel, 1100., false);
    frame(&ctx, &mut panel, 1100., true);
    assert!(panel.job.is_none());
}

fn bare_with_collections(dir: &Path) -> std::path::PathBuf {
    let work = dir.join("work");
    fs::create_dir_all(work.join("apis/users")).unwrap();
    fs::create_dir_all(work.join("apis/orders")).unwrap();
    fs::create_dir_all(work.join("broken")).unwrap();
    git(&work, &["init", "-q", "-b", "main"]);
    git(&work, &["config", "user.name", "Fixture"]);
    git(&work, &["config", "user.email", "fixture@example.invalid"]);
    git(&work, &["config", "commit.gpgSign", "false"]);
    git(&work, &["config", "core.autocrlf", "false"]);
    fs::write(
        work.join("apis/users/bruno.json"),
        r#"{"version":"1","name":"Users API","type":"collection"}"#,
    )
    .unwrap();
    fs::write(
        work.join("apis/orders/opencollection.yml"),
        "opencollection: 1.0.0\ninfo:\n  name: 订单\n",
    )
    .unwrap();
    fs::write(work.join("broken/bruno.json"), "{ not json").unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-qm", "init"]);
    git(&work, &["branch", "release"]);
    let bare = dir.join("collections.git");
    git(dir, &["clone", "-q", "--bare", "work", "collections.git"]);
    bare
}

#[test]
fn clone_lists_branches_clones_and_scans_a_local_repository() {
    let dir = tempfile::tempdir().unwrap();
    let bare = bare_with_collections(dir.path());
    let url = bare.to_string_lossy().into_owned();
    assert!(clone::valid_url(&url));
    assert_eq!(clone::repo_name(&url).as_deref(), Some("collections"));
    assert_eq!(
        clone::repo_name("https://github.com/org/repo").as_deref(),
        Some("repo")
    );
    assert_eq!(
        clone::repo_name("git@github.com:org/repo.git/").as_deref(),
        Some("repo")
    );
    // Credentials in a URL are refused before Git ever sees them.
    assert!(!clone::valid_url(
        "https://user:ghp_secret@github.com/org/repo"
    ));
    assert!(!clone::valid_url("https://github.com/org/repo?token=1"));

    let (branches, default) = clone::list_branches(&url).unwrap();
    assert_eq!(branches, ["main", "release"]);
    assert_eq!(default.as_deref(), Some("main"));
    assert_eq!(
        clone::parse_branches("ref: refs/heads/dev\tHEAD\nabc\tHEAD\nabc\trefs/heads/dev\r\ndef\trefs/heads/feature/x\n"),
        (vec!["dev".into(), "feature/x".into()], Some("dev".into()))
    );

    let target = dir.path().join("out/collections");
    fs::create_dir(dir.path().join("out")).unwrap();
    let progress = clone::Progress::default();
    clone::clone(&url, &target, "release", &progress).unwrap();
    assert_eq!(git(&target, &["branch", "--show-current"]), "release\n");
    let (found, skipped) = clone::scan(&target).unwrap();
    let names: Vec<_> = found.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["订单", "Users API"]);
    assert_eq!(skipped, [target.join("broken")]);
    // An existing folder is refused, as Git refuses it.
    let error = clone::clone(&url, &target, "", &progress).unwrap_err();
    assert!(error.contains("already exists"));
    let missing = dir
        .path()
        .join("missing.git")
        .to_string_lossy()
        .into_owned();
    let error = clone::clone(&missing, &dir.path().join("out/missing"), "", &progress).unwrap_err();
    assert!(error.starts_with("fatal:"), "{error}");
    assert!(clone::list_branches(&missing).is_err());
}

#[test]
fn clone_dialog_flow_and_drawing() {
    let dir = tempfile::tempdir().unwrap();
    let bare = bare_with_collections(dir.path());
    let ctx = egui::Context::default();
    let draw = |dialog: &mut CloneDialog| {
        // A modal sizes itself on its first frame and paints on the next.
        let mut output = None;
        for _ in 0..2 {
            output = Some(ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900., 700.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    dialog.show(ctx);
                },
            ));
        }
        texts(&output.unwrap())
    };
    let mut dialog = CloneDialog::new("");
    let shown = draw(&mut dialog);
    for label in [
        "Clone Git Repository",
        "Repository URL",
        "https://github.com/org/repo",
        "Any git host: GitHub, GitLab, Bitbucket or self-hosted.",
        "Clone to location",
        "Browse",
        "Branch",
        "Repository default",
        "Clone",
        "Cancel",
    ] {
        assert!(shown.iter().any(|t| t == label), "{label} in {shown:?}");
    }
    assert_eq!(
        dialog.test_submitted_errors(),
        (
            Some("Repository URL is required"),
            Some("Location is required")
        )
    );
    dialog.test_set_url("not a url");
    assert_eq!(
        dialog.test_submitted_errors().0,
        Some("Please enter a valid git repository URL")
    );
    dialog.test_start();
    assert_eq!(dialog.test_state().0, "Clone");
    let shown = draw(&mut dialog);
    assert!(shown
        .iter()
        .any(|t| t == "Please enter a valid git repository URL"));

    dialog.test_set_url(&bare.to_string_lossy());
    dialog.set_location(dir.path());
    dialog.test_start();
    dialog.test_wait();
    let (confirm, steps, found, error) = dialog.test_state();
    assert_eq!(error, None);
    assert_eq!(confirm, "Open");
    assert_eq!(steps, ["Cloning successful", "Scan successful"]);
    assert_eq!(found.len(), 2);
    let users = found[1].path.clone();
    let first = found[0].path.clone();
    assert_eq!(
        dialog.take_toasts(),
        [
            "Repository cloned successfully",
            "Repository scanned successfully"
        ]
    );
    let shown = draw(&mut dialog);
    for label in ["Collections", "0 of 2 selected", "Users API", "Open"] {
        assert!(shown.iter().any(|t| t == label), "{label} in {shown:?}");
    }
    dialog.test_select(&users);
    let shown = draw(&mut dialog);
    assert!(shown.iter().any(|t| t == "1 of 2 selected"));
    // B14: several collections open at once, in the list's order.
    assert!(shown.iter().any(|t| t == "Select all"));
    dialog.test_select(&first);
    let shown = draw(&mut dialog);
    assert!(shown.iter().any(|t| t == "2 of 2 selected"));
    assert_eq!(dialog.test_selected(), [first, users]);

    // Cloning again into the same folder fails and offers Back.
    let mut again = CloneDialog::new(dir.path().to_string_lossy());
    again.test_set_url(&bare.to_string_lossy());
    again.test_start();
    again.test_wait();
    let (confirm, steps, _, error) = again.test_state();
    assert_eq!(confirm, "Close");
    assert_eq!(steps, ["Cloning failed"]);
    assert!(error.unwrap().contains("already exists"));
    let shown = draw(&mut again);
    assert!(shown.iter().any(|t| t == "Back"));
    assert!(!shown.iter().any(|t| t == "Cancel"));
}

// ---- B10 rework: discard of links, odd names and submodules ----

#[cfg(unix)]
#[test]
fn discard_restores_a_retargeted_tracked_link_and_notices_a_later_change() {
    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("a.bru"), "a\n").unwrap();
    fs::write(api.join("b.bru"), "b\n").unwrap();
    std::os::unix::fs::symlink("a.bru", api.join("link.bru")).unwrap();
    record(dir.path());
    fs::remove_file(api.join("link.bru")).unwrap();
    std::os::unix::fs::symlink("b.bru", api.join("link.bru")).unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    let reviewed = repo.review(&s, &files(&s, Area::Working)).unwrap();
    // Retargeting the link after the review makes the discard stale.
    fs::remove_file(api.join("link.bru")).unwrap();
    std::os::unix::fs::symlink("c.bru", api.join("link.bru")).unwrap();
    assert!(repo.change(&s, &Action::Discard(reviewed)).is_err());
    assert_eq!(
        fs::read_link(api.join("link.bru")).unwrap(),
        Path::new("c.bru")
    );
    let s = repo.status().unwrap();
    let reviewed = repo.review(&s, &files(&s, Area::Working)).unwrap();
    assert_eq!(
        repo.change(&s, &Action::Discard(reviewed)),
        Ok("Discarded unstaged changes")
    );
    assert_eq!(
        fs::read_link(api.join("link.bru")).unwrap(),
        Path::new("a.bru")
    );
    assert_eq!(fs::read_to_string(api.join("b.bru")).unwrap(), "b\n");
}

#[cfg(unix)]
#[test]
fn discard_all_takes_backslash_quote_and_newline_names() {
    let dir = fixture();
    let api = dir.path().join("api");
    let names = ["a\\b.bru", "\"quoted\".bru", "line\nbreak.bru", "-\\-x.bru"];
    for name in names {
        fs::write(api.join(name), "one\n").unwrap();
    }
    record(dir.path());
    for name in names {
        fs::write(api.join(name), "two\n").unwrap();
    }
    fs::write(api.join("new\\x.bru"), "untracked\n").unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    assert_eq!(files(&s, Area::Working).len(), 5);
    let reviewed = repo.review(&s, &files(&s, Area::Working)).unwrap();
    // A change to a name read through the one-by-one fallback is noticed too.
    fs::write(api.join("line\nbreak.bru"), "three\n").unwrap();
    assert!(repo.change(&s, &Action::Discard(reviewed)).is_err());
    let s = repo.status().unwrap();
    let reviewed = repo.review(&s, &files(&s, Area::Working)).unwrap();
    assert_eq!(
        repo.change(&s, &Action::Discard(reviewed)),
        Ok("Discarded changes")
    );
    for name in names {
        assert_eq!(fs::read_to_string(api.join(name)).unwrap(), "one\n");
    }
    assert!(!api.join("new\\x.bru").exists());
}

#[test]
fn discard_all_leaves_a_submodule_and_discards_the_rest() {
    let dir = fixture();
    let root = dir.path();
    let api = root.join("api");
    // A submodule committed as a gitlink, with a commit of its own checked out.
    let sub = api.join("sub");
    fs::create_dir(&sub).unwrap();
    git(&sub, &["init", "-q", "-b", "main"]);
    git(&sub, &["config", "user.name", "Fixture"]);
    git(&sub, &["config", "user.email", "fixture@example.invalid"]);
    git(&sub, &["config", "commit.gpgSign", "false"]);
    git(&sub, &["config", "core.autocrlf", "false"]);
    fs::write(sub.join("x.bru"), "x\n").unwrap();
    git(&sub, &["add", "."]);
    git(&sub, &["commit", "-qm", "one"]);
    fs::write(api.join("a.bru"), "one\n").unwrap();
    record(root);
    fs::write(sub.join("x.bru"), "y\n").unwrap();
    git(&sub, &["commit", "-qam", "two"]);
    fs::write(api.join("a.bru"), "two\n").unwrap();
    let repo = Repo::open(&api).unwrap();
    let s = repo.status().unwrap();
    let changes = files(&s, Area::Working);
    assert_eq!(changes.len(), 2, "{changes:?}");
    let only_sub: Vec<File> = changes
        .iter()
        .filter(|f| f.path == "sub")
        .cloned()
        .collect();
    assert_eq!(repo.review(&s, &only_sub), Err(crate::git::SUBMODULE));
    let reviewed = repo.review(&s, &changes).unwrap();
    let confirm = crate::ui::discard_confirm(reviewed.clone(), Arc::new(repo.status().unwrap()));
    assert!(confirm.message.starts_with("Discard changes to 1 file?"));
    assert_eq!(
        repo.change(&s, &Action::Discard(reviewed)),
        Ok("Discarded changes. Submodules were left as they are.")
    );
    assert_eq!(fs::read_to_string(api.join("a.bru")).unwrap(), "one\n");
    // The submodule's own commit and files are untouched.
    assert_eq!(fs::read_to_string(sub.join("x.bru")).unwrap(), "y\n");
}

#[test]
fn visual_diff_lays_out_only_the_visible_body_lines() {
    let dir = fixture();
    let api = dir.path().join("api");
    let body = |marker: &str| {
        let lines: Vec<String> = (0..3000)
            .map(|i| format!("  \"k{i}\": \"{marker}\","))
            .collect();
        REQUEST.replace("  body: none\n", "  body: json\n")
            + &format!("\nbody:json {{\n  {{\n{}\n  }}\n}}\n", lines.join("\n"))
    };
    fs::write(api.join("a.bru"), body("old")).unwrap();
    record(dir.path());
    fs::write(api.join("a.bru"), body("new")).unwrap();
    let mut panel = GitPanel::new(api.clone());
    drain(&mut panel);
    let s = panel.status.clone().unwrap();
    panel.start(Action::Preview(
        super::file(&s, "a.bru", Area::Working).clone(),
    ));
    drain(&mut panel);
    let diff = panel
        .visual
        .as_ref()
        .expect("the worker built the visual diff");
    let section = diff.sections.iter().find(|s| s.title == "Body").unwrap();
    assert!(section.changed);
    let ctx = egui::Context::default();
    frame(&ctx, &mut panel, 1100., true);
    let shown = frame(&ctx, &mut panel, 1100., true);
    let body_lines = shown.iter().filter(|t| t.contains("\"k")).count();
    assert!(body_lines > 0, "{shown:?}");
    // Thousands of lines on each side, a screenful laid out.
    assert!(body_lines < 200, "{body_lines}");
}

// ---- B10 rework: clone cancel, stall, ssh and the Git check ----

/// A server that accepts connections and never answers, for `secs`.
fn mute_server(secs: u64) -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::tests::scaled(std::time::Duration::from_secs(secs)) {
            if let Ok((socket, _)) = listener.accept() {
                held.push(socket);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    });
    port
}

fn draw_dialog(dialog: &mut CloneDialog) -> (Vec<String>, Option<crate::ui::CloneEvent>) {
    let ctx = egui::Context::default();
    let mut event = None;
    let mut output = None;
    for _ in 0..2 {
        output = Some(ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900., 700.),
                )),
                ..Default::default()
            },
            |ctx| event = dialog.show(ctx),
        ));
    }
    (texts(&output.unwrap()), event)
}

fn wait_gone(path: &Path) {
    let start = std::time::Instant::now();
    while path.exists() {
        assert!(
            start.elapsed() < crate::tests::scaled(std::time::Duration::from_secs(5)),
            "{} still there",
            path.display()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn clone_dialog_offers_cancel_while_git_runs_and_cancel_stops_it() {
    let port = mute_server(30);
    let dir = tempfile::tempdir().unwrap();
    let mut dialog = CloneDialog::new(dir.path().to_string_lossy());
    assert!(
        dialog.test_git_checked(),
        "git --version ran off the UI thread"
    );
    dialog.test_set_url(&format!("https://127.0.0.1:{port}/org/stuck.git"));
    dialog.test_start();
    assert!(dialog.busy());
    let (shown, _) = draw_dialog(&mut dialog);
    assert!(shown.iter().any(|t| t == "Cloning repository"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "Cancel"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "×"), "{shown:?}");
    dialog.test_cancel();
    assert!(!dialog.busy());
    let (_, steps, _, error) = dialog.test_state();
    assert_eq!(steps, ["Cloning failed"]);
    assert_eq!(error, Some(clone::CANCELLED));
    wait_gone(&dir.path().join("stuck"));

    // A dialog the host drops mid-clone stops its clone too.
    let mut dropped = CloneDialog::new(dir.path().to_string_lossy());
    dropped.test_set_url(&format!("https://127.0.0.1:{port}/org/dropped.git"));
    dropped.test_start();
    std::thread::sleep(std::time::Duration::from_millis(300));
    drop(dropped);
    wait_gone(&dir.path().join("dropped"));
}

#[test]
fn network_commands_keep_the_users_own_ssh_command() {
    let dir = fixture();
    let api = dir.path().join("api");
    let repo = Repo::open(&api).unwrap();
    let ssh = |repo: &Repo| {
        let mut cmd = std::process::Command::new("git");
        repo.test_ssh(&mut cmd);
        cmd.get_envs()
            .find(|(key, _)| *key == "GIT_SSH_COMMAND")
            .and_then(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()))
    };
    let ours = ssh(&repo).expect("Bruno's ssh options by default");
    assert!(ours.contains("BatchMode=yes") && ours.contains("ConnectTimeout="));
    git(
        dir.path(),
        &["config", "core.sshCommand", "ssh -i ~/.ssh/work"],
    );
    assert_eq!(ssh(&repo), None, "core.sshCommand is left to Git");
}

#[test]
fn focus_regained_under_a_dialog_refreshes_once_it_closes() {
    let dir = fixture();
    let api = dir.path().join("api");
    fs::write(api.join("a.bru"), "a\n").unwrap();
    record(dir.path());
    let mut panel = GitPanel::new(api.clone());
    drain(&mut panel);
    let ctx = egui::Context::default();
    frame(&ctx, &mut panel, 1040., true);
    panel.manager = Some(crate::ui::Manager::Branches);
    assert!(panel.dialog_open());
    frame(&ctx, &mut panel, 1040., false);
    frame(&ctx, &mut panel, 1040., true);
    assert!(panel.job.is_none(), "no refresh under the dialog");
    frame(&ctx, &mut panel, 1040., true);
    assert!(panel.job.is_none());
    panel.manager = None;
    frame(&ctx, &mut panel, 1040., true);
    assert!(
        panel.job.is_some(),
        "the held refresh runs when the dialog closes"
    );
    drain(&mut panel);
    frame(&ctx, &mut panel, 1040., true);
    assert!(panel.job.is_none(), "and only once");
}
