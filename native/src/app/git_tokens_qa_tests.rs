//! Tokens QA (D43) through the real frame: the Access tokens dialog's
//! labels, order and enablement against GitPanel/CredentialsModal, and a
//! helper that never answers. Git sees only an isolated HOME and config.
use super::smoke_tests::{collection, Harness};
use super::*;
use std::{fs, process::Command};

const TOKEN: &str = "ghp_QaPaintToken_13579bdf";

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

/// A collection in a Git repository with an https origin, and a HOME
/// whose Git config is `config`.
fn setup(config: &str) -> Result<(tempfile::TempDir, PathBuf, tempfile::TempDir)> {
    let dir = tempfile::tempdir()?;
    let (root, _) = collection(dir.path(), "http://127.0.0.1:9/")?;
    git(&root, &["init", "-q", "-b", "main"]);
    git(
        &root,
        &[
            "remote",
            "add",
            "origin",
            "https://git.example.com/team/api.git",
        ],
    );
    let home = tempfile::tempdir()?;
    fs::write(home.path().join(".gitconfig"), config)?;
    Ok((dir, root, home))
}

fn open_dialog(h: &mut Harness, root: &Path, home: &Path, prefs: PathBuf) {
    h.app.prefs_file_for_test = Some(prefs);
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root.to_owned());
    h.until("the collection to load", |h| {
        h.app.c.scan.is_none() && h.app.c.root.is_some()
    });
    h.app.show_git();
    h.app.c.git.as_mut().unwrap().isolate_credentials(home);
    h.click("•••");
    h.click("Access tokens…");
    h.wait_for("Access tokens");
}

fn store_config(file: &Path) -> String {
    format!(
        "[credential]\n\thelper = store --file=\\\"{}\\\"\n",
        file.to_string_lossy().replace('\\', "/")
    )
}

/// The field under the label `label`.
fn field_below(h: &mut Harness, label: &str) -> egui::Pos2 {
    let at = h.wait_for(label);
    pos2(at.center().x, at.bottom() + 14.)
}

#[test]
fn qa_tokens_dialog_labels_order_and_enablement_follow_js() -> Result<()> {
    let home_store = tempfile::tempdir()?;
    let store = home_store.path().join("credentials");
    fs::write(&store, format!("https://alice:{TOKEN}@git.example.com\n"))?;
    let (dir, root, home) = setup(&store_config(&store))?;
    let mut h = Harness::new()?;
    open_dialog(&mut h, &root, home.path(), dir.path().join("prefs.json"));
    h.until("the row", |h| h.find("alice").is_some());

    // Title, description, row, the three fields, then Save token: top
    // to bottom, as in CredentialsModal.
    let title = h.wait_for("Access tokens");
    let description = h
        .painted
        .iter()
        .find(|(t, _)| t.starts_with("A token is used for HTTPS remotes on its host"))
        .map(|(t, r)| (t.clone(), *r))
        .expect("description");
    assert!(
        description
            .0
            .ends_with("is never written to the collection or to Git config."),
        "{}",
        description.0
    );
    let row_host = h.wait_for("git.example.com");
    let row_user = h.wait_for("alice");
    let host = h.wait_for("Host");
    let user = h.wait_for("Username");
    let token = h.wait_for("Token");
    let save = h.wait_for("Save token");
    assert!(title.top() < description.1.top());
    assert!(description.1.bottom() <= row_host.top() + 1.);
    assert!(row_host.bottom() <= host.top() + 1.);
    assert!(host.bottom() <= save.top());
    // Host, Username, Token side by side; placeholders as in JS.
    assert!((host.top() - user.top()).abs() < 2. && (user.top() - token.top()).abs() < 2.);
    assert!(host.left() < user.left() && user.left() < token.left());
    let host_hint = h.wait_for("github.com");
    let user_hint = h.wait_for("your username");
    assert!(host_hint.top() > host.bottom() && user_hint.top() > user.bottom());
    // The row: host, then the user name, then the bin.
    assert!(row_host.left() < row_user.left());
    assert!((row_host.center().y - row_user.center().y).abs() < 3.);
    // Save token sits on the right.
    assert!(save.left() > token.left());
    assert!(h.find("Remove the token for git.example.com").is_none());

    // Save token stays disabled until all three fields hold more than
    // spaces: a click does nothing.
    let at = field_below(&mut h, "Host");
    h.click_at(at);
    h.type_text("qa.example");
    let at = field_below(&mut h, "Username");
    h.click_at(at);
    h.type_text("bob");
    let at = field_below(&mut h, "Token");
    h.click_at(at);
    h.type_text("   ");
    h.click("Save token");
    h.frames(3);
    assert!(!h.shows("Asking your Git credential helper"));
    assert!(!h.shows("Saved the token"));
    assert!(!h.shows("Token is required"));

    // A value Bruno refuses: the error shows and the fields stay, as JS
    // keeps them.
    let at = field_below(&mut h, "Host");
    h.click_at(at);
    h.key(egui::Key::A, super::smoke_tests::primary());
    h.type_text("https://qa.example");
    let at = field_below(&mut h, "Token");
    h.click_at(at);
    h.type_text(TOKEN);
    h.click("Save token");
    h.wait_for("Host must look like github.com or git.example.com:8443");
    h.frames(2);
    assert!(h.find("https://qa.example").is_some());
    assert!(h.find("bob").is_some());
    assert!(
        h.painted_texts().iter().all(|t| !t.contains(TOKEN)),
        "{:?}",
        h.painted_texts()
    );
    // The token went nowhere.
    assert!(!fs::read_to_string(&store)?.contains("qa.example"));
    assert!(h.app.toasts.texts().iter().all(|t| !t.contains(TOKEN)));
    Ok(())
}

/// A helper that never answers: the frame keeps painting while the list
/// is asked, the dialog closes with its × and the helper is stopped.
#[cfg(unix)]
#[test]
fn qa_tokens_dialog_closes_while_the_helper_hangs() -> Result<()> {
    use std::time::{Duration, Instant};
    let marks = tempfile::tempdir()?;
    let pid = marks.path().join("pid");
    let (dir, root, home) = setup(&format!(
        "[credential]\n\thelper = \"!f() {{ echo $$ > '{}'; sleep 60; }}; f\"\n",
        pid.to_string_lossy()
    ))?;
    let mut h = Harness::new()?;
    open_dialog(&mut h, &root, home.path(), dir.path().join("prefs.json"));
    h.wait_for("Asking your Git credential helper…");
    let start = Instant::now();
    while !pid.exists() {
        h.frames(1);
        assert!(start.elapsed() < Duration::from_secs(20));
    }
    std::thread::sleep(Duration::from_millis(50));
    let pid = fs::read_to_string(&pid)?.trim().to_owned();
    // Frames stay quick while the helper hangs.
    for _ in 0..10 {
        let start = Instant::now();
        h.frames(1);
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_millis(500)),
            "{:?}",
            start.elapsed()
        );
    }
    assert!(h.shows("Asking your Git credential helper…"));
    h.click("×");
    h.frames(2);
    assert!(h.find("Access tokens").is_none(), "the dialog closed");
    let alive = || {
        Command::new("kill")
            .args(["-0", &pid])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    let start = Instant::now();
    while alive() {
        assert!(
            start.elapsed() < crate::test_time::scaled(Duration::from_secs(5)),
            "the helper still runs"
        );
        h.frames(1);
    }
    Ok(())
}
