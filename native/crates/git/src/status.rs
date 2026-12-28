use std::path::PathBuf;

use crate::git::{Branches, Operation, Remote, Result, Stash};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Area {
    Conflict,
    Staged,
    Working,
}

impl Area {
    pub fn label(self) -> &'static str {
        match self {
            Self::Conflict => "Merge conflicts",
            Self::Staged => "Staged changes",
            Self::Working => "Changes",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct File {
    pub path: String,
    pub area: Area,
    pub kind: char,
    // Index mode and blob ID identify what the user actually reviewed.
    pub index: String,
}

#[derive(Default, Debug)]
pub struct Status {
    pub git_dir: PathBuf,
    pub prefix: String,
    pub branch: String,
    pub oid: String,
    pub upstream: Option<String>,
    pub divergence: Option<String>,
    pub branches: Branches,
    pub remotes: Vec<Remote>,
    pub files: Vec<File>,
    pub outside: usize,
    pub conflicts: usize,
    pub operation: bool,
    pub progress: Option<Operation>,
    pub conflict_versions: Vec<Option<(u64, std::time::SystemTime)>>,
    pub stashes: Vec<Stash>,
}

pub const INVALID: &str = "Git returned unsupported status data. Check paths and Git version.";

impl Status {
    pub fn commit_guard(&self) -> Option<&'static str> {
        if self.conflicts > 0 {
            return Some("Resolve repository conflicts before committing.");
        }
        if self.operation {
            return Some("Finish the active Git operation first.");
        }
        if self.outside > 0 {
            return Some("Unstage changes outside the collection first.");
        }
        if !self.files.iter().any(|f| f.area == Area::Staged) {
            return Some("Stage a file to commit.");
        }
        None
    }

    pub fn can_stash_and_switch(&self) -> bool {
        self.prefix.is_empty()
            && !self.operation
            && self.conflicts == 0
            && self.oid != "(initial)"
            && !self.files.is_empty()
    }

    /// A tracked file has staged or unstaged changes (Bruno's
    /// `repoHasTrackedChanges`), so a switch first offers a stash.
    pub fn has_tracked_changes(&self) -> bool {
        self.outside > 0 || self.files.iter().any(|f| f.kind != '?')
    }

    pub fn switch_guard(&self) -> Option<&'static str> {
        if !self.prefix.is_empty() {
            Some("Open the repository root to switch branches.")
        } else if self.operation || !self.files.is_empty() {
            Some("Switching requires a clean repository.")
        } else {
            None
        }
    }

    pub fn same_head(&self, other: &Self) -> bool {
        self.git_dir == other.git_dir
            && self.prefix == other.prefix
            && self.oid == other.oid
            && self.branch == other.branch
    }

    pub fn same_staging(&self, other: &Self) -> bool {
        self.files
            .iter()
            .filter(|f| f.area == Area::Staged)
            .eq(other.files.iter().filter(|f| f.area == Area::Staged))
    }

    // Porcelain v2 always gives repository-relative names. Disabling rename
    // detection exposes both sides of a move across the collection boundary.
    pub fn tracked(&mut self, data: &[u8]) -> Result<()> {
        for record in data.split(|b| *b == 0).filter(|s| !s.is_empty()) {
            if record.starts_with(b"# ") {
                self.header(std::str::from_utf8(record).map_err(|_| INVALID)?);
                continue;
            }
            let conflict = record.starts_with(b"u ");
            if !conflict && !record.starts_with(b"1 ") {
                return Err(INVALID);
            }
            let count = if conflict { 11 } else { 9 };
            let fields: Vec<_> = record.splitn(count, |b| *b == b' ').collect();
            if fields.len() != count || fields[1].len() != 2 {
                return Err(INVALID);
            }
            let xy = fields[1];
            if conflict {
                self.conflicts += 1;
            }
            let Some(raw) = fields[count - 1].strip_prefix(self.prefix.as_bytes()) else {
                if !conflict && xy[0] != b'.' {
                    self.outside += 1;
                }
                continue;
            };
            let path = parse_path(raw)?;
            let mut add = |area, kind, index| {
                self.files.push(File {
                    path: path.to_owned(),
                    area,
                    kind,
                    index,
                })
            };
            if conflict {
                // Include the base, both sides, modes and absent stages.
                let stages = String::from_utf8(fields[..10].join(&b' ')).map_err(|_| INVALID)?;
                add(Area::Conflict, 'U', stages);
                continue;
            }
            let mode = std::str::from_utf8(fields[4]).map_err(|_| INVALID)?;
            let blob = std::str::from_utf8(fields[7]).map_err(|_| INVALID)?;
            if xy[0] != b'.' {
                add(Area::Staged, xy[0] as char, format!("{mode}:{blob}"));
            }
            if xy[1] != b'.' {
                add(Area::Working, xy[1] as char, format!("{mode}:{blob}"));
            }
        }
        if self.branch.is_empty() || self.oid.is_empty() {
            return Err(INVALID);
        }
        Ok(())
    }

    pub fn untracked(&mut self, data: &[u8]) -> Result<()> {
        for raw in data.split(|b| *b == 0).filter(|s| !s.is_empty()) {
            if raw.ends_with(b"/") {
                // Embedded repositories are not ordinary untracked files.
                continue;
            }
            self.files.push(File {
                path: parse_path(raw)?.to_owned(),
                area: Area::Working,
                kind: '?',
                index: String::new(),
            });
        }
        self.files
            .sort_unstable_by(|a, b| (a.area, &a.path).cmp(&(b.area, &b.path)));
        Ok(())
    }

    fn header(&mut self, line: &str) {
        if let Some(value) = line.strip_prefix("# branch.head ") {
            self.branch = value.into();
        } else if let Some(value) = line.strip_prefix("# branch.oid ") {
            self.oid = value.into();
        } else if let Some(value) = line.strip_prefix("# branch.upstream ") {
            self.upstream = Some(value.into());
        } else if let Some(value) = line.strip_prefix("# branch.ab ") {
            self.divergence = Some(value.into());
        }
    }
}

fn parse_path(raw: &[u8]) -> Result<&str> {
    let path = std::str::from_utf8(raw).map_err(|_| INVALID)?;
    if path.split('/').any(|part| matches!(part, "" | "." | ".."))
        || std::path::Path::new(path).is_absolute()
        || cfg!(windows) && path.contains(['\\', ':'])
    {
        return Err(INVALID);
    }
    Ok(path)
}
