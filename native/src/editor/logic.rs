//! Pure rules behind the request editor, kept apart from drawing so they can
//! be tested: tab indicators, the Name column sort cycle and tag checks.
use super::Section;
use crate::theme::Mark;
use bruno_files::{Field, Request};
use std::cmp::Ordering;

/// Bruno's sort cycle for a sortable column (`useSortCycle`).
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortMode {
    #[default]
    Default,
    Asc,
    Desc,
}

impl SortMode {
    pub fn next(self) -> Self {
        match self {
            Self::Default => Self::Asc,
            Self::Asc => Self::Desc,
            Self::Desc => Self::Default,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default order",
            Self::Asc => "Sorted A-Z",
            Self::Desc => "Sorted Z-A",
        }
    }
}

/// The display order of a sorted table. Bruno sorts once when the mode
/// changes and keeps that order while names are edited; rows added since
/// then follow in file order.
#[derive(Default, Clone, Debug)]
pub struct Sort {
    pub mode: SortMode,
    order: Vec<usize>,
}

impl Sort {
    pub fn cycle(&mut self, rows: &[Field]) {
        self.mode = self.mode.next();
        self.order = sort_order(rows, self.mode);
    }

    /// Row indices in display order. Edits keep the file order intact.
    pub fn display(&mut self, rows: &[Field]) -> Vec<usize> {
        if self.mode == SortMode::Default {
            return (0..rows.len()).collect();
        }
        if self.order.iter().any(|&i| i >= rows.len()) {
            // A row was removed: sort again rather than guess.
            self.order = sort_order(rows, self.mode);
        }
        let mut order = self.order.clone();
        order.extend((0..rows.len()).filter(|i| !self.order.contains(i)));
        order
    }

    /// Keep the cached order valid after removing row `index`.
    pub fn removed(&mut self, index: usize) {
        self.order.retain(|&i| i != index);
        for i in &mut self.order {
            if *i > index {
                *i -= 1;
            }
        }
    }
}

/// `sortRowsByName`: case-insensitive, numeric-aware, stable.
pub fn sort_order(rows: &[Field], mode: SortMode) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    match mode {
        SortMode::Default => {}
        SortMode::Asc => order.sort_by(|&a, &b| natural(&rows[a].name, &rows[b].name)),
        SortMode::Desc => order.sort_by(|&a, &b| natural(&rows[b].name, &rows[a].name)),
    }
    order
}

/// ASCII punctuation and symbols in the order of ICU's root collation
/// (CLDR), which `localeCompare` uses: all of them sort before digits.
const ROOT_PUNCTUATION: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// The primary weight of a character in ICU's root collation, roughly:
/// spaces, then punctuation and symbols, then digits, then letters with
/// case ignored (`sensitivity: 'base'`).
fn collation_weight(c: char) -> (u8, u32) {
    if c.is_whitespace() {
        (0, c as u32)
    } else if let Some(index) = ROOT_PUNCTUATION.find(c) {
        (1, index as u32)
    } else if c.is_ascii_digit() {
        (3, c as u32)
    } else if c.is_alphanumeric() {
        (4, c.to_lowercase().next().unwrap_or(c) as u32)
    } else {
        (2, c as u32)
    }
}

/// An approximation of `localeCompare(b, undefined, { sensitivity: 'base',
/// numeric: true })`: digit runs compare by value, letters ignore case and
/// punctuation sorts before digits in ICU's root order.
pub fn natural(a: &str, b: &str) -> Ordering {
    let mut a = a.chars().peekable();
    let mut b = b.chars().peekable();
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        it.next();
                    }
                    digits.trim_start_matches('0').to_owned()
                };
                let (x, y) = (take(&mut a), take(&mut b));
                let order = x.len().cmp(&y.len()).then_with(|| x.cmp(&y));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = collation_weight(x).cmp(&collation_weight(y));
                if order != Ordering::Equal {
                    return order;
                }
                a.next();
                b.next();
            }
        }
    }
}

fn enabled(rows: &[Field]) -> usize {
    rows.iter().filter(|row| row.enabled).count()
}

fn count(n: usize) -> Mark {
    if n > 0 {
        Mark::Count(n)
    } else {
        Mark::None
    }
}

