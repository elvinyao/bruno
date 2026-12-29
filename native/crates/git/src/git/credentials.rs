//! Access tokens for HTTPS remotes, kept by the user's own Git credential
//! helper (D43): `git credential approve`, `fill` and `reject`, so Bruno
//! itself never writes a token anywhere. Fetch, pull and push find the
//! token through the helpers of the user's own (system and global) Git
//! config; a repository's own config can't name a helper for them. No
//! token is put into a URL, an argument or an environment variable.
//!
//! Git has no command that lists stored credentials, so the dialog asks
//! the helper about the hosts Bruno knows of: the hosts a token was saved
//! for here (a host list kept in the preferences, never a token) and the
//! hosts of the repository's HTTPS remotes.

use std::{
    ffi::OsString,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

use super::{clone::kill_tree, Repo, MISSING};

/// How long a credential helper may take to answer before Bruno stops it;
/// for the dialog's list, how long all its hosts may take together.
pub const TIMEOUT: Duration = Duration::from_secs(20);
/// The most a Git answer may hold; a longer one is not read.
const MAX_OUTPUT: usize = 1024 * 1024;
/// The longest user name and token, together, that Save hands the
/// helper: well within [MAX_OUTPUT], so a saved token can always be read
/// back and listed.
pub const MAX_SECRET: usize = 256 * 1024;

pub const NO_HELPER: &str = "No Git credential helper is set up, so Git can't keep a token. Set credential.helper in your Git config (for example Git Credential Manager, osxkeychain or libsecret), then open this dialog again.";
pub const STORE_WARNING: &str =
    "Git's store helper keeps tokens unencrypted in a file in your home folder.";
pub const HTTP_PATH_WARNING: &str = "credential.useHttpPath is set for this host in your Git config, so Git asks your helper for each repository's path, and a fetch may not find a token saved here for the whole host.";
pub const INCLUDE_WARNING: &str = "Your Git config sets other credential helpers for this repository (includeIf), so fetch, pull and push may not find a token saved here.";
pub(crate) const CONFIG_FAILED: &str =
    "Could not read your Git settings. Check your Git config and this repository's, then try again.";
pub const TIMED_OUT: &str = "Git's credential helper did not answer in time.";
pub const TOO_LONG: &str = "The user name and token are too long (at most 256 KiB together).";
/// A helper's answer that isn't UTF-8, or is longer than [MAX_OUTPUT].
const UNREADABLE: &str = "Git's credential helper gave an answer Bruno can't read.";
const CANCELLED: &str = "Cancelled.";

/// The config keys read here: every credential helper, and useHttpPath.
const KEYS: &str = r"^credential\.(.+\.)?(helper|usehttppath)$";

/// A token the helper holds: its host and user name. The token itself is
/// never kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub host: String,
    pub username: String,
}

/// Extra environment for the Git commands here. Empty in the app; tests
/// point HOME and Git's config at a folder of their own, so the user's
/// Git config and credential store are never touched.
#[derive(Clone, Debug)]
pub struct Env {
    vars: Vec<(OsString, OsString)>,
    timeout: Duration,
    /// Set to stop the helper that is running (the dialog was closed).
    cancel: Option<Arc<AtomicBool>>,
}

impl Default for Env {
    fn default() -> Self {
        Self {
            vars: Vec::new(),
            timeout: TIMEOUT,
            cancel: None,
        }
    }
}

impl Env {
    /// Git with only `home/.gitconfig`: no system config, HOME, USERPROFILE
    /// and XDG_CONFIG_HOME in `home`.
    pub fn isolated(home: &Path) -> Self {
        let pairs: [(&str, OsString); 5] = [
            ("HOME", home.into()),
            ("USERPROFILE", home.into()),
            ("XDG_CONFIG_HOME", home.join(".config").into()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
            ("GIT_CONFIG_GLOBAL", home.join(".gitconfig").into()),
        ];
        Self {
            vars: pairs
                .into_iter()
                .map(|(key, value)| (key.into(), value))
                .collect(),
            ..Self::default()
        }
    }

    /// The same, stopping a helper after `timeout` (tests).
    #[cfg(test)]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The same, stopping the running helper once `cancel` is set.
    pub(crate) fn with_cancel(&self, cancel: Arc<AtomicBool>) -> Self {
        Self {
            cancel: Some(cancel),
            ..self.clone()
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
    }

    fn deadline(&self) -> Instant {
        Instant::now() + self.timeout
    }

    pub(crate) fn apply(&self, cmd: &mut Command) {
        for (key, value) in &self.vars {
            cmd.env(key, value);
        }
    }
}

/// JavaScript's String.prototype.trim: its white space (Unicode's, less
/// U+0085, plus U+FEFF, a byte order mark a paste can carry) off both
/// ends.
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| c == '\u{FEFF}' || (c.is_whitespace() && c != '\u{85}'))
}

/// Bruno's host check (git-panel.js): trimmed, lower case, letters,
/// digits, dots and hyphens with an optional port.
pub fn normalize_host(host: &str) -> Result<String, &'static str> {
    let host = js_trim(host).to_lowercase();
    if valid_host(&host) {
        Ok(host)
    } else {
        Err("Host must look like github.com or git.example.com:8443")
    }
}

