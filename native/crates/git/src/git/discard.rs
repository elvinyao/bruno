use super::{fs, io, Area, File, Repo, Result, Status, FAILED, STALE};

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ReviewedFile {
    pub file: File,
    // Porcelain reports the index blob, but not the working tree contents.
    // Hash the raw bytes so untracked and binary changes are covered too.
    version: Option<(String, fs::Permissions)>,
}

impl Repo {
    pub fn reviewed_file(&self, file: &File) -> Result<ReviewedFile> {
        if file.area != Area::Working || file.path.starts_with('-') || file.path.contains('\\') {
            return Err("Select a regular unstaged file.");
        }
        self.check_file(file)?;
        let version = match fs::symlink_metadata(self.root.join(&file.path)) {
            Ok(meta) if meta.is_file() => {
                let hash = self.line(&["hash-object", "--no-filters", "--", &file.path])?;
                Some((hash, meta.permissions()))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound && file.kind == 'D' => None,
            _ => return Err("Only regular files can be discarded."),
        };
        Ok(ReviewedFile {
            file: file.clone(),
            version,
        })
    }

    pub(super) fn discard(&self, status: &Status, reviewed: &ReviewedFile) -> Result<&'static str> {
        let file = &reviewed.file;
        if !status.files.contains(file) || self.reviewed_file(file)? != *reviewed {
            return Err(STALE);
        }
        if file.kind == '?' {
            fs::remove_file(self.root.join(&file.path)).map_err(|_| FAILED)?;
            Ok("Deleted untracked file")
        } else {
            // Restore from the index so staged edits to this file survive.
            self.run(&["restore", "--worktree", "--", &file.path])?;
            Ok("Discarded unstaged changes")
        }
    }
}
