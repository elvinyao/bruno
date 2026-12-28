//! Window-free rules of Bruno's .env file editor: the table and raw views,
//! their conversions, dirty tracking and name checks.
use std::collections::HashMap;

/// Bruno's `INVALID_VARIABLE_NAME_ERROR`.
pub const INVALID_NAME: &str =
    "Variable contains invalid characters. Must only contain alphanumeric characters, \"-\", \"_\", \".\"";

/// The table's name check: required, then `^[\w-.]*$`.
pub fn name_error(name: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        Some("Name cannot be empty")
    } else if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        Some(INVALID_NAME)
    } else {
        None
    }
}

/// The inline create row's check of a new file name.
pub fn file_name_error(name: &str, files: &[String]) -> Option<&'static str> {
    if name.trim().is_empty() {
        Some("Name is required")
    } else if !name.starts_with(".env") {
        Some("File name must start with .env")
    } else if !name[4..]
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        || !bruno_files::valid_dotenv_name(name)
    {
        Some("Invalid file name")
    } else if files.iter().any(|f| f == name) {
        Some("File already exists")
    } else {
        None
    }
}

/// The create input keeps its `.env` prefix.
pub fn keep_prefix(name: &mut String) {
    if !name.starts_with(".env") {
        *name = ".env".into();
    }
}