/// A host as the credential protocol may carry it here: letters (any
/// case), digits, dots and hyphens, with an optional port.
fn valid_host(host: &str) -> bool {
    let (name, port) = match host.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };
    let name_ok = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    let port_ok = port.is_none_or(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    name_ok && port_ok
}

/// The host Git hands its credential helper for an `https://` remote URL
/// (credential.c's credential_from_url): exactly as written, with its
/// case and any port (`:443` too), after any user name. A helper such as
/// credential-store matches it exactly, so the dialog asks about the same
/// spelling. A host Git would percent-decode, or an IPv6 address, is not
/// listed.
pub fn https_host(url: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let host = authority
        .split_once('@')
        .map_or(authority, |(_, host)| host);
    valid_host(host).then(|| host.to_owned())
}

/// JS `a.localeCompare(b)` (ICU's root collation) for hosts, which hold
/// only letters, digits, `-`, `:` and `.`: punctuation first (`-`, `:`,
/// `.`), then digits, then letters without case; on a tie lower case
/// before upper case.
pub fn host_order(a: &str, b: &str) -> std::cmp::Ordering {
    fn primary(c: char) -> u32 {
        match c {
            '-' => 1,
            ':' => 2,
            '.' => 3,
            '0'..='9' => 10 + (c as u32 - '0' as u32),
            'a'..='z' => 30 + (c as u32 - 'a' as u32),
            'A'..='Z' => 30 + (c as u32 - 'A' as u32),
            _ => 100 + c as u32,
        }
    }
    a.chars()
        .map(primary)
        .cmp(b.chars().map(primary))
        .then_with(|| {
            a.chars()
                .map(|c| c.is_ascii_uppercase())
                .cmp(b.chars().map(|c| c.is_ascii_uppercase()))
        })
        .then_with(|| a.cmp(b))
}

/// Overwrite a secret's bytes before dropping it.
pub fn wipe(secret: &mut String) {
    let mut bytes = std::mem::take(secret).into_bytes();
    wipe_bytes(&mut bytes);
}

fn wipe_bytes(bytes: &mut [u8]) {
    bytes.iter_mut().for_each(|b| *b = 0);
    std::hint::black_box(&bytes);
}

/// A credential-protocol value: one line, no NUL.
fn one_line(value: &str) -> bool {
    !value.contains(['\n', '\r', '\0'])
}

/// A `credential.*helper` or `credential.*.usehttppath` entry of the
/// user's Git config, in Git's order. `value` is None for a bare key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    pub value: Option<String>,
}

impl Entry {
    /// The URL part of `credential.<url>.<name>`, and the name.
    fn parts(&self) -> (Option<&str>, &str) {
        let rest = self.key.strip_prefix("credential.").unwrap_or_default();
        match rest.rsplit_once('.') {
            Some((url, name)) => (Some(url), name),
            None => (None, rest),
        }
    }
}

/// `git config -z --show-scope --get-regexp` output: scope NUL key, then
/// LF value when there is one, NUL.
fn parse_entries(bytes: &[u8]) -> Result<Vec<(String, Entry)>, &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| CONFIG_FAILED)?;
    let fields: Vec<_> = text.split('\0').collect();
    let mut entries = Vec::new();
    for pair in fields.chunks(2) {
        let [scope, entry] = pair else { continue };
        let (key, value) = match entry.split_once('\n') {
            Some((key, value)) => (key, Some(value.to_owned())),
            None => (*entry, None),
        };
        entries.push((
            (*scope).to_owned(),
            Entry {
                key: key.to_owned(),
                value,
            },
        ));
    }
    Ok(entries)
}

fn config_args() -> [&'static str; 6] {
    [
        "config",
        "--show-scope",
        "--includes",
        "-z",
        "--get-regexp",
        KEYS,
    ]
}

/// The credential entries of the user's own Git config (system and
/// global, with includes), read outside any repository: what the dialog's
/// approve, fill and reject use.
pub fn user_entries(env: &Env) -> Result<Vec<Entry>, &'static str> {
    entries_in(env, None)
}

/// The same read inside `repo`, where an `includeIf` of the user's config
/// may add or reset helpers; the repository's own entries are left out.
pub fn user_entries_in(env: &Env, repo: &Path) -> Result<Vec<Entry>, &'static str> {
    entries_in(env, Some(repo))
}

fn entries_in(env: &Env, dir: Option<&Path>) -> Result<Vec<Entry>, &'static str> {
    let ran = run(env, dir, &config_args(), None, env.deadline()).map_err(|error| match error {
        UNREADABLE => CONFIG_FAILED,
        error => error,
    })?;
    let entries = match ran {
        Ran::Done(text) => parse_entries(text.as_bytes())?,
        // No such key.
        Ran::Exit(Some(1)) => Vec::new(),
        Ran::Exit(_) => return Err(CONFIG_FAILED),
    };
    Ok(user_scope(entries))
}