fn dot(on: bool) -> Mark {
    if on {
        Mark::Dot
    } else {
        Mark::None
    }
}

/// The indicator of a request sub-tab, as `HttpRequestPane` computes it.
/// `inherited_auth` tells whether an inheriting request resolves to auth.
pub fn mark(req: &Request, section: Section, inherited_auth: bool) -> Mark {
    match section {
        Section::Params => count(enabled(&req.params) + enabled(&req.path_params)),
        Section::Body => dot(req.body_type != "none" && !req.body_type.is_empty()),
        Section::Headers => count(enabled(&req.headers)),
        Section::Auth => dot(match req.auth_type.as_str() {
            "" | "none" => false,
            "inherit" => inherited_auth,
            _ => true,
        }),
        Section::Vars => count(enabled(&req.vars) + enabled(&req.post_vars)),
        Section::Pre | Section::Post => {
            dot(!req.pre_script.is_empty() || !req.post_script.is_empty())
        }
        Section::Assertions => count(enabled(&req.assertions)),
        Section::Tests => dot(!req.tests.is_empty()),
        Section::Docs => dot(!req.docs.is_empty()),
        Section::Settings => dot(!req.tags.is_empty()),
    }
}

/// `[\p{L}\p{N}_-]` in `TagList`'s pattern.
fn tag_char(c: char) -> bool {
    bruno_files::unicode::is_letter(c) || c.is_numeric() || c == '_' || c == '-'
}

/// A tag that bru-lang can read back: its `listitem` is
/// `(alnum | "_" | "-")+`, narrower than `\p{N}` for digits.
fn bru_tag_char(c: char) -> bool {
    bruno_files::unicode::is_bru_alnum(c) || c == '_' || c == '-'
}

/// `TagList`'s checks before adding `text`, in its order.
pub fn validate_tag(
    text: &str,
    tags: &[String],
    inherited: &[(String, String)],
    bru: bool,
) -> Result<(), String> {
    let valid = if bru {
        !text.is_empty() && text.chars().all(bru_tag_char)
    } else {
        let mut chars = text.chars();
        let first = chars.next();
        let last = text.chars().next_back();
        first.is_some_and(tag_char)
            && last.is_some_and(tag_char)
            && text.chars().all(|c| tag_char(c) || c.is_whitespace())
    };
    if !valid {
        return Err(if bru {
            "Tags in BRU format must only contain letters, numbers, \"-\", \"_\".".into()
        } else {
            "Tags must only contain letters, numbers, spaces, \"-\", \"_\"".into()
        });
    }
    if tags.iter().any(|tag| tag == text) {
        return Err(format!("Tag \"{text}\" already exists"));
    }
    if let Some((_, folder)) = inherited.iter().find(|(tag, _)| tag == text) {
        return Err(format!(
            "Tag \"{text}\" is already inherited from folder \"{folder}\""
        ));
    }
    Ok(())
}

