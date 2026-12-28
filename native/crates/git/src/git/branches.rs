use super::{Repo, Result, Status, INVALID, STALE};

/// A normal delete refused because the branch has commits no other branch
/// holds. The panel then offers Bruno's "Delete anyway".
pub const UNMERGED: &str = "Branch is not fully merged.";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Branches {
    pub local: Vec<Branch>,
    pub remote: Vec<Branch>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub upstream: String,
    pub tracking: String,
    oid: String,
}

impl Branches {
    pub fn tracking(&self, remote: &str) -> Vec<&str> {
        let full = format!("refs/remotes/{remote}");
        self.local
            .iter()
            .filter(|branch| branch.upstream == full)
            .map(|branch| branch.name.as_str())
            .collect()
    }

    pub fn exists(&self, local: &str) -> bool {
        self.local.iter().any(|branch| branch.name == local)
    }
}

impl Repo {
    pub(super) fn branches(&self) -> Result<Branches> {
        let mut branches = Branches::default();
        let refs = self.line(&["for-each-ref",
            "--format=%(refname)%00%(objectname)%00%(upstream)%00%(upstream:track,nobracket)%00%(symref)",
            "refs/heads/", "refs/remotes/"])?;
        for row in refs.lines() {
            let parts: Vec<_> = row.split('\0').collect();
            let [reference, oid, upstream, tracking, symref] = parts.as_slice() else {
                return Err(INVALID);
            };
            if !symref.is_empty() {
                continue;
            }
            let (name, list) = if let Some(local) = reference.strip_prefix("refs/heads/") {
                (local, &mut branches.local)
            } else if let Some(remote) = reference.strip_prefix("refs/remotes/") {
                if remote.ends_with("/HEAD") {
                    continue;
                }
                (remote, &mut branches.remote)
            } else {
                continue;
            };
            list.push(Branch {
                name: name.into(),
                oid: oid.to_string(),
                upstream: upstream.to_string(),
                tracking: tracking.to_string(),
            });
        }
        Ok(branches)
    }

