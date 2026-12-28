//! B21: Bruno's "Switch anyway", the stash named after a stopped
//! stash-and-switch, and the stash hint for a subfolder collection.
use std::{fs, path::Path, sync::Arc};

use super::{fixture, git, record, Action, GitPanel, Repo};
use crate::{
    git::STASH_KEPT,
    ui::{stash_scope_hint, stash_switch_confirm},
    Report,
};

fn switch(name: &str) -> Action {
    Action::Switch {
        name: name.into(),
        create: false,
    }
}

/// `main` with api/a.bru and api/b.bru; `feature` changes only a.bru.
fn two_branches() -> tempfile::TempDir {
    let dir = fixture();
    let root = dir.path();
    fs::write(root.join("api/a.bru"), "a main\n").unwrap();
    fs::write(root.join("api/b.bru"), "b\n").unwrap();
    record(root);
    git(root, &["switch", "-qc", "feature"]);
    fs::write(root.join("api/a.bru"), "a feature\n").unwrap();
    record(root);
    git(root, &["switch", "-q", "main"]);
    dir
}

fn drain(panel: &mut GitPanel) {
    let start = std::time::Instant::now();
    while panel.job.is_some() {
        panel.poll();
        assert!(start.elapsed() < crate::tests::scaled(std::time::Duration::from_secs(20)));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn branch(root: &Path) -> String {
    git(root, &["branch", "--show-current"]).trim().to_owned()
}

#[test]
fn switch_anyway_carries_changes_over_or_stops_when_they_clash() {
    let dir = two_branches();
    let root = dir.path();
    let repo = Repo::open(root).unwrap();
    fs::write(root.join("api/b.bru"), "b local\n").unwrap();
    let before = repo.status().unwrap();
    // A plain switch still needs a clean repository.
    assert!(repo.change(&before, &switch("feature")).is_err());
    let anyway = Action::SwitchAnyway(Box::new(switch("feature")));
    assert!(anyway.writes_worktree());
    assert_eq!(repo.change(&before, &anyway), Ok("Branch switched"));
    assert_eq!(branch(root), "feature");
    assert_eq!(
        fs::read_to_string(root.join("api/b.bru")).unwrap(),
        "b local\n"
    );
    assert!(repo.status().unwrap().stashes.is_empty());

    // A change to a file that differs on the target: Git refuses and
    // nothing is lost or stashed.
    fs::write(root.join("api/a.bru"), "a local\n").unwrap();
    let s = repo.status().unwrap();
    let back = Action::SwitchAnyway(Box::new(switch("main")));
    assert!(repo.change(&s, &back).is_err());
    assert_eq!(branch(root), "feature");
    assert_eq!(
        fs::read_to_string(root.join("api/a.bru")).unwrap(),
        "a local\n"
    );
    assert!(repo.status().unwrap().stashes.is_empty());

    // A status read before an edit is stale for the switch.
    fs::write(root.join("api/c.bru"), "new\n").unwrap();
    assert!(repo.change(&s, &back).is_err());
}

#[test]
fn stash_prompt_is_bruno_text_and_untracked_files_alone_switch_directly() {
    let dir = two_branches();
    let root = dir.path();
    let repo = Repo::open(root).unwrap();
    fs::write(root.join("api/new.bru"), "untracked\n").unwrap();
    let s = repo.status().unwrap();
    assert!(!s.has_tracked_changes());
    fs::write(root.join("api/b.bru"), "b local\n").unwrap();
    let s = Arc::new(repo.status().unwrap());
    assert!(s.has_tracked_changes());
    let confirm = stash_switch_confirm(
        Action::Track {
            remote: "origin/feature".into(),
            local: "feature".into(),
        },
        s,
    );
    assert_eq!(
        confirm.title.as_deref(),
        Some("You have uncommitted changes")
    );
    assert_eq!(confirm.message, "Stash them first so they can be popped back later? Switching anyway carries them over, or fails if they clash with origin/feature.");
    assert_eq!(confirm.label, "Stash and switch");
    assert_eq!(confirm.alternative, Some("Switch anyway"));
    assert!(matches!(confirm.action, Action::StashAndSwitch(_)));
}

/// The panel's confirmation, drawn and answered through egui frames.
fn frame(
    ctx: &egui::Context,
    panel: &mut GitPanel,
    events: Vec<egui::Event>,
) -> Vec<(String, egui::Rect)> {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1000., 700.),
        )),
        events,
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| panel.show(ui));
    });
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

