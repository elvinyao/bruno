use std::{
    collections::hash_map::RandomState, hash::BuildHasher, path::Path, process::Stdio,
    sync::LazyLock,
};

use super::{worktree_lock, Repo, Result, Status, FAILED, INVALID, STALE};

#[derive(Debug, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    pub url: Option<String>,
    pub fetchable: bool,
    pub editable: bool,
    pub removable: bool,
    // Detect external changes even when the endpoint is hidden from the UI.
    version: u64,
}

#[derive(Debug)]
pub enum RemoteEdit {
    Add(String, String),
    Set(String, String),
    Remove(String),
}

pub fn valid_remote(name: &str) -> bool {
    name.as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && !name.contains("..")
        && !name.ends_with(['.'])
        && !name.ends_with(".lock")
}

/// The drive path of a `file://` URL's rest on Windows: `/C:/repo` is
/// `C:/repo` and `/C:` is `C:`; anything else (`xC:/repo`, `/C:repo`,
/// `/1:/repo`) is no drive path. Plain string work, the same everywhere.
pub(crate) fn file_drive_path(rest: &str) -> Option<&str> {
    let bytes = rest.as_bytes();
    (bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
        && (bytes.len() == 3 || bytes[3] == b'/'))
        .then(|| &rest[1..])
}

// Permit ordinary HTTPS, Git-over-SSH and absolute local repository paths.
// Treat unrecognized or credential-bearing configured URLs as opaque.
pub fn clean_url(url: &str) -> bool {
    if url.is_empty() || url.contains(['?', '#', '%', '\0']) || url.chars().any(char::is_control) {
        return false;
    }
    let local = match url.strip_prefix("file://") {
        // file:///C:/repo on Windows names the drive path C:/repo.
        Some(rest) if cfg!(windows) => file_drive_path(rest).unwrap_or(rest),
        Some(rest) => rest,
        None => url,
    };
    if Path::new(local).is_absolute() {
        return !local.contains('@') && !local.contains("://") && !local.starts_with("//");
    }
    if url.chars().any(char::is_whitespace) || url.contains('\\') {
        return false;
    }
    let (host, path) = if let Some(scp) = url.strip_prefix("git@") {
        let Some(parts) = scp.split_once(':') else {
            return false;
        };
        parts
    } else {
        let location = if let Some(s) = url.strip_prefix("https://") {
            s
        } else if let Some(s) = url.strip_prefix("ssh://") {
            s.strip_prefix("git@").unwrap_or(s)
        } else {
            return false;
        };
        let Some((authority, path)) = location.split_once('/') else {
            return false;
        };
        let host = match authority.split_once(':') {
            Some((host, port)) if port.parse::<u16>().is_ok_and(|n| n > 0) => host,
            Some(_) => return false,
            None => authority,
        };
        (host, path)
    };
    !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && !host.starts_with('-')
        && !path.is_empty()
        && !path.starts_with('-')
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._~-/+".contains(&b))
}

