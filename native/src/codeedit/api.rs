//! Hints for Bruno's script API in the script editors: typing `bru.`,
//! `req.` or `res.` lists the members the script can use, one segment at a
//! time, each with its summary, and the highlighted one's docs beside the
//! list (`utils/codemirror/autocomplete.js` and `scriptApi.js`).
use super::api_manifest::ENTRIES;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Global,
    Property,
    Method,
}

#[derive(Debug)]
pub struct Param {
    pub name: &'static str,
    pub optional: bool,
    pub rest: bool,
}

/// One member of the script API.
#[derive(Debug)]
pub struct Entry {
    pub path: &'static str,
    pub kind: Kind,
    pub signature: &'static str,
    pub summary: &'static str,
    pub description: &'static str,
    pub example: &'static str,
    pub params: &'static [Param],
    /// The scripts it exists in, one bit each in [`Script`] order.
    pub contexts: u8,
}

/// The script an editor holds, which decides the globals it is offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Script {
    PreRequest,
    PostResponse,
    Tests,
    GrpcBeforeCallStart,
    GrpcBeforeMessageSend,
    GrpcAfterMessageReceive,
    GrpcAfterCallEnd,
}

impl Script {
    fn bit(self) -> u8 {
        1 << self as u8
    }
    /// The globals offered, as each of Bruno's script editors sets
    /// `showHintsFor`.
    pub fn roots(self) -> &'static [&'static str] {
        match self {
            Script::PreRequest => &["req", "bru"],
            Script::PostResponse | Script::Tests => &["req", "res", "bru"],
            _ => &["bru"],
        }
    }
    /// The script of a gRPC hook phase (`grpc:before-call-start`, …).
    pub fn grpc(phase: &str) -> Option<Self> {
        Some(match phase.trim_start_matches("grpc:") {
            "before-call-start" => Script::GrpcBeforeCallStart,
            "before-message-send" => Script::GrpcBeforeMessageSend,
            "after-message-receive" => Script::GrpcAfterMessageReceive,
            "after-call-end" => Script::GrpcAfterCallEnd,
            _ => return None,
        })
    }
}

fn root_of(path: &str) -> &str {
    path.split('.').next().unwrap_or(path)
}

/// The entries the script can use, under its globals.
pub fn entries(script: Script) -> impl Iterator<Item = &'static Entry> {
    let roots = script.roots();
    ENTRIES
        .iter()
        .filter(move |e| e.contexts & script.bit() != 0 && roots.contains(&root_of(e.path)))
}

/// The texts an entry completes to: the path with its required
/// parameters, and with all of them when some are optional.
pub fn hint_texts(entry: &Entry) -> Vec<String> {
    if entry.kind != Kind::Method {
        return vec![entry.path.to_owned()];
    }
    let call = |all: bool| {
        let names: Vec<&str> = entry
            .params
            .iter()
            .filter(|p| all || (!p.optional && !p.rest))
            .map(|p| p.name)
            .collect();
        format!("{}({})", entry.path, names.join(", "))
    };
    let (required, all) = (call(false), call(true));
    if required == all {
        vec![all]
    } else {
        vec![required, all]
    }
}

/// Every hint of the script, with each path's leading segments too
/// (`bru`, `bru.cookies`, `bru.cookies.get(name)`), sorted. Built once.
pub fn all_hints(script: Script) -> &'static [String] {
    use std::sync::OnceLock;
    static HINTS: [OnceLock<Vec<String>>; 7] = [const { OnceLock::new() }; 7];
    HINTS[script as usize].get_or_init(|| build_hints(script))
}

fn build_hints(script: Script) -> Vec<String> {
    let mut hints: Vec<String> = entries(script)
        .flat_map(hint_texts)
        .flat_map(|hint| {
            let parts: Vec<&str> = hint.split('.').collect();
            (1..=parts.len())
                .map(|i| parts[..i].join("."))
                .collect::<Vec<_>>()
        })
        .collect();
    hints.sort();
    hints.dedup();
    hints
}

/// The entry a listed hint stands for: the hint itself, or the hint after
/// the word's last dot.
pub fn entry_for(script: Script, word: &str, hint: &str) -> Option<&'static Entry> {
    let prefix = &word[..word.rfind('.').map_or(0, |i| i + 1)];
    let whole = format!("{prefix}{hint}");
    entries(script).find(|e| hint_texts(e).iter().any(|t| t == hint || *t == whole))
}

fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '$' | '/' | '-')
}

