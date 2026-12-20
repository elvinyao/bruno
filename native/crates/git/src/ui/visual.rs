//! Bruno's request visual diff (Git/VisualDiffViewer): two panes, old and
//! new, with collapsible URL, Params, Headers, Auth and Body sections.
//! The model is plain data so it can be tested without drawing.
use std::collections::HashMap;

use bruno_files::{Field, MultipartValue, Request};
use egui::{vec2, Align, Color32, FontId, Label, Layout, RichText, Sense, Ui};

use super::{tint, ACCENT, GREEN, INK, LINE, MUTED, RED};
use crate::git::diff::Sides;

/// The height of a body line.
const ROW: f32 = 18.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Same,
    Added,
    Deleted,
    Modified,
}

impl Mark {
    fn badge(self) -> Option<&'static str> {
        match self {
            Self::Same => None,
            Self::Added => Some("A"),
            Self::Deleted => Some("D"),
            Self::Modified => Some("M"),
        }
    }

    fn color(self) -> Color32 {
        match self {
            Self::Same => INK(),
            Self::Added => GREEN(),
            Self::Deleted => RED(),
            Self::Modified => ACCENT(),
        }
    }
}

/// The side being drawn: old marks removals, new marks additions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Old,
    New,
}

impl Side {
    fn missing(self) -> Mark {
        match self {
            Self::Old => Mark::Deleted,
            Self::New => Mark::Added,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cell {
    pub mark: Mark,
    pub enabled: Option<bool>,
    pub key: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Block {
    Url {
        method: String,
        method_mark: Mark,
        parts: Vec<(String, Mark)>,
    },
    Table {
        title: Option<String>,
        mark: Mark,
        rows: Vec<Cell>,
    },
    Text {
        title: Option<String>,
        mark: Mark,
        lines: Vec<(String, Mark)>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Section {
    pub title: &'static str,
    pub changed: bool,
    pub old: Option<Vec<Block>>,
    pub new: Option<Vec<Block>>,
}

/// Longest common subsequence pairs of two token lists, as Bruno's
/// computeLCS. Large inputs fall back to marking everything changed.
fn lcs<T: PartialEq>(a: &[T], b: &[T]) -> Vec<(usize, usize)> {
    if a.len().saturating_mul(b.len()) > 4_000_000 {
        return Vec::new();
    }
    let mut table = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            table[i][j] = if a[i] == b[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut pairs) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            pairs.push((i, j));
            i += 1;
            j += 1;
        } else if table[i + 1][j] >= table[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}

/// Marks for `current`'s tokens against `other`'s: tokens outside the common
/// subsequence are removed (old side) or added (new side).
fn marks<T: PartialEq + Clone>(current: &[T], other: &[T], side: Side) -> Vec<(T, Mark)> {
    let pairs = lcs(current, other);
    let kept: std::collections::HashSet<usize> = pairs.iter().map(|(i, _)| *i).collect();
    current
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let mark = if kept.contains(&i) {
                Mark::Same
            } else {
                side.missing()
            };
            (t.clone(), mark)
        })
        .collect()
}

/// Bruno's splitWithSeparators: words and the separators between them.
fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        if c.is_whitespace() || "/?&=.-_:@".contains(c) {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            out.push(c.to_string());
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Bruno's computeWordDiffFor{Old,New}, with neighbouring parts of the same
/// mark merged.
pub(crate) fn word_diff(current: &str, other: &str, side: Side) -> Vec<(String, Mark)> {
    if current == other {
        return vec![(current.to_owned(), Mark::Same)];
    }
    if current.is_empty() {
        return Vec::new();
    }
    if other.is_empty() {
        return vec![(current.to_owned(), side.missing())];
    }
    let mut merged: Vec<(String, Mark)> = Vec::new();
    for (word, mark) in marks(&words(current), &words(other), side) {
        match merged.last_mut() {
            Some((text, last)) if *last == mark => text.push_str(&word),
            _ => merged.push((word, mark)),
        }
    }
    merged
}

/// Bruno's computeLineDiffFor{Old,New}.
pub(crate) fn line_diff(current: &str, other: &str, side: Side) -> Vec<(String, Mark)> {
    let lines = |s: &str| s.split('\n').map(str::to_owned).collect::<Vec<_>>();
    if current == other {
        return lines(current)
            .into_iter()
            .map(|l| (l, Mark::Same))
            .collect();
    }
    if current.is_empty() {
        return Vec::new();
    }
    if other.is_empty() {
        return lines(current)
            .into_iter()
            .map(|l| (l, side.missing()))
            .collect();
    }
    marks(&lines(current), &lines(other), side)
}

/// Rows of `current` keyed by name against `other`, as Bruno's
/// VisualDiffHeaders and VisualDiffParams.
fn field_rows(current: &[Field], other: &[Field], side: Side) -> Vec<Cell> {
    let others: HashMap<&str, &Field> = other.iter().map(|f| (f.name.as_str(), f)).collect();
    current
        .iter()
        .map(|field| {
            let mark = match others.get(field.name.as_str()) {
                None => side.missing(),
                Some(o) if o.value != field.value || o.enabled != field.enabled => Mark::Modified,
                Some(_) => Mark::Same,
            };
            Cell {
                mark,
                enabled: Some(field.enabled),
                key: field.name.clone(),
                value: field.value.clone(),
            }
        })
        .collect()
}

fn table(title: Option<&str>, mark: Mark, rows: Vec<Cell>) -> Option<Block> {
    (!rows.is_empty()).then(|| Block::Table {
        title: title.map(str::to_owned),
        mark,
        rows,
    })
}

fn pair_mark(current: &str, other: Option<&str>, side: Side) -> Mark {
    match other {
        None => side.missing(),
        Some(o) if o != current => Mark::Modified,
        Some(_) => Mark::Same,
    }
}

fn auth_label(mode: &str) -> String {
    match mode {
        "awsv4" => "AWS Signature v4",
        "basic" => "Basic Auth",
        "bearer" => "Bearer Token",
        "digest" => "Digest Auth",
        "ntlm" => "NTLM",
        "oauth2" => "OAuth 2.0",
        "wsse" => "WSSE",
        "apikey" => "API Key",
        other => other,
    }
    .to_owned()
}

fn auth_field_label(key: &str) -> String {
    // Rust keeps Bruno's file keys; the JS labels use camelCase keys.
    let mut camel = String::new();
    let mut upper = false;
    for c in key.chars() {
        if c == '_' {
            upper = true;
        } else if upper {
            camel.extend(c.to_uppercase());
            upper = false;
        } else {
            camel.push(c);
        }
    }
    match camel.as_str() {
        "accessKeyId" => "Access Key ID",
        "secretAccessKey" => "Secret Access Key",
        "sessionToken" => "Session Token",
        "service" => "Service",
        "region" => "Region",
        "profileName" => "Profile Name",
        "username" => "Username",
        "password" => "Password",
        "domain" => "Domain",
        "token" => "Token",
        "key" => "Key",
        "value" => "Value",
        "placement" => "Placement",
        "grantType" => "Grant Type",
        "callbackUrl" => "Callback URL",
        "authorizationUrl" => "Authorization URL",
        "accessTokenUrl" => "Access Token URL",
        "refreshTokenUrl" => "Refresh Token URL",
        "clientId" => "Client ID",
        "clientSecret" => "Client Secret",
        "scope" => "Scope",
        "state" => "State",
        "pkce" => "PKCE",
        "credentialsPlacement" => "Credentials Placement",
        "credentialsId" => "Credentials ID",
        "tokenPlacement" => "Token Placement",
        "tokenHeaderPrefix" => "Token Header Prefix",
        "tokenQueryKey" => "Token Query Key",
        "autoFetchToken" => "Auto Fetch Token",
        "autoRefreshToken" => "Auto Refresh Token",
        _ => key,
    }
    .to_owned()
}

fn body_label(mode: &str) -> String {
    match mode {
        "json" => "JSON",
        "text" => "Text",
        "xml" => "XML",
        "sparql" => "SPARQL",
        "graphql" => "GraphQL",
        "formUrlEncoded" => "Form URL Encoded",
        "multipartForm" => "Multipart Form",
        "file" => "File",
        other => other,
    }
    .to_owned()
}

fn url_blocks(current: &Request, other: Option<&Request>, side: Side) -> Vec<Block> {
    let other_url = other.map_or("", |o| o.url.as_str());
    let method_mark = match other {
        Some(o) if !o.method.eq_ignore_ascii_case(&current.method) => side.missing(),
        _ => Mark::Same,
    };
    vec![Block::Url {
        method: if current.method.is_empty() {
            "GET".into()
        } else {
            current.method.to_uppercase()
        },
        method_mark,
        parts: word_diff(&current.url, other_url, side),
    }]
}

fn params_blocks(current: &Request, other: Option<&Request>, side: Side) -> Vec<Block> {
    let empty = Vec::new();
    let (query, path) = other.map_or((&empty, &empty), |o| (&o.params, &o.path_params));
    [
        table(
            Some("Query Parameters"),
            Mark::Same,
            field_rows(&current.params, query, side),
        ),
        table(
            Some("Path Parameters"),
            Mark::Same,
            field_rows(&current.path_params, path, side),
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn auth_blocks(current: &Request, other: Option<&Request>, side: Side) -> Vec<Block> {
    let other_mode = other.map(|o| o.auth_type.as_str());
    let mut blocks = vec![Block::Table {
        title: None,
        mark: Mark::Same,
        rows: vec![Cell {
            mark: pair_mark(&current.auth_type, other_mode, side),
            enabled: None,
            key: "Auth Mode".into(),
            value: auth_label(&current.auth_type),
        }],
    }];
    if !current.auth.is_empty() {
        let others: HashMap<&str, &str> = other
            .filter(|o| o.auth_type == current.auth_type)
            .map(|o| {
                o.auth
                    .iter()
                    .map(|f| (f.name.as_str(), f.value.as_str()))
                    .collect()
            })
            .unwrap_or_default();
        let rows: Vec<Cell> = current
            .auth
            .iter()
            .map(|f| Cell {
                mark: pair_mark(&f.value, others.get(f.name.as_str()).copied(), side),
                enabled: None,
                key: auth_field_label(&f.name),
                value: f.value.clone(),
            })
            .collect();
        let mark = if others.is_empty() {
            side.missing()
        } else if rows.iter().any(|r| r.mark != Mark::Same) {
            Mark::Modified
        } else {
            Mark::Same
        };
        blocks.extend(table(Some(&auth_label(&current.auth_type)), mark, rows));
    }
    blocks
}

fn multipart_text(value: &MultipartValue) -> String {
    match value {
        MultipartValue::Text(text) => text.clone(),
        MultipartValue::Files(files) => files.join(", "),
    }
}

fn body_blocks(current: &Request, other: Option<&Request>, side: Side) -> Vec<Block> {
    let other_mode = other.map(|o| o.body_type.as_str());
    let mut blocks = vec![Block::Table {
        title: None,
        mark: Mark::Same,
        rows: vec![Cell {
            mark: pair_mark(&current.body_type, other_mode, side),
            enabled: None,
            key: "Body Mode".into(),
            value: body_label(&current.body_type),
        }],
    }];
    let same_mode = other_mode == Some(current.body_type.as_str());
    let title = Some(body_label(&current.body_type));
    let text_block = |title: Option<String>, mine: &str, theirs: &str| {
        let lines = line_diff(mine, theirs, side);
        let mark = if mine == theirs {
            Mark::Same
        } else if theirs.is_empty() {
            side.missing()
        } else {
            Mark::Modified
        };
        (!lines.is_empty()).then_some(Block::Text { title, mark, lines })
    };
    match current.body_type.as_str() {
        "json" | "text" | "xml" | "sparql" => {
            let theirs = other.filter(|_| same_mode).map_or("", |o| o.body.as_str());
            blocks.extend(text_block(title, &current.body, theirs));
        }
        "graphql" => {
            let theirs = other.filter(|_| same_mode).map(|o| &o.graphql);
            blocks.extend(text_block(
                Some("Query".into()),
                &current.graphql.query,
                theirs.map_or("", |g| g.query.as_str()),
            ));
            blocks.extend(text_block(
                Some("Variables".into()),
                &current.graphql.variables,
                theirs.map_or("", |g| g.variables.as_str()),
            ));
        }
        "formUrlEncoded" => {
            let empty = Vec::new();
            let theirs = other.filter(|_| same_mode).map_or(&empty, |o| &o.form);
            let rows = field_rows(&current.form, theirs, side);
            let mark = section_mark(&rows, theirs.is_empty(), side);
            blocks.extend(table(title.as_deref(), mark, rows));
        }
        "multipartForm" => {
            let others: HashMap<&str, (String, bool)> = other
                .filter(|_| same_mode)
                .map(|o| {
                    o.multipart
                        .iter()
                        .map(|f| (f.name.as_str(), (multipart_text(&f.value), f.enabled)))
                        .collect()
                })
                .unwrap_or_default();
            let rows: Vec<Cell> = current
                .multipart
                .iter()
                .map(|f| {
                    let value = multipart_text(&f.value);
                    let mark = match others.get(f.name.as_str()) {
                        None => side.missing(),
                        Some((v, e)) if *v != value || *e != f.enabled => Mark::Modified,
                        Some(_) => Mark::Same,
                    };
                    Cell {
                        mark,
                        enabled: Some(f.enabled),
                        key: f.name.clone(),
                        value,
                    }
                })
                .collect();
            let mark = section_mark(&rows, others.is_empty(), side);
            blocks.extend(table(title.as_deref(), mark, rows));
        }
        "file" => {
            let others: Vec<&str> = other
                .filter(|_| same_mode)
                .map(|o| o.binary.iter().map(|b| b.file_path.as_str()).collect())
                .unwrap_or_default();
            let rows: Vec<Cell> = current
                .binary
                .iter()
                .map(|b| Cell {
                    mark: if others.contains(&b.file_path.as_str()) {
                        Mark::Same
                    } else {
                        side.missing()
                    },
                    enabled: Some(b.selected),
                    key: "File Path".into(),
                    value: b.file_path.clone(),
                })
                .collect();
            let mark = section_mark(&rows, others.is_empty(), side);
            blocks.extend(table(title.as_deref(), mark, rows));
        }
        _ => {}
    }
    blocks
}

fn section_mark(rows: &[Cell], other_empty: bool, side: Side) -> Mark {
    if other_empty {
        side.missing()
    } else if rows.iter().any(|r| r.mark != Mark::Same) {
        Mark::Modified
    } else {
        Mark::Same
    }
}

type Builder = fn(&Request, Option<&Request>, Side) -> Vec<Block>;
/// A section's title, hasContent, blocks and sectionHasChanges.
type Spec = (
    &'static str,
    fn(&Request) -> bool,
    Builder,
    fn(&Request, &Request) -> bool,
);

/// Bruno's SECTIONS with hasContent and sectionHasChanges.
pub(crate) fn sections(sides: &Sides) -> Vec<Section> {
    let specs: [Spec; 5] = [
        (
            "URL",
            |_| true,
            url_blocks,
            |a, b| a.url != b.url || a.method != b.method,
        ),
        (
            "Params",
            |r| !r.params.is_empty() || !r.path_params.is_empty(),
            params_blocks,
            |a, b| a.params != b.params || a.path_params != b.path_params,
        ),
        (
            "Headers",
            |r| !r.headers.is_empty(),
            |c, o, s| {
                let empty = Vec::new();
                table(
                    None,
                    Mark::Same,
                    field_rows(&c.headers, o.map_or(&empty, |o| &o.headers), s),
                )
                .into_iter()
                .collect()
            },
            |a, b| a.headers != b.headers,
        ),
        (
            "Auth",
            |r| !matches!(r.auth_type.as_str(), "" | "none"),
            auth_blocks,
            |a, b| a.auth_type != b.auth_type || a.auth != b.auth,
        ),
        (
            "Body",
            |r| !matches!(r.body_type.as_str(), "" | "none"),
            body_blocks,
            |a, b| {
                a.body_type != b.body_type
                    || a.body != b.body
                    || a.form != b.form
                    || a.multipart != b.multipart
                    || a.binary != b.binary
                    || a.graphql != b.graphql
            },
        ),
    ];
    let (old, new) = (sides.old.as_ref(), sides.new.as_ref());
    specs
        .into_iter()
        .filter_map(|(title, has, build, differs)| {
            let has_old = old.filter(|r| has(r));
            let has_new = new.filter(|r| has(r));
            if has_old.is_none() && has_new.is_none() {
                return None;
            }
            let changed = match (old, new) {
                (Some(a), Some(b)) => differs(a, b),
                _ => true,
            };
            Some(Section {
                title,
                changed,
                old: has_old.map(|r| build(r, new, Side::Old)),
                new: has_new.map(|r| build(r, old, Side::New)),
            })
        })
        .collect()
}

/// A parsed visual diff with its sections, built once per diff on the Git
/// worker, since the LCS tables behind them are too costly for a frame.
#[derive(Clone, Debug)]
pub(crate) struct Visual {
    pub sides: Sides,
    pub sections: Vec<Section>,
}

impl Visual {
    pub(crate) fn new(sides: Sides) -> Self {
        let sections = sections(&sides);
        Self { sides, sections }
    }
}

/// Two diffs are the same when their requests are; the sections follow.
impl PartialEq for Visual {
    fn eq(&self, other: &Self) -> bool {
        self.sides == other.sides
    }
}

/// Draw the visual diff. `folded` keeps the sections the user toggled;
/// unchanged sections start folded, as in Bruno.
pub(crate) fn show(
    ui: &mut Ui,
    visual: &Visual,
    labels: (&str, &str),
    folded: &mut HashMap<&'static str, bool>,
) {
    if visual.sides.old.is_none() && visual.sides.new.is_none() {
        ui.label(RichText::new("No content to display").color(MUTED()));
        return;
    }
    let half = ((ui.available_width() - 12.) / 2.).max(60.);
    ui.horizontal(|ui| {
        for label in [labels.0, labels.1] {
            ui.allocate_ui_with_layout(
                vec2(half, 20.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.label(RichText::new(label).strong().color(MUTED()));
                },
            );
        }
    });
    ui.separator();
    for section in &visual.sections {
        let closed = folded.entry(section.title).or_insert(!section.changed);
        let arrow = if *closed { "▸" } else { "▾" };
        let header = ui.add(
            Label::new(RichText::new(format!("{arrow}  {}", section.title)).strong())
                .sense(Sense::click()),
        );
        if header.clicked() {
            *closed = !*closed;
        }
        if *closed {
            continue;
        }
        ui.horizontal_top(|ui| {
            for blocks in [&section.old, &section.new] {
                ui.allocate_ui_with_layout(vec2(half, 0.), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(half);
                    for block in blocks.iter().flatten() {
                        draw_block(ui, block);
                    }
                });
            }
        });
        ui.add_space(4.);
        ui.painter().hline(
            ui.max_rect().x_range(),
            ui.cursor().top(),
            egui::Stroke::new(1_f32, LINE()),
        );
        ui.add_space(4.);
    }
}

/// A left-aligned column of `width`.
fn cell(ui: &mut Ui, width: f32, label: Label) {
    ui.allocate_ui_with_layout(
        vec2(width, 18.),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_width(width);
            ui.add(label);
        },
    );
}

fn badge(ui: &mut Ui, mark: Mark) {
    let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
    if let Some(letter) = mark.badge() {
        ui.painter().rect_filled(rect, 3, tint(mark.color(), 0.2));
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            letter,
            FontId::monospace(11.),
            mark.color(),
        );
    }
}

fn draw_block(ui: &mut Ui, block: &Block) {
    let width = ui.available_width();
    match block {
        Block::Url {
            method,
            method_mark,
            parts,
        } => {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.label(
                    RichText::new(format!("{method} "))
                        .strong()
                        .color(method_mark.color()),
                );
                for (text, mark) in parts {
                    let mut rich = RichText::new(text).monospace().color(mark.color());
                    if *mark != Mark::Same {
                        rich = rich.background_color(tint(mark.color(), 0.18));
                    }
                    ui.label(rich);
                }
            });
        }
        Block::Table { title, mark, rows } => {
            if let Some(title) = title {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).size(12.).strong().color(MUTED()));
                    badge(ui, *mark);
                });
            }
            // Bruno's table heads: Key / Value for fields, Field / Value for modes.
            let head = match rows.first() {
                Some(row) if row.key == "File Path" => None,
                Some(row) if row.enabled.is_some() => Some(("Key", "Value")),
                Some(_) => Some(("Field", "Value")),
                None => None,
            };
            if let Some((key, value)) = head {
                ui.allocate_ui_with_layout(
                    vec2(width, 18.),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.add_space(if rows[0].enabled.is_some() { 40. } else { 24. });
                        let key_width = (ui.available_width() * 0.4).max(30.);
                        cell(
                            ui,
                            key_width,
                            Label::new(RichText::new(key).size(11.).color(MUTED())),
                        );
                        ui.label(RichText::new(value).size(11.).color(MUTED()));
                    },
                );
            }
            for row in rows {
                let fill = ui.painter().add(egui::Shape::Noop);
                let response = ui.allocate_ui_with_layout(
                    vec2(width, 22.),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        badge(ui, row.mark);
                        if let Some(enabled) = row.enabled {
                            ui.label(RichText::new(if enabled { "☑" } else { "☐" }).color(MUTED()));
                        }
                        let key_width = (ui.available_width() * 0.4).max(30.);
                        cell(
                            ui,
                            key_width,
                            Label::new(RichText::new(&row.key).strong()).truncate(),
                        );
                        ui.add(Label::new(RichText::new(&row.value).monospace()).truncate())
                            .on_hover_text(&row.value);
                    },
                );
                if row.mark != Mark::Same {
                    ui.painter().set(
                        fill,
                        egui::Shape::rect_filled(
                            response.response.rect,
                            0,
                            tint(row.mark.color(), 0.1),
                        ),
                    );
                }
            }
        }
        Block::Text { title, mark, lines } => {
            if let Some(title) = title {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).size(12.).strong().color(MUTED()));
                    badge(ui, *mark);
                });
            }
            // Lay out only the lines inside the view: a body can have
            // thousands, and both panes are drawn every frame.
            let (rect, _) =
                ui.allocate_exact_size(vec2(width, ROW * lines.len() as f32), Sense::hover());
            let clip = ui.clip_rect().intersect(rect);
            if clip.is_positive() {
                let first = ((clip.top() - rect.top()) / ROW).floor().max(0.) as usize;
                let last = (((clip.bottom() - rect.top()) / ROW).ceil() as usize).min(lines.len());
                let painter = ui.painter().with_clip_rect(clip);
                for (i, (line, mark)) in lines.iter().enumerate().take(last).skip(first) {
                    let row = egui::Rect::from_min_size(
                        rect.left_top() + vec2(0., ROW * i as f32),
                        vec2(width, ROW),
                    );
                    if *mark != Mark::Same {
                        painter.rect_filled(row, 0, tint(mark.color(), 0.1));
                    }
                    let galley =
                        painter.layout_no_wrap(line.clone(), FontId::monospace(12.), mark.color());
                    painter.galley(
                        row.left_center() + vec2(4., -galley.size().y / 2.),
                        galley,
                        mark.color(),
                    );
                }
            }
        }
    }
}