fn user_scope(entries: Vec<(String, Entry)>) -> Vec<Entry> {
    entries
        .into_iter()
        .filter(|(scope, _)| matches!(scope.as_str(), "system" | "global"))
        .map(|(_, entry)| entry)
        .collect()
}

/// How a fetch, pull or push in a repository is given the user's own
/// credential helpers: `-c` arguments (any Git), or GIT_CONFIG_COUNT
/// entries (Git 2.31 and later) when a key holds `=`, which `-c` can't
/// carry.
#[derive(Debug, Default)]
pub(crate) struct Helpers {
    pub(crate) args: Vec<String>,
    pub(crate) env: Vec<(String, String)>,
}

/// The helper settings for a fetch, pull or push in `repo`: the helper
/// list is reset, then the helpers of the user's own config (system and
/// global, includes and includeIf as Git reads them in this repository)
/// are given again, in Git's order, after every config file. A helper
/// that the repository's own config names (`credential.helper`,
/// `credential.<url>.helper`, also through include.path or includeIf) is
/// dropped, so it never receives the token on store or erase.
pub(crate) fn helpers_for(repo: &Repo) -> Result<Helpers, &'static str> {
    let output = repo
        .command(&config_args())
        .stdout(Stdio::piped())
        .output()
        .map_err(|_| MISSING)?;
    let entries = match output.status.code() {
        Some(0) => parse_entries(&output.stdout)?,
        Some(1) => Vec::new(),
        _ => return Err(CONFIG_FAILED),
    };
    let mut pairs = vec![("credential.helper".to_owned(), String::new())];
    for entry in user_scope(entries) {
        if entry.parts().1 != "helper" {
            continue;
        }
        // A bare key is an error to Git; it names no helper.
        if let Some(value) = entry.value {
            pairs.push((entry.key, value));
        }
    }
    let mut helpers = Helpers::default();
    if pairs.iter().any(|(key, _)| key.contains('=')) {
        helpers.env = vec![("GIT_CONFIG_COUNT".to_owned(), pairs.len().to_string())];
        for (i, (key, value)) in pairs.into_iter().enumerate() {
            helpers.env.push((format!("GIT_CONFIG_KEY_{i}"), key));
            helpers.env.push((format!("GIT_CONFIG_VALUE_{i}"), value));
        }
    } else {
        for (key, value) in pairs {
            helpers.args.push("-c".into());
            helpers.args.push(format!("{key}={value}"));
        }
    }
    Ok(helpers)
}

/// Whether a `credential.<url>` part applies to `https://{host}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Applies {
    Yes,
    /// Only to some requests on that host (a user name or a path), or
    /// Bruno can't tell.
    Maybe,
    No,
}

/// Git's matching of a config URL to a credential (urlmatch.c, and
/// credential.c's match_partial_url for a URL without a scheme), for a
/// request to `https://{host}` with no path or user name. Without a host
/// only `credential.<name>` applies.
fn applies(url: Option<&str>, host: Option<&str>) -> Applies {
    let Some(url) = url else {
        return Applies::Yes;
    };
    let Some(host) = host else {
        return Applies::No;
    };
    let (scheme, rest) = match url.split_once("://") {
        Some((scheme, rest)) => (Some(scheme), rest),
        None => (None, url),
    };
    if scheme.is_some_and(|s| !s.eq_ignore_ascii_case("https")) {
        return Applies::No;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    let (user, name) = match authority.split_once('@') {
        Some((user, name)) => (Some(user), name),
        None => (None, authority),
    };
    let matched = match scheme {
        // Partial: compared as the credential protocol does, exactly.
        None => name == host,
        Some(_) if name.contains(['%', '[']) => return Applies::Maybe,
        Some(_) => same_host(name, host),
    };
    if !matched {
        Applies::No
    } else if user.is_some() || !path.trim_matches('/').is_empty() {
        Applies::Maybe
    } else {
        Applies::Yes
    }
}

/// urlmatch's host and port comparison: no case, `*` for a whole label,
/// the default port 443 when none is given.
fn same_host(pattern: &str, host: &str) -> bool {
    fn split(host: &str) -> (String, &str) {
        match host.rsplit_once(':') {
            Some((name, port)) if !port.is_empty() => (name.to_ascii_lowercase(), port),
            Some((name, _)) => (name.to_ascii_lowercase(), "443"),
            None => (host.to_ascii_lowercase(), "443"),
        }
    }
    let (pattern, pattern_port) = split(pattern);
    let (host, port) = split(host);
    let labels: Vec<_> = pattern.trim_end_matches('.').split('.').collect();
    let wanted: Vec<_> = host.trim_end_matches('.').split('.').collect();
    pattern_port.trim_start_matches('0') == port.trim_start_matches('0')
        && labels.len() == wanted.len()
        && labels
            .iter()
            .zip(&wanted)
            .all(|(label, want)| *label == "*" || label == want)
}

/// A helper Git would run for `https://{host}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Helper {
    pub command: String,
    /// Applies to every request on the host, not only to some paths or
    /// user names.
    pub sure: bool,
}

