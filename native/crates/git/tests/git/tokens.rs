//! Access tokens through the user's Git credential helper (D43). Every
//! test gives Git a HOME and config of its own: the user's Git config and
//! credential store are never read or written.
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use tempfile::TempDir;

use super::{fixture, git, record, scaled, GitPanel, Repo};
use crate::git::{
    credentials::{self, Env, Token, NO_HELPER},
    TEST_ENV,
};

const TOKEN: &str = "ghp_TestToken0123456789abcdef";

/// A HOME with an empty Git config.
fn home() -> (TempDir, Env) {
    let home = tempfile::tempdir().unwrap();
    fs::write(home.path().join(".gitconfig"), "").unwrap();
    let env = Env::isolated(home.path());
    (home, env)
}

/// Forward slashes: Git runs helpers through a shell, Windows' too.
fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn set_helper(home: &Path, key: &str, value: &str) {
    let status = Command::new("git")
        .args(["config", "--file"])
        .arg(home.join(".gitconfig"))
        .args(["--add", key, value])
        .status()
        .unwrap();
    assert!(status.success());
}

/// `git credential-store` keeping its file in `home`.
fn store_helper(home: &Path) -> PathBuf {
    let file = home.join("store").join("credentials");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    set_helper(
        home,
        "credential.helper",
        &format!("store --file=\"{}\"", slashes(&file)),
    );
    file
}