    pub(super) fn fetch_branches(&self, s: &Status) -> Result<&'static str> {
        if s.operation || s.conflicts > 0 {
            return Err("Finish the active Git operation before fetching.");
        }
        if !s.prefix.is_empty() {
            let (name, _, _) = self.tracking(s)?;
            if !s.remotes.iter().any(|r| r.name == name && r.fetchable) {
                return Err("Configure a clean upstream URL and standard branch mapping first.");
            }
            return self.fetch(s);
        }
        if s.remotes.is_empty() || s.remotes.iter().any(|r| !r.fetchable) {
            return Err(
                "Configure clean remote URLs and standard branch mappings before fetching.",
            );
        }
        for remote in &s.remotes {
            // Ignore configured extra refspecs and never fetch into local branches or tags.
            let mapping = format!("refs/heads/*:refs/remotes/{}/*", remote.name);
            self.network(&[
                "fetch",
                "--quiet",
                "--no-prune",
                "--no-tags",
                "--no-recurse-submodules",
                "--no-write-fetch-head",
                "--refmap=",
                "--",
                &remote.name,
                &mapping,
            ])?;
        }
        Ok("Fetched remote branches")
    }

    fn validate_branch(&self, name: &str) -> Result<()> {
        if name.starts_with('-') || name.contains("@{") || matches!(name, "HEAD" | "@") {
            return Err("Invalid branch name.");
        }
        self.run(&["check-ref-format", &format!("refs/heads/{name}")])
            .map_err(|_| "Invalid branch name.")
    }

    /// Bruno's "Switch anyway": `git switch` with the uncommitted changes in
    /// place, which Git carries over or refuses to overwrite.
    pub(super) fn switch_anyway(
        &self,
        previous: &Status,
        s: &Status,
        target: &super::Action,
    ) -> Result<&'static str> {
        if !s.prefix.is_empty() {
            return Err("Open the repository root to switch branches.");
        }
        if s.operation || s.conflicts > 0 {
            return Err("Switching requires a clean repository.");
        }
        if previous.files != s.files {
            return Err(STALE);
        }
        self.switch_with(s, target, None, true)
    }

    pub(super) fn switch(
        &self,
        s: &Status,
        target: &super::Action,
        stash: Option<&Status>,
    ) -> Result<&'static str> {
        self.switch_with(s, target, stash, false)
    }

    fn switch_with(
        &self,
        s: &Status,
        target: &super::Action,
        stash: Option<&Status>,
        carry: bool,
    ) -> Result<&'static str> {
        let (name, create, remote) = match target {
            super::Action::Switch { name, create } => (name.as_str(), *create, None),
            super::Action::Track { remote, local } => {
                (local.as_str(), false, Some(remote.as_str()))
            }
            _ => return Err(INVALID),
        };
        if let Some(previous) = stash {
            if !s.can_stash_and_switch()
                || previous.files != s.files
                || previous.stashes != s.stashes
                || name == s.branch
            {
                return Err(STALE);
            }
        } else if let Some(reason) = s.switch_guard().filter(|_| !carry) {
            return Err(reason);
        }
        self.validate_branch(name)?;
        let mut args = vec![
            "switch",
            "--no-guess",
            "--no-overwrite-ignore",
            "--no-recurse-submodules",
        ];
        let exists = s.branches.exists(name);
        let reference;
        if let Some(target) = remote {
            if !s.branches.remote.iter().any(|branch| branch.name == target) {
                return Err(STALE);
            }
            let matches = s.branches.tracking(target);
            if !matches.is_empty() {
                if !matches.contains(&name) {
                    return Err("Choose an existing local branch tracking this remote.");
                }
                args.push(name);
            } else {
                if exists {
                    return Err("This local name is already in use. Choose another.");
                }
                reference = format!("refs/remotes/{target}");
                args.extend(["--track", "-c", name, &reference]);
            }
        } else {
            if create == exists || s.oid == "(initial)" {
                return Err("Choose an available branch or check out a remote branch.");
            }
            if create {
                args.push("-c");
            }
            args.push(name);
        }
        if let Some(previous) = stash {
            // Bruno names the stash after the branch it switches to: the
            // remote branch for a checkout of one.
            self.stash(
                previous,
                s,
                &format!("Before switching to {}", remote.unwrap_or(name)),
            )?;
            let stopped = super::STASH_KEPT;
            let clean = self.status().map_err(|_| stopped)?;
            if !clean.same_head(s)
                || clean.switch_guard().is_some()
                || clean.branches != s.branches
                || clean.remotes != s.remotes
                || clean.stashes == s.stashes
            {
                return Err(stopped);
            }
            self.run(&args).map_err(|_| stopped)?;
            return Ok("Changes stashed and branch switched");
        }
        self.run(&args)
            .map_err(|_| "Could not switch. Check branch name, worktrees and local files.")?;
        Ok("Branch switched")
    }

    pub(super) fn delete_branch(
        &self,
        s: &Status,
        name: &str,
        force: bool,
    ) -> Result<&'static str> {
        if !s.prefix.is_empty()
            || s.operation
            || s.conflicts > 0
            || s.branch == name
            || s.branch == "(detached)"
            || s.oid == "(initial)"
        {
            return Err("Check out another local branch at the repository root first.");
        }
        self.validate_branch(name)?;
        let branch = s
            .branches
            .local
            .iter()
            .find(|b| b.name == name)
            .ok_or(STALE)?;
        if force {
            // Bruno's "Delete anyway": -D, after the user saw the unmerged warning.
            return self
                .run_with_error(&["branch", "-D", "--", name])
                .map(|()| "Deleted local branch")
                .map_err(|error| delete_error(&error));
        }
        // Git -d alone checks upstream when present, which can be ahead of HEAD.
        self.run(&["merge-base", "--is-ancestor", &branch.oid, &s.oid])
            .map_err(|_| UNMERGED)?;
        match self.run_with_error(&["branch", "-d", "--", name]) {
            Ok(()) => Ok("Deleted local branch"),
            Err(error) if error.contains("not fully merged") => Err(UNMERGED),
            Err(error) => Err(delete_error(&error)),
        }
    }
}

/// Git's own reason a branch could not be deleted, such as "error: cannot
/// delete branch 'x' used by worktree at '/path'". Branch names and local
/// paths only, so it is shown as Git wrote it.
fn delete_error(error: &str) -> &'static str {
    let line = error
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("error:") || l.starts_with("fatal:"))
        .or_else(|| error.lines().map(str::trim).find(|l| !l.is_empty()));
    match line {
        None => "Could not delete the branch.",
        // The panel's notices are static text; a failed delete is rare and
        // user-initiated, so keeping its message for the session is cheap.
        Some(line) => Box::leak(line.chars().take(300).collect::<String>().into_boxed_str()),
    }
}