/// Git's helper list for `https://{host}` (None: before a host is typed,
/// only `credential.helper`): the entries in order, an empty value
/// clearing the list so far. An entry that only may apply never clears
/// it.
pub fn helpers(entries: &[Entry], host: Option<&str>) -> Vec<Helper> {
    let mut list: Vec<Helper> = Vec::new();
    for entry in entries {
        let (url, name) = entry.parts();
        let Some(value) = &entry.value else { continue };
        if name != "helper" {
            continue;
        }
        match applies(url, host) {
            Applies::Yes if value.is_empty() => list.clear(),
            Applies::Yes => list.push(Helper {
                command: value.clone(),
                sure: true,
            }),
            Applies::Maybe if !value.is_empty() => list.push(Helper {
                command: value.clone(),
                sure: false,
            }),
            _ => {}
        }
    }
    list
}

/// Whether `credential.useHttpPath` is (or may be) on for `https://{host}`:
/// then a fetch asks with the repository's path, and a helper that keeps
/// paths apart won't give it a token saved here for the host alone.
pub fn uses_http_path(entries: &[Entry], host: Option<&str>) -> bool {
    let mut on = false;
    let mut maybe = false;
    for entry in entries {
        let (url, name) = entry.parts();
        if name != "usehttppath" {
            continue;
        }
        let value = git_bool(entry.value.as_deref());
        match applies(url, host) {
            Applies::Yes => on = value,
            Applies::Maybe => maybe |= value,
            Applies::No => {}
        }
    }
    on || maybe
}

/// Git's boolean: a bare key, true/yes/on or a non-zero number.
fn git_bool(value: Option<&str>) -> bool {
    let Some(value) = value else { return true };
    let value = value.trim().to_ascii_lowercase();
    matches!(value.as_str(), "true" | "yes" | "on") || value.parse::<i64>().is_ok_and(|n| n != 0)
}

/// The words of a helper command, quotes taken off.
fn words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut quoted = false;
    for c in command.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                quoted = true;
            }
            None if c.is_whitespace() => {
                if quoted || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                quoted = false;
            }
            None => word.push(c),
        }
    }
    if quoted || !word.is_empty() {
        words.push(word);
    }
    words
}

fn basename(word: &str) -> &str {
    word.rsplit(['/', '\\']).next().unwrap_or(word)
}

/// The name the dialog shows for a helper: the last path part of its
/// first word, never the whole command (which may hold paths or options).
pub fn helper_name(command: &str) -> String {
    let command = command.trim();
    let command = command.strip_prefix('!').unwrap_or(command);
    words(command)
        .first()
        .map(|word| basename(word).to_owned())
        .unwrap_or_default()
}

/// Whether a helper is Git's plaintext store: `store …`, a path to
/// git-credential-store, or a shell command running it.
pub fn is_store(command: &str) -> bool {
    let command = command.trim();
    let shell = command.strip_prefix('!');
    let words = words(shell.unwrap_or(command));
    let names: Vec<_> = words.iter().map(|word| program(word)).collect();
    let path = words.first().is_some_and(|w| w.contains(['/', '\\']));
    if shell.is_none() && !path {
        // Git runs `git credential-<first word>`.
        return names.first().is_some_and(|n| n == "store");
    }
    names.iter().any(|n| n == "git-credential-store") || runs_git_store(&words)
}

/// A word as a program name: its file name, lower case, without `.exe`.
fn program(word: &str) -> String {
    let base = basename(word).to_ascii_lowercase();
    base.strip_suffix(".exe").map(str::to_owned).unwrap_or(base)
}

/// Whether shell words run `git … credential-store`, with any of Git's
/// own options (`-c x=y`, `--no-pager`, `-C dir` …) before the command.
fn runs_git_store(words: &[String]) -> bool {
    // Git's options that take the next word as their value.
    const VALUED: [&str; 9] = [
        "-c",
        "-C",
        "--git-dir",
        "--work-tree",
        "--namespace",
        "--config-env",
        "--super-prefix",
        "--attr-source",
        "--list-cmds",
    ];
    words.iter().enumerate().any(|(i, word)| {
        if program(word) != "git" {
            return false;
        }
        let mut rest = words[i + 1..].iter();
        while let Some(word) = rest.next() {
            if VALUED.contains(&word.as_str()) {
                rest.next();
            } else if !word.starts_with('-') {
                return word.eq_ignore_ascii_case("credential-store");
            }
        }
        false
    })
}

/// The name of the helper used for hosts without a host-specific one.
#[cfg(test)]
pub fn default_helper(env: &Env) -> Result<Option<String>, &'static str> {
    let entries = user_entries(env)?;
    Ok(helpers(&entries, None)
        .first()
        .map(|helper| helper_name(&helper.command)))
}