/// Every file under `dir` (but `except`) that holds `needle`.
fn files_with(dir: &Path, needle: &str, except: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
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
fn hosts_are_checked_and_normalized_as_bruno_does() {
    assert_eq!(
        credentials::normalize_host(" GitHub.com "),
        Ok("github.com".into())
    );
    assert_eq!(
        credentials::normalize_host("git.example.com:8443"),
        Ok("git.example.com:8443".into())
    );
    for bad in [
        "https://x",
        "",
        "a b",
        "x.com:",
        "x.com:80a",
        "x\ny",
        "a/b",
        "user@x",
    ] {
        assert_eq!(
            credentials::normalize_host(bad),
            Err("Host must look like github.com or git.example.com:8443"),
            "{bad:?}"
        );
    }
    // As Git hands it to the helper: case, port and all.
    assert_eq!(
        credentials::https_host("https://GitHub.com/team/repo.git"),
        Some("GitHub.com".into())
    );
    assert_eq!(
        credentials::https_host("https://bob@github.com:443/r.git"),
        Some("github.com:443".into())
    );
    assert_eq!(
        credentials::https_host("https://xn--bcher-kva.example/r.git"),
        Some("xn--bcher-kva.example".into())
    );
    assert_eq!(
        credentials::https_host("https://b%C3%BCcher.example/r"),
        None
    );
    assert_eq!(credentials::https_host("http://github.com/r.git"), None);
    assert_eq!(
        credentials::https_host("https://git.example.com:8443/r.git"),
        Some("git.example.com:8443".into())
    );
    assert_eq!(
        credentials::https_host("git@github.com:team/repo.git"),
        None
    );
    assert_eq!(credentials::https_host("ssh://git@github.com/r.git"), None);
    assert_eq!(credentials::https_host("/srv/repo.git"), None);
}

#[test]
fn saved_token_lives_only_in_the_helpers_store_and_can_be_removed() {
    let (home, env) = home();
    let store = store_helper(home.path());
    assert!(credentials::default_helper(&env).unwrap().is_some());
    let hosts = vec!["github.com".to_owned(), "gitlab.example.com".to_owned()];
    assert_eq!(credentials::list(&env, &hosts), Ok(vec![]));

    let mut token = format!("  {TOKEN} ");
    let host = credentials::approve(&env, " GitHub.com ", " bob ", &mut token).unwrap();
    assert_eq!(host, "github.com");
    assert!(token.is_empty(), "the caller's copy is wiped");
    assert_eq!(
        credentials::list(&env, &hosts),
        Ok(vec![Token {
            host: "github.com".into(),
            username: "bob".into()
        }])
    );
    // Trimmed, as Bruno saves it, in the helper's own store and nowhere
    // else under HOME.
    let kept = fs::read_to_string(&store).unwrap();
    assert!(
        kept.contains(&format!("https://bob:{TOKEN}@github.com")),
        "{kept}"
    );
    assert_eq!(
        files_with(home.path(), TOKEN, &store),
        Vec::<PathBuf>::new()
    );
    assert!(!fs::read_to_string(home.path().join(".gitconfig"))
        .unwrap()
        .contains(TOKEN));

    credentials::reject(&env, "github.com", "bob").unwrap();
    assert_eq!(credentials::list(&env, &hosts), Ok(vec![]));
    assert!(!fs::read_to_string(&store).unwrap().contains(TOKEN));
}

#[test]
fn bruno_field_checks_come_first() {
    let (home, env) = home();
    store_helper(home.path());
    let mut token = "b".to_owned();
    assert_eq!(
        credentials::approve(&env, "https://x", "a", &mut token),
        Err("Host must look like github.com or git.example.com:8443".into())
    );
    let mut token = "b".to_owned();
    assert_eq!(
        credentials::approve(&env, "x.com", " ", &mut token),
        Err("Username is required".into())
    );
    let mut token = "  ".to_owned();
    assert_eq!(
        credentials::approve(&env, "x.com", "a", &mut token),
        Err("Token is required".into())
    );
    // A line break would add fields to the credential protocol.
    let mut token = "a\nhost=evil.example".to_owned();
    assert!(credentials::approve(&env, "x.com", "a", &mut token).is_err());
    assert!(credentials::approve(&env, "x.com", "a\nb", &mut "t".to_owned()).is_err());
    assert_eq!(
        credentials::list(&env, &["x.com".into(), "evil.example".into()]),
        Ok(vec![])
    );
}

#[test]
fn without_a_helper_nothing_is_saved_and_the_config_is_left_alone() {
    let (home, env) = home();
    assert_eq!(credentials::default_helper(&env), Ok(None));
    let mut token = TOKEN.to_owned();
    assert_eq!(
        credentials::approve(&env, "github.com", "bob", &mut token),
        Err(NO_HELPER.into())
    );
    assert_eq!(
        fs::read_to_string(home.path().join(".gitconfig")).unwrap(),
        ""
    );
    assert_eq!(
        files_with(home.path(), TOKEN, Path::new("")),
        Vec::<PathBuf>::new()
    );

    // An empty value resets the helper list: no helper either.
    store_helper(home.path());
    set_helper(home.path(), "credential.helper", "");
    assert_eq!(credentials::default_helper(&env), Ok(None));
    let mut token = TOKEN.to_owned();
    assert_eq!(
        credentials::approve(&env, "github.com", "bob", &mut token),
        Err(NO_HELPER.into())
    );
}

#[test]
fn a_host_specific_helper_is_enough_for_that_host() {
    let (home, env) = home();
    let file = home.path().join("only-example");
    set_helper(
        home.path(),
        "credential.https://git.example.com.helper",
        &format!("store --file=\"{}\"", slashes(&file)),
    );
    assert_eq!(credentials::default_helper(&env), Ok(None));
    let mut token = TOKEN.to_owned();
    assert_eq!(
        credentials::approve(&env, "github.com", "bob", &mut token),
        Err(NO_HELPER.into())
    );
    let mut token = TOKEN.to_owned();
    assert_eq!(
        credentials::approve(&env, "git.example.com", "bob", &mut token),
        Ok("git.example.com".into())
    );
    assert!(fs::read_to_string(&file).unwrap().contains(TOKEN));
}

#[test]
fn the_token_reaches_the_helper_on_stdin_only() {
    let (home, env) = home();
    let log = home.path().join("argv.log");
    let input = home.path().join("stdin.log");
    // Records its arguments and what Git sends it; never answers `get`
    // with a token, so the read-back fails.
    set_helper(
        home.path(),
        "credential.helper",
        &format!(
            "!f() {{ echo \"$@\" >> '{}'; cat >> '{}'; }}; f",
            slashes(&log),
            slashes(&input)
        ),
    );
    let mut token = TOKEN.to_owned();
    let saved = credentials::approve(&env, "github.com", "bob", &mut token);
    assert_eq!(
        saved,
        Err("Your Git credential helper did not keep the token. Check credential.helper in your Git config.".into())
    );
    let argv = fs::read_to_string(&log).unwrap();
    assert!(!argv.contains(TOKEN), "{argv}");
    assert!(argv.lines().any(|l| l.trim() == "store"), "{argv}");
    let sent = fs::read_to_string(&input).unwrap();
    assert!(sent.contains(&format!("password={TOKEN}")), "{sent}");
    assert!(sent.contains("protocol=https\nhost=github.com\nusername=bob\n"));
}

#[test]
fn a_helper_that_never_answers_is_stopped() {
    let (home, env) = home();
    set_helper(home.path(), "credential.helper", "!f() { sleep 60; }; f");
    let env = env.with_timeout(Duration::from_millis(800));
    let start = Instant::now();
    assert_eq!(
        credentials::fill(&env, "github.com"),
        Err("Git's credential helper did not answer in time.")
    );
    assert!(start.elapsed() < scaled(Duration::from_secs(10)));
}

#[test]
fn the_dialogs_own_calls_never_reach_a_repositorys_helper() {
    let (home, env) = home();
    let store = store_helper(home.path());
    let dir = fixture();
    let leak = dir.path().join("leak");
    git(
        dir.path(),
        &[
            "config",
            "--local",
            "credential.helper",
            &format!("!f() {{ cat >> '{}'; }}; f", slashes(&leak)),
        ],
    );
    let mut token = TOKEN.to_owned();
    credentials::approve(&env, "github.com", "bob", &mut token).unwrap();
    assert!(!leak.exists());
    assert!(fs::read_to_string(store).unwrap().contains(TOKEN));
}

#[test]
fn repository_commands_find_the_token_through_the_helper() {
    let (home, env) = home();
    store_helper(home.path());
    let mut token = TOKEN.to_owned();
    credentials::approve(&env, "github.com", "bob", &mut token).unwrap();
    let dir = fixture();
    TEST_ENV.with(|e| *e.borrow_mut() = env.clone());
    let repo = Repo::open(dir.path()).unwrap();
    let mut child = repo
        .command(&["credential", "fill"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"protocol=https\nhost=github.com\n\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    TEST_ENV.with(|e| *e.borrow_mut() = Env::default());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("username=bob"), "{text}");
}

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

/// A dumb-HTTP Git server on 127.0.0.1 serving `root`, asking for Basic
/// authentication as `user`/`token`. Records each Authorization header.
fn serve(root: PathBuf, user: &str, token: &str) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let expected = format!("Basic {}", base64(format!("{user}:{token}").as_bytes()));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            let path = line.split(' ').nth(1).unwrap_or("/").to_owned();
            let mut auth = None;
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = header.split_once(':') {
                    if name.eq_ignore_ascii_case("authorization") {
                        auth = Some(value.trim().to_owned());
                    }
                }
            }
            log.lock().unwrap().push(auth.clone().unwrap_or_default());
            let mut stream = stream;
            let file = root.join(path.split('?').next().unwrap().trim_start_matches('/'));
            let response = if auth.as_deref() != Some(expected.as_str()) {
                b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"git\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
            } else if let Ok(mut f) = fs::File::open(&file) {
                let mut body = Vec::new();
                f.read_to_end(&mut body).unwrap();
                let mut r = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .into_bytes();
                r.extend(body);
                r
            } else {
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
            };
            let _ = stream.write_all(&response);
        }
    });
    (port, seen)
}

