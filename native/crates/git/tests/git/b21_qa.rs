//! QA B21: the SSH fallback of the clone dialog and "Switch anyway" for a
//! remote branch, against Bruno's utils/git (toSshRepositoryUrl,
//! getMissingHttpsCredentialsReason), bruno-electron's utils/git.js
//! (listSshPrivateKeys, buildSshCommandForKey) and SshFallbackPanel.
use std::{fs, path::Path, sync::Arc};

use super::{fixture, git, record, Action, Repo};
use crate::{
    git::clone::{self, missing_credentials_reason, ssh_keys, to_ssh_url},
    ui::CloneDialog,
};

const GIT_ERROR: &str =
    "fatal: could not read Username for 'https://github.com': terminal prompts disabled\n";

/// Cases where `new URL()` and the port agree.
#[test]
fn ssh_url_follows_bruno_for_ordinary_urls() {
    let cases = [
        // Credentials and port are dropped; only the hostname is kept.
        (
            "https://user:pa@ss@git.example.com:8443/team/api",
            Some("git@git.example.com:team/api.git"),
        ),
        (
            "http://h.example/team/api",
            Some("git@h.example:team/api.git"),
        ),
        // IPv6 hosts keep their brackets, as URL.hostname does.
        ("https://[::1]:8080/a/b", Some("git@[::1]:a/b.git")),
        // Leading and trailing slashes go; inner ones stay.
        ("https://h//team//api//", Some("git@h:team//api.git")),
        // `.git` is matched case-sensitively, as endsWith does.
        ("https://h/api.GIT", Some("git@h:api.GIT.git")),
        ("https://h:/api", Some("git@h:api.git")),
        ("https://h/api#readme", Some("git@h:api.git")),
        // No path at all.
        ("https://h?x=/a", None),
        ("https://h", None),
        ("ftp://h/a", None),
        ("not a url", None),
        ("", None),
    ];
    for (url, want) in cases {
        assert_eq!(to_ssh_url(url).as_deref(), want, "{url}");
    }
}

/// `new URL()` normalises what Bruno converts: spaces are percent-encoded,
/// dot segments resolved, a backslash read as a slash, and an invalid port
/// makes the URL unparseable (no SSH offer).
#[test]
fn ssh_url_normalises_like_whatwg_url() {
    let cases = [
        ("https://h/team/my repo", Some("git@h:team/my%20repo.git")),
        ("https://h/a/../b", Some("git@h:b.git")),
        ("https://h\\team\\api", Some("git@h:team/api.git")),
        ("https://h:99999/team/api", None),
    ];
    for (url, want) in cases {
        assert_eq!(to_ssh_url(url).as_deref(), want, "{url}");
    }
}

#[test]
fn credentials_reason_is_found_among_git_output() {
    // Remote noise first, Windows line endings.
    let output = "Cloning into 'api'...\r\nremote: Support for password authentication was removed.\r\nfatal: could not read Password for 'https://me@github.com': terminal prompts disabled\r\n";
    assert_eq!(
        missing_credentials_reason(output).as_deref(),
        Some("terminal prompts disabled")
    );
    // Case-insensitive, as the /i flag.
    assert_eq!(
        missing_credentials_reason(
            "FATAL: COULD NOT READ USERNAME FOR 'https://h': Device not configured"
        )
        .as_deref(),
        Some("Device not configured")
    );
    // Nothing after the colon: no match.
    assert_eq!(
        missing_credentials_reason("fatal: could not read Username for 'https://h':"),
        None
    );
    assert_eq!(
        missing_credentials_reason("fatal: Authentication failed for 'https://h/'"),
        None
    );
}

/// The regex keeps looking after a line that only starts the pattern.
#[test]
fn credentials_reason_after_a_partial_match() {
    let output = "warning: could not read Username for 'odd\nfatal: could not read Username for 'https://h': terminal prompts disabled\n";
    assert_eq!(
        missing_credentials_reason(output).as_deref(),
        Some("terminal prompts disabled")
    );
}