/// A credential request: preallocated, so no reallocation leaves a partial
/// copy of the token behind.
fn request(host: &str, username: Option<&str>, token: Option<&str>) -> String {
    let len = "protocol=https\nhost=\n\n".len()
        + host.len()
        + username.map_or(0, |u| "username=\n".len() + u.len())
        + token.map_or(0, |t| "password=\n".len() + t.len());
    let mut text = String::with_capacity(len);
    text.push_str("protocol=https\nhost=");
    text.push_str(host);
    text.push('\n');
    if let Some(username) = username {
        text.push_str("username=");
        text.push_str(username);
        text.push('\n');
    }
    if let Some(token) = token {
        text.push_str("password=");
        text.push_str(token);
        text.push('\n');
    }
    text.push('\n');
    debug_assert_eq!(text.len(), len);
    text
}

/// What the helper holds for `host` (and `username`, when given): the user
/// name and the token. None when it holds nothing.
fn lookup(
    env: &Env,
    host: &str,
    username: Option<&str>,
    deadline: Instant,
) -> Result<Option<(String, String)>, &'static str> {
    let mut input = request(host, username, None);
    let Ran::Done(mut text) = run(
        env,
        None,
        &["credential", "fill"],
        Some(&mut input),
        deadline,
    )?
    else {
        return Ok(None);
    };
    let mut user = None;
    let mut token = None;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("username=") {
            user = Some(value.to_owned());
        } else if let Some(value) = line.strip_prefix("password=") {
            token = Some(value.to_owned());
        }
    }
    wipe(&mut text);
    Ok(match (user, token) {
        (Some(user), Some(token)) if !user.is_empty() && !token.is_empty() => Some((user, token)),
        (_, Some(mut token)) => {
            wipe(&mut token);
            None
        }
        _ => None,
    })
}

fn fill_by(env: &Env, host: &str, deadline: Instant) -> Result<Option<String>, &'static str> {
    Ok(lookup(env, host, None, deadline)?.map(|(user, mut token)| {
        wipe(&mut token);
        user
    }))
}

/// The user name the helper holds a token for at `host`.
#[cfg(test)]
pub fn fill(env: &Env, host: &str) -> Result<Option<String>, &'static str> {
    fill_by(env, host, env.deadline())
}

/// What the dialog lists: the tokens the helper holds, sorted by host as
/// JS sorts them (localeCompare), and the hosts whose answer couldn't be
/// read (left out, so one bad answer doesn't hide the others).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listed {
    pub rows: Vec<Token>,
    pub unreadable: Vec<String>,
}

/// The tokens the helper holds for `hosts` ([list_all] without the
/// unreadable hosts).
#[cfg(test)]
pub fn list(env: &Env, hosts: &[String]) -> Result<Vec<Token>, &'static str> {
    list_all(env, hosts).map(|listed| listed.rows)
}

/// The tokens the helper holds for `hosts`. All hosts together get the
/// environment's timeout ([TIMEOUT]); a timeout, a cancel or a missing
/// Git fails the whole list, an unreadable answer only its host.
pub fn list_all(env: &Env, hosts: &[String]) -> Result<Listed, &'static str> {
    // Hosts come from the preferences file too: only well-formed ones
    // reach the credential protocol.
    let mut hosts: Vec<_> = hosts
        .iter()
        .filter(|host| valid_host(host))
        .cloned()
        .collect();
    hosts.sort();
    hosts.dedup();
    let deadline = env.deadline();
    let mut listed = Listed::default();
    for host in hosts {
        match fill_by(env, &host, deadline) {
            Ok(Some(username)) => listed.rows.push(Token { host, username }),
            Ok(None) => {}
            Err(UNREADABLE) => listed.unreadable.push(host),
            Err(error) => return Err(error),
        }
    }
    listed.rows.sort_by(|a, b| host_order(&a.host, &b.host));
    listed.unreadable.sort_by(|a, b| host_order(a, b));
    Ok(listed)
}

/// Bruno's Save token: check the fields as Bruno does, then hand the token
/// to the helper on stdin and read it back. Returns the normalized host.
pub fn approve(
    env: &Env,
    host: &str,
    username: &str,
    token: &mut String,
) -> Result<String, String> {
    let host = normalize_host(host)?;
    let username = js_trim(username);
    if username.is_empty() {
        return Err("Username is required".into());
    }
    let mut secret = js_trim(token).to_owned();
    wipe(token);
    let result = save(env, &host, username, &secret);
    wipe(&mut secret);
    result.map(|()| host)
}

fn save(env: &Env, host: &str, username: &str, token: &str) -> Result<(), String> {
    if token.is_empty() {
        return Err("Token is required".into());
    }
    if !one_line(username) || !one_line(token) {
        return Err("The user name and the token must each be on one line.".into());
    }
    // Refused before the helper keeps it: a longer answer couldn't be
    // read back, and the token would be kept but never listed.
    if username.len() + token.len() > MAX_SECRET {
        return Err(TOO_LONG.into());
    }
    if helpers(&user_entries(env)?, Some(host)).is_empty() {
        return Err(NO_HELPER.into());
    }
    let mut input = request(host, Some(username), Some(token));
    let stored = run(
        env,
        None,
        &["credential", "approve"],
        Some(&mut input),
        env.deadline(),
    )?;
    if !matches!(stored, Ran::Done(_)) {
        return Err("Git's credential helper did not save the token.".into());
    }
    match lookup(env, host, Some(username), env.deadline())? {
        Some((_, mut kept)) => {
            let same = kept == token;
            wipe(&mut kept);
            if same {
                Ok(())
            } else {
                Err(format!("Your Git credential helpers return another token for {username} on {host}. Remove the older token, then save again."))
            }
        }
        None => Err(
            "Your Git credential helper did not keep the token. Check credential.helper in your Git config."
                .into(),
        ),
    }
}