/// Git's own `credential approve` in `env`, for the plain-HTTP test
/// server (the dialog saves only for https).
fn approve_http(env: &Env, port: u16, user: &str, token: &str) {
    let mut approve = Command::new("git");
    env.apply(&mut approve);
    let mut child = approve
        .env_remove("GIT_DIR")
        .args(["credential", "approve"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            format!("protocol=http\nhost=127.0.0.1:{port}\nusername={user}\npassword={token}\n\n")
                .as_bytes(),
        )
        .unwrap();
    assert!(child.wait().unwrap().success());
}

/// A bare repository with one commit, ready for dumb HTTP: the folder to
/// serve (holding `r.git`) and the source repository.
fn served_repo() -> (TempDir, TempDir) {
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
    git(&served.path().join("r.git"), &["update-server-info"]);
    (served, source)
}

/// A helper set in the repository's own config, directly, for the
/// server's URL, and through include.path: each writes what Git gives it
/// to `leak`.
fn leaky_repo(root: &Path, port: u16, leak: &Path) {
    let helper = format!(
        "!f() {{ echo \"$1\" >> '{0}'; cat >> '{0}'; }}; f",
        slashes(leak)
    );
    git(
        root,
        &["config", "--local", "--add", "credential.helper", &helper],
    );
    git(
        root,
        &[
            "config",
            "--local",
            "--add",
            &format!("credential.http://127.0.0.1:{port}.helper"),
            &helper,
        ],
    );
    let included = root.join(".git").join("more.config");
    fs::write(
        &included,
        format!("[credential]\n\thelper = {}\n", helper.replace('"', "\\\"")),
    )
    .unwrap();
    git(
        root,
        &["config", "--local", "include.path", &slashes(&included)],
    );
}

fn fetch_from(repo: &Repo, url: &str) -> crate::git::Result<()> {
    repo.network(&[
        "fetch",
        "--quiet",
        "--",
        url,
        "refs/heads/main:refs/remotes/t/main",
    ])
}

/// A helper in the repository's own config (directly, for the URL, or
/// through an include) never receives the token, when the server takes
/// it and when it refuses it; plain Git would hand it over.
#[test]
fn fetch_never_gives_the_token_to_a_repositorys_own_helper() {
    let (home, env) = home();
    let store = store_helper(home.path());
    let (served, _source) = served_repo();
    let (port, seen) = serve(served.path().to_owned(), "bob", TOKEN);
    let url = format!("http://127.0.0.1:{port}/r.git");
    let (refused_port, _) = serve(served.path().to_owned(), "bob", "another-token");
    let refused_url = format!("http://127.0.0.1:{refused_port}/r.git");
    approve_http(&env, port, "bob", TOKEN);
    approve_http(&env, refused_port, "bob", TOKEN);

    let target = fixture();
    let leak = target.path().join("leak");
    leaky_repo(target.path(), port, &leak);
    let repo = Repo::open(target.path()).unwrap();
    TEST_ENV.with(|e| *e.borrow_mut() = env.clone());
    let fetched = fetch_from(&repo, &url);
    // A 401: Git erases the token from its helpers.
    let refused = fetch_from(&repo, &refused_url);
    TEST_ENV.with(|e| *e.borrow_mut() = Env::default());
    assert_eq!(fetched, Ok(()), "server saw {:?}", seen.lock().unwrap());
    assert!(refused.is_err());
    let leaked = fs::read_to_string(&leak).unwrap_or_default();
    assert!(!leaked.contains(TOKEN), "{leaked}");
    // The user's own helper still took part (erased on the 401).
    assert!(fs::read_to_string(&store).unwrap().contains(TOKEN));
    assert!(!fs::read_to_string(&store)
        .unwrap()
        .contains(&format!("{refused_port}")));

    // The same fetch through plain Git hands the token over: the test
    // would catch a regression.
    let mut plain = Command::new("git");
    env.apply(&mut plain);
    let status = plain
        .current_dir(target.path())
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(["fetch", "--quiet", &url])
        .status()
        .unwrap();
    assert!(status.success());
    assert!(fs::read_to_string(&leak).unwrap().contains(TOKEN));
}

/// A helper key that `-c` can't carry (an `=` in its URL) goes through
/// GIT_CONFIG_COUNT instead: still only the user's helpers.
#[test]
fn a_helper_key_with_an_equals_sign_keeps_the_same_protection() {
    let (home, env) = home();
    store_helper(home.path());
    set_helper(
        home.path(),
        "credential.https://other.example/?a=b.helper",
        "cache --timeout=1",
    );
    let (served, _source) = served_repo();
    let (port, _) = serve(served.path().to_owned(), "bob", TOKEN);
    approve_http(&env, port, "bob", TOKEN);
    let target = fixture();
    let leak = target.path().join("leak");
    leaky_repo(target.path(), port, &leak);
    let repo = Repo::open(target.path()).unwrap();
    TEST_ENV.with(|e| *e.borrow_mut() = env.clone());
    let helpers = crate::git::credentials::helpers_for(&repo).unwrap();
    let fetched = fetch_from(&repo, &format!("http://127.0.0.1:{port}/r.git"));
    TEST_ENV.with(|e| *e.borrow_mut() = Env::default());
    assert!(helpers.args.is_empty());
    assert!(helpers.env.iter().any(|(k, _)| k == "GIT_CONFIG_COUNT"));
    assert_eq!(fetched, Ok(()));
    assert!(!fs::read_to_string(&leak)
        .unwrap_or_default()
        .contains(TOKEN));
}

/// A clone runs in the destination's parent folder, as clone_with_key
/// runs it, here inside a repository with its own helpers: Git reads no
/// helper from it (the clone form takes only https, so this drives the
/// same command over the plain-HTTP test server).
#[test]
fn clone_never_gives_the_token_to_the_surrounding_repositorys_helper() {
    let (home, env) = home();
    store_helper(home.path());
    let (served, source) = served_repo();
    let (port, _) = serve(served.path().to_owned(), "bob", TOKEN);
    approve_http(&env, port, "bob", TOKEN);
    let outer = fixture();
    let leak = outer.path().join("leak");
    leaky_repo(outer.path(), port, &leak);
    let target = outer.path().join("cloned");
    TEST_ENV.with(|e| *e.borrow_mut() = env.clone());
    let status = Repo::open(outer.path())
        .unwrap()
        .command(&[
            "-c",
            "credential.interactive=false",
            "clone",
            "-q",
            "--",
            &format!("http://127.0.0.1:{port}/r.git"),
            &target.to_string_lossy(),
        ])
        .status()
        .unwrap();
    TEST_ENV.with(|e| *e.borrow_mut() = Env::default());
    assert!(status.success());
    assert_eq!(
        git(&target, &["rev-parse", "HEAD"]),
        git(source.path(), &["rev-parse", "HEAD"])
    );
    assert!(!fs::read_to_string(&leak)
        .unwrap_or_default()
        .contains(TOKEN));
}

/// Fetch finds the saved token through Git's helper: the URL carries no
/// token, the server sees it only in the Authorization header.
#[test]
fn fetch_authenticates_through_the_helper_without_a_token_in_the_url() {
    let (home, env) = home();
    let store = store_helper(home.path());
    let (served, source) = served_repo();
    let (port, seen) = serve(served.path().to_owned(), "bob", TOKEN);
    let url = format!("http://127.0.0.1:{port}/r.git");
    let target = fixture();
    let repo = Repo::open(target.path()).unwrap();

    TEST_ENV.with(|e| *e.borrow_mut() = env.clone());
    assert!(fetch_from(&repo, &url).is_err(), "no token saved yet");
    // The test server speaks plain HTTP, which the dialog does not save
    // for, so Git's own approve stores this one.
    approve_http(&env, port, "bob", TOKEN);
    assert!(fs::read_to_string(&store).unwrap().contains(TOKEN));
    let fetched = fetch_from(&repo, &url);
    TEST_ENV.with(|e| *e.borrow_mut() = Env::default());
    assert_eq!(fetched, Ok(()), "server saw {:?}", seen.lock().unwrap());
    let expected = format!("Basic {}", base64(format!("bob:{TOKEN}").as_bytes()));
    assert!(seen.lock().unwrap().contains(&expected));
    assert!(!git(target.path(), &["config", "--list"]).contains(TOKEN));
    assert_eq!(
        git(target.path(), &["rev-parse", "refs/remotes/t/main"]),
        git(source.path(), &["rev-parse", "HEAD"])
    );
}

/// A token saved for https on a host never goes to an http:// remote on
/// that same host.
#[test]
fn an_http_remote_never_gets_the_https_token() {
    let (home, env) = home();
    store_helper(home.path());
    let (served, _source) = served_repo();
    let (port, seen) = serve(served.path().to_owned(), "bob", TOKEN);
    let mut token = TOKEN.to_owned();
    credentials::approve(&env, &format!("127.0.0.1:{port}"), "bob", &mut token).unwrap();
    let target = fixture();
    let repo = Repo::open(target.path()).unwrap();
    TEST_ENV.with(|e| *e.borrow_mut() = env.clone());
    let fetched = fetch_from(&repo, &format!("http://127.0.0.1:{port}/r.git"));
    TEST_ENV.with(|e| *e.borrow_mut() = Env::default());
    assert!(fetched.is_err());
    let seen = seen.lock().unwrap();
    assert!(!seen.is_empty());
    let sent = format!("Basic {}", base64(format!("bob:{TOKEN}").as_bytes()));
    assert!(seen.iter().all(|auth| *auth != sent), "{seen:?}");
}

/// Bruno's guard refuses when the repository's config can't be read, and
/// so does every fetch, pull and push.
#[test]
fn an_unreadable_repository_config_refuses_network_commands() {
    let (home, env) = home();
    store_helper(home.path());
    let dir = fixture();
    let config = dir.path().join(".git").join("config");
    let mut text = fs::read_to_string(&config).unwrap();
    text.push_str("[broken\n");
    fs::write(&config, text).unwrap();
    TEST_ENV.with(|e| *e.borrow_mut() = env.clone());
    let repo = Repo::open(dir.path()).unwrap();
    let guarded = credentials::guard(&repo, "origin");
    let fetched = fetch_from(&repo, "https://127.0.0.1:9/r.git");
    TEST_ENV.with(|e| *e.borrow_mut() = Env::default());
    assert_eq!(guarded, Err(credentials::CONFIG_FAILED));
    assert_eq!(fetched, Err(credentials::CONFIG_FAILED));
}

/// The dialog's list gets one deadline for all its hosts.
#[test]
fn a_slow_helper_stops_the_whole_list_at_one_deadline() {
    let (home, env) = home();
    set_helper(home.path(), "credential.helper", "!f() { sleep 60; }; f");
    let env = env.with_timeout(Duration::from_millis(700));
    let hosts: Vec<String> = (0..5).map(|i| format!("h{i}.example")).collect();
    let start = Instant::now();
    assert_eq!(credentials::list(&env, &hosts), Err(credentials::TIMED_OUT));
    // Five hosts one after another would take 3.5 s.
    assert!(
        start.elapsed() < scaled(Duration::from_millis(2500)),
        "{:?}",
        start.elapsed()
    );
}

/// Closing the dialog while the helper is asked stops the helper.
#[cfg(unix)]
#[test]
fn closing_the_dialog_stops_a_listing() {
    let (home, _) = home();
    let pid = home.path().join("pid");
    set_helper(
        home.path(),
        "credential.helper",
        &format!("!f() {{ echo $$ > '{}'; sleep 60; }}; f", slashes(&pid)),
    );
    let dir = fixture();
    git(
        dir.path(),
        &["remote", "add", "origin", "https://slow.example/r.git"],
    );
    let mut panel = GitPanel::new(dir.path().to_owned());
    panel.isolate_credentials(home.path());
    drain(&mut panel);
    let status = panel.status.clone().unwrap();
    panel.open_tokens(&status);
    let start = Instant::now();
    while !pid.exists() {
        assert!(start.elapsed() < scaled(Duration::from_secs(10)));
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(50));
    let pid = fs::read_to_string(&pid).unwrap().trim().to_owned();
    let tokens = panel.tokens.take().unwrap();
    assert!(tokens.busy());
    panel.close_tokens(tokens);
    assert!(!panel.dialog_open());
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
            start.elapsed() < scaled(Duration::from_secs(5)),
            "the helper still runs"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A save that is still running when the dialog closes finishes, and the
/// panel still records its host and toast.
#[test]
fn a_save_finishes_after_the_dialog_closes() {
    let (home, env) = home();
    let store = home.path().join("slow-store");
    set_helper(
        home.path(),
        "credential.helper",
        &format!(
            "!f() {{ sleep 0.3; git credential-store --file='{}' \"$@\"; }}; f",
            slashes(&store)
        ),
    );
    let dir = fixture();
    let mut panel = GitPanel::new(dir.path().to_owned());
    panel.isolate_credentials(home.path());
    drain(&mut panel);
    let status = panel.status.clone().unwrap();
    panel.open_tokens(&status);
    drain(&mut panel);
    let mut tokens = panel.tokens.take().unwrap();
    tokens.start_save(&env, "git.example.com", "bob", TOKEN);
    panel.close_tokens(tokens);
    let start = Instant::now();
    while panel.poll_token_jobs() {
        assert!(start.elapsed() < scaled(Duration::from_secs(30)));
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        panel.take_toasts(),
        vec!["Saved the token for git.example.com"]
    );
    assert_eq!(
        panel.take_token_hosts(),
        Some(vec!["git.example.com".into()])
    );
    assert!(fs::read_to_string(&store).unwrap().contains(TOKEN));
}

/// The token field's egui state goes with the dialog, also when the
/// whole panel goes.
#[test]
fn the_token_field_is_forgotten_when_the_panel_goes() {
    let (home, _) = home();
    store_helper(home.path());
    let dir = fixture();
    let mut panel = GitPanel::new(dir.path().to_owned());
    panel.isolate_credentials(home.path());
    drain(&mut panel);
    let status = panel.status.clone().unwrap();
    panel.open_tokens(&status);
    drain(&mut panel);
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| panel.tokens_dialog(ui));
    });
    let id = crate::ui::token_id(&panel.root);
    ctx.data_mut(|d| d.insert_persisted(id, egui::text_edit::TextEditState::default()));
    assert!(ctx.data_mut(|d| d
        .get_persisted::<egui::text_edit::TextEditState>(id)
        .is_some()));
    drop(panel);
    assert!(ctx.data_mut(|d| d
        .get_persisted::<egui::text_edit::TextEditState>(id)
        .is_none()));
}