fn click(ctx: &egui::Context, panel: &mut GitPanel, text: &str) {
    let painted = frame(ctx, panel, vec![]);
    let at = painted
        .iter()
        .find(|(t, _)| t == text)
        .unwrap_or_else(|| panic!("{text:?} not painted: {painted:?}"))
        .1
        .center();
    let press = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(ctx, panel, vec![egui::Event::PointerMoved(at)]);
    frame(ctx, panel, vec![press(true)]);
    frame(ctx, panel, vec![press(false)]);
}

/// Bruno's requestSwitch: with only untracked files the switch runs at
/// once, unasked; a tracked change brings up the stash question.
#[test]
fn panel_switch_with_only_untracked_files_asks_nothing() {
    let dir = two_branches();
    let root = dir.path();
    fs::write(root.join("api/new.bru"), "untracked\n").unwrap();
    let ctx = egui::Context::default();
    let mut panel = GitPanel::new(root.to_path_buf());
    drain(&mut panel);
    let mut asked = None;
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            asked = panel.dialogs(ui, Some(switch("feature")));
        });
    });
    assert!(panel.confirm.is_none());
    match asked {
        Some(Action::SwitchAnyway(target)) => assert!(matches!(
            *target,
            Action::Switch { ref name, create: false } if name == "feature"
        )),
        other => panic!("not switched at once: {other:?}"),
    }
    fs::write(root.join("api/b.bru"), "b local\n").unwrap();
    let mut panel = GitPanel::new(root.to_path_buf());
    drain(&mut panel);
    let mut asked = None;
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            asked = panel.dialogs(ui, Some(switch("feature")));
        });
    });
    assert!(asked.is_none());
    assert_eq!(
        panel.confirm.as_ref().and_then(|c| c.title.as_deref()),
        Some("You have uncommitted changes")
    );
}

#[test]
fn panel_switch_anyway_button_switches_without_a_stash() {
    let dir = two_branches();
    let root = dir.path();
    fs::write(root.join("api/b.bru"), "b local\n").unwrap();
    let ctx = egui::Context::default();
    let mut panel = GitPanel::new(root.to_path_buf());
    drain(&mut panel);
    let status = panel.status.clone().unwrap();
    panel.confirm = Some(stash_switch_confirm(switch("feature"), status));
    // A new modal is sized on its first frame and painted from the next.
    frame(&ctx, &mut panel, vec![]);
    let painted = frame(&ctx, &mut panel, vec![]);
    let texts: Vec<_> = painted.iter().map(|(t, _)| t.as_str()).collect();
    for text in [
        "You have uncommitted changes",
        "Switch anyway",
        "Cancel",
        "Stash and switch",
    ] {
        assert!(texts.contains(&text), "{text} missing: {texts:?}");
    }
    // Bruno's footerLeft: "Switch anyway" sits left of Cancel.
    let x = |t: &str| painted.iter().find(|(p, _)| p == t).unwrap().1.left();
    assert!(x("Switch anyway") < x("Cancel") && x("Cancel") < x("Stash and switch"));
    click(&ctx, &mut panel, "Switch anyway");
    drain(&mut panel);
    frame(&ctx, &mut panel, vec![]);
    assert!(panel.confirm.is_none());
    assert_eq!(branch(root), "feature");
    assert_eq!(
        fs::read_to_string(root.join("api/b.bru")).unwrap(),
        "b local\n"
    );
    assert!(panel.status.as_ref().unwrap().stashes.is_empty());
}