impl Repo {
    pub fn can_init(&self) -> bool {
        // Git may reject discovery because a parent repository is inaccessible,
        // unsafe or has a broken gitfile. Never initialize a nested repo there.
        self.root.is_dir()
            && self.root.ancestors().all(|folder| {
                std::fs::symlink_metadata(folder.join(".git"))
                    .is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound)
            })
            && self.run(&["rev-parse", "--absolute-git-dir"]).is_err()
    }

    pub fn init(&self, expected: &Path) -> Result<&'static str> {
        let lock = worktree_lock(&self.root.join(".git"))?;
        let _guard = lock.lock().map_err(|_| FAILED)?;
        if self.root != expected || !self.can_init() {
            return Err("Directory changed or is already in a repository. Refresh first.");
        }
        self.run(&["init", "--quiet", "--initial-branch=main"])?;
        Ok("Initialized repository on main")
    }

    pub(super) fn remotes(&self) -> Result<Vec<Remote>> {
        static KEY: LazyLock<RandomState> = LazyLock::new(RandomState::new);
        // Read configured URLs directly. 'remote -v' expands insteadOf rules
        // and may include authentication material absent from the stored URL.
        let output = self
            .command(&["config", "--null", "--get-regexp", r"^remote\..*\."])
            .stdout(Stdio::piped())
            .output()
            .map_err(|_| FAILED)?;
        if output.status.code() == Some(1) {
            return Ok(Vec::new());
        }
        if !output.status.success() {
            return Err(FAILED);
        }
        let mut entries = std::collections::BTreeMap::new();
        for item in output
            .stdout
            .split(|b| *b == 0)
            .filter(|row| !row.is_empty())
        {
            let mut pair = item.splitn(2, |b| *b == b'\n');
            let key = std::str::from_utf8(pair.next().ok_or(INVALID)?).map_err(|_| INVALID)?;
            let Some((name, field)) = key
                .strip_prefix("remote.")
                .and_then(|key| key.rsplit_once('.'))
            else {
                continue;
            };
            if !valid_remote(name) {
                continue;
            }
            entries
                .entry(name)
                .or_insert_with(Vec::new)
                .push((field, pair.next().unwrap_or_default()));
        }
        let mut result = Vec::new();
        for (name, fields) in entries {
            let values = |key| {
                fields
                    .iter()
                    .filter_map(move |(field, value)| (*field == key).then_some(*value))
                    .collect::<Vec<_>>()
            };
            let urls = values("url");
            let url = match urls.as_slice() {
                [value] => std::str::from_utf8(value)
                    .ok()
                    .filter(|v| clean_url(v))
                    .map(str::to_owned),
                _ => None,
            };
            let mapping = format!("+refs/heads/*:refs/remotes/{name}/*");
            let standard = values("fetch") == [mapping.as_bytes()] && values("mirror").is_empty();
            let editable = urls.len() == 1 && values("pushurl").is_empty();
            result.push(Remote {
                name: name.to_owned(),
                fetchable: standard && url.is_some(),
                editable,
                removable: standard,
                url,
                version: KEY.hash_one(fields),
            });
        }
        Ok(result)
    }

    pub(super) fn edit_remote(&self, status: &Status, edit: &RemoteEdit) -> Result<&'static str> {
        if !status.prefix.is_empty() || status.operation || status.conflicts > 0 {
            return Err("Manage remotes at the repository root after finishing active operations.");
        }
        let name = match edit {
            RemoteEdit::Add(name, url) | RemoteEdit::Set(name, url) => {
                if !clean_url(url) {
                    return Err(
                        "Use a clean HTTPS, SSH or local URL without embedded credentials.",
                    );
                }
                name
            }
            RemoteEdit::Remove(name) => name,
        };
        if !valid_remote(name) {
            return Err("Invalid remote name.");
        }
        let existing = status.remotes.iter().find(|r| &r.name == name);
        match edit {
            RemoteEdit::Add(_, url) if existing.is_none() => {
                self.run(&["remote", "add", name, url])?;
                Ok("Remote added")
            }
            RemoteEdit::Set(_, url) if existing.is_some_and(|r| r.editable) => {
                self.run(&["remote", "set-url", name, url])?;
                Ok("Remote updated")
            }
            RemoteEdit::Remove(_) if existing.is_some_and(|r| r.removable) => {
                self.run(&["remote", "remove", name])?;
                Ok("Remote removed")
            }
            _ => Err(STALE),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::file_drive_path;

    #[test]
    fn file_urls_name_a_drive_only_after_a_slash() {
        assert_eq!(file_drive_path("/C:/repo"), Some("C:/repo"));
        assert_eq!(file_drive_path("/d:/"), Some("d:/"));
        assert_eq!(file_drive_path("/C:"), Some("C:"));
        for no in [
            "xC:/repo", "C:/repo", "/C:repo", "/1:/repo", "//C:/x", "/", "", "/C",
        ] {
            assert_eq!(file_drive_path(no), None, "{no}");
        }
    }
}