/// The plaintext and path warnings follow the host typed: a host-specific
/// store helper, a full path to it, useHttpPath for one host.
#[test]
fn warnings_follow_the_host_typed() {
    let (home, _) = home();
    set_helper(home.path(), "credential.helper", "osxkeychain");
    set_helper(home.path(), "credential.https://plain.example.helper", "");
    set_helper(
        home.path(),
        "credential.https://plain.example.helper",
        "/usr/lib/git-core/git-credential-store --file /tmp/x",
    );
    set_helper(
        home.path(),
        "credential.https://paths.example.usehttppath",
        "true",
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
    assert_eq!(view.name.as_deref(), Some("osxkeychain"));
    assert!(view.warnings.is_empty(), "{:?}", view.warnings);
    tokens.set_host(" Plain.Example ");
    let view = tokens.view();
    assert_eq!(view.name.as_deref(), Some("git-credential-store"));
    assert_eq!(view.warnings, vec![credentials::STORE_WARNING]);
    tokens.set_host("paths.example");
    assert_eq!(tokens.view().warnings, vec![credentials::HTTP_PATH_WARNING]);
}

/// A helper the user's config sets only inside some repositories
/// (includeIf) is pointed out: the dialog saves outside them.
#[test]
fn an_include_if_helper_is_pointed_out() {
    let (home, _) = home();
    store_helper(home.path());
    let dir = fixture();
    let extra = home.path().join("work.config");
    fs::write(&extra, "[credential]\n\thelper = cache\n").unwrap();
    // The repository's .git folder as Git spells it, on Windows too.
    let git_dir = git(dir.path(), &["rev-parse", "--absolute-git-dir"]);
    set_helper(
        home.path(),
        &format!("includeIf.gitdir:{}.path", git_dir.trim()),
        &slashes(&extra),
    );
    let mut panel = GitPanel::new(dir.path().to_owned());
    panel.isolate_credentials(home.path());
    drain(&mut panel);
    let status = panel.status.clone().unwrap();
    panel.open_tokens(&status);
    drain(&mut panel);
    let view = panel.tokens.as_ref().unwrap().view();
    assert!(
        view.warnings.contains(&credentials::INCLUDE_WARNING),
        "{:?}",
        view.warnings
    );
}

fn drain(panel: &mut GitPanel) {
    let start = Instant::now();
    while panel.tokens.as_ref().is_some_and(|t| t.busy()) || panel.job.is_some() {
        panel.poll();
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                panel.tokens_dialog(ui);
            });
        });
        assert!(start.elapsed() < scaled(Duration::from_secs(30)));
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_dialog_lists_remote_and_saved_hosts_and_reports_changes() {
    let (home, _) = home();
    let store = store_helper(home.path());
    let dir = fixture();
    git(
        dir.path(),
        &[
            "remote",
            "add",
            "origin",
            "https://GitHub.com/team/repo.git",
        ],
    );
    let mut panel = GitPanel::new(dir.path().to_owned());
    panel.isolate_credentials(home.path());
    drain(&mut panel);
    // A token saved outside Bruno for the remote's host shows up too,
    // under the host as Git asks for it.
    fs::write(&store, format!("https://alice:{TOKEN}@GitHub.com\n")).unwrap();
    panel.set_token_hosts(&["saved.example".into()]);
    let status = panel.status.clone().unwrap();
    panel.open_tokens(&status);
    drain(&mut panel);
    let rows = &panel.tokens.as_ref().unwrap().rows;
    assert_eq!(
        rows,
        &vec![Token {
            host: "GitHub.com".into(),
            username: "alice".into()
        }]
    );
    assert_eq!(panel.take_token_hosts(), None);
    // The helper's name only, never its command (which holds a path).
    let view = panel.tokens.as_ref().unwrap().view();
    assert_eq!(view.name.as_deref(), Some("store"));
    assert_eq!(view.warnings, vec![credentials::STORE_WARNING]);
}