/// Collection tags offered while typing, without assigned or inherited ones.
pub fn tag_hints<'a>(
    all: &'a [String],
    tags: &[String],
    inherited: &[(String, String)],
    text: &str,
) -> Vec<&'a str> {
    let needle = text.trim().to_lowercase();
    all.iter()
        .filter(|tag| !tags.contains(tag) && !inherited.iter().any(|(known, _)| known == *tag))
        .filter(|tag| tag.to_lowercase().contains(&needle))
        .map(String::as_str)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, enabled: bool) -> Field {
        Field {
            name: name.into(),
            enabled,
            ..Field::default()
        }
    }

    #[test]
    fn natural_sort_cycles_like_bruno() {
        let rows: Vec<Field> = ["b", "item10", "A", "item9", "a"]
            .iter()
            .map(|n| field(n, true))
            .collect();
        assert_eq!(sort_order(&rows, SortMode::Asc), vec![2, 4, 0, 3, 1]);
        assert_eq!(sort_order(&rows, SortMode::Desc), vec![1, 3, 0, 2, 4]);
        assert_eq!(sort_order(&rows, SortMode::Default), vec![0, 1, 2, 3, 4]);
        let mut sort = Sort::default();
        sort.cycle(&rows);
        assert_eq!(sort.mode.label(), "Sorted A-Z");
        let mut more = rows.clone();
        more.push(field("0", true));
        // Added rows follow; the sorted order is not recomputed on edits.
        more[2].name = "zzz".into();
        assert_eq!(sort.display(&more), vec![2, 4, 0, 3, 1, 5]);
        sort.removed(0);
        more.remove(0);
        assert_eq!(sort.display(&more), vec![1, 3, 2, 0, 4]);
        sort.cycle(&more);
        sort.cycle(&more);
        assert_eq!(sort.mode, SortMode::Default);
        assert_eq!(sort.mode.label(), "Default order");
    }

    #[test]
    fn indicators_follow_http_request_pane() {
        let mut req = Request {
            body_type: "none".into(),
            auth_type: "none".into(),
            ..Request::default()
        };
        for section in [
            Section::Params,
            Section::Body,
            Section::Auth,
            Section::Vars,
            Section::Pre,
            Section::Docs,
            Section::Settings,
        ] {
            assert_eq!(mark(&req, section, true), Mark::None, "{section:?}");
        }
        req.params = vec![field("a", true), field("b", false)];
        req.path_params = vec![field("id", true)];
        req.vars = vec![field("v", true)];
        req.post_vars = vec![field("w", true)];
        req.body_type = "json".into();
        req.auth_type = "inherit".into();
        req.post_script = "x".into();
        req.docs = "# Docs".into();
        req.tags = vec!["smoke".into()];
        assert_eq!(mark(&req, Section::Params, false), Mark::Count(2));
        assert_eq!(mark(&req, Section::Vars, false), Mark::Count(2));
        assert_eq!(mark(&req, Section::Body, false), Mark::Dot);
        assert_eq!(mark(&req, Section::Auth, false), Mark::None);
        assert_eq!(mark(&req, Section::Auth, true), Mark::Dot);
        assert_eq!(mark(&req, Section::Pre, false), Mark::Dot);
        assert_eq!(mark(&req, Section::Docs, false), Mark::Dot);
        assert_eq!(mark(&req, Section::Settings, false), Mark::Dot);
        assert_eq!(mark(&req, Section::Assertions, false), Mark::None);
    }

    #[test]
    fn tags_are_checked_like_tag_list() {
        let tags = vec!["smoke".to_owned()];
        let inherited = vec![("auth".to_owned(), "Users".to_owned())];
        assert_eq!(validate_tag("ready-1_ü", &tags, &inherited, true), Ok(()));
        assert_eq!(
            validate_tag("two words", &tags, &inherited, true).unwrap_err(),
            "Tags in BRU format must only contain letters, numbers, \"-\", \"_\"."
        );
        assert_eq!(validate_tag("two words", &tags, &inherited, false), Ok(()));
        assert!(validate_tag(" lead", &tags, &inherited, false).is_err());
        assert_eq!(
            validate_tag("smoke", &tags, &inherited, true).unwrap_err(),
            "Tag \"smoke\" already exists"
        );
        assert_eq!(
            validate_tag("auth", &tags, &inherited, true).unwrap_err(),
            "Tag \"auth\" is already inherited from folder \"Users\""
        );
        let all = vec![
            "auth".to_owned(),
            "Production".to_owned(),
            "smoke".to_owned(),
        ];
        assert_eq!(
            tag_hints(&all, &tags, &inherited, "pro"),
            vec!["Production"]
        );
        assert_eq!(tag_hints(&all, &tags, &inherited, ""), vec!["Production"]);
    }
}

/// Whether an inheriting request resolves to authentication: the innermost
/// folder or collection that sets a mode decides, as `hasEffectiveAuth`.
pub fn inherited_auth(scopes: &[bruno_files::Scope]) -> bool {
    auth_source(scopes).is_some_and(|i| scopes[i].auth_type != "none")
}

/// The scope an inheriting request takes its authentication from: the
/// deepest one (collection first, then folders) that sets a mode other
/// than Inherit.
pub fn auth_source(scopes: &[bruno_files::Scope]) -> Option<usize> {
    scopes
        .iter()
        .rposition(|scope| !matches!(scope.auth_type.as_str(), "" | "inherit"))
}

#[cfg(test)]
mod auth_tests {
    use super::*;
    use bruno_files::Scope;

    fn scope(mode: &str) -> Scope {
        Scope {
            auth_type: mode.into(),
            ..Scope::default()
        }
    }

