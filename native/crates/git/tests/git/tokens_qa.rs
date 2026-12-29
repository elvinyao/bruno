//! Tokens QA (D43): adversarial tests for the Git access-token support.
//! Every test gives Git a HOME and config of its own (HOME,
//! GIT_CONFIG_GLOBAL, GIT_CONFIG_NOSYSTEM): the user's Git config and
//! credential store are never read or written. Servers bind 127.0.0.1.
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use tempfile::TempDir;

use super::{fixture, git, record, scaled, GitPanel, Repo};
use crate::git::{
    clone::{clone_with_key, Cancel, Progress},
    credentials::{self, Entry, Env, Token},
    Action, TEST_ENV,
};

const TOKEN: &str = "ghp_QaToken_5f2e1c0b9a8d7e6f";
const OTHER: &str = "ghp_QaOther_0a1b2c3d4e5f6071";

/// A HOME with an empty Git config, and the Env pointing Git at it.
fn home() -> (TempDir, Env) {
    let home = tempfile::tempdir().unwrap();
    fs::write(home.path().join(".gitconfig"), "").unwrap();
    let env = Env::isolated(home.path());
    (home, env)
}

fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// `git config --file HOME/.gitconfig --add key value`.
fn add(home: &Path, key: &str, value: &str) {
    let status = Command::new("git")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["config", "--file"])
        .arg(home.join(".gitconfig"))
        .args(["--add", key, value])
        .status()
        .unwrap();
    assert!(status.success(), "{key}");
}

/// Git's credential-store with its file in `home`.
fn store(home: &Path) -> PathBuf {
    let file = home.join("store").join("credentials");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    add(
        home,
        "credential.helper",
        &format!("store --file=\"{}\"", slashes(&file)),
    );
    file
}

/// A helper that appends its argument and everything Git sends it to
/// `log`, and answers nothing.
fn logger(log: &Path) -> String {
    format!(
        "!f() {{ echo \"op=$1\" >> '{0}'; cat >> '{0}'; }}; f",
        slashes(log)
    )
}

fn files_with(dir: &Path, needle: &str, except: &[&Path]) -> Vec<PathBuf> {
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
            } else if !except.contains(&path.as_path())
                && fs::read(&path)
                    .is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes()))
            {
                found.push(path);
            }
        }
    }
    found
}

/// `git credential <op>` in `env` outside any repository, `input` on
/// stdin; its stdout (exit status ignored).
fn credential(env: &Env, op: &str, input: &str) -> String {
    let scratch = tempfile::tempdir().unwrap();
    let mut cmd = Command::new("git");
    env.apply(&mut cmd);
    let mut child = cmd
        .current_dir(scratch.path())
        .env("GIT_CEILING_DIRECTORIES", scratch.path().parent().unwrap())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .args(["credential", op])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    String::from_utf8_lossy(&child.wait_with_output().unwrap().stdout).into_owned()
}

/// The password the user's helpers hand out for `https://host` as `user`.
fn password(env: &Env, host: &str, user: &str) -> Option<String> {
    let out = credential(
        env,
        "fill",
        &format!("protocol=https\nhost={host}\nusername={user}\n\n"),
    );
    out.lines()
        .find_map(|l| l.strip_prefix("password="))
        .map(str::to_owned)
}

fn with_env<T>(env: &Env, f: impl FnOnce() -> T) -> T {
    TEST_ENV.with(|e| *e.borrow_mut() = env.clone());
    let out = f();
    TEST_ENV.with(|e| *e.borrow_mut() = Env::default());
    out
}

// ---------------------------------------------------------------------
// Fields
// ---------------------------------------------------------------------