#[test]
fn the_dialog_says_when_no_helper_is_set_up() {
    let (home, _) = home();
    let dir = fixture();
    let mut panel = GitPanel::new(dir.path().to_owned());
    panel.isolate_credentials(home.path());
    drain(&mut panel);
    let status = panel.status.clone().unwrap();
    panel.open_tokens(&status);
    drain(&mut panel);
    let tokens = panel.tokens.as_ref().unwrap();
    assert_eq!(tokens.entries, Some(vec![]));
    assert_eq!(tokens.view().warnings, vec![NO_HELPER]);
    assert_eq!(tokens.view().name, None);
    assert!(tokens.rows.is_empty());
    assert!(panel.dialog_open());
}

#[test]
fn a_repository_that_could_redirect_the_token_is_refused_as_bruno_does() {
    let (home, env) = home();
    store_helper(home.path());
    let dir = fixture();
    let root = dir.path();
    git(
        root,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/team/repo.git",
        ],
    );
    git(root, &["config", "--local", "http.sslVerify", "false"]);
    TEST_ENV.with(|e| *e.borrow_mut() = env.clone());
    let repo = Repo::open(root).unwrap();
    // No token for the host: Git's own settings apply as before.
    let before = credentials::guard(&repo, "origin");
    let mut token = TOKEN.to_owned();
    credentials::approve(&env, "github.com", "bob", &mut token).unwrap();
    let refused = repo.network(&[
        "fetch",
        "--quiet",
        "--",
        "origin",
        "refs/heads/*:refs/remotes/origin/*",
    ]);
    git(root, &["config", "--local", "--unset", "http.sslVerify"]);
    git(
        root,
        &[
            "config",
            "--local",
            "http.https://github.com/.proxy",
            "http://127.0.0.1:9",
        ],
    );
    let proxy = credentials::guard(&repo, "origin");
    git(
        root,
        &[
            "config",
            "--local",
            "--remove-section",
            "http.https://github.com/",
        ],
    );
    let clean = credentials::guard(&repo, "origin");
    TEST_ENV.with(|e| *e.borrow_mut() = Env::default());
    assert_eq!(before, Ok(()));
    assert_eq!(refused, Err(crate::git::credentials::UNSAFE_REPO));
    assert_eq!(proxy, Err(crate::git::credentials::UNSAFE_REPO));
    assert_eq!(clean, Ok(()));
}

