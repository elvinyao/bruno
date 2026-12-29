//! Git access tokens (D43) through the real frame: the token goes to the
//! Git credential helper of an isolated Git config, and nowhere else.
use super::smoke_tests::{collection, Harness};
use super::*;
use std::{fs, process::Command};

const TOKEN: &str = "ghp_SmokeToken9876543210zyxwvu";

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

/// Every file under `dir` but `except` holding `needle`.
fn files_with(dir: &Path, needle: &str, except: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path != except
                && fs::read(&path)
                    .is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes()))
            {
                found.push(path);
            }
        }
    }
    found
}

#[test]
fn smoke_access_tokens_save_list_and_remove_through_the_credential_helper() -> Result<()> {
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
    // Git's config for the dialog: only this HOME, with credential-store
    // keeping its file here.
    let home = tempfile::tempdir()?;
    let store = home.path().join("credentials");
    fs::write(
        home.path().join(".gitconfig"),
        format!(
            "[credential]\n\thelper = store --file=\\\"{}\\\"\n",
            store.to_string_lossy().replace('\\', "/")
        ),
    )?;
    let prefs = dir.path().join("prefs").join("preferences.json");

    let mut h = Harness::new()?;
    h.app.prefs_file_for_test = Some(prefs.clone());
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root.clone());
    h.until("the collection to load", |h| {
        h.app.c.scan.is_none() && h.app.c.root.is_some()
    });
    h.app.show_git();
    h.app
        .c
        .git
        .as_mut()
        .unwrap()
        .isolate_credentials(home.path());
    h.click("•••");
    h.click("Access tokens…");
    h.wait_for("Access tokens");
    h.until("the helper's answer", |h| {
        h.shows("credential helper (store")
    });
    assert!(!h.shows("No Git credential helper"));

    h.click("github.com");
    h.type_text("Git.Example.com");
    h.click("your username");
    h.type_text("bob");
    let label = h.wait_for("Token");
    h.click_at(pos2(label.center().x, label.bottom() + 14.));
    h.type_text(TOKEN);
    assert!(!h.shows(TOKEN), "the token field is masked");
    h.click("Save token");
    h.wait_for("Saved the token for git.example.com");
    h.until("the token's row", |h| h.shows("bob"));
    assert!(h.shows("git.example.com"));
    // The fields are cleared, as Bruno clears them.
    assert!(h.shows("your username"));

    crate::workspace::Preferences::flush();
    let kept = fs::read_to_string(&store)?;
    assert!(kept.contains(&format!("https://bob:{TOKEN}@git.example.com")));
    let saved = fs::read_to_string(&prefs)?;
    assert!(
        saved.contains("\"gitTokenHosts\":[\"git.example.com\"]"),
        "{saved}"
    );
    assert!(!serde_json::to_string(&h.app.prefs)?.contains(TOKEN));
    for place in [dir.path(), home.path()] {
        assert_eq!(files_with(place, TOKEN, &store), Vec::<PathBuf>::new());
    }
    if let Some(process_home) = std::env::var_os("HOME").map(PathBuf::from) {
        if process_home.starts_with(std::env::temp_dir()) {
            assert_eq!(
                files_with(&process_home, TOKEN, &store),
                Vec::<PathBuf>::new()
            );
        }
    }

    // The bin right of the user name removes it.
    let user = h.wait_for("bob");
    let bin = pos2(user.right() + 8. + 11., user.center().y);
    h.hover(bin);
    h.frames(2);
    h.wait_for("Remove the token for git.example.com");
    h.click_at(bin);
    h.until("the row to go", |h| {
        !h.shows("bob") && h.app.c.git.as_ref().is_some_and(|g| !g.busy())
    });
    h.frames(3);
    assert!(!h.shows("bob"));
    crate::workspace::Preferences::flush();
    assert!(!fs::read_to_string(&store)?.contains(TOKEN));
    assert!(!fs::read_to_string(&prefs)?.contains("git.example.com"));
    Ok(())
}