#[test]
fn stopped_stash_and_switch_names_the_stash_in_the_notice() {
    let dir = fixture();
    let root = dir.path();
    fs::write(root.join(".gitignore"), "api/secret.bru\n").unwrap();
    fs::write(root.join("api/a.bru"), "a\n").unwrap();
    record(root);
    git(root, &["switch", "-qc", "feature"]);
    fs::write(root.join("api/secret.bru"), "tracked here\n").unwrap();
    git(root, &["add", "-f", "api/secret.bru"]);
    git(root, &["commit", "-qm", "secret"]);
    git(root, &["switch", "-q", "main"]);
    // An ignored file the switch would overwrite: the stash leaves it, and
    // Bruno's --no-overwrite-ignore switch then stops.
    fs::write(root.join("api/secret.bru"), "mine\n").unwrap();
    fs::write(root.join("api/a.bru"), "a local\n").unwrap();
    let repo = Repo::open(root).unwrap();
    let s = Arc::new(repo.status().unwrap());
    let report = Report::work(
        root,
        Action::StashAndSwitch(Box::new(switch("feature"))),
        Some(s),
        None,
    );
    assert_eq!(report.notice, Some(Err(STASH_KEPT)));
    assert_eq!(
        report.stash_kept.as_deref(),
        Some("Your changes are saved in the stash \"Before switching to feature\". Pop it to get them back.")
    );
    assert_eq!(branch(root), "main");
    assert_eq!(
        fs::read_to_string(root.join("api/secret.bru")).unwrap(),
        "mine\n"
    );
    let stashes = repo.status().unwrap().stashes;
    assert_eq!(stashes.len(), 1);
    assert!(stashes[0].subject.contains("Before switching to feature"));

    // The panel's footer shows that text.
    let ctx = egui::Context::default();
    let mut panel = GitPanel::new(root.to_path_buf());
    drain(&mut panel);
    fs::write(root.join("api/a.bru"), "a again\n").unwrap();
    panel.refresh();
    drain(&mut panel);
    panel.start(Action::StashAndSwitch(Box::new(switch("feature"))));
    drain(&mut panel);
    let painted = frame(&ctx, &mut panel, vec![]);
    assert!(
        painted
            .iter()
            .any(|(t, _)| t.contains("Pop it to get them back.")),
        "{painted:?}"
    );
}

#[test]
fn subfolder_collections_get_bruno_stash_hint() {
    let dir = fixture();
    let root = dir.path();
    fs::write(root.join("api/a.bru"), "a\n").unwrap();
    fs::write(root.join("top.txt"), "t\n").unwrap();
    record(root);
    let at_root = Repo::open(root).unwrap().status().unwrap();
    assert_eq!(stash_scope_hint(&at_root), None);
    let sub = Repo::open(&root.join("api")).unwrap();
    let s = sub.status().unwrap();
    assert_eq!(
        stash_scope_hint(&s),
        Some("Stash saves this folder. Apply and Pop affect the whole repository.")
    );
    fs::write(root.join("top.txt"), "changed\n").unwrap();
    git(root, &["add", "top.txt"]);
    let s = sub.status().unwrap();
    assert_eq!(
        stash_scope_hint(&s),
        Some("Unstage changes outside this folder to stash here.")
    );
}

mod ssh_fallback {
    use super::*;
    use crate::{
        git::clone::{
            self, missing_credentials_reason, ssh_command_for_key, ssh_keys, ssh_offer, to_ssh_url,
        },
        ui::CloneDialog,
    };

    const GIT_ERROR: &str =
        "fatal: could not read Username for 'https://github.com': terminal prompts disabled\n";

    fn keys_dir(dir: &Path) -> std::path::PathBuf {
        let ssh = dir.join(".ssh");
        fs::create_dir_all(&ssh).unwrap();
        for name in [
            "id_ed25519",
            "id_ed25519.pub",
            "work@host",
            "work@host.pub",
            "lonely.pub",
            "bad name",
            "bad name.pub",
            "config",
            "known_hosts",
        ] {
            fs::write(ssh.join(name), "k").unwrap();
        }
        fs::create_dir(ssh.join("dir.pub")).unwrap();
        ssh
    }