#[test]
fn ssh_keys_follow_list_ssh_private_keys() {
    let dir = tempfile::tempdir().unwrap();
    let ssh = dir.path();
    for name in [
        "Zeta",
        "Zeta.pub",
        "alpha",
        "alpha.pub",
        ".hidden",
        ".hidden.pub",
        "a+b",
        "a+b.pub",
        "ünï",
        "ünï.pub",
    ] {
        fs::write(ssh.join(name), "k").unwrap();
    }
    #[cfg(unix)]
    {
        // A symlinked key is not a plain file entry (Dirent.isFile).
        std::os::unix::fs::symlink(ssh.join("alpha"), ssh.join("linked")).unwrap();
        fs::write(ssh.join("linked.pub"), "k").unwrap();
    }
    // Sorted by code unit: upper case first.
    assert_eq!(ssh_keys(ssh), [".hidden", "Zeta", "alpha"]);
}

/// The key path is quoted for the shell Git runs core.sshCommand through:
/// a folder with spaces and a quote reaches ssh as one argument.
#[cfg(unix)]
#[test]
fn ssh_command_quotes_the_key_path_as_one_shell_word() {
    let dir = tempfile::tempdir().unwrap();
    let ssh = dir.path().join("it's my $HOME").join(".ssh");
    fs::create_dir_all(&ssh).unwrap();
    fs::write(ssh.join("id_ed25519"), "k").unwrap();
    fs::write(ssh.join("id_ed25519.pub"), "k").unwrap();
    let command = clone::ssh_command_for_key(&ssh, "id_ed25519").unwrap();
    let words = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("set -- {command}; printf '%s\\n' \"$#\" \"$3\""))
        .output()
        .unwrap();
    let words = String::from_utf8(words.stdout).unwrap();
    let mut lines = words.lines();
    assert_eq!(lines.next(), Some("5"), "{command}");
    assert_eq!(
        lines.next(),
        Some(ssh.join("id_ed25519").to_str().unwrap()),
        "{command}"
    );
    // And it survives into the clone's config.
    let origin = fixture();
    fs::write(origin.path().join("api/a.bru"), "a\n").unwrap();
    record(origin.path());
    let target = dir.path().join("copy");
    clone::clone_with_key(
        origin.path().to_str().unwrap(),
        &target,
        "",
        Some((&ssh, "id_ed25519")),
        &Default::default(),
        &Default::default(),
        clone::STALL,
    )
    .unwrap();
    let stored = git(&target, &["config", "--local", "--get", "core.sshCommand"]);
    assert_eq!(stored.trim(), command);
}

/// A failed key clone leaves no folder behind.
#[test]
fn a_failed_key_clone_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let ssh = dir.path().join(".ssh");
    fs::create_dir_all(&ssh).unwrap();
    fs::write(ssh.join("k"), "k").unwrap();
    fs::write(ssh.join("k.pub"), "k").unwrap();
    let target = dir.path().join("copy");
    let missing = dir.path().join("no-such-repo");
    let error = clone::clone_with_key(
        missing.to_str().unwrap(),
        &target,
        "",
        Some((&ssh, "k")),
        &Default::default(),
        &Default::default(),
        clone::STALL,
    )
    .unwrap_err();
    assert!(!error.is_empty());
    assert!(!target.exists());
    assert!(clone::ssh_offer(missing.to_str().unwrap(), &error, Some(&ssh)).is_none());
}

fn draw(
    ctx: &egui::Context,
    dialog: &mut CloneDialog,
    events: Vec<egui::Event>,
) -> Vec<(String, egui::Rect)> {
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 700.),
            )),
            modifiers: events
                .iter()
                .find_map(|e| match e {
                    egui::Event::Key { modifiers, .. } => Some(*modifiers),
                    _ => None,
                })
                .unwrap_or_default(),
            events,
            ..Default::default()
        },
        |ctx| {
            dialog.show(ctx);
        },
    );
    output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => {
                Some((text.galley.text().to_owned(), text.visual_bounding_rect()))
            }
            _ => None,
        })
        .collect()
}