    #[test]
    fn innermost_mode_decides() {
        assert!(!inherited_auth(&[]));
        assert!(inherited_auth(&[scope("bearer"), scope("inherit")]));
        assert!(!inherited_auth(&[scope("bearer"), scope("none")]));
        assert!(inherited_auth(&[scope("none"), scope("basic"), scope("")]));
    }
}

#[cfg(test)]
#[path = "logic_qa_tests.rs"]
mod qa_tests;

/// Which cell of an editable table a row error belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cell {
    Name,
    Value,
}

/// Bruno's header row checks (`headerNameRegex`, `headerValueRegex`).
pub fn header_error(field: &Field, cell: Cell) -> Option<&'static str> {
    match cell {
        Cell::Name if field.name.contains(js_space) => {
            Some("Header name cannot contain spaces or newlines")
        }
        Cell::Value if field.value.contains(['\r', '\n']) => {
            Some("Header value cannot contain newlines")
        }
        _ => None,
    }
}

/// JavaScript's `\s`: Unicode white space without U+0085, plus U+FEFF.
fn js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// Bruno's variable name check (`variableNameRegex`: `^[\w-.]*$`, whose
/// `\w` is ASCII only).
pub fn variable_error(field: &Field, cell: Cell) -> Option<&'static str> {
    let valid = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.';
    (cell == Cell::Name && !field.name.trim().is_empty() && !field.name.chars().all(valid)).then_some(
        "Variable contains invalid characters. Must only contain alphanumeric characters, \"-\", \"_\", \".\"",
    )
}

/// Bruno's authentication modes in the request and folder menu order,
/// with whether Bruno Native can edit and send each.
pub const AUTH_MODES: [(&str, &str, bool); 12] = [
    ("awsv4", "AWS Sig v4", true),
    ("basic", "Basic Auth", true),
    ("bearer", "Bearer Token", true),
    ("digest", "Digest Auth", true),
    ("ntlm", "NTLM Auth", true),
    ("oauth1", "OAuth 1.0", true),
    ("oauth2", "OAuth 2.0", true),
    ("wsse", "WSSE Auth", true),
    ("apikey", "API Key", true),
    ("akamai-edgegrid", "Akamai EdgeGrid", true),
    ("inherit", "Inherit", true),
    ("none", "No Auth", true),
];

/// The collection settings menu, which lists WSSE third and has no
/// Inherit.
pub const COLLECTION_AUTH_MODES: [&str; 11] = [
    "awsv4",
    "basic",
    "wsse",
    "bearer",
    "digest",
    "ntlm",
    "oauth1",
    "oauth2",
    "apikey",
    "akamai-edgegrid",
    "none",
];

/// Modes whose menu entry carries Bruno's "Beta" badge.
pub fn auth_mode_beta(mode: &str) -> bool {
    mode == "akamai-edgegrid"
}

/// One field of the Digest, NTLM, WSSE, AWS Sig v4 and EdgeGrid forms, in
/// Bruno's form order: name, label, whether it is masked, its InfoTip and
/// whether it sits under "Advanced Settings".
pub struct AuthField {
    pub name: &'static str,
    pub label: &'static str,
    pub secret: bool,
    pub tip: Option<&'static str>,
    pub advanced: bool,
}

const fn plain(name: &'static str, label: &'static str) -> AuthField {
    AuthField {
        name,
        label,
        secret: false,
        tip: None,
        advanced: false,
    }
}

const fn secret(name: &'static str, label: &'static str) -> AuthField {
    AuthField {
        name,
        label,
        secret: true,
        tip: None,
        advanced: false,
    }
}

const fn advanced(name: &'static str, label: &'static str, tip: &'static str) -> AuthField {
    AuthField {
        name,
        label,
        secret: false,
        tip: Some(tip),
        advanced: true,
    }
}

