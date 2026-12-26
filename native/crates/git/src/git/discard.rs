use std::path::PathBuf;

use super::{fs, io, Area, File, Repo, Result, Status, Stdio, Write, FAILED, MISSING, STALE};

/// Paths per Git invocation on the command line, well inside every
/// platform's argument limits.
const CHUNK: usize = 200;

pub(crate) const SUBMODULE: &str =
    "Submodule changes are not discarded here. Discard them inside the submodule.";

/// What the working tree held for a file when the user reviewed it.
#[derive(Debug, Clone, Eq, PartialEq)]
enum Version {
    /// A deleted tracked file.
    Missing,
    /// A regular file's blob ID (raw bytes, as Git hashes them) and mode.
    Blob(String, fs::Permissions),
    /// A symbolic link's target, which is what Git stores for a link.
    Link(PathBuf),
    /// A submodule, which Bruno's `checkout --` leaves alone; skipped.
    Submodule,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ReviewedFile {
    pub file: File,
    // Porcelain reports the index blob, but not the working tree contents.
    // Hash the raw bytes so untracked and binary changes are covered too.
    version: Version,
}

impl ReviewedFile {
    /// Submodules are listed but left alone: `checkout --` on a submodule
    /// does not touch the submodule's own files.
    pub fn is_submodule(&self) -> bool {
        self.version == Version::Submodule
    }
}

fn is_submodule(file: &File) -> bool {
    file.kind != '?' && file.index.starts_with("160000:")
}

/// Names `git hash-object --stdin-paths` would read differently: it reads
/// one path per line and unquotes C-style quoted ones.
fn line_safe(path: &str) -> bool {
    !path.contains('\n') && !path.ends_with('\r') && !path.starts_with('"')
}

impl Repo {
    /// Check `file` and read what it is on disk. None is a regular file,
    /// left for the caller to hash in a batch.
    fn kind_of(&self, file: &File) -> Result<Option<Version>> {
        if file.area != Area::Working || cfg!(windows) && file.path.contains('\\') {
            return Err("Select an unstaged file.");
        }
        if is_submodule(file) {
            return Ok(Some(Version::Submodule));
        }
        self.check_file(file)?;
        let path = self.root.join(&file.path);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_symlink() => fs::read_link(&path)
                .map(|target| Some(Version::Link(target)))
                .map_err(|_| STALE),
            Ok(meta) if meta.is_file() => Ok(None),
            Err(e) if e.kind() == io::ErrorKind::NotFound && file.kind != '?' => {
                Ok(Some(Version::Missing))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Err(STALE),
            _ => Err("Only files and links can be discarded."),
        }
    }

    /// Blob IDs of regular files (`paths` relative to the repository root)
    /// from one `git hash-object` process.
    fn hash_files(&self, paths: &[String]) -> Result<Vec<String>> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let mut child = self
            .command(&["hash-object", "--no-filters", "--stdin-paths"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| MISSING)?;
        let mut input = child.stdin.take().ok_or(FAILED)?;
        let mut lines = Vec::with_capacity(paths.iter().map(|p| p.len() + 1).sum());
        for path in paths {
            lines.extend_from_slice(path.as_bytes());
            lines.push(b'\n');
        }
        // Write from another thread so a full output pipe cannot deadlock.
        let writer = std::thread::spawn(move || input.write_all(&lines));
        let output = child.wait_with_output().map_err(|_| FAILED)?;
        let written = writer.join().map_err(|_| FAILED)?;
        if written.is_err() || !output.status.success() {
            // Typically a file removed since the status was read.
            return Err(STALE);
        }
        let text = String::from_utf8(output.stdout).map_err(|_| FAILED)?;
        let hashes: Vec<String> = text.lines().map(str::to_owned).collect();
        if hashes.len() != paths.len() {
            return Err(FAILED);
        }
        Ok(hashes)
    }