/// Bruno's remove icon: ask the helper to forget `username`'s token on
/// `host` (as listed).
pub fn reject(env: &Env, host: &str, username: &str) -> Result<(), String> {
    if !valid_host(host) || !one_line(username) {
        return Err("Could not update access tokens".into());
    }
    let mut input = request(host, Some(username), None);
    let ran = run(
        env,
        None,
        &["credential", "reject"],
        Some(&mut input),
        env.deadline(),
    )?;
    if !matches!(ran, Ran::Done(_)) {
        return Err("Git's credential helper did not remove the token.".into());
    }
    if let Some((_, mut token)) = lookup(env, host, Some(username), env.deadline())? {
        wipe(&mut token);
        return Err(format!(
            "Your Git credential helper still has a token for {host}."
        ));
    }
    Ok(())
}

/// How a Git command ended: its stdout when it exited with 0, its exit
/// code otherwise.
enum Ran {
    Done(String),
    Exit(Option<i32>),
}

/// Run `git args` with `input` on stdin (wiped once written): outside any
/// repository, or in `dir`. Stopped at `deadline`, or once the
/// environment's cancel flag is set, with every process it started.
fn run(
    env: &Env,
    dir: Option<&Path>,
    args: &[&str],
    input: Option<&mut String>,
    deadline: Instant,
) -> Result<Ran, &'static str> {
    const FAILED: &str = "Could not reach Git's credential helper.";
    if env.cancelled() {
        return Err(CANCELLED);
    }
    let scratch = match dir {
        Some(_) => None,
        None => Some(
            tempfile::Builder::new()
                .prefix("bruno-git-")
                .tempdir()
                .map_err(|_| FAILED)?,
        ),
    };
    let root = match (&scratch, dir) {
        (Some(scratch), _) => scratch.path(),
        (None, Some(dir)) => dir,
        (None, None) => return Err(FAILED),
    };
    let repo = Repo {
        root: root.to_owned(),
        index: None,
    };
    // Never let a helper ask: on a terminal, through an askpass program
    // or (Git 2.46 and later) through its own window.
    let mut full = vec!["-c", "credential.interactive=false"];
    full.extend_from_slice(args);
    let mut cmd = repo.command(&full);
    // Outside a repository, never read one's own config, which could name
    // a helper that sends the token elsewhere.
    if let Some(parent) = scratch.as_ref().and_then(|s| s.path().parent()) {
        cmd.env("GIT_CEILING_DIRECTORIES", parent);
    }
    env.apply(&mut cmd);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| MISSING)?;
    if let Some(input) = input {
        let written = child
            .stdin
            .take()
            .map(|mut stdin| stdin.write_all(input.as_bytes()));
        wipe(input);
        if !matches!(written, Some(Ok(()))) {
            kill_tree(&mut child);
            return Err(FAILED);
        }
    }
    let stdout = child.stdout.take().ok_or(FAILED)?;
    let (sender, received) = mpsc::channel();
    thread::spawn(move || {
        // Room for the whole answer up front: no reallocation leaves a
        // copy of a token behind.
        let mut bytes = Vec::with_capacity(MAX_OUTPUT + 64);
        let mut stdout = stdout;
        let read = (&mut stdout)
            .take(MAX_OUTPUT as u64 + 1)
            .read_to_end(&mut bytes);
        let long = bytes.len() > MAX_OUTPUT;
        if long {
            // Read the rest away, so Git isn't left waiting to write it.
            let mut chunk = [0u8; 4096];
            while matches!(stdout.read(&mut chunk), Ok(n) if n > 0) {}
            wipe_bytes(&mut chunk);
        }
        if read.is_err() || long {
            wipe_bytes(&mut bytes);
        }
        let answer = match read {
            Ok(_) if long => Err(UNREADABLE),
            Ok(_) => Ok(bytes),
            Err(_) => Err(FAILED),
        };
        if let Err(mpsc::SendError(Ok(mut bytes))) = sender.send(answer) {
            wipe_bytes(&mut bytes);
        }
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if env.cancelled() => {
                kill_tree(&mut child);
                return Err(CANCELLED);
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                kill_tree(&mut child);
                return Err(TIMED_OUT);
            }
            Err(_) => {
                kill_tree(&mut child);
                return Err(FAILED);
            }
        }
    };
    let bytes = received
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or(Err(FAILED));
    if !status.success() {
        if let Ok(mut bytes) = bytes {
            wipe_bytes(&mut bytes);
        }
        return Ok(Ran::Exit(status.code()));
    }
    String::from_utf8(bytes?).map(Ran::Done).map_err(|e| {
        wipe_bytes(&mut e.into_bytes());
        UNREADABLE
    })
}