fn at(painted: &[(String, egui::Rect)], text: &str) -> egui::Rect {
    painted
        .iter()
        .find(|(t, _)| t == text)
        .unwrap_or_else(|| panic!("{text:?} not painted: {painted:?}"))
        .1
}

fn click_at(ctx: &egui::Context, dialog: &mut CloneDialog, pos: egui::Pos2) {
    let press = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    draw(ctx, dialog, vec![egui::Event::PointerMoved(pos)]);
    draw(ctx, dialog, vec![press(true)]);
    draw(ctx, dialog, vec![press(false)]);
}

fn key(ctx: &egui::Context, dialog: &mut CloneDialog, key: egui::Key, modifiers: egui::Modifiers) {
    let event = |pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    };
    draw(ctx, dialog, vec![event(true)]);
    draw(ctx, dialog, vec![event(false)]);
}

fn keys_dir(dir: &Path) -> std::path::PathBuf {
    let ssh = dir.join(".ssh");
    fs::create_dir_all(&ssh).unwrap();
    for name in ["id_ed25519", "id_ed25519.pub", "work@host", "work@host.pub"] {
        fs::write(ssh.join(name), "k").unwrap();
    }
    ssh
}

/// The SSH account menu picks another key; an emptied Repository URL
/// disables Clone; an SSH clone that fails comes back, with Back, to the
/// SSH choice as it was left (Bruno keeps `sshFallback`).
#[test]
fn ssh_fallback_key_choice_empty_url_and_back_keep_the_choice() {
    let dir = tempfile::tempdir().unwrap();
    let ssh = keys_dir(dir.path());
    let ctx = egui::Context::default();
    let mut dialog = CloneDialog::new(dir.path().to_string_lossy());
    dialog.test_set_url("https://github.com/team/api");
    dialog.test_failed("https://github.com/team/api", GIT_ERROR, Some(&ssh));
    draw(&ctx, &mut dialog, vec![]);
    let painted = draw(&ctx, &mut dialog, vec![]);
    // "1 key" vs "2 keys": two here.
    assert!(painted.iter().any(|(t, _)| t == "2 keys found in ~/.ssh"));
    // Pick the second key.
    let combo = at(&painted, "🔑 id_ed25519");
    click_at(&ctx, &mut dialog, combo.center());
    let painted = draw(&ctx, &mut dialog, vec![]);
    let item = at(&painted, "work@host");
    click_at(&ctx, &mut dialog, item.center());
    draw(&ctx, &mut dialog, vec![]);
    assert_eq!(dialog.test_ssh().map(|s| s.1), Some("work@host"));

    // Empty the URL: Clone does nothing.
    let painted = draw(&ctx, &mut dialog, vec![]);
    let url = at(&painted, "git@github.com:team/api.git");
    click_at(&ctx, &mut dialog, url.center());
    let all = egui::Modifiers::COMMAND | egui::Modifiers::CTRL;
    key(&ctx, &mut dialog, egui::Key::A, all);
    key(
        &ctx,
        &mut dialog,
        egui::Key::Backspace,
        egui::Modifiers::NONE,
    );
    draw(&ctx, &mut dialog, vec![]);
    assert_eq!(dialog.test_ssh().map(|s| s.2), Some(""));
    let painted = draw(&ctx, &mut dialog, vec![]);
    let clone_button = at(&painted, "Clone");
    click_at(&ctx, &mut dialog, clone_button.center());
    draw(&ctx, &mut dialog, vec![]);
    assert_eq!(
        dialog.test_ssh().map(|s| s.0),
        Some(true),
        "still the SSH choice"
    );
    assert!(dialog.test_state().1.is_empty(), "no clone started");

    // A URL of its own and Clone: the key is looked up in this machine's
    // ~/.ssh (the test's HOME has none), so the clone fails.
    let painted = draw(&ctx, &mut dialog, vec![]);
    let field = at(&painted, "Repository URL");
    click_at(
        &ctx,
        &mut dialog,
        egui::pos2(field.left() + 40., field.bottom() + 14.),
    );
    draw(
        &ctx,
        &mut dialog,
        vec![egui::Event::Text("git@h.example:team/api.git".into())],
    );
    draw(&ctx, &mut dialog, vec![]);
    assert_eq!(
        dialog.test_ssh().map(|s| s.2),
        Some("git@h.example:team/api.git")
    );
    let painted = draw(&ctx, &mut dialog, vec![]);
    let clone_button = at(&painted, "Clone");
    click_at(&ctx, &mut dialog, clone_button.center());
    dialog.test_wait();
    let (_, steps, _, error) = dialog.test_state();
    assert_eq!(steps, ["Cloning failed"]);
    assert!(error.is_some_and(|e| !e.is_empty()));
    // Back: the SSH choice as it was left.
    draw(&ctx, &mut dialog, vec![]);
    let painted = draw(&ctx, &mut dialog, vec![]);
    let back = at(&painted, "Back");
    click_at(&ctx, &mut dialog, back.center());
    draw(&ctx, &mut dialog, vec![]);
    assert_eq!(
        dialog.test_ssh(),
        Some((true, "work@host", "git@h.example:team/api.git"))
    );
}