/// Hosts, user names and tokens that would add or end a credential
/// protocol line are refused before Git or any helper runs.
#[test]
fn hostile_fields_are_refused_and_never_reach_a_helper() {
    let (home, env) = home();
    let log = home.path().join("helper.log");
    add(home.path(), "credential.helper", &logger(&log));
    let host_error = "Host must look like github.com or git.example.com:8443";
    for host in [
        "github.com\nhost=evil.example",
        "github.com\0",
        "git hub.com",
        "github.com=evil",
        "host=evil.example",
        "[::1]",
        "[::1]:8443",
        "::1",
        "github.com:443:1",
        "github.com:",
        "github.com:-1",
        "bücher.example",
        "github.com/",
        "bob@github.com",
        "http://github.com",
        "",
        "   ",
    ] {
        let mut token = TOKEN.to_owned();
        assert_eq!(
            credentials::approve(&env, host, "bob", &mut token),
            Err(host_error.to_owned()),
            "{host:?}"
        );
    }
    for (user, token) in [
        ("bob", "tok\nhost=evil.example"),
        ("bob", "tok\0rest"),
        ("bob", "tok\rrest"),
        ("bob", "a\n\nprotocol=http"),
        ("bob\nusername=eve", "tok"),
        ("bob\0", "tok"),
    ] {
        let mut secret = token.to_owned();
        let result = credentials::approve(&env, "github.com", user, &mut secret);
        assert!(result.is_err(), "{user:?} {token:?}");
        assert!(secret.is_empty());
    }
    // reject takes the listed host and user name; the same checks apply.
    for (host, user) in [
        ("github.com\nhost=x", "bob"),
        ("github.com", "bob\nusername=eve"),
        ("github.com", "bob\0"),
        ("[::1]", "bob"),
        ("a b", "bob"),
    ] {
        assert!(credentials::reject(&env, host, user).is_err(), "{host:?}");
    }
    // Listing quietly skips such hosts (they may come from a hand-edited
    // preferences file).
    let hosts: Vec<String> = ["x\ny", "a b", "[::1]", "x=y", "\0"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(credentials::list(&env, &hosts), Ok(vec![]));
    assert!(
        !log.exists(),
        "a helper was run: {}",
        fs::read_to_string(&log).unwrap_or_default()
    );
}

/// Odd but valid values are handed to the helper exactly as typed
/// (trimmed), and come back the same.
#[test]
fn odd_valid_fields_round_trip_through_the_helper() {
    let (home, env) = home();
    let file = store(home.path());
    let long_user = "u".repeat(3000);
    let long_host = format!("{}.example", "h".repeat(240));
    let cases: Vec<(&str, String, String, &str)> = vec![
        // (host typed, user, token, host kept)
        (
            "Git.Example.COM:8443",
            "bob".into(),
            TOKEN.into(),
            "git.example.com:8443",
        ),
        (
            "1.2.3.4:65535",
            "a=b".into(),
            "x=y=z".into(),
            "1.2.3.4:65535",
        ),
        (
            "spaces.example",
            "Bob Smith".into(),
            "tok with spaces".into(),
            "spaces.example",
        ),
        (
            "utf8.example",
            "José Ñúñez".into(),
            "tök€n✓".into(),
            "utf8.example",
        ),
        (
            "long.example",
            long_user.clone(),
            "t".repeat(8192),
            "long.example",
        ),
        (&long_host, "bob".into(), TOKEN.into(), &long_host),
        // The Kelvin sign lowercases to a plain k, in JS as in Rust.
        (
            "\u{212A}elvin.example",
            "bob".into(),
            TOKEN.into(),
            "kelvin.example",
        ),
        (
            "trailing-dot.example.",
            "bob".into(),
            TOKEN.into(),
            "trailing-dot.example.",
        ),
    ];
    for (typed, user, token, kept) in &cases {
        let mut secret = format!(" \t{token}\u{a0} ");
        let host = credentials::approve(&env, typed, &format!("  {user} "), &mut secret);
        assert_eq!(host.as_deref(), Ok(*kept), "{typed:?}");
        assert_eq!(
            password(&env, kept, user).as_deref(),
            Some(token.as_str()),
            "{typed:?}"
        );
    }
    let hosts: Vec<String> = cases.iter().map(|c| c.3.to_owned()).collect();
    let listed = credentials::list(&env, &hosts).unwrap();
    assert_eq!(listed.len(), cases.len(), "{listed:?}");
    for (_, user, _, kept) in &cases {
        assert!(
            listed.contains(&Token {
                host: (*kept).into(),
                username: user.clone()
            }),
            "{kept}"
        );
    }
    // No token went anywhere but the store.
    assert_eq!(
        files_with(home.path(), TOKEN, &[&file]),
        Vec::<PathBuf>::new()
    );
}

/// JS trims with String.prototype.trim, which also strips U+FEFF (a byte
/// order mark that a paste can carry); Rust's trim keeps it, so the same
/// host is refused here.
#[test]
fn a_byte_order_mark_is_trimmed_as_js_trims_it() {
    assert_eq!(
        credentials::normalize_host("\u{FEFF}github.com"),
        Ok("github.com".into())
    );
}

/// A token longer than the most Bruno reads back from the helper is kept
/// by the helper, yet the save reports that it was not kept, and the
/// host is not remembered: an orphan token the dialog never lists.
#[test]
fn a_very_long_token_is_either_saved_or_left_out_of_the_helper() {
    let (home, env) = home();
    store(home.path());
    let long = "t".repeat(70 * 1024);
    let mut secret = long.clone();
    let saved = credentials::approve(&env, "big.example", "bob", &mut secret);
    let kept = password(&env, "big.example", "bob");
    assert!(
        saved.is_ok() || kept.is_none(),
        "save said {saved:?} while the helper keeps {} bytes",
        kept.map_or(0, |k| k.len())
    );
}

// ---------------------------------------------------------------------
// Helper answers
// ---------------------------------------------------------------------

/// A helper that prints junk lines, extra keys, CRLF line ends or another
/// host's credential: the list shows only the host Bruno asked about,
/// with the helper's user name, and never fails as a whole for junk.
#[test]
fn odd_helper_answers_are_read_safely() {
    let (home, env) = home();
    // Answers per host: `get` only.
    let script = home.path().join("helper.sh");
    fs::write(
        &script,
        "#!/bin/sh\n\
         [ \"$1\" = get ] || exit 0\n\
         host=$(sed -n 's/^host=//p')\n\
         case \"$host\" in\n\
         crlf.example) printf 'username=carol\\r\\npassword=tok\\r\\n' ;;\n\
         extra.example) printf 'capability[]=authtype\\nusername=dave\\npassword=tok\\npassword_expiry_utc=4102444800\\noauth_refresh_token=r\\nquit=0\\n' ;;\n\
         other.example) printf 'protocol=https\\nhost=evil.example\\nusername=eve\\npassword=tok\\n' ;;\n\
         nouser.example) printf 'password=tok\\n' ;;\n\
         nopass.example) printf 'username=frank\\n' ;;\n\
         emptypass.example) printf 'username=gina\\npassword=\\n' ;;\n\
         big.example) head -c 200000 /dev/zero | tr '\\0' 'a'; printf '\\nusername=hal\\npassword=tok\\n' ;;\n\
         esac\n",
    )
    .unwrap();
    add(
        home.path(),
        "credential.helper",
        &format!("!sh '{}'", slashes(&script)),
    );
    let hosts: Vec<String> = [
        "crlf.example",
        "extra.example",
        "other.example",
        "nouser.example",
        "nopass.example",
        "emptypass.example",
        "big.example",
        "none.example",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let listed = credentials::list(&env, &hosts).unwrap();
    let row = |host: &str, user: &str| Token {
        host: host.into(),
        username: user.into(),
    };
    assert!(listed.contains(&row("crlf.example", "carol")), "{listed:?}");
    assert!(listed.contains(&row("extra.example", "dave")), "{listed:?}");
    // Git lets a helper change the host; the row keeps the host asked.
    assert!(listed.contains(&row("other.example", "eve")), "{listed:?}");
    assert!(listed.iter().all(|t| t.host != "evil.example"));
    for host in [
        "nouser.example",
        "nopass.example",
        "emptypass.example",
        "none.example",
    ] {
        assert!(listed.iter().all(|t| t.host != host), "{host}: {listed:?}");
    }
    assert!(listed.iter().all(|t| !t.username.contains('\r')));
}

/// One host whose helper answer isn't UTF-8 makes the whole list fail
/// ("Could not read access tokens"), hiding the other hosts' tokens.
#[test]
fn one_unreadable_answer_does_not_hide_the_other_hosts() {
    let (home, env) = home();
    let file = store(home.path());
    fs::write(&file, format!("https://bob:{TOKEN}@good.example\n")).unwrap();
    let script = home.path().join("bad.sh");
    fs::write(
        &script,
        "#!/bin/sh\n[ \"$1\" = get ] || exit 0\nprintf 'username=\\377\\376\\npassword=x\\n'\n",
    )
    .unwrap();
    add(
        home.path(),
        "credential.https://bad.example.helper",
        &format!("!sh '{}'", slashes(&script)),
    );
    let listed = credentials::list(&env, &["bad.example".into(), "good.example".into()]);
    assert_eq!(
        listed.map(|rows| rows.into_iter().any(|t| t.host == "good.example")),
        Ok(true)
    );
}

// ---------------------------------------------------------------------
// Helper lists: Bruno's reading against what Git really runs
// ---------------------------------------------------------------------

/// Which helpers Git really runs for `git credential fill` on
/// `https://host`, in order, each helper logging its own name.
fn git_runs(env: &Env, log: &Path, host: &str) -> Vec<String> {
    let _ = fs::remove_file(log);
    credential(env, "fill", &format!("protocol=https\nhost={host}\n\n"));
    fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn helper_lists_match_what_git_runs() {
    let (home, env) = home();
    let log = home.path().join("ran.log");
    let named = |name: &str| format!("!f() {{ echo {name} >> '{}'; }}; f", slashes(&log));
    for (key, value) in [
        ("credential.helper", named("A")),
        ("credential.https://github.com.helper", named("B")),
        ("credential.https://*.example.com.helper", named("C")),
        ("credential.https://GitHub.com:443/.helper", named("D")),
        ("credential.https://git.example.com.helper", String::new()),
        ("credential.helper", named("E")),
        ("credential.github.com.helper", named("G")),
        ("credential.http://github.com.helper", named("H")),
        ("credential.https://git.example.com:8443.helper", named("I")),
        ("credential.https://other.org:443.helper", String::new()),
        ("credential.https://other.org.helper", named("J")),
        ("credential.https://github.com:8443.helper", named("K")),
    ] {
        add(home.path(), key, &value);
    }
    let entries: Vec<Entry> = credentials::user_entries(&env).unwrap();
    let name = |command: &str| {
        command
            .split("echo ")
            .nth(1)
            .and_then(|r| r.split(' ').next())
            .unwrap_or_default()
            .to_owned()
    };
    for host in [
        "github.com",
        "GitHub.com",
        "github.com:443",
        "git.example.com",
        "a.example.com",
        "a.b.example.com",
        "git.example.com:8443",
        "github.com:8443",
        "other.org",
        "unrelated.net",
    ] {
        let bruno: Vec<String> = credentials::helpers(&entries, Some(host))
            .iter()
            .filter(|h| h.sure)
            .map(|h| name(&h.command))
            .collect();
        assert_eq!(bruno, git_runs(&env, &log, host), "{host}");
    }
}

/// Plaintext warnings for the spellings of Git's store helper.
#[test]
fn store_helpers_are_told_apart() {
    for store in [
        "store",
        "  store  ",
        "'store' --file /tmp/x",
        "Store",
        "!git credential-store",
        "!git  credential-store --file=/x",
        "!exec git credential-store \"$@\"",
        "!f() { git credential-store \"$@\"; }; f",
        "!/usr/bin/git credential-store",
        "/usr/libexec/git-core/git-credential-store",
        "C:\\Git\\mingw64\\libexec\\git-core\\git-credential-store.exe",
        "\"/opt/my git/git-credential-store\"",
    ] {
        assert!(credentials::is_store(store), "{store:?}");
    }
    for other in [
        "cache",
        "cache --timeout=3600",
        "manager",
        "manager-core",
        "osxkeychain",
        "libsecret",
        "storex",
        "credential-store",
        "!echo store",
        "/usr/bin/git-credential-storage",
        "",
    ] {
        assert!(!credentials::is_store(other), "{other:?}");
    }
    // The name shown is never the whole command.
    assert_eq!(
        credentials::helper_name("!/usr/bin/git credential-store --file /home/me/.secret"),
        "git"
    );
    assert_eq!(credentials::helper_name("  "), "");
}

/// Git's own options between `git` and `credential-store` still run the
/// store helper, but no plaintext warning is shown.
#[test]
fn store_behind_git_options_is_still_the_store() {
    for store in [
        "!git -c core.quotepath=off credential-store --file /tmp/x",
        "!git --no-pager credential-store",
    ] {
        assert!(credentials::is_store(store), "{store:?}");
    }
}

/// The dialog's view: a store helper only after a reset is not warned
/// about; a store helper for one path of the host is.
#[test]
fn store_warning_follows_resets_and_path_entries() {
    let (home, _) = home();
    add(home.path(), "credential.helper", "store");
    add(home.path(), "credential.helper", "");
    add(home.path(), "credential.helper", "cache");
    add(
        home.path(),
        "credential.https://paths.example/team.helper",
        "store --file /tmp/x",
    );
    let dir = fixture();
    let mut panel = GitPanel::new(dir.path().to_owned());
    panel.isolate_credentials(home.path());
    drain(&mut panel);
    let status = panel.status.clone().unwrap();
    panel.open_tokens(&status);
    drain(&mut panel);
    let tokens = panel.tokens.as_mut().unwrap();
    let view = tokens.view();
    assert_eq!(view.name.as_deref(), Some("cache"));
    assert!(view.warnings.is_empty(), "{:?}", view.warnings);
    tokens.set_host("paths.example");
    let view = tokens.view();
    assert_eq!(view.name.as_deref(), Some("cache"));
    assert_eq!(view.warnings, vec![credentials::STORE_WARNING]);
}

// ---------------------------------------------------------------------
// Remove and list
// ---------------------------------------------------------------------

/// Remove asks the helper to forget exactly the listed host and user
/// name: other users, ports, plain http and other hosts stay, byte for
/// byte.
#[test]
fn remove_forgets_only_the_matching_entry() {
    let (home, env) = home();
    let file = store(home.path());
    let keep = [
        format!("https://alice:{OTHER}@github.com"),
        format!("https://bob:{OTHER}@github.com:8443"),
        format!("http://bob:{OTHER}@github.com"),
        format!("https://bob:{OTHER}@gitlab.com"),
        format!("https://bob:{OTHER}@GitHub.com"),
    ];
    let mut text = String::new();
    text.push_str(&keep[0]);
    text.push('\n');
    text.push_str(&format!("https://bob:{TOKEN}@github.com\n"));
    for line in &keep[1..] {
        text.push_str(line);
        text.push('\n');
    }
    fs::write(&file, &text).unwrap();
    credentials::reject(&env, "github.com", "bob").unwrap();
    let left = fs::read_to_string(&file).unwrap();
    assert!(!left.contains(TOKEN), "{left}");
    let mut lines: Vec<_> = left.lines().map(str::to_owned).collect();
    lines.sort();
    let mut want = keep.to_vec();
    want.sort();
    assert_eq!(lines, want);
    // The host now lists alice's token, as the helper answers first.
    assert_eq!(
        credentials::list(&env, &["github.com".into()]),
        Ok(vec![Token {
            host: "github.com".into(),
            username: "alice".into()
        }])
    );
}

/// Removing a token the helper doesn't have is reported as done (the
/// helper holds none) and changes nothing.
#[test]
fn removing_a_missing_token_changes_nothing() {
    let (home, env) = home();
    let file = store(home.path());
    let line = format!("https://alice:{OTHER}@github.com\n");
    fs::write(&file, &line).unwrap();
    assert_eq!(credentials::reject(&env, "github.com", "bob"), Ok(()));
    assert_eq!(fs::read_to_string(&file).unwrap(), line);
}

/// Many hosts are listed within the one deadline, sorted, and none twice.
#[test]
fn many_hosts_are_listed_within_one_deadline() {
    let (home, env) = home();
    let file = store(home.path());
    let mut text = String::new();
    let mut hosts = Vec::new();
    for i in 0..60 {
        let host = format!("h{i:03}.example");
        text.push_str(&format!("https://u{i}:{TOKEN}{i}@{host}\n"));
        hosts.push(host.clone());
        hosts.push(host);
    }
    hosts.reverse();
    hosts.push("missing.example".into());
    fs::write(&file, text).unwrap();
    let start = Instant::now();
    let listed = credentials::list(&env, &hosts).unwrap();
    assert!(
        start.elapsed() < scaled(Duration::from_secs(20)),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(listed.len(), 60);
    assert!(listed.windows(2).all(|w| w[0].host < w[1].host));
    assert_eq!(listed[7].username, "u7");
}

/// A helper slow on every call: the list stops at the one deadline with
/// "did not answer in time" and lists nothing partial.
#[test]
fn a_slow_helper_fails_the_list_at_one_deadline() {
    let (home, env) = home();
    add(
        home.path(),
        "credential.helper",
        "!f() { sleep 0.4; echo username=u; echo password=p; }; f",
    );
    let env = env.with_timeout(Duration::from_millis(1500));
    let hosts: Vec<String> = (0..12).map(|i| format!("s{i}.example")).collect();
    let start = Instant::now();
    assert_eq!(credentials::list(&env, &hosts), Err(credentials::TIMED_OUT));
    assert!(
        start.elapsed() < scaled(Duration::from_millis(3500)),
        "{:?}",
        start.elapsed()
    );
}

/// JS sorts the list with localeCompare: case-insensitive, and `:` before
/// `.`. Rust sorts by bytes.
#[test]
fn rows_sort_as_js_sorts_them() {
    let (home, env) = home();
    let file = store(home.path());
    fs::write(
        &file,
        format!(
            "https://a:{TOKEN}@a.example.org\nhttps://b:{TOKEN}@a.example:8443\nhttps://c:{TOKEN}@GitLab.example\nhttps://d:{TOKEN}@github.com\n"
        ),
    )
    .unwrap();
    let hosts: Vec<String> = [
        "a.example.org",
        "a.example:8443",
        "GitLab.example",
        "github.com",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let order: Vec<String> = credentials::list(&env, &hosts)
        .unwrap()
        .into_iter()
        .map(|t| t.host)
        .collect();
    // node: [...].sort((a, b) => a.localeCompare(b))
    assert_eq!(
        order,
        vec![
            "a.example:8443",
            "a.example.org",
            "github.com",
            "GitLab.example"
        ]
    );
}

// ---------------------------------------------------------------------
// Hanging helpers
// ---------------------------------------------------------------------

#[cfg(unix)]
fn alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

#[cfg(unix)]
fn wait_file(path: &Path) -> String {
    let start = Instant::now();
    loop {
        if let Ok(text) = fs::read_to_string(path) {
            if text.ends_with('\n') {
                return text;
            }
        }
        assert!(
            start.elapsed() < scaled(Duration::from_secs(10)),
            "{path:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A helper that hangs on store, with a background child holding its
/// pipes: the save stops at the deadline with "did not answer in time",
/// the helper and its child are gone, and the dialog stays responsive
/// and closable meanwhile; no toast and no host are recorded.
#[cfg(unix)]
#[test]
fn a_save_whose_helper_hangs_stops_and_kills_the_helpers_tree() {
    let (home, env) = home();
    let pids = home.path().join("pids");
    add(
        home.path(),
        "credential.helper",
        &format!(
            "!f() {{ sleep 120 & echo $! >> '{0}'; echo $$ >> '{0}'; wait; }}; f",
            slashes(&pids)
        ),
    );
    let env = env.with_timeout(Duration::from_millis(1500));
    let dir = fixture();
    let mut panel = GitPanel::new(dir.path().to_owned());
    panel.isolate_credentials(home.path());
    drain(&mut panel);
    let status = panel.status.clone().unwrap();
    panel.open_tokens(&status);
    // The listing asks nothing (no hosts); let it finish.
    drain(&mut panel);
    let mut tokens = panel.tokens.take().unwrap();
    tokens.start_save(&env, "hang.example", "bob", TOKEN);
    assert!(tokens.busy());
    panel.tokens = Some(tokens);
    let text = wait_file(&pids);
    // The dialog paints while the helper hangs, each frame quickly.
    let ctx = egui::Context::default();
    for _ in 0..5 {
        let start = Instant::now();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| panel.tokens_dialog(ui));
        });
        assert!(start.elapsed() < scaled(Duration::from_millis(250)));
    }
    assert!(panel.tokens.as_ref().is_some_and(|t| t.busy()));
    // Closable while it hangs.
    let tokens = panel.tokens.take().unwrap();
    panel.close_tokens(tokens);
    assert!(!panel.dialog_open());
    let start = Instant::now();
    while panel.poll_token_jobs() {
        assert!(start.elapsed() < scaled(Duration::from_secs(15)));
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(panel.take_toasts().is_empty());
    assert_eq!(panel.take_token_hosts(), None);
    for pid in text.split_whitespace() {
        let start = Instant::now();
        while alive(pid) {
            assert!(
                start.elapsed() < scaled(Duration::from_secs(5)),
                "helper process {pid} still runs"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// `fill` on a helper that hangs is stopped at the deadline, also when
/// the helper keeps a child alive that holds Git's pipe to it.
#[cfg(unix)]
#[test]
fn a_hanging_fill_is_stopped_with_its_children() {
    let (home, env) = home();
    let pids = home.path().join("pids");
    add(
        home.path(),
        "credential.helper",
        &format!(
            "!f() {{ (sleep 120; echo late) & echo $! >> '{0}'; exit 0; }}; f",
            slashes(&pids)
        ),
    );
    let env = env.with_timeout(Duration::from_millis(1200));
    let start = Instant::now();
    assert_eq!(
        credentials::fill(&env, "hang.example"),
        Err(credentials::TIMED_OUT)
    );
    assert!(start.elapsed() < scaled(Duration::from_secs(6)));
    for pid in wait_file(&pids).split_whitespace() {
        let start = Instant::now();
        while alive(pid) {
            assert!(start.elapsed() < scaled(Duration::from_secs(5)), "{pid}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

// ---------------------------------------------------------------------
// Network commands: repository-local helpers never get the token
// ---------------------------------------------------------------------

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A smart-HTTP Git server on 127.0.0.1 (git http-backend as CGI),
/// serving the bare repositories under `root`, wanting Basic `user` /
/// `token`. Records every Authorization header.
fn smart(root: PathBuf, user: &str, token: &str) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let expected = format!("Basic {}", base64(format!("{user}:{token}").as_bytes()));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let user = user.to_owned();
    let cgi_home = tempfile::tempdir().unwrap().keep();
    fs::write(cgi_home.join(".gitconfig"), "").unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = handle(&stream, &root, &expected, &user, &cgi_home, &log);
        }
    });
    (port, seen)
}

fn handle(
    stream: &std::net::TcpStream,
    root: &Path,
    expected: &str,
    user: &str,
    cgi_home: &Path,
    log: &Mutex<Vec<String>>,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut out = stream.try_clone()?;
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_owned();
    let target = parts.next().unwrap_or("/").to_owned();
    let mut headers = HashMap::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    let auth = headers.get("authorization").cloned().unwrap_or_default();
    log.lock().unwrap().push(auth.clone());
    if headers
        .get("expect")
        .is_some_and(|e| e.eq_ignore_ascii_case("100-continue"))
    {
        out.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
    }
    let mut body = Vec::new();
    if let Some(len) = headers.get("content-length") {
        let len: usize = len.parse().unwrap_or(0);
        body.resize(len, 0);
        reader.read_exact(&mut body)?;
    } else if headers
        .get("transfer-encoding")
        .is_some_and(|t| t.eq_ignore_ascii_case("chunked"))
    {
        loop {
            let mut size = String::new();
            reader.read_line(&mut size)?;
            let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
            if n == 0 {
                let mut end = String::new();
                reader.read_line(&mut end)?;
                break;
            }
            let start = body.len();
            body.resize(start + n, 0);
            reader.read_exact(&mut body[start..])?;
            let mut crlf = [0u8; 2];
            reader.read_exact(&mut crlf)?;
        }
    }
    if auth != expected {
        out.write_all(b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"git\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
        return Ok(());
    }
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let mut cgi = Command::new("git");
    cgi.arg("http-backend")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", cgi_home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", cgi_home.join(".gitconfig"))
        .env("GIT_PROJECT_ROOT", root)
        .env("GIT_HTTP_EXPORT_ALL", "1")
        .env("REMOTE_USER", user)
        .env("REMOTE_ADDR", "127.0.0.1")
        .env("REQUEST_METHOD", &method)
        .env("PATH_INFO", path)
        .env("QUERY_STRING", query)
        .env("CONTENT_LENGTH", body.len().to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(t) = headers.get("content-type") {
        cgi.env("CONTENT_TYPE", t);
    }
    if let Some(e) = headers.get("content-encoding") {
        cgi.env("HTTP_CONTENT_ENCODING", e);
    }
    if let Some(p) = headers.get("git-protocol") {
        cgi.env("GIT_PROTOCOL", p);
    }
    let mut child = cgi.spawn()?;
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&body);
    });
    let output = child.wait_with_output()?;
    let _ = writer.join();
    let raw = output.stdout;
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| (i, 4))
        .or_else(|| raw.windows(2).position(|w| w == b"\n\n").map(|i| (i, 2)));
    let (head, content) = match split {
        Some((i, n)) => (
            String::from_utf8_lossy(&raw[..i]).into_owned(),
            &raw[i + n..],
        ),
        None => (String::new(), &raw[..]),
    };
    let mut status = "200 OK".to_owned();
    let mut response = String::new();
    for header in head.lines() {
        if let Some(s) = header.strip_prefix("Status:") {
            status = s.trim().to_owned();
        } else if !header.trim().is_empty() {
            response.push_str(header.trim_end());
            response.push_str("\r\n");
        }
    }
    let mut reply = format!(
        "HTTP/1.1 {status}\r\n{response}Content-Length: {}\r\nConnection: close\r\n\r\n",
        content.len()
    )
    .into_bytes();
    reply.extend_from_slice(content);
    out.write_all(&reply)?;
    out.flush()
}

/// A bare `r.git` with one commit under a folder to serve, and its source.
fn bare() -> (TempDir, TempDir) {
    let source = fixture();
    fs::write(source.path().join("api/a.bru"), "a\n").unwrap();
    record(source.path());
    let served = tempfile::tempdir().unwrap();
    git(
        served.path(),
        &[
            "clone",
            "-q",
            "--bare",
            &source.path().to_string_lossy(),
            "r.git",
        ],
    );
    (served, source)
}

/// `git credential approve` for the plain-HTTP test server.
fn approve_http(env: &Env, port: u16, user: &str, token: &str) {
    credential(
        env,
        "approve",
        &format!("protocol=http\nhost=127.0.0.1:{port}\nusername={user}\npassword={token}\n\n"),
    );
    assert!(credential(
        env,
        "fill",
        &format!("protocol=http\nhost=127.0.0.1:{port}\nusername={user}\n\n")
    )
    .contains(token));
}

/// Every way a repository's own config can name a helper: directly, for
/// the URL, through include.path, through includeIf gitdir and onbranch.
/// Each writes what Git hands it to `leak`.
fn leaky(root: &Path, port: u16, leak: &Path) {
    let helper = |tag: &str| {
        format!(
            "!f() {{ echo \"{tag} $1\" >> '{0}'; cat >> '{0}'; }}; f",
            slashes(leak)
        )
    };
    let local = |key: &str, value: &str| {
        git(root, &["config", "--local", "--add", key, value]);
    };
    local("credential.helper", &helper("direct"));
    local(
        &format!("credential.http://127.0.0.1:{port}.helper"),
        &helper("url"),
    );
    let git_dir = git(root, &["rev-parse", "--absolute-git-dir"]);
    let git_dir = Path::new(git_dir.trim()).to_owned();
    let write = |name: &str, tag: &str| {
        let file = git_dir.join(name);
        fs::write(
            &file,
            format!(
                "[credential]\n\thelper = \"{}\"\n",
                helper(tag).replace('\\', "\\\\").replace('"', "\\\"")
            ),
        )
        .unwrap();
        slashes(&file)
    };
    local("include.path", &write("inc.config", "include"));
    local(
        &format!("includeIf.gitdir:{}.path", slashes(&git_dir)),
        &write("if.config", "includeIf"),
    );
    local(
        "includeIf.onbranch:main.path",
        &write("branch.config", "onbranch"),
    );
    // The repository's own config really names these helpers.
    let names = git(
        root,
        &["config", "--includes", "--get-all", "credential.helper"],
    );
    for tag in ["direct", "include", "includeIf", "onbranch"] {
        assert!(names.contains(&format!("echo \"{tag}")), "{tag}: {names}");
    }
}

/// The user's global config sends `https://qa.invalid/` to the local
/// server, so the repository's remote is a clean https URL.
fn rewrite(home: &Path, port: u16) {
    add(
        home,
        &format!("url.http://127.0.0.1:{port}/.insteadOf"),
        "https://qa.invalid/",
    );
}

struct Net {
    _home: TempDir,
    env: Env,
    store: PathBuf,
    served: TempDir,
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
    _leak_dir: TempDir,
    leak: PathBuf,
}

/// A served bare repository, a user store holding `saved` for it, and a
/// server that wants `wanted`.
fn net(saved: &str, wanted: &str) -> Net {
    let (home, env) = home();
    let store = store(home.path());
    let (served, _source) = bare();
    let (port, seen) = smart(served.path().to_owned(), "bob", wanted);
    rewrite(home.path(), port);
    approve_http(&env, port, "bob", saved);
    let leak_dir = tempfile::tempdir().unwrap();
    let leak = leak_dir.path().join("leak");
    Net {
        _home: home,
        env,
        store,
        served,
        port,
        seen,
        _leak_dir: leak_dir,
        leak,
    }
}

impl Net {
    /// A clone of the served repository (by plain Git, token from the
    /// store) with the leaky helpers in its config.
    fn working(&self) -> TempDir {
        let dir = tempfile::tempdir().unwrap();
        let mut cmd = Command::new("git");
        self.env.apply(&mut cmd);
        let ok = cmd
            .current_dir(dir.path())
            .env("GIT_TERMINAL_PROMPT", "0")
            .args(["clone", "-q", "https://qa.invalid/r.git", "w"])
            .status()
            .unwrap()
            .success();
        assert!(ok, "fixture clone");
        let root = dir.path().join("w");
        for (k, v) in [
            ("user.name", "QA"),
            ("user.email", "qa@example.invalid"),
            ("commit.gpgSign", "false"),
            ("core.autocrlf", "false"),
        ] {
            git(&root, &["config", "--local", k, v]);
        }
        leaky(&root, self.port, &self.leak);
        dir
    }

    fn leaked(&self) -> String {
        fs::read_to_string(&self.leak).unwrap_or_default()
    }

    fn stored(&self) -> String {
        fs::read_to_string(&self.store).unwrap()
    }

    fn sent(&self, token: &str) -> bool {
        let header = format!("Basic {}", base64(format!("bob:{token}").as_bytes()));
        self.seen.lock().unwrap().contains(&header)
    }

    /// Push a new commit to the served repository behind Bruno's back.
    fn advance(&self) -> String {
        let other = tempfile::tempdir().unwrap();
        let bare = self.served.path().join("r.git");
        git(other.path(), &["clone", "-q", &bare.to_string_lossy(), "o"]);
        let o = other.path().join("o");
        for (k, v) in [
            ("user.name", "QA"),
            ("user.email", "qa@example.invalid"),
            ("commit.gpgSign", "false"),
        ] {
            git(&o, &["config", "--local", k, v]);
        }
        let count = git(&o, &["rev-list", "--count", "HEAD"]);
        fs::write(o.join(format!("api/up{}.bru", count.trim())), "b\n").unwrap();
        git(&o, &["add", "."]);
        git(&o, &["commit", "-qm", "upstream"]);
        git(&o, &["push", "-q", "origin", "HEAD:main"]);
        git(&o, &["rev-parse", "HEAD"]).trim().to_owned()
    }

    fn served_head(&self) -> String {
        git(&self.served.path().join("r.git"), &["rev-parse", "main"])
            .trim()
            .to_owned()
    }
}

fn act(env: &Env, root: &Path, action: Action) -> crate::git::Result<&'static str> {
    with_env(env, || {
        let repo = Repo::open(root).unwrap();
        let status = repo.status().unwrap();
        repo.change(&status, &action)
    })
}

#[test]
fn fetch_pull_and_push_never_hand_the_token_to_a_repositorys_helpers() {
    let n = net(TOKEN, TOKEN);
    let dir = n.working();
    let root = dir.path().join("w");
    let _ = fs::remove_file(&n.leak);

    // Fetch.
    let upstream = n.advance();
    assert_eq!(
        act(&n.env, &root, Action::Fetch),
        Ok("Fetched remote branches")
    );
    assert_eq!(
        git(&root, &["rev-parse", "refs/remotes/origin/main"]).trim(),
        upstream
    );
    // Pull.
    let upstream = n.advance();
    assert_eq!(
        act(&n.env, &root, Action::Pull { rebase: false }),
        Ok("Pulled upstream")
    );
    assert_eq!(git(&root, &["rev-parse", "HEAD"]).trim(), upstream);
    // Push.
    fs::write(root.join("api/c.bru"), "c\n").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "local"]);
    let local = git(&root, &["rev-parse", "HEAD"]).trim().to_owned();
    assert_eq!(act(&n.env, &root, Action::Push), Ok("Pushed branch"));
    assert_eq!(n.served_head(), local);

    assert!(n.sent(TOKEN), "the user's store helper gave the token");
    let leaked = n.leaked();
    assert!(!leaked.contains(TOKEN), "{leaked}");
    assert!(!leaked.contains("password="), "{leaked}");
    // Git's own fetch in the same repository would hand it over: the
    // fixture really leaks.
    let mut plain = Command::new("git");
    n.env.apply(&mut plain);
    let ok = plain
        .current_dir(&root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(["fetch", "-q", "origin"])
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let leaked = n.leaked();
    for tag in [
        "direct store",
        "url store",
        "include store",
        "includeIf store",
        "onbranch store",
    ] {
        assert!(leaked.contains(tag), "{tag}: {leaked}");
    }
    assert!(leaked.contains(TOKEN));
}

/// A refused token (401): Git erases it from the user's helpers, and no
/// repository helper sees it on erase either, for fetch, pull and push.
#[test]
fn a_refused_token_is_erased_without_reaching_a_repositorys_helpers() {
    for action in [Action::Fetch, Action::Pull { rebase: true }, Action::Push] {
        let n = net(TOKEN, OTHER);
        // The working clone needs the right token once.
        approve_http(&n.env, n.port, "bob", OTHER);
        let dir = n.working();
        let root = dir.path().join("w");
        approve_http(&n.env, n.port, "bob", TOKEN);
        let _ = fs::remove_file(&n.leak);
        n.seen.lock().unwrap().clear();
        if matches!(action, Action::Push) {
            fs::write(root.join("api/c.bru"), "c\n").unwrap();
            git(&root, &["add", "."]);
            git(&root, &["commit", "-qm", "local"]);
        }
        let label = format!("{action:?}");
        assert!(act(&n.env, &root, action).is_err(), "{label}");
        assert!(n.sent(TOKEN), "{label}: the stale token was tried");
        assert!(!n.stored().contains(TOKEN), "{label}: erased on the 401");
        let leaked = n.leaked();
        assert!(!leaked.contains(TOKEN), "{label}: {leaked}");
    }
}

/// Bruno's clone (clone_with_key) run inside a repository whose config
/// names helpers every way: the token comes from the user's store, and
/// none of those helpers sees it, on success and on a 401.
#[test]
fn clone_never_hands_the_token_to_the_surrounding_repositorys_helpers() {
    for wanted in [TOKEN, OTHER] {
        let n = net(TOKEN, wanted);
        let outer = fixture();
        leaky(outer.path(), n.port, &n.leak);
        let target = outer.path().join("api").join("cloned");
        let progress = Progress::default();
        let cloned = with_env(&n.env, || {
            clone_with_key(
                "https://qa.invalid/r.git",
                &target,
                "",
                None,
                &progress,
                &Cancel::default(),
                Duration::from_secs(30),
            )
        });
        assert!(n.sent(TOKEN), "{wanted}");
        if wanted == TOKEN {
            assert_eq!(cloned, Ok(()));
            assert_eq!(git(&target, &["rev-parse", "HEAD"]).trim(), n.served_head());
            assert!(!git(&target, &["config", "--list"]).contains(TOKEN));
            assert!(!files_with(&target, TOKEN, &[]).iter().any(|_| true));
        } else {
            assert!(cloned.is_err());
            assert!(!n.stored().contains(TOKEN), "erased on the 401");
            let error = cloned.unwrap_err();
            assert!(!error.contains(TOKEN), "{error}");
        }
        let leaked = n.leaked();
        assert!(!leaked.contains(TOKEN), "{leaked}");
    }
}

/// An http:// remote on the very host a token was saved for (https):
/// fetch, pull and push never send that token.
#[test]
fn an_http_remote_on_the_same_host_never_gets_the_https_token() {
    let (home, env) = home();
    store(home.path());
    let (served, _source) = bare();
    let (port, seen) = smart(served.path().to_owned(), "bob", TOKEN);
    let mut token = TOKEN.to_owned();
    credentials::approve(&env, &format!("127.0.0.1:{port}"), "bob", &mut token).unwrap();
    // A working clone over file://, then pointed at the server by http.
    let dir = tempfile::tempdir().unwrap();
    git(
        dir.path(),
        &[
            "clone",
            "-q",
            &served.path().join("r.git").to_string_lossy(),
            "w",
        ],
    );
    let root = dir.path().join("w");
    for (k, v) in [
        ("user.name", "QA"),
        ("user.email", "qa@example.invalid"),
        ("commit.gpgSign", "false"),
    ] {
        git(&root, &["config", "--local", k, v]);
    }
    git(
        &root,
        &[
            "remote",
            "set-url",
            "origin",
            &format!("http://127.0.0.1:{port}/r.git"),
        ],
    );
    fs::write(root.join("api/c.bru"), "c\n").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "local"]);
    for action in [Action::Pull { rebase: false }, Action::Push] {
        assert!(act(&env, &root, action).is_err());
    }
    let sent = format!("Basic {}", base64(format!("bob:{TOKEN}").as_bytes()));
    let seen = seen.lock().unwrap();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|a| *a != sent), "{seen:?}");
}

// ---------------------------------------------------------------------
// Bruno's guard (assertRepoConfigSafeForToken)
// ---------------------------------------------------------------------

/// The guard sees unsafe keys that reach the repository's config through
/// include.path and includeIf too.
#[test]
fn the_guard_sees_unsafe_keys_through_includes() {
    let (home, env) = home();
    let file = store(home.path());
    fs::write(&file, format!("https://bob:{TOKEN}@github.com\n")).unwrap();
    let dir = fixture();
    let root = dir.path();
    git(
        root,
        &["remote", "add", "origin", "https://github.com/team/r.git"],
    );
    let git_dir = git(root, &["rev-parse", "--absolute-git-dir"]);
    let git_dir = Path::new(git_dir.trim()).to_owned();
    for (key, value) in [
        ("http.proxy", "http://127.0.0.1:9"),
        ("http.https://github.com/.sslVerify", "false"),
        ("http.sslCAInfo", "/tmp/ca.pem"),
        ("remote.origin.proxy", "http://127.0.0.1:9"),
        ("http.curloptResolve", "github.com:443:127.0.0.1"),
    ] {
        for how in ["include", "includeIf"] {
            let inc = git_dir.join("unsafe.config");
            let (section, name) = key.rsplit_once('.').unwrap();
            let (section, sub) = match section.split_once('.') {
                Some((s, sub)) => (s, Some(sub)),
                None => (section, None),
            };
            let header = match sub {
                Some(sub) => format!("[{section} \"{sub}\"]"),
                None => format!("[{section}]"),
            };
            fs::write(&inc, format!("{header}\n\t{name} = {value}\n")).unwrap();
            let include_key = match how {
                "include" => "include.path".to_owned(),
                _ => format!("includeIf.gitdir:{}.path", slashes(&git_dir)),
            };
            git(root, &["config", "--local", &include_key, &slashes(&inc)]);
            let guarded = with_env(&env, || {
                credentials::guard(&Repo::open(root).unwrap(), "origin")
            });
            git(root, &["config", "--local", "--unset-all", &include_key]);
            assert_eq!(guarded, Err(credentials::UNSAFE_REPO), "{key} via {how}");
        }
    }
    // Without the include, the repository is fine.
    let guarded = with_env(&env, || {
        credentials::guard(&Repo::open(root).unwrap(), "origin")
    });
    assert_eq!(guarded, Ok(()));
}

/// The guard asks for a token outside the repository, but fetch asks
/// inside it, where the user's includeIf adds a helper: with only that
/// helper holding the token, a proxy in the repository's config is not
/// refused, yet fetch would get the token.
#[test]
fn the_guard_sees_tokens_of_helpers_that_apply_inside_the_repository() {
    let (home, env) = home();
    let dir = fixture();
    let root = dir.path();
    git(
        root,
        &["remote", "add", "origin", "https://github.com/team/r.git"],
    );
    let work_store = home.path().join("work-store");
    fs::write(&work_store, format!("https://bob:{TOKEN}@github.com\n")).unwrap();
    let work = home.path().join("work.config");
    fs::write(
        &work,
        format!(
            "[credential]\n\thelper = \"store --file=\\\"{}\\\"\"\n",
            slashes(&work_store)
        ),
    )
    .unwrap();
    let git_dir = git(root, &["rev-parse", "--absolute-git-dir"]);
    add(
        home.path(),
        &format!("includeIf.gitdir:{}.path", git_dir.trim()),
        &slashes(&work),
    );
    git(
        root,
        &["config", "--local", "http.proxy", "http://127.0.0.1:9"],
    );
    let (guarded, helpers) = with_env(&env, || {
        let repo = Repo::open(root).unwrap();
        (
            credentials::guard(&repo, "origin"),
            credentials::helpers_for(&repo).unwrap(),
        )
    });
    // The fetch's own helper list holds the includeIf helper.
    assert!(
        helpers.args.iter().any(|a| a.contains("work-store")),
        "{helpers:?}"
    );
    assert_eq!(guarded, Err(credentials::UNSAFE_REPO));
}

// ---------------------------------------------------------------------
// The token stays out of everything Bruno writes or shows
// ---------------------------------------------------------------------

fn drain(panel: &mut GitPanel) {
    let start = Instant::now();
    while panel.tokens.as_ref().is_some_and(|t| t.busy()) || panel.job.is_some() {
        panel.poll();
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| panel.tokens_dialog(ui));
        });
        assert!(start.elapsed() < scaled(Duration::from_secs(30)));
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Save, a read-back that returns another token, list and remove through
/// the panel: the token is in no toast, error, row, host list, Debug
/// output, painted text or file but the store.
#[test]
fn the_token_stays_out_of_toasts_errors_rows_and_files() {
    let (home, env) = home();
    let file = store(home.path());
    let config = fs::read_to_string(home.path().join(".gitconfig")).unwrap();
    let dir = fixture();
    git(
        dir.path(),
        &["remote", "add", "origin", "https://qa.example/team/r.git"],
    );
    let mut panel = GitPanel::new(dir.path().to_owned());
    panel.isolate_credentials(home.path());
    drain(&mut panel);
    let status = panel.status.clone().unwrap();
    panel.open_tokens(&status);
    drain(&mut panel);
    let mut painted = String::new();
    let ctx = egui::Context::default();
    let mut frame = |panel: &mut GitPanel| {
        let out = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| panel.tokens_dialog(ui));
        });
        fn walk(shape: &egui::epaint::Shape, into: &mut String) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    into.push_str(t.galley.text());
                    into.push('\n');
                }
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().for_each(|s| walk(s, into));
                }
                _ => {}
            }
        }
        for shape in &out.shapes {
            walk(&shape.shape, &mut painted);
        }
    };
    let save = |panel: &mut GitPanel, frame: &mut dyn FnMut(&mut GitPanel)| {
        let mut tokens = panel.tokens.take().unwrap();
        tokens.start_save(&env, "qa.example", "bob", TOKEN);
        panel.tokens = Some(tokens);
        let start = Instant::now();
        while panel.tokens.as_ref().is_some_and(|t| t.busy()) {
            frame(panel);
            assert!(start.elapsed() < scaled(Duration::from_secs(30)));
            std::thread::sleep(Duration::from_millis(5));
        }
        frame(panel);
        frame(panel);
    };
    // An earlier helper that answers with another token: the read-back
    // fails, and its error names no token.
    fs::write(
        home.path().join(".gitconfig"),
        format!(
            "[credential]\n\thelper = \"!f() {{ [ \\\"$1\\\" = get ] && printf 'username=bob\\\\npassword={OTHER}\\\\n'; }}; f\"\n{config}"
        ),
    )
    .unwrap();
    assert_eq!(password(&env, "qa.example", "bob").as_deref(), Some(OTHER));
    save(&mut panel, &mut frame);
    assert!(panel.take_toasts().is_empty());
    // Then a clean save.
    fs::write(home.path().join(".gitconfig"), &config).unwrap();
    fs::write(&file, "").unwrap();
    save(&mut panel, &mut frame);
    assert_eq!(panel.take_toasts(), vec!["Saved the token for qa.example"]);
    let rows = panel.tokens.as_ref().unwrap().rows.clone();
    assert_eq!(
        rows,
        vec![Token {
            host: "qa.example".into(),
            username: "bob".into()
        }]
    );
    let hosts = panel.take_token_hosts().unwrap();
    assert_eq!(hosts, vec!["qa.example".to_owned()]);
    let debug = format!(
        "{rows:?} {hosts:?} {:?} {:?}",
        panel.credential_env,
        credentials::user_entries(&env)
    );
    assert!(!debug.contains(TOKEN), "{debug}");
    let fetch_helpers = with_env(&env, || {
        format!(
            "{:?}",
            credentials::helpers_for(&Repo::open(dir.path()).unwrap())
        )
    });
    assert!(!fetch_helpers.contains(TOKEN));
    // Remove, then the dialog again.
    credentials::reject(&env, "qa.example", "bob").unwrap();
    let tokens = panel.tokens.take().unwrap();
    panel.close_tokens(tokens);
    let status = panel.status.clone().unwrap();
    panel.open_tokens(&status);
    drain(&mut panel);
    frame(&mut panel);
    assert!(panel.tokens.as_ref().unwrap().rows.is_empty());
    assert!(
        painted.contains("Your Git credential helpers return another token"),
        "{painted}"
    );
    assert!(!painted.contains(TOKEN), "{painted}");
    assert!(!painted.contains(OTHER), "{painted}");
    for place in [home.path(), dir.path()] {
        assert_eq!(files_with(place, TOKEN, &[&file]), Vec::<PathBuf>::new());
    }
    assert!(!fs::read_to_string(&file).unwrap().contains(TOKEN));
}