    /// The versions of `files`, hashing every regular file in one batch.
    fn versions(&self, prefix: &str, files: &[&File]) -> Result<Vec<Version>> {
        let mut kinds = Vec::with_capacity(files.len());
        let mut batch = Vec::new();
        for file in files {
            let kind = self.kind_of(file)?;
            if kind.is_none() && line_safe(&file.path) {
                batch.push(format!("{prefix}{}", file.path));
            }
            kinds.push(kind);
        }
        let mut hashes = self.hash_files(&batch)?.into_iter();
        files
            .iter()
            .zip(kinds)
            .map(|(file, kind)| {
                if let Some(version) = kind {
                    return Ok(version);
                }
                let hash = if line_safe(&file.path) {
                    hashes.next().ok_or(FAILED)?
                } else {
                    self.line(&["hash-object", "--no-filters", "--", &file.path])
                        .map_err(|_| STALE)?
                };
                // A change between the hash and this read is caught by the
                // re-check before discarding.
                let meta = fs::symlink_metadata(self.root.join(&file.path)).map_err(|_| STALE)?;
                if !meta.is_file() {
                    return Err(STALE);
                }
                Ok(Version::Blob(hash, meta.permissions()))
            })
            .collect()
    }

    /// One file's version; the panel reviews through [Repo::review].
    #[cfg(test)]
    pub fn reviewed_file(&self, file: &File) -> Result<ReviewedFile> {
        let prefix = self.line(&["rev-parse", "--show-prefix"])?;
        let version = self.versions(&prefix, &[file])?.pop().ok_or(FAILED)?;
        Ok(ReviewedFile {
            file: file.clone(),
            version,
        })
    }

    /// The versions a discard confirmation shows. Every file must still be
    /// listed as an unstaged change.
    pub fn review(&self, status: &Status, files: &[File]) -> Result<Vec<ReviewedFile>> {
        if files.is_empty() {
            return Err("Select an unstaged file.");
        }
        let listed = listed(status);
        if files.iter().any(|file| !listed.contains(file)) {
            return Err(STALE);
        }
        if files.iter().all(is_submodule) {
            return Err(SUBMODULE);
        }
        let list: Vec<&File> = files.iter().collect();
        let versions = self.versions(&status.prefix, &list)?;
        Ok(files
            .iter()
            .cloned()
            .zip(versions)
            .map(|(file, version)| ReviewedFile { file, version })
            .collect())
    }

    pub(super) fn discard(
        &self,
        status: &Status,
        reviewed: &[ReviewedFile],
    ) -> Result<&'static str> {
        if reviewed.is_empty() {
            return Err(STALE);
        }
        // Check every file before changing any, so a stale entry stops the lot.
        let listed = listed(status);
        if reviewed.iter().any(|r| !listed.contains(&r.file)) {
            return Err(STALE);
        }
        let files: Vec<&File> = reviewed.iter().map(|r| &r.file).collect();
        let current = self.versions(&status.prefix, &files)?;
        if current
            .iter()
            .zip(reviewed)
            .any(|(now, r)| *now != r.version)
        {
            return Err(STALE);
        }
        let skipped = reviewed.iter().filter(|r| r.is_submodule()).count();
        let (untracked, tracked): (Vec<_>, Vec<_>) = reviewed
            .iter()
            .filter(|r| !r.is_submodule())
            .map(|r| &r.file)
            .partition(|f| f.kind == '?');
        // Bruno restores tracked files first (`checkout --`), then deletes
        // untracked ones (`clean -f --`).
        // Restore from the index so staged edits to these files survive.
        let paths: Vec<&str> = tracked.iter().map(|f| f.path.as_str()).collect();
        self.run_paths(&["restore", "--worktree"], &paths)?;
        for file in &untracked {
            // Removes a link itself, never its target.
            let path = self.root.join(&file.path);
            fs::remove_file(&path)
                .or_else(|e| {
                    // Windows removes a link to a folder as a folder.
                    if cfg!(windows) && fs::symlink_metadata(&path).is_ok_and(|m| m.is_symlink()) {
                        fs::remove_dir(&path)
                    } else {
                        Err(e)
                    }
                })
                .map_err(|_| FAILED)?;
        }
        Ok(match (reviewed.len() - skipped, untracked.len(), skipped) {
            (_, _, 1..) => "Discarded changes. Submodules were left as they are.",
            (1, 1, _) => "Deleted untracked file",
            (1, _, _) => "Discarded unstaged changes",
            _ => "Discarded changes",
        })
    }