/// Bruno's "Switch anyway" on a remote branch: the local tracking branch
/// is made and the changes come along, nothing stashed.
#[test]
fn switch_anyway_to_a_remote_branch_tracks_it_and_keeps_changes() {
    let origin = fixture();
    let root = origin.path();
    fs::write(root.join("api/a.bru"), "a\n").unwrap();
    fs::write(root.join("api/b.bru"), "b\n").unwrap();
    record(root);
    git(root, &["switch", "-qc", "feature"]);
    fs::write(root.join("api/a.bru"), "a feature\n").unwrap();
    record(root);
    git(root, &["switch", "-q", "main"]);
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("copy");
    git(
        dir.path(),
        &[
            "clone",
            "-q",
            // Git for Windows checks out with CRLF (core.autocrlf=true in
            // its system config): the copy's files would then differ from
            // what was committed, and the switch would refuse them.
            "-c",
            "core.autocrlf=false",
            root.to_str().unwrap(),
            copy.to_str().unwrap(),
        ],
    );
    for (k, v) in [
        ("user.name", "Fixture"),
        ("user.email", "fixture@example.invalid"),
        ("core.autocrlf", "false"),
    ] {
        git(&copy, &["config", "--local", k, v]);
    }
    fs::write(copy.join("api/b.bru"), "b local\n").unwrap();
    let repo = Repo::open(&copy).unwrap();
    let status = Arc::new(repo.status().unwrap());
    assert!(status.has_tracked_changes());
    let track = Action::Track {
        remote: "origin/feature".into(),
        local: "feature".into(),
    };
    let anyway = Action::SwitchAnyway(Box::new(track));
    assert!(repo.change(&status, &anyway).is_ok());
    assert_eq!(git(&copy, &["branch", "--show-current"]).trim(), "feature");
    assert_eq!(
        git(&copy, &["rev-parse", "--abbrev-ref", "feature@{upstream}"]).trim(),
        "origin/feature"
    );
    assert_eq!(
        fs::read_to_string(copy.join("api/b.bru")).unwrap(),
        "b local\n"
    );
    assert_eq!(
        fs::read_to_string(copy.join("api/a.bru")).unwrap(),
        "a feature\n"
    );
    assert!(repo.status().unwrap().stashes.is_empty());
}