    #[test]
    fn helpers_follow_bruno() {
        assert_eq!(
            to_ssh_url("https://github.com/team/api").as_deref(),
            Some("git@github.com:team/api.git")
        );
        assert_eq!(
            to_ssh_url(" HTTPS://GitHub.com:8443/team/api.git/?x=1 ").as_deref(),
            Some("git@github.com:team/api.git")
        );
        assert_eq!(to_ssh_url("https://github.com/"), None);
        assert_eq!(to_ssh_url("git@github.com:team/api.git"), None);
        assert_eq!(to_ssh_url("ssh://git@github.com/team/api.git"), None);
        assert_eq!(
            missing_credentials_reason(GIT_ERROR).as_deref(),
            Some("terminal prompts disabled")
        );
        assert_eq!(
            missing_credentials_reason(
                "fatal: Could not read Password for 'https://x@h': No such device or address"
            )
            .as_deref(),
            Some("No such device or address")
        );
        assert_eq!(
            missing_credentials_reason("fatal: repository not found"),
            None
        );

        let dir = tempfile::tempdir().unwrap();
        let ssh = keys_dir(dir.path());
        assert_eq!(ssh_keys(&ssh), ["id_ed25519", "work@host"]);
        assert!(ssh_keys(&dir.path().join("missing")).is_empty());
        let command = ssh_command_for_key(&ssh, "work@host").unwrap();
        assert!(
            command.starts_with("ssh -i '")
                && command.ends_with("/work@host' -o IdentitiesOnly=yes"),
            "{command}"
        );
        assert!(ssh_command_for_key(&ssh, "lonely")
            .unwrap_err()
            .contains("SSH key \"lonely\" was not found in"));

        let offer = ssh_offer("https://github.com/team/api", GIT_ERROR, Some(&ssh)).unwrap();
        assert_eq!(offer.reason, "terminal prompts disabled");
        assert_eq!(offer.url, "git@github.com:team/api.git");
        assert_eq!(offer.keys, ["id_ed25519", "work@host"]);
        // No keys, another error or an SSH address: no offer.
        assert!(ssh_offer(
            "https://github.com/team/api",
            GIT_ERROR,
            Some(&dir.path().join("none"))
        )
        .is_none());
        assert!(ssh_offer(
            "https://github.com/team/api",
            "fatal: not found",
            Some(&ssh)
        )
        .is_none());
        assert!(ssh_offer("git@github.com:team/api.git", GIT_ERROR, Some(&ssh)).is_none());
    }

    #[test]
    fn a_clone_with_a_key_keeps_its_ssh_command_in_the_clone() {
        let dir = tempfile::tempdir().unwrap();
        let ssh = keys_dir(dir.path());
        let origin = fixture();
        fs::write(origin.path().join("api/a.bru"), "a\n").unwrap();
        record(origin.path());
        let target = dir.path().join("copy");
        let url = origin.path().to_string_lossy().into_owned();
        clone::clone_with_key(
            &url,
            &target,
            "",
            Some((&ssh, "id_ed25519")),
            &Default::default(),
            &Default::default(),
            clone::STALL,
        )
        .unwrap();
        let config = git(&target, &["config", "--local", "--get", "core.sshCommand"]);
        assert!(
            config
                .trim()
                .ends_with("/id_ed25519' -o IdentitiesOnly=yes"),
            "{config}"
        );
        // A key not in ~/.ssh never reaches Git.
        let other = dir.path().join("other");
        let refused = clone::clone_with_key(
            &url,
            &other,
            "",
            Some((&ssh, "lonely")),
            &Default::default(),
            &Default::default(),
            clone::STALL,
        );
        assert!(refused.unwrap_err().contains("was not found"));
        assert!(!other.exists());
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

    fn click(
        ctx: &egui::Context,
        dialog: &mut CloneDialog,
        text: &str,
    ) -> Vec<(String, egui::Rect)> {
        draw(ctx, dialog, vec![]);
        let painted = draw(ctx, dialog, vec![]);
        let at = painted
            .iter()
            .find(|(t, _)| t == text)
            .unwrap_or_else(|| panic!("{text:?} not painted: {painted:?}"))
            .1
            .center();
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(ctx, dialog, vec![egui::Event::PointerMoved(at)]);
        draw(ctx, dialog, vec![press(true)]);
        draw(ctx, dialog, vec![press(false)]);
        draw(ctx, dialog, vec![])
    }

    #[test]
    fn dialog_offers_ssh_after_missing_https_credentials_and_back_returns_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let ssh = keys_dir(dir.path());
        let ctx = egui::Context::default();
        let mut dialog = CloneDialog::new(dir.path().to_string_lossy());
        dialog.test_set_url("https://github.com/team/api");
        dialog.test_failed("https://github.com/team/api", GIT_ERROR, Some(&ssh));
        assert_eq!(
            dialog.test_ssh(),
            Some((true, "id_ed25519", "git@github.com:team/api.git"))
        );
        draw(&ctx, &mut dialog, vec![]);
        let texts: Vec<_> = draw(&ctx, &mut dialog, vec![])
            .into_iter()
            .map(|(t, _)| t)
            .collect();
        for text in [
            "Use your SSH credentials instead?",
            "Show details",
            "SSH account",
            "2 keys found in ~/.ssh",
            "Repository URL",
            "Back",
            "Cancel",
            "Clone",
        ] {
            assert!(texts.iter().any(|t| t == text), "{text} missing: {texts:?}");
        }
        assert!(texts.iter().any(|t| t
            .contains("We ran into a terminal prompts disabled error while cloning over HTTPS")));
        let shown: Vec<_> = click(&ctx, &mut dialog, "Show details")
            .into_iter()
            .map(|(t, _)| t)
            .collect();
        assert!(shown.iter().any(|t| t == "Hide details"));
        assert!(shown.iter().any(|t| t.contains("could not read Username")));

        // An SSH clone that fails too shows the failure, and Back returns
        // to the SSH choice rather than the form.
        dialog.test_failed(
            "git@github.com:team/api.git",
            "fatal: Could not read from remote repository.",
            Some(&ssh),
        );
        let (_, steps, _, error) = dialog.test_state();
        assert_eq!(steps, ["Cloning failed"]);
        assert_eq!(error, Some("fatal: Could not read from remote repository."));
        click(&ctx, &mut dialog, "Back");
        assert_eq!(dialog.test_ssh().map(|s| s.0), Some(true));
        // Back from the SSH choice goes to the form.
        let form: Vec<_> = click(&ctx, &mut dialog, "Back")
            .into_iter()
            .map(|(t, _)| t)
            .collect();
        assert_eq!(dialog.test_ssh(), None);
        assert!(form.iter().any(|t| t == "Clone to location"), "{form:?}");
    }