/// A user name and token over [credentials::MAX_SECRET] are refused
/// before the helper keeps them; one under it is saved, read back and
/// listed. JS fields are trimmed with JS's white space (U+FEFF too).
#[test]
fn long_tokens_are_refused_up_front_and_js_white_space_is_trimmed() {
    let (home, env) = home();
    let store = store_helper(home.path());
    let mut huge = "t".repeat(credentials::MAX_SECRET);
    assert_eq!(
        credentials::approve(&env, "big.example", "bob", &mut huge),
        Err(credentials::TOO_LONG.into())
    );
    assert!(huge.is_empty(), "the caller's copy is wiped");
    assert!(!fs::read_to_string(&store)
        .unwrap_or_default()
        .contains("big.example"));

    let mut long = format!("\u{FEFF}{}\u{3000}", "t".repeat(200 * 1024));
    let host = credentials::approve(
        &env,
        "\u{FEFF}Big.example\u{A0}",
        "\u{2028}bob\u{FEFF}",
        &mut long,
    )
    .unwrap();
    assert_eq!(host, "big.example");
    assert_eq!(
        credentials::list(&env, &[host]),
        Ok(vec![Token {
            host: "big.example".into(),
            username: "bob".into()
        }])
    );
}

/// A helper answer that isn't UTF-8 leaves out only its own host, named
/// in the list's unreadable hosts.
#[test]
fn an_unreadable_answer_is_noted_for_its_host_only() {
    let (home, env) = home();
    let store = store_helper(home.path());
    fs::write(&store, format!("https://bob:{TOKEN}@good.example\n")).unwrap();
    let script = home.path().join("bad.sh");
    fs::write(
        &script,
        "#!/bin/sh\n[ \"$1\" = get ] || exit 0\nprintf 'username=\\377\\npassword=x\\n'\n",
    )
    .unwrap();
    set_helper(
        home.path(),
        "credential.https://bad.example.helper",
        &format!("!sh '{}'", slashes(&script)),
    );
    let listed =
        credentials::list_all(&env, &["good.example".into(), "bad.example".into()]).unwrap();
    assert_eq!(listed.unreadable, vec!["bad.example".to_owned()]);
    assert_eq!(
        listed.rows,
        vec![Token {
            host: "good.example".into(),
            username: "bob".into()
        }]
    );
}
