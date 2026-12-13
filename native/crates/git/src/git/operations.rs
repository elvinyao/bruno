use super::{Repo, Result, Status, INVALID, STALE};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
    pub index: usize,
    pub oid: String,
    pub subject: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StashOp {
    Apply,
    Pop,
    Drop,
}

impl Repo {
    fn sync_guard(previous: &Status, current: &Status) -> Result<()> {
        if current.upstream != previous.upstream {
            return Err(STALE);
        }
        if current.operation
            || current.conflicts != 0
            || current.branch == "(detached)"
            || current.oid == "(initial)"
        {
            return Err("Finish the current operation and check out a committed branch first.");
        }
        if !current.prefix.is_empty() {
            return Err("Open the repository root for branch-wide sync.");
        }
        Ok(())
    }

    pub(super) fn pull(
        &self,
        previous: &Status,
        current: &Status,
        rebase: bool,
    ) -> Result<&'static str> {
        Self::sync_guard(previous, current)?;
        if !current.files.is_empty() {
            return Err("Commit or stash changes before pulling.");
        }
        let (_, _, target) = self.tracking(current)?;
        self.fetch(current)?;
        // Do not leave a worktree-changing command under a network timeout.
        let fresh = self.status()?;
        Self::sync_guard(current, &fresh)?;
        if !current.same_head(&fresh)
            || !fresh.files.is_empty()
            || self.tracking(&fresh)?.2 != target
        {
            return Err(STALE);
        }
        let oid = self.line(&["rev-parse", "--verify", &format!("{target}^{{commit}}")])?;
        if rebase {
            // Unlike merge, rebase has no --no-overwrite-ignore option.
            let paths = self.read(&["ls-tree", "-r", "--name-only", "-z", &oid])?;
            self.protect_ignored(&paths)?;
            self.run(&["rebase", "--no-autostash", "--no-update-refs", &oid])
        } else {
            self.run(&[
                "merge",
                "--no-edit",
                "--no-autostash",
                "--no-overwrite-ignore",
                "--ff",
                &oid,
            ])
        }
        .map_err(|_| "Pull stopped. Check conflicts, local files and branch history.")?;
        Ok("Pulled upstream")
    }

    pub(super) fn push(&self, previous: &Status, current: &Status) -> Result<&'static str> {
        Self::sync_guard(previous, current)?;
        let local = format!("refs/heads/{}", current.branch);
        let mut args = vec![
            "push",
            "--no-force",
            "--no-follow-tags",
            "--no-recurse-submodules",
        ];
        let (remote, destination) = if current.upstream.is_some() {
            let (remote, source, _) = self.tracking(current)?;
            (remote, source)
        } else {
            let names = self.line(&["remote"])?;
            let remotes: Vec<_> = names.lines().collect();
            let remote = if remotes.contains(&"origin") {
                "origin"
            } else if let [only] = remotes.as_slice() {
                only
            } else {
                return Err("Configure origin or set an upstream before pushing.");
            };
            args.push("--set-upstream");
            (remote.to_owned(), local.clone())
        };
        if remote.starts_with('-')
            || remote == "."
            || self
                .line(&["remote", "get-url", "--push", "--all", &remote])?
                .lines()
                .count()
                != 1
        {
            return Err("Configure a single push destination.");
        }
        let refspec = format!("{local}:{destination}");
        args.extend(["--", &remote, &refspec]);
        self.network(&args)?;
        Ok("Pushed branch")
    }

    pub(super) fn stashes(&self) -> Result<Vec<Stash>> {
        let bytes = self.read(&["stash", "list", "-z", "--format=%H%x00%gs"])?;
        let mut fields = bytes.split(|b| *b == 0);
        let mut stashes = Vec::new();
        while let Some(oid) = fields.next().filter(|oid| !oid.is_empty()) {
            if !matches!(oid.len(), 40 | 64) || !oid.iter().all(u8::is_ascii_hexdigit) {
                return Err(INVALID);
            }
            stashes.push(Stash {
                index: stashes.len(),
                oid: String::from_utf8_lossy(oid).into_owned(),
                subject: String::from_utf8_lossy(fields.next().ok_or(INVALID)?).into_owned(),
            });
        }
        Ok(stashes)
    }

    pub(super) fn stash(
        &self,
        previous: &Status,
        status: &Status,
        message: &str,
    ) -> Result<&'static str> {
        if status.operation || status.conflicts > 0 || status.outside > 0 {
            return Err("Finish conflicts and unstage changes outside this collection first.");
        }
        if status.oid == "(initial)" || status.files.is_empty() {
            return Err("Stash needs a commit and local changes.");
        }
        if previous.files != status.files {
            return Err(STALE);
        }
        // Git can run its cleanup step at the top level with the original
        // pathspec. Never pass "." from a subdirectory: it can clean siblings.
        let root = self.line(&["rev-parse", "--show-toplevel"])?;
        let scope = if status.prefix.is_empty() {
            "."
        } else {
            &status.prefix
        };
        let mut args = vec!["-C", &root, "stash", "push", "--include-untracked"];
        let message = message.trim();
        if !message.is_empty() {
            args.extend(["-m", message]);
        }
        args.extend(["--", scope]);
        self.run(&args)
            .map_err(|_| "Stash stopped. Check the working tree and stash list.")?;
        Ok("Stashed collection changes")
    }

    fn protect_ignored(&self, paths: &[u8]) -> Result<()> {
        let ignored = self.read(&[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--full-name",
            "-z",
        ])?;
        let mut names: Vec<_> = ignored
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            .collect();
        names.sort_unstable();
        for path in paths.split(|b| *b == 0).filter(|p| !p.is_empty()) {
            for end in path
                .iter()
                .enumerate()
                .filter_map(|(i, b)| (*b == b'/').then_some(i))
                .chain([path.len()])
            {
                if names.binary_search(&&path[..end]).is_ok() {
                    return Err("An ignored file would be overwritten.");
                }
            }
            let mut dir = path.to_vec();
            dir.push(b'/');
            let pos = names.partition_point(|p| *p < dir.as_slice());
            if names.get(pos).is_some_and(|name| name.starts_with(&dir)) {
                return Err("An ignored directory would be overwritten.");
            }
        }
        Ok(())
    }

    fn check_stash_paths(&self, status: &Status, entry: &Stash, applying: bool) -> Result<()> {
        // A stash has a working tree, an index parent and optionally a
        // separate untracked tree. Check all three, including both rename ends.
        let oid = &entry.oid;
        let parents = self.line(&["rev-list", "--parents", "-n1", oid])?;
        let ids: Vec<_> = parents.split_whitespace().collect();
        if !matches!(ids.len(), 3 | 4) {
            return Err(INVALID);
        }
        let mut paths = Vec::new();
        for tree in [oid.as_str(), ids[2]] {
            paths.extend(self.read(&[
                "diff",
                "--no-relative",
                "--no-renames",
                "--name-only",
                "-z",
                ids[1],
                tree,
                "--",
            ])?);
        }
        if ids.len() == 4 {
            paths.extend(self.read(&[
                "ls-tree",
                "--full-tree",
                "-r",
                "--name-only",
                "-z",
                ids[3],
            ])?);
        }
        if paths
            .split(|b| *b == 0)
            .any(|p| !p.is_empty() && !p.starts_with(status.prefix.as_bytes()))
        {
            return Err("This stash includes other collections. Open the repository root.");
        }
        if applying {
            self.protect_ignored(&paths)?;
        }
        Ok(())
    }

    pub(super) fn saved(
        &self,
        status: &Status,
        entry: &Stash,
        op: StashOp,
    ) -> Result<&'static str> {
        if status.stashes.get(entry.index) != Some(entry) {
            return Err(STALE);
        }
        if status.operation || status.conflicts > 0 {
            return Err("Finish the active operation before modifying stashes.");
        }
        let applying = op != StashOp::Drop;
        self.check_stash_paths(status, entry, applying)?;
        if applying {
            if !status.files.is_empty() || status.outside > 0 {
                return Err("Commit or stash local changes before applying.");
            }
            // Apply by immutable object ID. A failed pop always retains the stash.
            self.run(&["-c", "merge.renames=false", "stash", "apply", &entry.oid])
                .map_err(|_| "Apply stopped. Stash retained. Check conflicts and local files.")?;
            if op == StashOp::Apply {
                return Ok("Applied stash");
            }
        }
        let reference = format!("stash@{{{}}}", entry.index);
        if self.line(&["rev-parse", "--verify", &reference])? != entry.oid {
            return Err("Stash list changed. Nothing dropped.");
        }
        self.run(&["stash", "drop", &reference])?;
        Ok(if applying {
            "Popped stash"
        } else {
            "Dropped stash"
        })
    }
}