/// `jsonToDotenv`: one `NAME=value` line each, quoted only where dotenv
/// would otherwise change the value.
pub fn to_raw(rows: &[(String, String)]) -> String {
    rows.iter()
        .filter(|(name, _)| !name.trim().is_empty())
        .map(|(name, value)| {
            if value.contains(['\n', '\r']) {
                let escaped = value.replace('\r', "\\r").replace('\n', "\\n");
                format!("{name}=\"{escaped}\"")
            } else if value.contains('#') || value != value.trim() {
                if !value.contains('\'') {
                    format!("{name}='{value}'")
                } else if !value.contains('`') {
                    format!("{name}=`{value}`")
                } else if value.contains('#') {
                    format!("{name}=\"{}\"", value.replace('"', "\\\""))
                } else {
                    format!("{name}=\"{value}\"")
                }
            } else {
                format!("{name}={value}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// JavaScript's `String.prototype.trim`, which also removes a BOM.
fn js_trim(text: &str) -> &str {
    text.trim_matches(crate::fsops::js_space)
}

/// `value.slice(1, -1)`: empty for a lone quote.
fn unquote(value: &str) -> &str {
    value.get(1..value.len().saturating_sub(1)).unwrap_or("")
}

/// `rawToVariables`: the raw view's text as table rows.
pub fn from_raw(text: &str) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    for line in text.split('\n') {
        let line = js_trim(line);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(eq) = line.find('=') else {
            continue;
        };
        let name = js_trim(&line[..eq]);
        let mut value = line[eq + 1..].to_owned();
        // A lone quote both starts and ends the value, as in JS.
        let quoted = |q: char| value.starts_with(q) && value.ends_with(q);
        if quoted('\'') || quoted('`') {
            value = unquote(&value).to_owned();
        } else if quoted('"') {
            value = unquote(&value)
                .replace("\\\"", "\"")
                .replace("\\n", "\n")
                .replace("\\r", "\r");
        }
        if !name.is_empty() {
            rows.push((name.to_owned(), value));
        }
    }
    rows
}

/// The rows a saved file shows in the table: as dotenv reads it, or as
/// the raw view reads it when dotenv refuses the text.
pub fn parse(text: &str) -> Vec<(String, String)> {
    match bruno_files::parse_dotenv(text) {
        Ok(fields) => fields.into_iter().map(|f| (f.name, f.value)).collect(),
        Err(_) => from_raw(text),
    }
}

/// One table row; `touched` shows its name error.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub name: String,
    pub value: String,
    pub touched: bool,
}

/// An open .env file: the saved text, the table and the raw draft.
#[derive(Debug, Clone, PartialEq)]
pub struct Doc {
    pub name: String,
    /// The text on disk.
    pub saved: String,
    pub raw: String,
    pub rows: Vec<Row>,
    pub raw_view: bool,
    /// The saved text as table rows, read once per save.
    saved_rows: Vec<(String, String)>,
}

fn rows_of(pairs: Vec<(String, String)>) -> Vec<Row> {
    let mut rows: Vec<Row> = pairs
        .into_iter()
        .map(|(name, value)| Row {
            name,
            value,
            touched: false,
        })
        .collect();
    rows.push(Row::default());
    rows
}

fn named(rows: &[Row]) -> Vec<(String, String)> {
    rows.iter()
        .filter(|r| !r.name.trim().is_empty())
        .map(|r| (r.name.clone(), r.value.clone()))
        .collect()
}

impl Doc {
    pub fn new(name: &str, saved: String, raw_view: bool) -> Self {
        let saved_rows = parse(&saved);
        Self {
            name: name.to_owned(),
            rows: rows_of(saved_rows.clone()),
            raw: saved.clone(),
            saved,
            raw_view,
            saved_rows,
        }
    }

    pub fn dirty(&self) -> bool {
        if self.raw_view {
            self.raw != self.saved
        } else {
            // Compare without cloning: this runs every frame.
            let mut named = self.rows.iter().filter(|r| !r.name.trim().is_empty());
            let mut saved = self.saved_rows.iter();
            loop {
                match (named.next(), saved.next()) {
                    (None, None) => return false,
                    (Some(row), Some((name, value)))
                        if row.name == *name && row.value == *value => {}
                    _ => return true,
                }
            }
        }
    }

    /// Switch views, carrying the edits over as Bruno does.
    pub fn set_raw_view(&mut self, raw: bool) {
        if raw == self.raw_view {
            return;
        }
        if raw {
            // Unchanged rows keep the file's own text, comments included.
            self.raw = if self.dirty() {
                to_raw(&named(&self.rows))
            } else {
                self.saved.clone()
            };
        } else {
            self.rows = rows_of(from_raw(&self.raw));
        }
        self.raw_view = raw;
    }

    /// A name was typed: a filled last row gets a new empty row after it.
    pub fn name_changed(&mut self, index: usize) {
        if index + 1 == self.rows.len() && !self.rows[index].name.trim().is_empty() {
            self.rows.push(Row::default());
        }
    }

    /// Remove a row; the trailing empty row stays.
    pub fn remove(&mut self, index: usize) {
        let last = index + 1 == self.rows.len();
        if index >= self.rows.len() || (last && self.rows[index].name.trim().is_empty()) {
            return;
        }
        self.rows.remove(index);
        if self.rows.last().is_none_or(|r| !r.name.trim().is_empty()) {
            self.rows.push(Row::default());
        }
    }

    /// The error a row shows, except on the trailing empty row.
    pub fn row_error(&self, index: usize) -> Option<&'static str> {
        let row = &self.rows[index];
        if index + 1 == self.rows.len() && row.name.trim().is_empty() {
            return None;
        }
        name_error(&row.name)
    }

    /// The text the table's Save writes, or None when a name is invalid.
    pub fn table_text(&self) -> Option<String> {
        let rows = named(&self.rows);
        rows.iter()
            .all(|(name, _)| name_error(name).is_none())
            .then(|| to_raw(&rows))
    }

    /// After a save of `text`.
    pub fn saved_as(&mut self, text: String) {
        self.saved_rows = parse(&text);
        self.saved = text;
        self.reset();
    }

    /// The view's Reset: back to the saved text.
    pub fn reset(&mut self) {
        self.raw = self.saved.clone();
        self.rows = rows_of(self.saved_rows.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn quoting_matches_json_to_dotenv() {
        let rows = pairs(&[
            ("A", "plain \"q\" 'x'"),
            ("B", "a#b"),
            ("C", "it's #1"),
            ("D", "it's `#`"),
            ("E", " pad "),
            ("F", "x\ny\r"),
            ("", "skipped"),
        ]);
        assert_eq!(
            to_raw(&rows),
            "A=plain \"q\" 'x'\nB='a#b'\nC=`it's #1`\nD=\"it's `#`\"\nE=' pad '\nF=\"x\\ny\\r\""
        );
        // Every quoting reads back to the same value.
        let back = parse(&to_raw(&rows));
        assert_eq!(back, rows[..6]);
        assert_eq!(from_raw(&to_raw(&rows)), rows[..6]);
    }

    #[test]
    fn raw_rows_skip_comments_and_lines_without_assignment() {
        let text = "# c\n\nA = 1\nnoeq\n B='x # y'\nC=\"a\\nb\"\r\n=v\n";
        assert_eq!(
            from_raw(text),
            pairs(&[("A", " 1"), ("B", "x # y"), ("C", "a\nb")])
        );
    }

    #[test]
    fn names_are_checked_like_bruno() {
        assert_eq!(name_error(" "), Some("Name cannot be empty"));
        assert_eq!(name_error("a b"), Some(INVALID_NAME));
        assert_eq!(name_error("a.b-c_1"), None);
        let files = vec![".env".to_string()];
        assert_eq!(file_name_error("", &files), Some("Name is required"));
        assert_eq!(
            file_name_error("env", &files),
            Some("File name must start with .env")
        );
        assert_eq!(file_name_error(".env/x", &files), Some("Invalid file name"));
        assert_eq!(file_name_error(".envx", &files), Some("Invalid file name"));
        assert_eq!(file_name_error(".env", &files), Some("File already exists"));
        assert_eq!(file_name_error(".env.local", &files), None);
        let mut name = "env".to_string();
        keep_prefix(&mut name);
        assert_eq!(name, ".env");
    }

    #[test]
    fn table_and_raw_views_track_changes() {
        let mut doc = Doc::new(".env", "# keep\nA=1\nB=2\n".into(), false);
        assert_eq!(doc.rows.len(), 3);
        assert!(!doc.dirty());
        doc.rows[2].name = "C".into();
        doc.name_changed(2);
        assert_eq!(doc.rows.len(), 4);
        assert!(doc.dirty());
        doc.remove(3);
        assert_eq!(doc.rows.len(), 4, "the trailing empty row stays");
        doc.remove(0);
        assert_eq!(doc.rows[0].name, "B");
        assert_eq!(doc.table_text().unwrap(), "B=2\nC=");
        doc.set_raw_view(true);
        assert_eq!(doc.raw, "B=2\nC=");
        doc.raw.push_str("\nD=4");
        doc.set_raw_view(false);
        assert_eq!(doc.rows.len(), 4);
        doc.rows[0].name = "bad name".into();
        assert_eq!(doc.row_error(0), Some(INVALID_NAME));
        assert_eq!(doc.row_error(3), None);
        assert!(doc.table_text().is_none());
        doc.reset();
        assert!(!doc.dirty());
        doc.set_raw_view(true);
        assert_eq!(
            doc.raw, "# keep\nA=1\nB=2\n",
            "unchanged rows keep comments"
        );
        assert!(!doc.dirty());
        doc.saved_as("X=1".into());
        assert_eq!(doc.rows[0].name, "X");
    }
}

#[cfg(test)]
#[path = "dotenvrows_qa_tests.rs"]
mod qa_tests;

/// The ways `NAME=value` can be written, in the order tried: Bruno's own
/// `jsonToDotenv` quoting first, then each quote kind.
fn encodings(name: &str, value: &str) -> Vec<String> {
    let escaped = value.replace('\r', "\\r").replace('\n', "\\n");
    vec![
        to_raw(&[(name.to_owned(), value.to_owned())]),
        format!("{name}={value}"),
        format!("{name}='{value}'"),
        format!("{name}=`{value}`"),
        format!("{name}=\"{escaped}\""),
        format!("{name}=\"{value}\""),
    ]
}

/// The values dotenv reads in `text`, the last of each name winning.
fn values(text: &str) -> HashMap<String, String> {
    bruno_files::dotenv_entries(text)
        .into_iter()
        .map(|e| (e.name, e.value))
        .collect()
}

/// `text` with `name` set to `value` (B20, D37): the last assignment of
/// `name` that dotenv reads is replaced whole (a multi-line quoted value
/// included, its `export ` prefix, indent and trailing comment kept), or
/// a line is appended; every other byte stays. A `NAME=` inside another
/// value's body is never taken for it. The result is read back: when no
/// quoting lets dotenv read exactly `value` while every other variable
/// keeps its value, this refuses rather than write a changed value.
pub fn set_line(text: &str, name: &str, value: &str) -> Result<String, String> {
    if name_error(name).is_some() {
        return Err(format!("\"{name}\" is not a valid .env variable name"));
    }
    let before = values(text);
    let last = bruno_files::dotenv_entries(text)
        .into_iter()
        .rfind(|e| e.name == name);
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    for line in encodings(name, value) {
        let candidate = match &last {
            Some(entry) => format!(
                "{}{line}{}",
                &text[..entry.span.start],
                &text[entry.span.end..]
            ),
            None if text.is_empty() => line,
            None if text.ends_with('\n') => format!("{text}{line}{newline}"),
            None => format!("{text}{newline}{line}"),
        };
        let mut expected = before.clone();
        expected.insert(name.to_owned(), value.to_owned());
        if values(&candidate) == expected {
            return Ok(candidate);
        }
    }
    Err(format!(
        "The value of \"{name}\" can't be written to a .env file: dotenv would read it differently"
    ))
}

/// What writing the secret `name` = `value` to the `.env` text needs
/// (D37): None when the file already holds that value, the new text
/// otherwise. A name the file already holds with another value is
/// refused, so no secret is ever overwritten.
pub fn add_secret(
    text: &str,
    file: &str,
    name: &str,
    value: &str,
) -> Result<Option<String>, String> {
    match values(text).get(name) {
        Some(existing) if existing == value => Ok(None),
        Some(_) => Err(format!(
            "\"{name}\" already exists in {file} with a different value. Use a different name, or change it in {file} first."
        )),
        None => set_line(text, name, value).map(Some),
    }
}