    #[test]
    fn no_keys_shows_the_plain_failure() {
        let dir = tempfile::tempdir().unwrap();
        let mut dialog = CloneDialog::new(dir.path().to_string_lossy());
        dialog.test_failed(
            "https://github.com/team/api",
            GIT_ERROR,
            Some(&dir.path().join(".ssh")),
        );
        assert_eq!(dialog.test_ssh(), None);
        let (text, steps, _, error) = dialog.test_state();
        assert_eq!((text, steps), ("Close", vec!["Cloning failed"]));
        assert_eq!(error, Some(GIT_ERROR));
    }

    /// A clone made by the SSH fallback keeps its key in core.sshCommand;
    /// later fetch, pull and push still run without prompts (BatchMode,
    /// known hosts only, a connect timeout). A command the user wrote
    /// themselves is left to Git.
    #[test]
    fn later_network_commands_keep_the_no_prompt_options() {
        let dir = fixture();
        let api = dir.path().join("api");
        let repo = Repo::open(&api).unwrap();
        let ssh_env = |repo: &Repo| {
            let mut cmd = std::process::Command::new("git");
            repo.test_ssh(&mut cmd);
            cmd.get_envs()
                .find(|(key, _)| *key == "GIT_SSH_COMMAND")
                .and_then(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()))
        };
        let keys = tempfile::tempdir().unwrap();
        let ssh = keys_dir(keys.path());
        let command = ssh_command_for_key(&ssh, "work@host").unwrap();
        assert!(clone::is_key_command(&command));
        git(dir.path(), &["config", "core.sshCommand", &command]);
        let used = ssh_env(&repo).expect("the key command with the app's options");
        assert!(used.starts_with(&command), "{used}");
        for option in [
            "BatchMode=yes",
            "StrictHostKeyChecking=yes",
            "ConnectTimeout=30",
        ] {
            assert!(used.contains(option), "{used}");
        }
        // A key path with a quote is still one of ours.
        assert!(clone::is_key_command(
            "ssh -i '/home/o'\\''neil/.ssh/id' -o IdentitiesOnly=yes"
        ));
        for own in [
            "ssh -i ~/.ssh/work",
            "ssh -i '/k' -o IdentitiesOnly=yes -o ProxyCommand=x",
            "ssh -i '/k'x' -o IdentitiesOnly=yes",
        ] {
            assert!(!clone::is_key_command(own), "{own}");
            git(dir.path(), &["config", "core.sshCommand", own]);
            assert_eq!(ssh_env(&repo), None, "{own}");
        }
    }
}
