use std::{
    fs,
    io::{ErrorKind, Write},
    path::Path,
};

use super::{Area, File, Repo, Result, Status, FAILED, INVALID, STALE};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operation {
    pub rebase: bool,
    markers: Vec<(&'static str, Vec<u8>)>,
}

impl Operation {
    pub(super) fn read(dir: &Path) -> Result<Option<Self>> {
        let rebase =
            dir.join("rebase-merge").is_dir() || dir.join("rebase-apply/rebasing").is_file();
        if !rebase && !dir.join("MERGE_HEAD").is_file() {
            return Ok(None);
        }
        // HEAD can stay put across stops. Also identify the commit being
        // replayed, the sequence position and the original branch tip.
        let mut markers = Vec::new();
        for name in [
            "MERGE_HEAD",
            "REBASE_HEAD",
            "ORIG_HEAD",
            "rebase-merge/orig-head",
            "rebase-merge/onto",
            "rebase-merge/msgnum",
            "rebase-merge/stopped-sha",
            "rebase-apply/next",
            "rebase-apply/onto",
            "rebase-apply/original-commit",
        ] {
            match fs::read(dir.join(name)) {
                Ok(bytes) => markers.push((name, bytes)),
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(_) => return Err(FAILED),
            }
        }
        Ok(Some(Self { rebase, markers }))
    }
}

#[derive(Debug)]
pub struct Conflict {
    pub file: File,
    pub current: Option<Vec<u8>>,
    pub incoming: Option<Vec<u8>>,
    pub working: Option<Vec<u8>>,
    operation: Option<Operation>,
    git_dir: std::path::PathBuf,
    head: String,
}

impl Conflict {
    pub fn binary(&self) -> bool {
        [&self.current, &self.incoming, &self.working]
            .into_iter()
            .flatten()
            .any(|data| data.contains(&0) || std::str::from_utf8(data).is_err())
    }
}

#[derive(Debug)]
pub enum Choice {
    Current,
    Incoming,
    Edited(String),
}

const TOO_LARGE: &str = "Conflict exceeds 2 MiB. Resolve this file with an external editor.";
const LIMIT: u64 = 2 * 1024 * 1024;

impl Repo {
    fn working_copy(&self, file: &File) -> Result<Option<Vec<u8>>> {
        self.check_file(file)?;
        let path = self.root.join(&file.path);
        match fs::symlink_metadata(&path) {
            Ok(meta) if !meta.is_file() => Err("Only regular conflict files can be edited."),
            Ok(meta) if meta.len() > LIMIT => Err(TOO_LARGE),
            Ok(_) => fs::read(path).map(Some).map_err(|_| FAILED),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(_) => Err(FAILED),
        }
    }

    pub fn conflict(&self, status: &Status, file: &File) -> Result<Conflict> {
        if file.area != Area::Conflict || !status.files.contains(file) {
            return Err(STALE);
        }
        let fields: Vec<_> = file.index.split(' ').collect();
        if fields.len() != 10
            || fields[3..6]
                .iter()
                .any(|mode| !matches!(*mode, "000000" | "100644" | "100755"))
        {
            return Err("Resolve symlink and submodule conflicts externally.");
        }
        let side = |mode: &str, oid: &str| -> Result<Option<Vec<u8>>> {
            if mode == "000000" {
                return Ok(None);
            }
            if self
                .line(&["cat-file", "-s", oid])?
                .parse::<u64>()
                .map_err(|_| INVALID)?
                > LIMIT
            {
                return Err(TOO_LARGE);
            }
            self.read(&["cat-file", "blob", oid]).map(Some)
        };
        Ok(Conflict {
            file: file.clone(),
            operation: status.progress.clone(),
            git_dir: status.git_dir.clone(),
            head: status.oid.clone(),
            current: side(fields[4], fields[8])?,
            incoming: side(fields[5], fields[9])?,
            working: self.working_copy(file)?,
        })
    }

    pub(super) fn resolve(
        &self,
        status: &Status,
        snapshot: &Conflict,
        choice: &Choice,
    ) -> Result<&'static str> {
        let file = &snapshot.file;
        let path = self.root.join(&file.path);
        let validate = |s: &Status| -> Result<()> {
            if !s.same_head(status)
                || snapshot.git_dir != s.git_dir
                || snapshot.head != s.oid
                || snapshot.operation != s.progress
                || !s.files.contains(file)
                || self.working_copy(file)? != snapshot.working
            {
                return Err("Conflict changed. Reopen it and review the latest version.");
            }
            Ok(())
        };
        validate(status)?;
        match choice {
            Choice::Current | Choice::Incoming => {
                let (flag, side) = if matches!(choice, Choice::Current) {
                    ("--ours", &snapshot.current)
                } else {
                    ("--theirs", &snapshot.incoming)
                };
                validate(&self.status()?)?;
                if side.is_none() {
                    self.run(&["rm", "-q", "--", &file.path])?;
                    return Ok("Staged deletion");
                }
                self.run(&["checkout", flag, "--", &file.path])?;
            }
            Choice::Edited(text) => {
                if snapshot.binary() || text.contains('\0') {
                    return Err("Choose a side for binary files.");
                }
                if text.lines().any(|line| {
                    let line = line.trim_start();
                    line.starts_with("<<<<<<<")
                        || line.starts_with(">>>>>>>")
                        || line.starts_with("|||||||")
                        || line.trim_end() == "======="
                }) {
                    return Err("Remove all conflict markers before staging.");
                }
                let mut content = text.replace("\r\n", "\n");
                if snapshot
                    .working
                    .as_ref()
                    .is_some_and(|bytes| bytes.windows(2).any(|w| w == b"\r\n"))
                {
                    content = content.replace('\n', "\r\n");
                }
                let mut tmp = tempfile::NamedTempFile::new_in(bruno_files::paths::long(
                    path.parent().ok_or(INVALID)?,
                ))
                .map_err(|_| FAILED)?;
                if let Ok(meta) = fs::symlink_metadata(&path) {
                    tmp.as_file()
                        .set_permissions(meta.permissions())
                        .map_err(|_| FAILED)?;
                }
                tmp.write_all(content.as_bytes()).map_err(|_| FAILED)?;
                validate(&self.status()?)?;
                // Replace the directory entry atomically instead of opening an
                // existing target for truncation (including symlinks/hardlinks).
                tmp.persist(bruno_files::paths::long(&path))
                    .map_err(|_| FAILED)?;
            }
        }
        self.run(&["add", "--", &file.path])
            .map_err(|_| "File written. Staging failed. Review the working file.")?;
        Ok("Resolution staged")
    }

    pub(super) fn finish(
        &self,
        previous: &Status,
        current: &Status,
        abort: bool,
    ) -> Result<&'static str> {
        let op = current
            .progress
            .as_ref()
            .ok_or("No active merge or rebase.")?;
        if !current.prefix.is_empty() {
            return Err("Open the repository root to finish a merge or rebase.");
        }
        if previous.progress != current.progress
            || previous.files != current.files
            || previous.conflict_versions != current.conflict_versions
        {
            return Err(STALE);
        }
        if current
            .files
            .iter()
            .any(|file| file.area == Area::Working && (abort || file.kind != '?'))
        {
            return Err("Preserve unstaged edits before finishing this operation.");
        }
        if abort {
            self.run(&[if op.rebase { "rebase" } else { "merge" }, "--abort"])?;
            return Ok("Operation aborted");
        }
        if current.conflicts != 0 {
            return Err("Resolve and stage every conflict before continuing.");
        }
        if op.rebase {
            self.run(&["rebase", "--continue"])
                .map_err(|_| "Rebase stopped. Check the next conflict or Git signing settings.")?;
        } else {
            self.run(&["merge", "--continue"])?;
        }
        Ok("Operation continued")
    }
}