/// Bruno's TOKEN_UNSAFE_KEY: repository settings that could send a token
/// to another server (a proxy, TLS checks or CA, an address override).
fn unsafe_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    let parts: Vec<_> = key.split('.').collect();
    let last = parts.last().copied().unwrap_or_default();
    (parts.len() >= 2
        && parts[0] == "http"
        && [
            "proxy",
            "sslverify",
            "sslcainfo",
            "sslcapath",
            "curloptresolve",
        ]
        .contains(&last))
        || (parts.len() >= 3 && parts[0] == "remote" && last == "proxy")
}

pub(crate) const UNSAFE_REPO: &str = "This repository's own Git settings set a proxy, TLS or address override, which could send your access token to another server. Remove that setting from the repository's Git config, or remove the saved token for this host, then try again.";

/// Bruno's assertRepoConfigSafeForToken, before a fetch, pull or push to
/// `remote` (a remote name or URL): refused when the repository's own
/// config (which travels with a copied folder) sets an [unsafe_key] and
/// the helpers that fetch will use ([helpers_for]: the user's system and
/// global config as Git reads it in this repository, includeIf too)
/// hold a token for one of the remote's HTTPS URLs; also when that config
/// can't be read or the helpers can't be asked. The user's global and
/// system config are trusted.
pub(crate) fn guard(repo: &Repo, remote: &str) -> Result<(), &'static str> {
    let config = repo
        .read(&["config", "--list", "--show-scope", "--includes", "-z"])
        .map_err(|_| CONFIG_FAILED)?;
    let config = String::from_utf8_lossy(&config);
    // -z: scope NUL key LF value NUL
    let fields: Vec<_> = config.split('\0').collect();
    let risky = fields.chunks(2).any(|pair| {
        let [scope, entry] = pair else { return false };
        let key = entry.split('\n').next().unwrap_or_default();
        matches!(*scope, "local" | "worktree") && unsafe_key(key)
    });
    if !risky {
        return Ok(());
    }
    let urls = if remote.contains("://") {
        vec![remote.to_owned()]
    } else {
        let mut urls = Vec::new();
        for args in [
            ["remote", "get-url", "--all", remote].as_slice(),
            ["remote", "get-url", "--push", "--all", remote].as_slice(),
        ] {
            if let Ok(text) = repo.line(args) {
                urls.extend(text.lines().map(str::to_owned));
            }
        }
        urls
    };
    let helpers = helpers_for(repo).map_err(|_| UNSAFE_REPO)?;
    for url in urls.iter().filter(|url| https_host(url).is_some()) {
        if !matches!(holds_token(repo, &helpers, url), Ok(false)) {
            return Err(UNSAFE_REPO);
        }
    }
    Ok(())
}

