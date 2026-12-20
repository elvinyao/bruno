//! The text and visual diffs of Bruno's Git panel detail pane.
use std::path::Path;

use bruno_files::Request;

use super::{fs, Area, File, Repo, MAX_DIFF};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Same,
    Added,
    Removed,
    /// A line about the diff itself, such as a binary file or a clipped preview.
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub kind: RowKind,
    pub text: String,
}

const LONG_LINE: usize = 4096;

/// The whole-file rows of a one-file unified diff with full context, as
/// Bruno's TextDiff shows them: headers and hunk markers dropped, CRLF line
/// ends trimmed, long lines shortened.
pub fn rows(diff: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut in_hunk = false;
    for line in diff.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.starts_with("@@") {
            in_hunk = true;
            continue;
        }
        if !in_hunk {
            if line.starts_with("Binary files ") && line.ends_with(" differ") {
                rows.push(note("Binary file changed"));
            } else if line.starts_with("… Preview limited") {
                rows.push(note(line));
            }
            continue;
        }
        let kind = match line.chars().next() {
            Some('+') => RowKind::Added,
            Some('-') => RowKind::Removed,
            Some(' ') => RowKind::Same,
            // "\ No newline at end of file"
            Some('\\') => continue,
            None => continue,
            _ if line.starts_with("… Preview limited") => {
                rows.push(note(line));
                continue;
            }
            // A following file's header; a one-file diff has none.
            _ => {
                in_hunk = false;
                continue;
            }
        };
        rows.push(Row {
            kind,
            text: shorten(&line[1..]),
        });
    }
    rows
}

fn note(text: &str) -> Row {
    Row {
        kind: RowKind::Note,
        text: text.to_owned(),
    }
}

fn shorten(line: &str) -> String {
    if line.len() > LONG_LINE {
        let mut short: String = line.chars().take(1024).collect();
        short.push_str(" …");
        short
    } else {
        line.to_owned()
    }
}

/// Bruno's `supportsVisualDiff`: request files, not folder or collection files.
pub fn supports_visual(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    !matches!(
        name,
        "folder.yml" | "folder.bru" | "opencollection.yml" | "collection.bru"
    ) && (path.ends_with(".bru") || path.ends_with(".yml"))
}

/// Both sides of a request file, parsed. Either is None when the file is
/// missing on that side or does not parse as an HTTP request.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sides {
    pub old: Option<Request>,
    pub new: Option<Request>,
}

impl Repo {
    fn blob(&self, spec: &str) -> Option<String> {
        let bytes = self.read(&["cat-file", "blob", spec]).ok()?;
        (bytes.len() as u64 <= MAX_DIFF)
            .then(|| String::from_utf8(bytes).ok())
            .flatten()
    }

    /// The visual diff of a staged (HEAD → index) or unstaged (index or
    /// HEAD → working tree) request file, or None when neither side parses.
    pub fn visual(&self, file: &File) -> Option<Sides> {
        if !supports_visual(&file.path) || file.area == Area::Conflict {
            return None;
        }
        // "./" makes rev:path relative to the collection folder.
        let index = format!(":./{}", file.path);
        let head = format!("HEAD:./{}", file.path);
        let (old, new) = if file.area == Area::Staged {
            (self.blob(&head), self.blob(&index))
        } else {
            let old = self.blob(&index).or_else(|| self.blob(&head));
            let path = self.root.join(&file.path);
            let new = fs::symlink_metadata(&path)
                .ok()
                .filter(|m| m.is_file() && m.len() <= MAX_DIFF)
                .and_then(|_| fs::read_to_string(&path).ok());
            (old, new)
        };
        let parse =
            |text: Option<String>| bruno_files::parse_request(Path::new(&file.path), &text?).ok();
        let sides = Sides {
            old: parse(old),
            new: parse(new),
        };
        (sides.old.is_some() || sides.new.is_some()).then_some(sides)
    }
}