    /// Stage or unstage every listed file in one step, as "Stage all" and
    /// "Unstage all" do.
    pub(super) fn bulk(
        &self,
        status: &Status,
        files: &[File],
        stage: bool,
    ) -> Result<&'static str> {
        let area = if stage { Area::Working } else { Area::Staged };
        if files.is_empty() {
            return Err(STALE);
        }
        let listed = listed(status);
        for file in files {
            if file.area != area || !listed.contains(file) {
                return Err(STALE);
            }
            self.check_file(file)?;
        }
        // The path-only reset changes only the index, including on unborn branches.
        let args: &[&str] = if stage {
            &["add", "-A"]
        } else {
            &["reset", "-q"]
        };
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        self.run_paths(args, &paths)?;
        Ok(if stage { "Staged" } else { "Unstaged" })
    }

    /// `git <args> -- <paths>` for any number of paths. One process reads
    /// them all from its input (a process each costs most on Windows);
    /// only a Git without `--pathspec-from-file` (before 2.25) gets them on
    /// the command line in chunks. Rerunning is safe: each command only
    /// sets the paths to a state.
    fn run_paths(&self, args: &[&str], paths: &[&str]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut full = args.to_vec();
        full.extend(["--pathspec-from-file=-", "--pathspec-file-nul"]);
        let mut child = self
            .command(&full)
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| MISSING)?;
        let mut input = child.stdin.take().ok_or(FAILED)?;
        let mut list = Vec::with_capacity(paths.iter().map(|p| p.len() + 1).sum());
        for path in paths {
            list.extend_from_slice(path.as_bytes());
            list.push(0);
        }
        // Only a short error comes back, so writing first cannot block on it.
        let written = input.write_all(&list);
        drop(input);
        let output = child.wait_with_output().map_err(|_| FAILED)?;
        if output.status.success() {
            return if written.is_ok() { Ok(()) } else { Err(FAILED) };
        }
        if !pathspec_file_unknown(&String::from_utf8_lossy(&output.stderr)) {
            return Err(FAILED);
        }
        for chunk in paths.chunks(CHUNK) {
            let mut command = args.to_vec();
            command.push("--");
            command.extend(chunk);
            self.run(&command)?;
        }
        Ok(())
    }
}

/// The status's files as a set, so checking thousands of selected files
/// against thousands listed takes linear time, not quadratic.
fn listed(status: &Status) -> std::collections::HashSet<&File> {
    status.files.iter().collect()
}

/// Whether Git refused `--pathspec-from-file` as an option it does not
/// know (Git before 2.25; `LC_ALL=C` keeps the text English), the one
/// failure that falls back to paths on the command line.
fn pathspec_file_unknown(stderr: &str) -> bool {
    stderr
        .lines()
        .any(|line| line.contains("unknown option") && line.contains("pathspec-from-file"))
}

#[cfg(test)]
mod pathspec_tests {
    use super::pathspec_file_unknown;

    #[test]
    fn only_an_old_git_falls_back_to_command_line_paths() {
        // Git 2.23/2.24, which have `restore` but not the option.
        assert!(pathspec_file_unknown(
            "error: unknown option `pathspec-from-file=-'\nusage: git restore [<options>] [--source=<branch>] <file>...\n"
        ));
        for other in [
            "",
            "fatal: Unable to create '/r/.git/index.lock': File exists.\n",
            "error: pathspec 'a.bru' did not match any file(s) known to git\n",
            "error: unknown option `staged'\n",
            "fatal: --pathspec-from-file is incompatible with pathspec arguments\n",
        ] {
            assert!(!pathspec_file_unknown(other), "{other}");
        }
    }
}