/// Whether `helpers` (a fetch's own list) give a token for `url`, asked
/// as the fetch asks: inside the repository, with the whole URL.
fn holds_token(repo: &Repo, helpers: &Helpers, url: &str) -> Result<bool, &'static str> {
    if !one_line(url) {
        return Err(UNREADABLE);
    }
    let env = Env {
        vars: helpers
            .env
            .iter()
            .map(|(key, value)| (key.into(), value.into()))
            .collect(),
        ..Env::default()
    };
    let mut args: Vec<&str> = helpers.args.iter().map(String::as_str).collect();
    args.extend(["credential", "fill"]);
    let mut input = String::with_capacity(url.len() + 6);
    input.push_str("url=");
    input.push_str(url);
    input.push_str("\n\n");
    let Ran::Done(mut text) = run(
        &env,
        Some(&repo.root),
        &args,
        Some(&mut input),
        env.deadline(),
    )?
    else {
        return Ok(false);
    };
    let found = text.lines().any(|line| {
        line.strip_prefix("password=")
            .is_some_and(|p| !p.is_empty())
    });
    wipe(&mut text);
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, value: &str) -> Entry {
        Entry {
            key: key.into(),
            value: Some(value.into()),
        }
    }

    #[test]
    fn config_urls_match_as_git_matches_them() {
        let host = Some("github.com");
        for (url, want) in [
            ("https://github.com", Applies::Yes),
            ("https://GitHub.com/", Applies::Yes),
            ("https://github.com:443", Applies::Yes),
            ("https://*.com", Applies::Yes),
            ("HTTPS://github.com", Applies::Yes),
            ("https://github.com:8443", Applies::No),
            ("http://github.com", Applies::No),
            ("https://gitlab.com", Applies::No),
            ("https://example.github.com", Applies::No),
            ("https://github.com/team", Applies::Maybe),
            ("https://bob@github.com", Applies::Maybe),
            ("github.com", Applies::Yes),
            ("GitHub.com", Applies::No),
            ("github.com/team", Applies::Maybe),
        ] {
            assert_eq!(applies(Some(url), host), want, "{url}");
        }
        assert_eq!(applies(None, None), Applies::Yes);
        assert_eq!(applies(Some("https://github.com"), None), Applies::No);
    }

    #[test]
    fn helper_lists_honour_resets_in_order() {
        let entries = vec![
            entry("credential.helper", "store"),
            entry("credential.https://github.com.helper", ""),
            entry("credential.https://github.com/team.helper", ""),
            entry("credential.https://github.com.helper", "manager"),
            entry("credential.https://github.com/team.helper", "/opt/x"),
        ];
        assert_eq!(
            helpers(&entries, Some("github.com")),
            vec![
                Helper {
                    command: "manager".into(),
                    sure: true
                },
                Helper {
                    command: "/opt/x".into(),
                    sure: false
                }
            ]
        );
        assert_eq!(helpers(&entries, None).len(), 1);
        assert_eq!(helpers(&entries, Some("gitlab.com")).len(), 1);
        let reset = vec![
            entry("credential.helper", "store"),
            entry("credential.helper", ""),
        ];
        assert!(helpers(&reset, None).is_empty());
    }

    #[test]
    fn store_helpers_are_recognised_in_every_spelling() {
        for store in [
            "store",
            "store --file=\"/tmp/x\"",
            "!git credential-store --file ~/.c",
            "!/usr/bin/git credential-store",
            "/usr/lib/git-core/git-credential-store",
            "\"C:/Program Files/Git/mingw64/libexec/git-core/git-credential-store.exe\"",
        ] {
            assert!(is_store(store), "{store}");
        }
        for other in [
            "manager",
            "osxkeychain",
            "cache --timeout 30",
            // Mentions store, but runs no store.
            "!f() { echo store; }; f",
            "/usr/bin/git-credential-libsecret",
        ] {
            assert!(!is_store(other), "{other}");
        }
    }

    #[test]
    fn store_behind_git_options_is_recognised() {
        for store in [
            "!git -C /a/b credential-store",
            "!git --git-dir=/x/.git --no-pager -c a.b=c/d credential-store --file /tmp/x",
            "!/usr/bin/git.exe --exec-path=/usr/lib Credential-Store",
            "!git --work-tree /w credential-store",
        ] {
            assert!(is_store(store), "{store}");
        }
        for other in [
            "!git -c credential-store x",
            "!git config credential-store",
            "!git --no-pager",
        ] {
            assert!(!is_store(other), "{other}");
        }
    }

    #[test]
    fn js_trim_matches_string_prototype_trim() {
        assert_eq!(
            js_trim("\u{FEFF} \t\u{A0}\u{2028}\u{3000}x y\u{200A}\n"),
            "x y"
        );
        // U+0085 is not white space to JS.
        assert_eq!(js_trim("\u{85}x\u{85}"), "\u{85}x\u{85}");
        // Nor is U+200B.
        assert_eq!(js_trim("\u{200B}x"), "\u{200B}x");
    }

    #[test]
    fn hosts_sort_as_locale_compare_sorts_them() {
        let mut hosts = vec![
            "b.example",
            "a-b.example",
            "a.example.org",
            "A.example",
            "a.example:8443",
            "a1.example",
            "a.example",
        ];
        hosts.sort_by(|a, b| host_order(a, b));
        assert_eq!(
            hosts,
            vec![
                "a-b.example",
                "a.example",
                "A.example",
                "a.example:8443",
                "a.example.org",
                "a1.example",
                "b.example"
            ]
        );
    }

    #[test]
    fn only_the_helpers_name_is_shown() {
        assert_eq!(helper_name("manager"), "manager");
        assert_eq!(
            helper_name("/usr/local/bin/git-credential-manager --no-ui"),
            "git-credential-manager"
        );
        assert_eq!(
            helper_name("\"C:/Program Files/Git/git-credential-manager.exe\" -v"),
            "git-credential-manager.exe"
        );
        assert_eq!(helper_name("store --file=/home/me/secret"), "store");
        assert_eq!(helper_name("!f() { cat; }; f"), "f()");
    }

    #[test]
    fn use_http_path_is_found_for_the_host() {
        let on = vec![entry("credential.usehttppath", "true")];
        assert!(uses_http_path(&on, Some("github.com")));
        let off_again = vec![
            entry("credential.usehttppath", "true"),
            entry("credential.https://github.com.usehttppath", "false"),
        ];
        assert!(!uses_http_path(&off_again, Some("github.com")));
        assert!(uses_http_path(&off_again, Some("gitlab.com")));
        let bare = vec![Entry {
            key: "credential.https://github.com.usehttppath".into(),
            value: None,
        }];
        assert!(uses_http_path(&bare, Some("github.com")));
        assert!(!uses_http_path(&bare, None));
    }

    #[test]
    fn requests_fit_their_allocation() {
        let text = request("h.example:1", Some("bob"), Some("tok"));
        assert_eq!(
            text,
            "protocol=https\nhost=h.example:1\nusername=bob\npassword=tok\n\n"
        );
        assert_eq!(request("h", None, None), "protocol=https\nhost=h\n\n");
    }
}