const USER_PASSWORD: &[AuthField] = &[
    plain("username", "Username"),
    secret("password", "Password"),
];
const NTLM: &[AuthField] = &[
    plain("username", "Username"),
    secret("password", "Password"),
    plain("domain", "Domain"),
];
const AWSV4: &[AuthField] = &[
    plain("accessKeyId", "Access Key ID"),
    secret("secretAccessKey", "Secret Access Key"),
    secret("sessionToken", "Session Token"),
    plain("service", "Service"),
    plain("region", "Region"),
    plain("profileName", "Profile Name"),
];
const EDGEGRID: &[AuthField] = &[
    secret("accessToken", "Access Token"),
    secret("clientToken", "Client Token"),
    secret("clientSecret", "Client Secret"),
    advanced("baseURL", "Base URL", "Defaults to the request URL if not specified."),
    advanced(
        "nonce",
        "Nonce",
        "A unique nonce is required per request. Defaults to an auto-generated UUID v4 if not provided.",
    ),
    advanced(
        "timestamp",
        "Timestamp",
        "UTC timestamp of when the request is signed (yyyyMMddTHH:mm:ss+0000). Defaults to current time if not provided.",
    ),
    advanced(
        "headersToSign",
        "Headers to Sign",
        "Comma-separated list of headers to include in the signature.",
    ),
    advanced(
        "maxBodySize",
        "Max Body Size",
        "Maximum message body size to include in the signature, in bytes. Defaults to 131072.",
    ),
];

/// The form of a Digest, NTLM, WSSE, AWS Sig v4 or EdgeGrid mode.
pub fn signed_auth_form(mode: &str) -> Option<&'static [AuthField]> {
    match mode {
        "digest" | "wsse" => Some(USER_PASSWORD),
        "ntlm" => Some(NTLM),
        "awsv4" => Some(AWSV4),
        "akamai-edgegrid" => Some(EDGEGRID),
        _ => None,
    }
}

/// The menu label of an authentication mode id.
pub fn auth_mode_label(mode: &str) -> &str {
    AUTH_MODES
        .iter()
        .find(|(id, ..)| *id == mode)
        .map_or(mode, |(_, label, _)| label)
}

/// The form label of a Basic, Bearer or API Key field.
pub fn auth_field_label(name: &str) -> &str {
    match name {
        "username" => "Username",
        "password" => "Password",
        "token" => "Token",
        "key" => "Key",
        "value" => "Value",
        "placement" => "Add To",
        other => other,
    }
}

#[cfg(test)]
mod row_checks {
    use super::*;

    fn field(name: &str, value: &str) -> Field {
        Field {
            name: name.into(),
            value: value.into(),
            ..Default::default()
        }
    }

    #[test]
    fn header_and_variable_errors() {
        assert_eq!(header_error(&field("X-A", "a b"), Cell::Name), None);
        assert!(header_error(&field("X A", ""), Cell::Name).is_some());
        assert!(header_error(&field("X\tA", ""), Cell::Name).is_some());
        assert_eq!(header_error(&field("", "a b"), Cell::Value), None);
        assert!(header_error(&field("", "a\nb"), Cell::Value).is_some());
        assert_eq!(variable_error(&field("api.key-1_x", ""), Cell::Name), None);
        assert_eq!(variable_error(&field("  ", ""), Cell::Name), None);
        assert!(variable_error(&field("a b", ""), Cell::Name).is_some());
        assert!(variable_error(&field("a{b", ""), Cell::Value).is_none());
    }

    #[test]
    fn auth_labels() {
        assert_eq!(auth_mode_label("apikey"), "API Key");
        assert_eq!(auth_mode_label("none"), "No Auth");
        assert_eq!(auth_mode_label("custom"), "custom");
        assert_eq!(auth_field_label("placement"), "Add To");
        assert!(AUTH_MODES.iter().all(|m| m.2));
        assert_eq!(auth_mode_label("akamai-edgegrid"), "Akamai EdgeGrid");
        assert!(auth_mode_beta("akamai-edgegrid") && !auth_mode_beta("ntlm"));
        // Every form field is one Bruno stores for the mode, and back.
        for mode in ["digest", "ntlm", "wsse", "awsv4", "akamai-edgegrid"] {
            let form = signed_auth_form(mode).unwrap();
            let stored = bruno_files::auth_fields(mode);
            assert_eq!(form.len(), stored.len(), "{mode}");
            assert!(form.iter().all(|f| stored.contains(&f.name)), "{mode}");
        }
        assert!(signed_auth_form("basic").is_none());
        assert_eq!(
            COLLECTION_AUTH_MODES.len() + 1,
            AUTH_MODES.len(),
            "the collection menu has every mode but Inherit"
        );
    }
}