/// The word around `cursor` (a byte offset in `line`), as Bruno reads it:
/// letters, digits and `_.$/-`, keeping a zero-argument call before a dot
/// (`bru.cookies.jar().get`). Returns its byte range.
pub fn word_at(line: &str, cursor: usize) -> Option<Range<usize>> {
    if cursor > line.len() || !line.is_char_boundary(cursor) {
        return None;
    }
    let end = cursor
        + line[cursor..]
            .char_indices()
            .find(|(_, c)| !word_char(*c))
            .map_or(line.len() - cursor, |(i, _)| i);
    let mut start = cursor;
    loop {
        if let Some(c) = line[..start].chars().next_back().filter(|c| word_char(*c)) {
            start -= c.len_utf8();
        } else if start >= 3
            && line.as_bytes()[start - 2..start] == *b"()"
            && line[start..].starts_with('.')
            && line[..start - 2]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        {
            start -= 2;
        } else {
            break;
        }
    }
    (start < end).then_some(start..end)
}

/// Whether a word is one the API completes: a prefix of a global, or
/// starting with one.
pub fn is_api_word(word: &str, script: Script) -> bool {
    let lower = word.to_lowercase();
    ["bru", "req", "res"]
        .iter()
        .filter(|r| script.roots().contains(r))
        .any(|r| r.starts_with(&lower) || lower.starts_with(r))
}

/// The hints listed for a typed word: hints that contain it, cut to the
/// segment being typed (or the next one after a dot), those that start
/// with it first, each group sorted, at most fifty.
pub fn suggestions(script: Script, word: &str) -> Vec<String> {
    if word.is_empty() {
        return Vec::new();
    }
    let lower = word.to_lowercase();
    let mut prefix: Vec<String> = Vec::new();
    let mut inside: Vec<String> = Vec::new();
    for hint in all_hints(script) {
        let hint = hint.clone();
        let lower_hint = hint.to_lowercase();
        if lower_hint.starts_with(&lower) {
            let segment = if lower_hint == lower {
                hint[hint.rfind('.').map_or(0, |i| i + 1)..].to_owned()
            } else if word.ends_with('.') {
                let after = hint.get(word.len()..).unwrap_or("");
                after.split('.').next().unwrap_or("").to_owned()
            } else {
                let from = word.rfind('.').map_or(0, |i| i + 1);
                let rest = hint.get(from..).unwrap_or("");
                rest.split('.').next().unwrap_or("").to_owned()
            };
            if !prefix.contains(&segment) {
                prefix.push(segment);
            }
        } else if lower_hint.contains(&lower) && !inside.contains(&hint) {
            inside.push(hint);
        }
    }
    let order = |a: &String, b: &String| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    };
    prefix.sort_by(order);
    inside.sort_by(order);
    prefix.extend(inside);
    prefix.truncate(super::marks::HINT_LIMIT);
    prefix
}

/// What a picked hint replaces: after the word's last dot to its end, or
/// the whole word.
pub fn replaced(word: &str, at: Range<usize>) -> Range<usize> {
    if word.ends_with('.') {
        return at.end..at.end;
    }
    match word.rfind('.') {
        Some(dot) => at.start + dot + 1..at.end,
        None => at,
    }
}

/// The entry's page in Bruno's API reference: its parent's interface,
/// anchored at the member, or else its global's page.
pub fn reference_url(entry: &Entry) -> String {
    const BASE: &str = "https://api-reference.usebruno.com/";
    let global = root_of(entry.path);
    let global_url = format!("{BASE}variables/{global}.html");
    let Some(dot) = entry.path.rfind('.') else {
        return global_url;
    };
    let parent = &entry.path[..dot];
    let owner = if parent == "res" {
        "Response".to_owned()
    } else if let Some(call) = parent.strip_suffix("()") {
        ENTRIES
            .iter()
            .find(|e| e.path == call)
            .and_then(|e| e.signature.rsplit_once("): "))
            .map(|(_, ty)| ty.to_owned())
            .unwrap_or_default()
    } else {
        ENTRIES
            .iter()
            .find(|e| e.path == parent)
            .and_then(|e| e.signature.split_once(": "))
            .map(|(_, ty)| ty.to_owned())
            .unwrap_or_default()
    };
    let owner = owner.replace(" | null", "").replace(" | undefined", "");
    if owner.is_empty() || !owner.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return global_url;
    }
    format!(
        "{BASE}interfaces/{owner}.html#{}",
        entry.path[dot + 1..].to_lowercase()
    )
}
