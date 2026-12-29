pub(crate) mod alerts;
pub mod events;
pub(crate) mod format;
pub(crate) mod highlight;
mod jsonpath;
pub mod timeline;
mod tree;
pub(crate) mod xml;

use crate::{theme::*, toast::Kind as ToastKind};
use eframe::egui::*;
use format::{Format, Preview};
use highlight::{Lang, Tok};
use serde_json::Value;
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex, OnceLock, PoisonError},
    time::{Duration, Instant},
};

pub use format::{format_size, status_ok, status_text, stopwatch};
// The editors' Ctrl/Cmd+click links (not used by the examples that
// include this file).
#[allow(unused_imports)]
pub use format::links;
pub use timeline::Outcome;

pub struct Reply {
    pub status: u16,
    pub elapsed: Duration,
    pub headers: Vec<(String, String)>,
    /// The body, shared with the viewer's workers and the timeline.
    pub raw: Arc<[u8]>,
    /// Whether a script, test or assertion failed.
    pub failed: bool,
    /// The server's reason phrase when it is not the usual one for the
    /// status, as Bruno's `statusText` keeps it.
    pub reason: Option<String>,
    pub view: Arc<Body>,
    /// The URL the request went to, for download names and HTML previews.
    pub url: String,
    pub results: TestResults,
    /// Console output of the request's scripts.
    pub logs: Vec<String>,
    /// Script errors after the response arrived.
    pub errors: Vec<String>,
    /// The first post-response and tests script error, as the runner
    /// lists them.
    pub script_errors: Vec<(ScriptKind, String)>,
}

/// A script that runs after the response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptKind {
    PostResponse,
    Tests,
}

/// One test or assertion result.
#[derive(Clone, Debug, PartialEq)]
pub struct TestRow {
    pub name: String,
    pub passed: bool,
    pub error: Option<String>,
}

/// Results grouped as Bruno's Tests tab shows them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TestResults {
    pub pre: Vec<TestRow>,
    pub post: Vec<TestRow>,
    pub tests: Vec<TestRow>,
    pub assertions: Vec<TestRow>,
}

impl TestResults {
    /// File a result under the group of the script phase that produced it.
    pub fn push(&mut self, phase: &str, row: TestRow) {
        let phase = phase.to_ascii_lowercase();
        let group = if phase.contains("pre-request") {
            &mut self.pre
        } else if phase.contains("post-response") || phase.contains("post response") {
            &mut self.post
        } else if phase == "assertions" {
            &mut self.assertions
        } else {
            &mut self.tests
        };
        group.push(row);
    }
    fn groups(&self) -> [(&'static str, &[TestRow]); 4] {
        [
            ("Pre-Request Tests", &self.pre),
            ("Post-Response Tests", &self.post),
            ("Tests", &self.tests),
            ("Assertions", &self.assertions),
        ]
    }
    fn counts(&self) -> [usize; 4] {
        self.groups().map(|(_, rows)| rows.len())
    }
    /// The Tests tab's superscript: failures in red, else the total in green.
    fn mark(&self) -> Mark {
        let rows = self.groups().into_iter().flat_map(|(_, rows)| rows.iter());
        let (total, failed) = rows.fold((0, 0), |(t, f), r| (t + 1, f + usize::from(!r.passed)));
        match (total, failed) {
            (0, _) => Mark::None,
            (_, 0) => Mark::Tinted(total, green()),
            (_, f) => Mark::Tinted(f, red()),
        }
    }
}

/// Where a response is shown: the request file, whose folder a download
/// starts in, and the pane layout.
pub struct Host<'a> {
    pub path: Option<&'a Path>,
    pub stacked: bool,
}

/// A change the viewer asks its owner to make.
pub enum Action {
    Clear,
    ToggleLayout,
    /// The bookmark: save the response as an example (B16).
    SaveExample,
    Toast(ToastKind, String),
    /// The Large Response Warning's "Preferences" link: General.
    OpenPreferences,
    /// An error's source location: open this kind of script
    /// (`pre-request`, `post-response` or `test`) of the request.
    JumpToScript(&'static str),
}

/// Bruno's default `maxPreviewSizeMB`.
const MAX_PREVIEW_BYTES: usize = 10 * 1024 * 1024;

thread_local! {
    /// Preferences > General > Max Preview Size, for this thread's viewers.
    static MAX_PREVIEW: std::cell::Cell<usize> = const { std::cell::Cell::new(MAX_PREVIEW_BYTES) };
}

/// Responses larger than `bytes` open on the Large Response Warning.
pub fn set_max_preview_bytes(bytes: usize) {
    MAX_PREVIEW.with(|max| max.set(bytes));
}

pub(crate) fn max_preview_bytes() -> usize {
    MAX_PREVIEW.with(std::cell::Cell::get)
}
/// Formatting larger bodies runs off the UI thread.
const BACKGROUND_BYTES: usize = 512 * 1024;
const ROW: f32 = 19.;

/// The app's "Set as variable" (Bruno's SetAsVariableMenu and popover)
/// for text selected in the response body: `open` on a right-click over
/// the selection with the body text and the selected bytes, `show` every
/// frame the body is drawn. Given by the app, so the viewer stays free of
/// the editors.
#[derive(Clone, Copy)]
pub struct SetVarHooks {
    pub open: fn(&Ui, Id, &str, Range<usize>),
    pub show: fn(&Ui, Id),
}

static SET_VAR: OnceLock<SetVarHooks> = OnceLock::new();

/// Offer "Set as variable" in response bodies (once, at start).
pub fn set_var_hooks(hooks: SetVarHooks) {
    let _ = SET_VAR.set(hooks);
}

/// Text selected in the editor body, in bytes of the body's text, kept by
/// the viewer and drawn over the rows in view only, so long bodies cost
/// nothing more to scroll.
#[derive(Clone, Debug, Default)]
struct BodySelection {
    /// The body it belongs to (its [`Body::generation`]; an address could
    /// be reused by the next body after a clear or a resend).
    body: u64,
    anchor: usize,
    head: usize,
    dragging: bool,
}

impl BodySelection {
    fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    /// Keep both ends inside `text` and on character boundaries, so a
    /// selection can never slice a multibyte character.
    fn clamp(&mut self, text: &str) {
        let floor = |mut at: usize| {
            at = at.min(text.len());
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            at
        };
        self.anchor = floor(self.anchor);
        self.head = floor(self.head);
    }
}

/// Each body gets its own number, for [`BodySelection::body`].
static BODY_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// One drawn row: its screen rect for the text, its galley and where its
/// text starts in the body.
struct DrawnRow {
    rect: Rect,
    origin: Pos2,
    galley: Arc<Galley>,
    start: usize,
    len: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
enum Pane {
    #[default]
    Response,
    Headers,
    Timeline,
    Tests,
}

/// What the editor shows: a format and, for JSON, the filter.
#[derive(Clone, PartialEq, Eq)]
struct BodyKey(Format, String);

#[derive(Default)]
struct Find {
    query: String,
    matches: Vec<usize>,
    current: usize,
    jump: bool,
    pending: Option<mpsc::Receiver<(String, Vec<usize>)>>,
    searched: String,
}

/// A value made on the UI thread for small bodies and on a worker thread
/// for large ones.
#[derive(Default)]
enum Lazy<T> {
    #[default]
    Empty,
    Pending(mpsc::Receiver<T>),
    Ready(T),
    Failed,
}

impl<T: Send + 'static> Lazy<T> {
    fn is_empty(&self) -> bool {
        matches!(self, Lazy::Empty)
    }
    fn set(&mut self, value: T) {
        *self = Lazy::Ready(value);
    }
    fn spawn(&mut self, ctx: &eframe::egui::Context, make: impl FnOnce() -> T + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(make());
            ctx.request_repaint();
        });
        *self = Lazy::Pending(rx);
    }
    /// The value once it is ready.
    fn poll(&mut self) -> Option<&T> {
        if let Lazy::Pending(rx) = self {
            match rx.try_recv() {
                Ok(value) => *self = Lazy::Ready(value),
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => *self = Lazy::Failed,
            }
        }
        match self {
            Lazy::Ready(value) => Some(value),
            _ => None,
        }
    }
}

/// The response body parsed as JSON once per response, shared by the
/// filter, the JSON tree and copy.
type Parsed = Arc<OnceLock<Result<Value, String>>>;

fn parse_json(raw: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(raw).map_err(|e| e.to_string())
}

#[derive(Default)]
struct JsonTree {
    /// A worker thread is filling `Viewer::parsed`.
    parsing: bool,
    toggles: tree::Toggles,
    rows: Option<Arc<Vec<tree::Row>>>,
}

type XmlModel = Result<(String, Value), &'static str>;

#[derive(Default)]
struct XmlTree {
    root: Lazy<Arc<XmlModel>>,
    toggles: tree::Toggles,
    rows: Option<Arc<Vec<tree::Row>>>,
}

/// The text preview's decoded body, its lines and its http(s) links.
struct TextLines {
    text: String,
    lines: Vec<Range<usize>>,
    links: Vec<Range<usize>>,
}

impl TextLines {
    fn new(raw: &[u8]) -> Self {
        let text = String::from_utf8_lossy(raw).into_owned();
        let lines = line_ranges(&text);
        // Links never cross a line break, so one pass over the whole text
        // finds the same links as one pass per line.
        let links = format::links(&text);
        Self { text, lines, links }
    }
}

/// Byte ranges of the text preview's rows.
type TextRows = Arc<Vec<Range<usize>>>;

/// The text preview: wrapped into rows of `cols` columns, so the scroll
/// area draws only the rows in view.
#[derive(Default)]
struct TextPreview {
    source: Lazy<Arc<TextLines>>,
    rows: Option<(usize, TextRows)>,
    pending_rows: Option<(usize, mpsc::Receiver<TextRows>)>,
}

#[derive(Default)]
pub struct Viewer {
    /// Moves the response body to this scroll offset on the next frame.
    pub scroll_offset: Option<f32>,
    /// Offer "Save current response as example" (a saved HTTP request,
    /// B16).
    pub examples: bool,
    pane: Pane,
    format: Option<Format>,
    preview: bool,
    content_type: Option<String>,
    filter_open: bool,
    filter: String,
    find: Find,
    body: Option<(BodyKey, Arc<Body>)>,
    pending_body: Option<(BodyKey, mpsc::Receiver<Arc<Body>>)>,
    large_shown: bool,
    parsed: Parsed,
    json: JsonTree,
    xml: XmlTree,
    text: TextPreview,
    test_counts: Option<[usize; 4]>,
    tests_open: [bool; 4],
    console_open: bool,
    copied: Option<Instant>,
    copy_pending: Option<mpsc::Receiver<String>>,
    /// Files written for "Open in browser" / "Open in default app".
    temp_files: Vec<PathBuf>,
    /// The runner's result details: no response actions and no Clear
    /// Timeline.
    runner: bool,
    timeline: timeline::Timeline,
    alerts: alerts::Alerts,
    selection: BodySelection,
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.remove_temp_files();
    }
}

pub struct Body {
    text: String,
    offsets: Vec<usize>,
    lang: Lang,
    /// Unique per body made, never reused.
    generation: u64,
}

// Insert whitespace only. Parsing to a JSON map would lose duplicate keys,
// significant digits and property order. Cap expansion for deep documents.
pub(crate) fn indent_json(source: &str) -> Option<String> {
    let src = source.trim();
    if !src.starts_with(['{', '[']) || serde_json::from_str::<serde::de::IgnoredAny>(src).is_err() {
        return None;
    }
    let mut out = String::with_capacity(src.len());
    let mut quoted = false;
    let mut escape = false;
    let mut depth = 0usize;
    let mut last = ' ';
    for c in src.chars() {
        if out.len() > 64 * 1024 * 1024 {
            return None;
        }
        if quoted {
            out.push(c);
            if escape {
                escape = false
            } else if c == '\\' {
                escape = true
            } else if c == '"' {
                quoted = false
            }
            last = c;
            continue;
        }
        if c.is_ascii_whitespace() {
            continue;
        }
        let close = matches!(c, ']' | '}');
        if close {
            depth = depth.checked_sub(1)?
        }
        if last == ',' || (matches!(last, '{' | '[') != close) {
            out.push('\n');
            out.extend(std::iter::repeat_n(' ', depth * 2));
        }
        out.push(c);
        match c {
            '{' | '[' => depth += 1,
            ':' => out.push(' '),
            '"' => quoted = true,
            _ => {}
        }
        last = c;
    }
    Some(out)
}

#[cfg(test)]
/// The editor text of a format, as Bruno's `formatResponse`, and the
/// colouring it uses.
fn render(raw: &[u8], format: Format, filter: &str) -> (String, Lang) {
    render_with(raw, format, filter, &OnceLock::new())
}

/// `render` with the body's JSON parsed at most once.
fn render_with(
    raw: &[u8],
    format: Format,
    filter: &str,
    parsed: &OnceLock<Result<Value, String>>,
) -> (String, Lang) {
    let text = || String::from_utf8_lossy(raw);
    match format {
        Format::Json => {
            let shown = (!filter.trim().is_empty())
                .then(|| match parsed.get_or_init(|| parse_json(raw)) {
                    Ok(value) => Some(jsonpath::filtered_value(value, filter)),
                    Err(_) => None,
                })
                .flatten()
                .or_else(|| indent_json(&text()))
                .unwrap_or_else(|| text().into_owned());
            (shown, Lang::Json)
        }
        Format::Html | Format::Xml => {
            let source = text();
            let shown =
                xml::format(&source, format == Format::Html).unwrap_or_else(|| source.into_owned());
            (shown, Lang::Xml)
        }
        Format::JavaScript => (text().into_owned(), Lang::JavaScript),
        Format::Raw => (text().into_owned(), Lang::Plain),
        Format::Hex => (format::hex_view(raw), Lang::Plain),
        Format::Base64 => {
            use base64::Engine;
            (
                base64::engine::general_purpose::STANDARD.encode(raw),
                Lang::Plain,
            )
        }
    }
}

#[cfg(test)]
/// What the copy action puts on the clipboard: in the preview the response
/// data (JSON indented), in the editor the selected format's text.
fn copy_text(raw: &[u8], format: Format, preview: bool) -> String {
    copy_text_with(raw, format, preview, &OnceLock::new())
}

fn copy_text_with(
    raw: &[u8],
    format: Format,
    preview: bool,
    parsed: &OnceLock<Result<Value, String>>,
) -> String {
    if preview {
        match parsed.get_or_init(|| parse_json(raw)) {
            Ok(value @ (Value::Object(_) | Value::Array(_))) => {
                let mut out = String::new();
                jsonpath::stringify(&mut out, value, 0);
                out
            }
            _ => String::from_utf8_lossy(raw).into_owned(),
        }
    } else {
        render_with(raw, format, "", parsed).0
    }
}

/// The HTML preview's document: Bruno adds a `<base>` for the request URL
/// so relative links and assets resolve.
fn html_document(raw: &[u8], url: &str) -> String {
    let data = String::from_utf8_lossy(raw);
    let escaped = url
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;");
    let base = format!("<base href=\"{escaped}\">");
    if data.contains("<head>") {
        data.replacen("<head>", &format!("<head>{base}"), 1)
    } else {
        format!("<head>{base}</head>{data}")
    }
}

/// The policy of a response opened in the browser: no scripts, plugins,
/// frames, workers or form posts (decision D-csp; Bruno's preview is an
/// Electron webview, not the user's browser).
pub const BROWSER_CSP: &str =
    "script-src 'none'; object-src 'none'; frame-src 'none'; worker-src 'none'; form-action 'none'";

/// [`html_document`] for the user's browser: the policy meta comes first
/// (after a doctype), before anything the page could run.
fn browser_document(raw: &[u8], url: &str) -> String {
    let html = html_document(raw, url);
    let meta = format!("<meta http-equiv=\"Content-Security-Policy\" content=\"{BROWSER_CSP}\">");
    let start = html.len() - html.trim_start().len();
    let rest = &html[start..];
    if rest
        .get(..9)
        .is_some_and(|p| p.eq_ignore_ascii_case("<!doctype"))
    {
        if let Some(end) = rest.find('>') {
            let at = start + end + 1;
            return format!("{}{meta}{}", &html[..at], &html[at..]);
        }
    }
    format!("{meta}{html}")
}

fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, _) in text.match_indices('\n') {
        out.push(start..i);
        start = i + 1;
    }
    out.push(start..text.len());
    out
}

/// Whether a character takes two columns of a monospace row (East Asian
/// wide and full-width forms, emoji).
fn is_wide(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115F
        | 0x2E80..=0x303E
        | 0x3041..=0x33FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1F64F
        | 0x1F900..=0x1F9FF
        | 0x20000..=0x3FFFD)
}

/// The text preview's rows: each line broken into pieces of at most `cols`
/// columns (a wide character counts `wide` columns, a tab four), as
/// `break-words` wraps a long line. Byte ranges into `source.text`.
fn wrap_rows(source: &TextLines, cols: usize, wide: usize) -> Vec<Range<usize>> {
    let cols = cols.max(1);
    let mut rows = Vec::with_capacity(source.lines.len());
    for line in &source.lines {
        let end = line.start + source.text[line.clone()].trim_end_matches('\r').len();
        let mut start = line.start;
        let mut width = 0;
        for (i, c) in source.text[line.start..end].char_indices() {
            let w = match c {
                '\t' => 4,
                c if is_wide(c) => wide,
                _ => 1,
            };
            if width > 0 && width + w > cols {
                rows.push(start..line.start + i);
                start = line.start + i;
                width = 0;
            }
            width += w;
        }
        rows.push(start..end);
    }
    rows
}

/// One row of the text preview, its links underlined and clickable.
fn text_row(ui: &mut Ui, source: &TextLines, row: Range<usize>, font: &FontId) -> Option<Action> {
    let text = &source.text;
    let plain = |ui: &mut Ui, piece: &str| {
        ui.add(Label::new(RichText::new(piece).font(font.clone())).wrap_mode(TextWrapMode::Extend));
    };
    let first = source.links.partition_point(|link| link.end <= row.start);
    let mut at = row.start;
    let mut action = None;
    for link in source.links[first..]
        .iter()
        .take_while(|link| link.start < row.end)
    {
        let (start, end) = (link.start.max(row.start), link.end.min(row.end));
        if start > at {
            plain(ui, &text[at..start]);
        }
        let url = &text[link.clone()];
        let response = ui
            .add(
                Label::new(
                    RichText::new(&text[start..end])
                        .font(font.clone())
                        .underline(),
                )
                .wrap_mode(TextWrapMode::Extend)
                .sense(Sense::click()),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(url);
        if response.clicked() {
            action = open_url(url);
        }
        at = end;
    }
    if at < row.end {
        plain(ui, &text[at..row.end]);
    }
    action
}

fn tok_color(tok: Tok) -> Color32 {
    match tok {
        Tok::Plain => ink(),
        Tok::Key => palette().property,
        Tok::Str => palette().string,
        Tok::Number => palette().number,
        Tok::Atom => palette().atom,
        Tok::Tag => palette().tag,
        Tok::Attr => palette().definition,
        Tok::Punct => palette().operator,
        Tok::Comment => palette().comment,
    }
}

impl Body {
    pub fn new(raw: &[u8]) -> Self {
        let source = String::from_utf8_lossy(raw);
        let text = indent_json(&source).unwrap_or_else(|| source.into_owned());
        Self::text(text, Lang::Json)
    }
    fn text(text: String, lang: Lang) -> Self {
        let mut offsets = vec![0];
        for (i, ch) in text.char_indices() {
            if ch == '\n' {
                offsets.push(i + 1);
            } else if i - offsets.last().unwrap() >= 1024 {
                offsets.push(i);
            }
        }
        if offsets.len() > 1 && *offsets.last().unwrap() == text.len() {
            offsets.pop();
        }
        Self {
            text,
            offsets,
            lang,
            generation: BODY_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }
    fn line(&self, i: usize) -> &str {
        self.text[self.offsets[i]..self.offsets.get(i + 1).copied().unwrap_or(self.text.len())]
            .trim_end_matches(['\r', '\n'])
    }
    fn job(&self, line: &str) -> text::LayoutJob {
        let mut job = text::LayoutJob::default();
        for (range, tok) in highlight::spans(line, self.lang) {
            job.append(
                &line[range],
                0.,
                TextFormat::simple(FontId::monospace(13.), tok_color(tok)),
            );
        }
        job
    }
    fn draw(&self, ui: &mut Ui, range: Range<usize>, matches: &[usize], cursor: usize) {
        let _ = self.draw_rows(ui, range, matches, cursor, None);
    }

    /// Draw the rows in `range`, painting `selected` (bytes of the text)
    /// over them, and return where each row's text went.
    fn draw_rows(
        &self,
        ui: &mut Ui,
        range: Range<usize>,
        matches: &[usize],
        cursor: usize,
        selected: Option<Range<usize>>,
    ) -> Vec<DrawnRow> {
        let mut drawn = Vec::with_capacity(range.len());
        for i in range {
            let line = self.line(i);
            let galley = ui.fonts(|f| f.layout_job(self.job(line)));
            let size = vec2(ui.available_width().max(86. + galley.size().x), ROW);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            if let Ok(pos) = matches.binary_search(&i) {
                ui.painter().rect_filled(
                    rect,
                    0,
                    if pos == cursor {
                        tint(palette().search_current, 0.35)
                    } else {
                        lift()
                    },
                );
            }
            ui.painter().text(
                rect.left_center() + vec2(58., 0.),
                Align2::RIGHT_CENTER,
                (i + 1).to_string(),
                FontId::monospace(11.),
                muted(),
            );
            let text_rect = Rect::from_min_max(rect.min + vec2(74., 0.), rect.max);
            let start = self.offsets[i];
            let origin = pos2(text_rect.left(), rect.center().y - galley.size().y / 2.);
            if let Some(sel) = selected.as_ref() {
                let (from, to) = (sel.start.max(start), sel.end.min(start + line.len()));
                // A selection that runs past this row's end covers its end too.
                let past = sel.end > start + line.len() && sel.start <= start + line.len();
                if from < to || (past && from <= to) {
                    let x = |byte: usize| {
                        let chars = line[..byte - start].chars().count();
                        galley.pos_from_cursor(text::CCursor::new(chars)).min.x
                    };
                    let left = origin.x + x(from);
                    let right = origin.x + x(to) + if past { 6. } else { 0. };
                    ui.painter().rect_filled(
                        Rect::from_x_y_ranges(left..=right, rect.y_range()),
                        0,
                        ui.visuals().selection.bg_fill,
                    );
                }
            }
            ui.painter().galley(origin, galley.clone(), ink());
            drawn.push(DrawnRow {
                rect,
                origin,
                galley,
                start,
                len: line.len(),
            });
        }
        drawn
    }

    /// The byte of the text under `pos`, from the rows in view: above
    /// them the first row's start, below them the last row's end.
    fn byte_at(rows: &[DrawnRow], pos: Pos2) -> Option<usize> {
        let first = rows.first()?;
        if pos.y < first.rect.top() {
            return Some(first.start);
        }
        let Some(row) = rows.iter().find(|row| pos.y < row.rect.bottom()) else {
            let last = rows.last()?;
            return Some(last.start + last.len);
        };
        let local = pos - row.origin;
        let chars = row
            .galley
            .cursor_from_pos(vec2(local.x, row.galley.size().y / 2.))
            .index;
        let text = row.galley.text();
        let byte = text
            .char_indices()
            .nth(chars)
            .map_or(text.len(), |(b, _)| b)
            .min(row.len);
        Some(row.start + byte)
    }

    /// The word around `byte` (a double-click), as CodeMirror selects it.
    fn word_at(&self, byte: usize) -> Range<usize> {
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let text = &self.text;
        let start = text[..byte]
            .char_indices()
            .rev()
            .take_while(|(_, c)| word(*c))
            .last()
            .map_or(byte, |(i, _)| i);
        let end = text[byte..]
            .char_indices()
            .find(|(_, c)| !word(*c))
            .map_or(text.len(), |(i, _)| byte + i);
        start..end
    }

    /// The selected text, for copying and "Set as variable".
    fn selected(&self, range: Range<usize>) -> &str {
        self.text.get(range).unwrap_or_default()
    }
}

/// Small line icons the bundled icon font lacks, drawn like Tabler's.
#[derive(Clone, Copy)]
enum Glyph {
    Copy,
    Download,
    Eraser,
    Filter,
    Eye,
    Pass,
    Fail,
    Off,
    /// Tabler's alert-circle and info-circle.
    Alert,
    Info,
    /// Arrows out and in: "Expand to full pane" / "Restore height".
    Grow,
    Shrink,
    /// Arrows apart and together: "Expand all" / "Collapse all".
    Unfold,
    Fold,
    /// Tabler's bookmark: "Save current response as example".
    Bookmark,
}

fn paint_glyph(ui: &Ui, center: Pos2, size: f32, color: Color32, glyph: Glyph) {
    let s = size / 16.;
    let p = |x: f32, y: f32| center + vec2(x * s, y * s);
    let stroke = Stroke::new(1.4_f32, color);
    let painter = ui.painter();
    match glyph {
        Glyph::Copy => {
            painter.rect_stroke(
                Rect::from_min_max(p(-2., -2.), p(6., 6.)),
                2.,
                stroke,
                StrokeKind::Middle,
            );
            painter.line(
                vec![p(2., -4.), p(2., -6.), p(-6., -6.), p(-6., 2.), p(-4., 2.)],
                stroke,
            );
        }
        Glyph::Download => {
            painter.line_segment([p(0., -6.), p(0., 3.)], stroke);
            painter.line(vec![p(-4., -1.), p(0., 3.), p(4., -1.)], stroke);
            painter.line(vec![p(-6., 3.), p(-6., 6.), p(6., 6.), p(6., 3.)], stroke);
        }
        Glyph::Eraser => {
            painter.add(Shape::closed_line(
                vec![p(-6., 2.), p(2., -6.), p(6., -2.), p(-1., 5.), p(-3., 5.)],
                stroke,
            ));
            painter.line_segment([p(-2., -2.), p(3., 3.)], stroke);
            painter.line_segment([p(-1., 6.), p(6., 6.)], stroke);
        }
        Glyph::Filter => {
            painter.add(Shape::closed_line(
                vec![
                    p(-6., -5.),
                    p(6., -5.),
                    p(1.5, 1.),
                    p(1.5, 6.),
                    p(-1.5, 4.5),
                    p(-1.5, 1.),
                ],
                stroke,
            ));
        }
        Glyph::Eye => paint_eye(ui, center, size, color, true),
        Glyph::Alert | Glyph::Info => {
            painter.circle_stroke(center, 6.5 * s, stroke);
            let (line, dot) = if matches!(glyph, Glyph::Alert) {
                ([p(0., -3.5), p(0., 0.8)], p(0., 3.4))
            } else {
                ([p(0., -0.8), p(0., 3.5)], p(0., -3.4))
            };
            painter.line_segment(line, stroke);
            painter.circle_filled(dot, 0.9 * s, color);
        }
        Glyph::Grow | Glyph::Shrink => {
            // Two corner arrows on the diagonal, pointing out or in.
            let (tip, tail) = if matches!(glyph, Glyph::Grow) {
                (6., 1.5)
            } else {
                (1.5, 6.)
            };
            for sign in [-1_f32, 1.] {
                let at = |a: f32, b: f32| p(sign * a, -sign * b);
                painter.line_segment([at(tip, tip), at(tail, tail)], stroke);
                let back = if tip > tail { -3.5 } else { 3.5 };
                painter.line(
                    vec![at(tip + back, tip), at(tip, tip), at(tip, tip + back)],
                    stroke,
                );
            }
        }
        Glyph::Bookmark => crate::theme::paint_bookmark(ui, center, size, color),
        Glyph::Unfold | Glyph::Fold => {
            painter.line_segment([p(-6., 0.), p(6., 0.)], stroke);
            let (near, far) = if matches!(glyph, Glyph::Unfold) {
                (2.5, 6.5)
            } else {
                (6.5, 2.5)
            };
            for sign in [-1_f32, 1.] {
                painter.line_segment([p(0., sign * near), p(0., sign * far)], stroke);
                let tip = if matches!(glyph, Glyph::Unfold) {
                    far
                } else {
                    near
                };
                let wing = if matches!(glyph, Glyph::Unfold) {
                    tip - 2.5
                } else {
                    tip + 2.5
                };
                painter.line(
                    vec![p(-2.5, sign * wing), p(0., sign * tip), p(2.5, sign * wing)],
                    stroke,
                );
            }
        }
        Glyph::Pass | Glyph::Fail | Glyph::Off => {
            painter.circle_stroke(center, 6. * s, stroke);
            match glyph {
                Glyph::Pass => {
                    painter.line(vec![p(-3., 0.), p(-1., 2.5), p(3.2, -2.)], stroke);
                }
                Glyph::Fail => {
                    painter.line_segment([p(-2.5, -2.5), p(2.5, 2.5)], stroke);
                    painter.line_segment([p(2.5, -2.5), p(-2.5, 2.5)], stroke);
                }
                _ => {
                    painter.line_segment([p(-4.2, -4.2), p(4.2, 4.2)], stroke);
                }
            }
        }
    }
}

/// An icon button in the style of `Icon::button`; a disabled one is dimmed
/// and reports no click.
fn glyph_button(ui: &mut Ui, glyph: Glyph, tip: &str, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(22., 22.), sense);
    let hovered = enabled && response.hovered();
    if hovered {
        ui.painter().rect_filled(rect, 4, edge());
    }
    let color = match (enabled, hovered) {
        (false, _) => muted().gamma_multiply(0.45),
        (true, true) => ink(),
        _ => muted(),
    };
    paint_glyph(ui, rect.center(), 16., color, glyph);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, tip));
    response.on_hover_text(tip)
}

/// Bruno's ResponseBookmark title and whether it is enabled: a response
/// of 5 MB or more cannot be saved as an example.
fn bookmark_state(reply: &Reply) -> (&'static str, bool) {
    if reply.raw.len() >= 5 * 1024 * 1024 {
        (
            "Response size exceeds 5MB limit. Cannot save as example.",
            false,
        )
    } else {
        ("Save current response as example", true)
    }
}

/// A button with a leading line icon, as Bruno's buttons with `icon`.
fn labelled_button(ui: &mut Ui, glyph: Glyph, label: &str, tip: &str, enabled: bool) -> bool {
    let response = ui.add_enabled(
        enabled,
        Button::new(RichText::new(format!("      {label}")).size(12.)).min_size(vec2(0., 28.)),
    );
    let color = if enabled {
        ink()
    } else {
        muted().gamma_multiply(0.45)
    };
    paint_glyph(
        ui,
        response.rect.left_center() + vec2(16., 0.),
        14.,
        color,
        glyph,
    );
    response.on_hover_text(tip).clicked()
}

/// Bruno's ToggleSwitch at its smallest size.
fn toggle_switch(ui: &mut Ui, on: bool, tip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(26., 14.), Sense::click());
    let how = ui.ctx().animate_bool(response.id, on);
    let track = if on { accent() } else { palette().edge_strong };
    ui.painter().rect_filled(rect, 7, track);
    let x = lerp(rect.left() + 7.0..=rect.right() - 7., how);
    ui.painter()
        .circle_filled(pos2(x, rect.center().y), 5., bg());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, tip));
    response.on_hover_text(tip).clicked()
}

/// A short marker for each format, beside its name in the selector.
fn format_mark(format: Format) -> &'static str {
    match format {
        Format::Json => "{}",
        Format::Html => "</>",
        Format::Xml => "<>",
        Format::JavaScript => "JS",
        Format::Raw => "T",
        Format::Hex => "0x",
        Format::Base64 => "64",
    }
}

/// Bruno's ErrorBanner: a red panel with a title and its reason.
fn error_banner(ui: &mut Ui, title: &str, message: &str) {
    Frame::new()
        .fill(palette().danger_bg)
        .stroke(Stroke::new(1_f32, tint(red(), 0.3)))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).font(bold(13.)).color(red()));
            ui.label(RichText::new(message).size(12.).color(ink()));
        });
}

fn open_url(url: &str) -> Option<Action> {
    webbrowser::open(url.trim())
        .err()
        .map(|e| Action::Toast(ToastKind::Error, format!("Could not open the link: {e}")))
}

/// A clickable http(s) value, underlined like Bruno's preview links; a
/// click opens it in the system browser.
fn link_label(ui: &mut Ui, text: RichText, url: &str) -> Option<Action> {
    let response = ui
        .add(Label::new(text.underline()).sense(Sense::click()))
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(url);
    if response.clicked() {
        return open_url(url);
    }
    None
}

impl Find {
    fn reset(&mut self) {
        self.matches.clear();
        self.searched.clear();
        self.pending = None;
        self.current = 0;
    }
    fn search(&mut self, ctx: &eframe::egui::Context, body: &Arc<Body>) {
        // Coalesce edits while scanning a large response. The channel belongs
        // to this viewer, so replacing a reply also drops stale results.
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok((query, rows)) => {
                    self.pending = None;
                    if query == self.query {
                        self.searched = query;
                        self.matches = rows;
                        self.current = 0;
                        self.jump = true;
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
                Err(mpsc::TryRecvError::Empty) => return,
            }
        }
        if self.searched == self.query || self.query.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let body = body.clone();
        let ctx = ctx.clone();
        let query = self.query.clone();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let rows = (0..body.offsets.len())
                .filter(|i| body.line(*i).contains(&query))
                .collect();
            let _ = tx.send((query, rows));
            ctx.request_repaint();
        });
    }
}

impl Viewer {
    /// A viewer for the runner's result details, as Bruno's runner
    /// ResponsePane: Response, Headers, Timeline and Tests, with the status,
    /// time and size but without copy, download, clear or layout actions.
    pub fn for_runner() -> Self {
        let mut viewer = Self::default();
        viewer.runner = true;
        viewer
    }

    /// A send ended: add its timeline entries and show its script errors
    /// and unresolved variables, as Bruno's response pane does.
    pub fn on_outcome(&mut self, outcome: &Outcome) {
        self.timeline.push(&outcome.exchanges);
        self.alerts
            .set(outcome.errors.clone(), outcome.unresolved.clone());
    }

    /// The runner's result details show one result's timeline and alerts,
    /// as Bruno's RunnerTimeline reads them from the run item only.
    pub fn show_result(&mut self, outcome: Option<&Outcome>) {
        let empty = Outcome::default();
        let outcome = outcome.unwrap_or(&empty);
        self.timeline.replace(&outcome.exchanges);
        self.alerts
            .set(outcome.errors.clone(), outcome.unresolved.clone());
    }

    /// Whether the timeline has entries; Bruno shows the pane for them even
    /// without a response.
    pub fn has_timeline(&self) -> bool {
        !self.timeline.is_empty()
    }

    /// Take a new response for this request tab. The tab keeps its pane and
    /// filter; the format starts over when the content type changes, as in
    /// Bruno.
    pub fn on_reply(&mut self, reply: &Reply) {
        let content_type = format::content_type(&reply.headers);
        let (initial, preview) = format::initial_format(&reply.raw, &reply.headers);
        let options = format::options(&reply.raw, &reply.headers);
        if format::detect(&reply.raw).is_some() {
            let changed = self.content_type.as_deref() != Some(content_type.as_str());
            if changed || self.format.is_none_or(|f| !options.contains(&f)) {
                self.format = Some(initial);
                self.preview = preview;
            }
            self.content_type = Some(content_type);
        }
        // The selector cannot show a format it does not list, such as HTML
        // for a body that turns out to be an image.
        if self.format.is_some_and(|f| !options.contains(&f)) {
            self.format = Some(Format::Raw);
            self.preview = false;
        }
        self.reset_caches();
        self.large_shown = false;
        self.test_counts = None;
    }

    /// Forget everything prepared for the last response, as when the
    /// response is cleared or the request fails: bodies, the parsed JSON,
    /// tree rows, preview lines and the temporary files opened outside.
    pub fn clear(&mut self) {
        self.reset_caches();
        self.remove_temp_files();
        // Bruno's responseCleared drops the unresolved variables notice.
        self.alerts.clear_unresolved();
    }

    fn reset_caches(&mut self) {
        self.find.reset();
        self.body = None;
        self.pending_body = None;
        self.parsed = Parsed::default();
        self.json = Default::default();
        self.xml = Default::default();
        self.text = Default::default();
        self.copied = None;
        self.copy_pending = None;
    }

    fn remove_temp_files(&mut self) {
        for path in self.temp_files.drain(..) {
            let _ = std::fs::remove_file(path);
        }
    }

    /// The body for worker threads, shared with the reply.
    fn shared(&mut self, reply: &Reply) -> Arc<[u8]> {
        reply.raw.clone()
    }

    /// Whether `parsed` is filled; a large body parses on a worker thread
    /// and is not ready until it finishes.
    fn ensure_parsed(&mut self, ctx: &eframe::egui::Context, reply: &Reply) -> bool {
        if self.parsed.get().is_some() {
            return true;
        }
        if reply.raw.len() <= BACKGROUND_BYTES {
            self.parsed.get_or_init(|| parse_json(&reply.raw));
            return true;
        }
        if !self.json.parsing {
            self.json.parsing = true;
            let raw = self.shared(reply);
            let parsed = self.parsed.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                parsed.get_or_init(|| parse_json(&raw));
                ctx.request_repaint();
            });
        }
        false
    }

    /// Put the copy text on the clipboard, preparing a large one on a
    /// worker thread; the toast follows when it is ready.
    fn copy(
        &mut self,
        ctx: &eframe::egui::Context,
        reply: &Reply,
        format: Format,
        preview: bool,
    ) -> Option<Action> {
        if reply.raw.len() <= BACKGROUND_BYTES {
            ctx.copy_text(copy_text_with(&reply.raw, format, preview, &self.parsed));
            self.copied = Some(Instant::now());
            return Some(Action::Toast(
                ToastKind::Success,
                "Response copied to clipboard".into(),
            ));
        }
        if self.copy_pending.is_some() {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        let raw = self.shared(reply);
        let parsed = self.parsed.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(copy_text_with(&raw, format, preview, &parsed));
            ctx.request_repaint();
        });
        self.copy_pending = Some(rx);
        None
    }

    fn poll_copy(&mut self, ctx: &eframe::egui::Context) -> Option<Action> {
        let rx = self.copy_pending.as_ref()?;
        match rx.try_recv() {
            Ok(text) => {
                self.copy_pending = None;
                ctx.copy_text(text);
                self.copied = Some(Instant::now());
                Some(Action::Toast(
                    ToastKind::Success,
                    "Response copied to clipboard".into(),
                ))
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.copy_pending = None;
                Some(Action::Toast(
                    ToastKind::Error,
                    "Failed to copy response".into(),
                ))
            }
        }
    }

    fn format(&self) -> Format {
        self.format.unwrap_or(Format::Raw)
    }

    fn filter_applies(&self) -> bool {
        self.format() == Format::Json && !self.preview && self.filter_open
    }

    /// The editor body for the current format and filter; `None` while it
    /// is being prepared.
    fn body(&mut self, ctx: &eframe::egui::Context, reply: &Reply) -> Option<Arc<Body>> {
        let filter = if self.filter_applies() {
            self.filter.trim().to_owned()
        } else {
            String::new()
        };
        let key = BodyKey(self.format(), filter);
        if key.0 == Format::Json && key.1.is_empty() {
            return Some(reply.view.clone());
        }
        if let Some((known, body)) = &self.body {
            if *known == key {
                return Some(body.clone());
            }
        }
        // One worker at a time: while one runs, later edits of the filter
        // wait, and the newest one starts when it ends.
        if let Some((pending, rx)) = &self.pending_body {
            match rx.try_recv() {
                Ok(body) => {
                    let done = pending.clone();
                    self.pending_body = None;
                    self.find.reset();
                    self.body = Some((done.clone(), body.clone()));
                    if done == key {
                        return Some(body);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    let done = pending.clone();
                    self.pending_body = None;
                    let empty = Arc::new(Body::text(String::new(), Lang::Plain));
                    self.body = Some((done.clone(), empty.clone()));
                    if done == key {
                        return Some(empty);
                    }
                }
            }
        }
        self.find.reset();
        if reply.raw.len() <= BACKGROUND_BYTES {
            let (text, lang) = render_with(&reply.raw, key.0, &key.1, &self.parsed);
            let body = Arc::new(Body::text(text, lang));
            self.body = Some((key, body.clone()));
            return Some(body);
        }
        let (tx, rx) = mpsc::channel();
        let raw = self.shared(reply);
        let parsed = self.parsed.clone();
        let (format, filter) = (key.0, key.1.clone());
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let (text, lang) = render_with(&raw, format, &filter, &parsed);
            let _ = tx.send(Arc::new(Body::text(text, lang)));
            ctx.request_repaint();
        });
        self.pending_body = Some((key, rx));
        None
    }

    pub fn show(&mut self, ui: &mut Ui, reply: &Reply, host: Host) -> Option<Action> {
        self.show_pane(ui, Some(reply), None, host)
    }

    /// The pane for a send that failed, or for a timeline without a
    /// response: the same tabs, with the error in place of the response.
    pub fn show_failure(&mut self, ui: &mut Ui, error: Option<&str>, host: Host) -> Option<Action> {
        self.show_pane(ui, None, error, host)
    }

    fn show_pane(
        &mut self,
        ui: &mut Ui,
        reply: Option<&Reply>,
        error: Option<&str>,
        host: Host,
    ) -> Option<Action> {
        let mut action = self
            .poll_copy(ui.ctx())
            .or_else(|| crate::picker::answer::<Action>(ui.ctx(), download_id()));
        let shown = reply.unwrap_or_else(|| empty_reply());
        let counts = shown.results.counts();
        if self.test_counts != Some(counts) {
            // Groups with results open whenever the result counts change.
            self.test_counts = Some(counts);
            self.tests_open = counts.map(|n| n > 0);
        }
        let header = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.;
            let headers = shown.headers.len();
            let tabs = [
                (Pane::Response, "Response", Mark::None),
                (
                    Pane::Headers,
                    "Headers",
                    if headers > 0 {
                        Mark::Count(headers)
                    } else {
                        Mark::None
                    },
                ),
                (Pane::Timeline, "Timeline", Mark::None),
                (Pane::Tests, "Tests", shown.results.mark()),
            ];
            for (pane, title, mark) in tabs {
                if tab_marked(ui, title, self.pane == pane, mark).clicked() {
                    self.pane = pane;
                }
            }
            if !shown.errors.is_empty() {
                ui.colored_label(red(), "Failed");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                if !self.runner {
                    if self.pane == Pane::Timeline {
                        // Bruno's ClearTimeline replaces the actions there.
                        let clear = ui
                            .add(
                                Label::new(RichText::new("Clear Timeline").size(12.).color(blue()))
                                    .sense(Sense::click()),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text("Clear Timeline");
                        if clear.clicked() {
                            self.timeline.clear();
                        }
                    } else if let Some(reply) = reply {
                        let wide = ui.available_width() > 430.;
                        action = self.actions(ui, reply, &host, wide).or(action.take());
                    }
                    ui.add_space(2.);
                }
                if let Some(reply) = reply {
                    self.badges(ui, reply);
                    if self.pane == Pane::Response {
                        ui.add_space(2.);
                        self.format_selector(ui, reply);
                    }
                }
                if self.alerts.card_closed(self.pane == Pane::Response) && self.alerts.icon(ui) {
                    self.pane = Pane::Response;
                }
            });
        });
        rule(ui, header.response.rect);
        ui.add_space(4.);
        let response_tab = self.pane == Pane::Response;
        if response_tab {
            self.alerts.show(ui, !self.runner);
            if let Some(kind) = self.alerts.take_jump() {
                action = Some(Action::JumpToScript(kind));
            }
            if self.alerts.full_pane(true) {
                return action;
            }
        }
        let shown_action = match self.pane {
            Pane::Headers => {
                headers(ui, shown);
                None
            }
            Pane::Tests => {
                self.tests(ui, shown);
                None
            }
            Pane::Timeline => {
                self.timeline.show(ui, self.runner);
                None
            }
            Pane::Response => match (reply, error) {
                (Some(reply), _) => self.response(ui, reply, &host),
                // Bruno's QueryResult hides the request error behind a
                // script error.
                (None, Some(error)) if !self.alerts.has_errors() => {
                    request_error(ui, error);
                    None
                }
                _ => None,
            },
        };
        action.or(shown_action)
    }

    fn badges(&self, ui: &mut Ui, reply: &Reply) {
        let size = reply.raw.len() as u64;
        ui.label(
            RichText::new(format_size(size, 2))
                .font(bold(12.))
                .color(muted()),
        )
        .on_hover_text(format!("{}B", format::group_digits(size)));
        ui.label(
            RichText::new(format::format_duration(reply.elapsed))
                .font(bold(12.))
                .color(muted()),
        );
        let color = match status_ok(reply.status) {
            Some(true) => green(),
            Some(false) => red(),
            None => ink(),
        };
        ui.label(
            RichText::new(status_text(reply.status, false))
                .font(bold(12.))
                .color(color),
        );
    }

    fn actions(&mut self, ui: &mut Ui, reply: &Reply, host: &Host, wide: bool) -> Option<Action> {
        let has_data = !reply.raw.is_empty();
        if self
            .copied
            .is_some_and(|at| at.elapsed() >= Duration::from_secs(2))
        {
            self.copied = None;
        }
        let (layout_tip, layout_icon) = if host.stacked {
            ("Switch to horizontal layout", Icon::LayoutColumns)
        } else {
            ("Switch to vertical layout", Icon::LayoutRows)
        };
        let mut chosen: Option<&str> = None;
        if wide {
            ui.spacing_mut().item_spacing.x = 2.;
            if layout_icon.button(ui, layout_tip).clicked() {
                chosen = Some("layout");
            }
            if glyph_button(ui, Glyph::Eraser, "Clear response", true).clicked() {
                chosen = Some("clear");
            }
            if glyph_button(ui, Glyph::Download, "Save response to file", has_data).clicked() {
                chosen = Some("download");
            }
            if self.examples {
                let (tip, enabled) = bookmark_state(reply);
                if glyph_button(ui, Glyph::Bookmark, tip, enabled).clicked() && enabled {
                    chosen = Some("example");
                }
            }
            let copy = if self.copy_pending.is_some() {
                let (rect, response) = ui.allocate_exact_size(vec2(22., 22.), Sense::hover());
                ui.put(rect.shrink(4.), Spinner::new().size(14.).color(muted()));
                response.on_hover_text("Copy response to clipboard")
            } else if self.copied.is_some() {
                let (rect, response) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
                Icon::Check.paint(ui, rect.center(), 16., green());
                ui.ctx().request_repaint_after(Duration::from_millis(200));
                response.on_hover_text("Copy response to clipboard")
            } else {
                glyph_button(ui, Glyph::Copy, "Copy response to clipboard", has_data)
            };
            if copy.clicked() && has_data {
                chosen = Some("copy");
            }
        } else {
            let more = Icon::Dots.button(ui, "More actions");
            Popup::menu(&more).width(200.).show(|ui| {
                let shortcut = ui
                    .ctx()
                    .format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::J));
                let examples = self.examples;
                let (_, can_save) = bookmark_state(reply);
                for (id, label, enabled, keys) in [
                    ("copy", "Copy response", has_data, None),
                    ("example", "Save response", can_save, None),
                    ("download", "Download response", has_data, None),
                    ("clear", "Clear response", true, None),
                    ("layout", "Change layout", true, Some(shortcut)),
                ] {
                    if id == "example" && !examples {
                        continue;
                    }
                    let mut button = Button::new(label);
                    if let Some(keys) = keys {
                        button = button.shortcut_text(keys);
                    }
                    if ui.add_enabled(enabled, button).clicked() {
                        chosen = Some(id);
                    }
                }
            });
        }
        match chosen? {
            "copy" => {
                let (format, preview) = (self.format(), self.preview);
                self.copy(ui.ctx(), reply, format, preview)
            }
            "download" => download(ui.ctx(), reply, host.path),
            "example" => Some(Action::SaveExample),
            "clear" => Some(Action::Clear),
            _ => Some(Action::ToggleLayout),
        }
    }

    fn format_selector(&mut self, ui: &mut Ui, reply: &Reply) {
        let format = self.format();
        let prefix = if self.preview {
            "   "
        } else {
            format_mark(format)
        };
        let button = ui.add(
            Button::new(RichText::new(format!("{prefix}  {}", format.label())).size(11.))
                .right_text(RichText::new("▾").size(9.).color(muted()))
                .min_size(vec2(0., 22.))
                .corner_radius(6),
        );
        if self.preview {
            paint_eye(
                ui,
                button.rect.left_center() + vec2(13., 0.),
                13.,
                accent(),
                true,
            );
        }
        let options = format::options(&reply.raw, &reply.headers);
        Popup::menu(&button)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .width(170.)
            .show(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Preview").size(12.));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let tip = if self.preview {
                            "Turn off Preview Mode"
                        } else {
                            "Turn on Preview Mode"
                        };
                        if toggle_switch(ui, self.preview, tip) {
                            self.preview = !self.preview;
                        }
                    });
                });
                ui.separator();
                for (i, &option) in options.iter().enumerate() {
                    if i > 0
                        && Format::BYTES.contains(&option)
                        && !Format::BYTES.contains(&options[i - 1])
                    {
                        ui.separator();
                    }
                    let tick = if option == format { "✓" } else { "" };
                    let item =
                        Button::new(format!("{:<3}  {}", format_mark(option), option.label()))
                            .frame(false)
                            .right_text(RichText::new(tick).color(accent()))
                            .min_size(vec2(ui.available_width(), 22.));
                    if ui.add(item).clicked() {
                        self.format = Some(option);
                        ui.close();
                    }
                }
            });
    }

    fn response(&mut self, ui: &mut Ui, reply: &Reply, host: &Host) -> Option<Action> {
        if reply.raw.len() > max_preview_bytes() && !self.large_shown {
            return self.large_warning(ui, reply, host);
        }
        if self.preview {
            return self.preview(ui, reply);
        }
        self.editor(ui, reply);
        None
    }

    fn large_warning(&mut self, ui: &mut Ui, reply: &Reply, host: &Host) -> Option<Action> {
        let mut action = None;
        ui.add_space(18.);
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(48., 48.), Sense::hover());
            Icon::AlertTriangle.paint(ui, rect.center(), 42., accent());
            ui.add_space(6.);
            ui.label(RichText::new("Large Response Warning").font(bold(15.)));
            ui.add_space(2.);
            ui.label(
                RichText::new("This response exceeds your configured preview size limit.")
                    .size(12.)
                    .color(muted()),
            );
            ui.horizontal(|ui| {
                let text = "Current response size: ";
                let size = format_size(reply.raw.len() as u64, 1);
                let width = ui.fonts(|f| {
                    f.layout_no_wrap(format!("{text}{size}"), FontId::proportional(12.), ink())
                        .size()
                        .x
                });
                ui.add_space(((ui.available_width() - width) / 2.).max(0.));
                ui.spacing_mut().item_spacing.x = 0.;
                ui.label(RichText::new(text).size(12.).color(muted()));
                ui.label(RichText::new(size).font(bold(12.)).color(accent()));
            });
            ui.horizontal(|ui| {
                let text = "You can configure this limit in Preferences.";
                let width = ui.fonts(|f| {
                    f.layout_no_wrap(text.into(), FontId::proportional(12.), ink())
                        .size()
                        .x
                });
                ui.add_space(((ui.available_width() - width) / 2.).max(0.));
                ui.spacing_mut().item_spacing.x = 0.;
                ui.label(
                    RichText::new("You can configure this limit in ")
                        .size(12.)
                        .color(muted()),
                );
                if ui
                    .link(RichText::new("Preferences").size(12.).color(blue()))
                    .clicked()
                {
                    action = Some(Action::OpenPreferences);
                }
                ui.label(RichText::new(".").size(12.).color(muted()));
            });
            ui.add_space(12.);
            ui.horizontal(|ui| {
                ui.add_space(((ui.available_width() - 280.) / 2.).max(0.));
                let has_data = !reply.raw.is_empty();
                if labelled_button(ui, Glyph::Eye, "View", "Show response content", true) {
                    self.large_shown = true;
                }
                if labelled_button(
                    ui,
                    Glyph::Download,
                    "Download",
                    "Save response to file",
                    has_data,
                ) {
                    action = download(ui.ctx(), reply, host.path);
                }
                if labelled_button(
                    ui,
                    Glyph::Copy,
                    "Copy",
                    "Copy response to clipboard",
                    has_data,
                ) {
                    action = self.copy(ui.ctx(), reply, Format::Raw, true);
                }
            });
        });
        action
    }

    fn editor(&mut self, ui: &mut Ui, reply: &Reply) {
        let body = self.body(ui.ctx(), reply);
        let filterable = self.format() == Format::Json;
        ui.horizontal(|ui| {
            let search = ui.add(
                TextEdit::singleline(&mut self.find.query)
                    .hint_text("Find in response")
                    .desired_width(142.),
            );
            if search.changed() {
                self.find.matches.clear();
                self.find.searched.clear();
                self.find.current = 0;
                self.find.jump = true;
            }
            if let Some(body) = &body {
                self.find.search(ui.ctx(), body);
            }
            if !self.find.query.is_empty() {
                let count = self.find.matches.len();
                if self.find.pending.is_some() || body.is_none() {
                    ui.spinner();
                } else if count > 0 {
                    if ui.small_button("<").clicked() {
                        self.find.current = (self.find.current + count - 1) % count;
                        self.find.jump = true
                    }
                    if ui.small_button(">").clicked()
                        || (search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        self.find.current = (self.find.current + 1) % count;
                        self.find.jump = true;
                        search.request_focus();
                    }
                    ui.label(format!("{}/{}", self.find.current + 1, count));
                } else {
                    ui.weak("No match");
                }
            }
            if filterable {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    if self.filter_open {
                        if Icon::X.button(ui, "Close filter").clicked() {
                            self.filter_open = false;
                            self.filter.clear();
                        }
                        ui.add(
                            TextEdit::singleline(&mut self.filter)
                                .hint_text("$.store.books..author")
                                .desired_width(ui.available_width().clamp(80., 320.)),
                        );
                    } else if glyph_button(ui, Glyph::Filter, "Filter with JSONPath", true)
                        .clicked()
                    {
                        self.filter_open = true;
                    }
                });
            }
        });
        let Some(body) = body else {
            ui.centered_and_justified(|ui| ui.spinner());
            return;
        };
        ui.spacing_mut().item_spacing.y = 0.;
        let mut scroll = ScrollArea::both()
            .id_salt(("response-body", self.format()))
            .auto_shrink([false, false]);
        if let Some(offset) = self.scroll_offset.take() {
            scroll = scroll.vertical_scroll_offset(offset);
        } else if std::mem::take(&mut self.find.jump) {
            scroll = scroll.vertical_scroll_offset(
                self.find
                    .matches
                    .get(self.find.current)
                    .copied()
                    .unwrap_or(0) as f32
                    * ROW,
            );
        }
        if self.selection.body != body.generation {
            self.selection = BodySelection {
                body: body.generation,
                ..Default::default()
            };
        }
        self.selection.clamp(&body.text);
        let selection = &mut self.selection;
        let set_var_id = ui.id().with("response-set-as-variable");
        let hooks = SET_VAR.get().copied().filter(|_| !self.runner);
        let (matches, current) = (&self.find.matches, self.find.current);
        let shown = scroll.show_rows(ui, ROW, body.offsets.len(), |ui, range| {
            let selected = Some(selection.range()).filter(|r| !r.is_empty());
            let rows = body.draw_rows(ui, range, matches, current, selected);
            let area = ui.clip_rect();
            let id = ui.id().with("response-body-select");
            let response = ui.interact(area, id, Sense::click_and_drag());
            if response.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Text);
            }
            let pointer = ui.ctx().pointer_interact_pos();
            let at = pointer.and_then(|pos| Body::byte_at(&rows, pos));
            if response.drag_started_by(PointerButton::Primary) {
                let origin = ui.input(|i| i.pointer.press_origin()).or(pointer);
                if let Some(byte) = origin.and_then(|pos| Body::byte_at(&rows, pos)) {
                    let extend =
                        ui.input(|i| i.modifiers.shift) && selection.anchor != selection.head;
                    if !extend {
                        selection.anchor = byte;
                    }
                    selection.head = byte;
                    selection.dragging = true;
                }
                response.request_focus();
            }
            if selection.dragging {
                if let Some(byte) = at {
                    selection.head = byte;
                }
                // Keep selecting past the edge of the view.
                if let Some(pos) = pointer {
                    let dy = if pos.y < area.top() {
                        (area.top() - pos.y).min(ROW * 3.)
                    } else if pos.y > area.bottom() {
                        -(pos.y - area.bottom()).min(ROW * 3.)
                    } else {
                        0.
                    };
                    if dy != 0. {
                        ui.scroll_with_delta(vec2(0., dy));
                    }
                }
                if !ui.input(|i| i.pointer.primary_down()) {
                    selection.dragging = false;
                }
            }
            if response.triple_clicked() {
                // CodeMirror: a triple click takes the whole line.
                if let Some(byte) = at {
                    let text = &body.text;
                    selection.anchor = text[..byte].rfind('\n').map_or(0, |i| i + 1);
                    let mut head = text[byte..].find('\n').map_or(text.len(), |i| byte + i);
                    // A CRLF line's `\r` belongs to its break, not the line.
                    if head > selection.anchor && text[..head].ends_with('\r') {
                        head -= 1;
                    }
                    selection.head = head;
                }
            } else if response.double_clicked() {
                if let Some(byte) = at {
                    let word = body.word_at(byte);
                    selection.anchor = word.start;
                    selection.head = word.end;
                }
            } else if response.clicked() {
                if let Some(byte) = at {
                    if ui.input(|i| i.modifiers.shift) {
                        selection.head = byte;
                    } else {
                        selection.anchor = byte;
                        selection.head = byte;
                    }
                }
                response.request_focus();
            }
            let range = selection.range();
            if !range.is_empty() && response.has_focus() {
                let copy = ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy)));
                if copy {
                    ui.ctx().copy_text(body.selected(range.clone()).to_owned());
                }
            }
            // Bruno's openFromCodeMirror on the read-only response: a
            // right-click over the selection offers "Set as variable".
            if let (Some(hooks), true) = (hooks, response.secondary_clicked()) {
                let inside = at.is_some_and(|b| range.start <= b && b <= range.end);
                if inside && !body.selected(range.clone()).trim().is_empty() {
                    (hooks.open)(ui, set_var_id, &body.text, range);
                }
            }
        });
        let _ = shown;
        if let Some(hooks) = hooks {
            (hooks.show)(ui, set_var_id);
        }
    }

    fn preview(&mut self, ui: &mut Ui, reply: &Reply) -> Option<Action> {
        let detected = format::detect(&reply.raw);
        match format::preview_mode(self.format(), detected) {
            Preview::Json => self.json_tree(ui, reply),
            Preview::Xml => self.xml_tree(ui, reply),
            Preview::Text => self.text_preview(ui, reply),
            Preview::Image => self.external(ui, reply, detected, false, true),
            Preview::Web => self.external(ui, reply, detected, true, false),
            Preview::Pdf | Preview::Audio | Preview::Video => {
                self.external(ui, reply, detected, false, false)
            }
        }
    }

    fn text_preview(&mut self, ui: &mut Ui, reply: &Reply) -> Option<Action> {
        let ctx = ui.ctx().clone();
        if self.text.source.is_empty() {
            if reply.raw.len() > BACKGROUND_BYTES {
                let raw = self.shared(reply);
                self.text
                    .source
                    .spawn(&ctx, move || Arc::new(TextLines::new(&raw)));
            } else {
                self.text.source.set(Arc::new(TextLines::new(&reply.raw)));
            }
        }
        let Some(source) = self.text.source.poll().cloned() else {
            ui.centered_and_justified(|ui| ui.spinner());
            return None;
        };
        // Rows of whole characters that fit the width, so each row has
        // the same height and only the rows in view are laid out.
        let font = FontId::monospace(13.);
        let (unit, wide) = ui.fonts(|f| (f.glyph_width(&font, '0'), f.glyph_width(&font, '中')));
        let wide_cols = ((wide / unit.max(1.)).round() as usize).clamp(1, 2);
        let cols = ((ui.available_width() - 16.) / unit.max(1.))
            .floor()
            .max(8.) as usize;
        if let Some((wanted, rx)) = &self.text.pending_rows {
            match rx.try_recv() {
                Ok(rows) => {
                    self.text.rows = Some((*wanted, rows));
                    self.text.pending_rows = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.text.pending_rows = None,
            }
        }
        let current = self.text.rows.as_ref().map(|(c, _)| *c);
        let waiting = self.text.pending_rows.as_ref().map(|(c, _)| *c);
        if current != Some(cols) && waiting.is_none() {
            if source.text.len() > BACKGROUND_BYTES {
                let (tx, rx) = mpsc::channel();
                let source = source.clone();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(Arc::new(wrap_rows(&source, cols, wide_cols)));
                    ctx.request_repaint();
                });
                self.text.pending_rows = Some((cols, rx));
            } else {
                self.text.rows = Some((cols, Arc::new(wrap_rows(&source, cols, wide_cols))));
            }
        }
        // Earlier rows stay on screen while rows for a new width are made.
        let Some((_, rows)) = self.text.rows.clone() else {
            ui.centered_and_justified(|ui| ui.spinner());
            return None;
        };
        let mut action = None;
        ui.spacing_mut().item_spacing.y = 0.;
        ScrollArea::vertical()
            .id_salt("response-text")
            .auto_shrink([false, false])
            .show_rows(ui, ROW, rows.len(), |ui, range| {
                for (i, row) in rows[range].iter().enumerate() {
                    let size = vec2(ui.available_width(), ROW);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    let mut line = ui.new_child(
                        UiBuilder::new()
                            .id_salt(("text-row", row.start, i))
                            .max_rect(rect.shrink2(vec2(8., 0.)))
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    line.spacing_mut().item_spacing.x = 0.;
                    let clicked = text_row(&mut line, &source, row.clone(), &font);
                    action = action.take().or(clicked);
                }
            });
        action
    }

    fn json_tree(&mut self, ui: &mut Ui, reply: &Reply) -> Option<Action> {
        if !self.ensure_parsed(ui.ctx(), reply) {
            ui.centered_and_justified(|ui| ui.spinner());
            return None;
        }
        let parsed = self.parsed.clone();
        let value = match parsed.get() {
            Some(Ok(value)) if value.is_object() || value.is_array() => value,
            Some(Ok(_)) => {
                error_banner(
                    ui,
                    "Cannot preview as JSON",
                    "Data cannot be rendered as a JSON tree. Expected a JSON object or array.",
                );
                return None;
            }
            Some(Err(e)) => {
                error_banner(
                    ui,
                    "Cannot preview as JSON",
                    &format!("Invalid JSON format: {e}"),
                );
                return None;
            }
            None => return None,
        };
        let rows = self
            .json
            .rows
            .get_or_insert_with(|| Arc::new(tree::json_rows(value, &self.json.toggles)))
            .clone();
        let mut action = None;
        let mut toggled = None;
        ui.spacing_mut().item_spacing.y = 0.;
        ScrollArea::both()
            .id_salt("response-json-tree")
            .auto_shrink([false, false])
            .show_rows(ui, 20., rows.len(), |ui, range| {
                for row in &rows[range] {
                    ui.horizontal(|ui| {
                        ui.set_height(20.);
                        ui.spacing_mut().item_spacing.x = 4.;
                        ui.add_space(8. + row.depth as f32 * 16.);
                        let node = value.pointer(&row.pointer).unwrap_or(&Value::Null);
                        match row.kind {
                            tree::Kind::Branch { open, .. } => {
                                if chevron(ui, open).clicked() {
                                    toggled = Some((row.pointer.clone(), !open));
                                }
                            }
                            _ => ui.add_space(14.),
                        }
                        if let Some(name) = &row.name {
                            let in_array = row
                                .pointer
                                .rsplit_once('/')
                                .and_then(|(parent, _)| value.pointer(parent))
                                .is_some_and(Value::is_array);
                            let key = if in_array {
                                name.clone()
                            } else {
                                format!("\"{name}\"")
                            };
                            ui.label(RichText::new(key).monospace().color(tok_color(Tok::Key)));
                            ui.label(RichText::new(":").monospace().color(muted()));
                        }
                        match row.kind {
                            tree::Kind::Branch { open, array, len } => {
                                let (o, c) = if array { ("[", "]") } else { ("{", "}") };
                                let text = if open {
                                    o.to_owned()
                                } else {
                                    format!("{o}...{c}")
                                };
                                ui.label(RichText::new(text).monospace().color(muted()));
                                let items = if len == 1 { "item" } else { "items" };
                                ui.label(
                                    RichText::new(format!("{len} {items}"))
                                        .size(11.)
                                        .color(muted()),
                                );
                            }
                            tree::Kind::Close { array } => {
                                let text = if array { "]" } else { "}" };
                                ui.label(RichText::new(text).monospace().color(muted()));
                            }
                            tree::Kind::Leaf => {
                                let clicked = json_value(ui, node);
                                action = action.take().or(clicked);
                            }
                        }
                        let close = matches!(row.kind, tree::Kind::Close { .. });
                        if !close && ui.rect_contains_pointer(ui.max_rect()) {
                            let copy = glyph_button(ui, Glyph::Copy, "Copy to clipboard", true);
                            if copy.clicked() {
                                let text = serde_json::to_string_pretty(node).unwrap_or_default();
                                ui.ctx().copy_text(text);
                            }
                        }
                    });
                }
            });
        if let Some((pointer, open)) = toggled {
            self.json.toggles.insert(pointer, open);
            self.json.rows = None;
        }
        action
    }

    fn xml_tree(&mut self, ui: &mut Ui, reply: &Reply) -> Option<Action> {
        if self.xml.root.is_empty() {
            if reply.raw.len() > BACKGROUND_BYTES {
                let raw = self.shared(reply);
                self.xml.root.spawn(ui.ctx(), move || {
                    Arc::new(xml::tree(&String::from_utf8_lossy(&raw)))
                });
            } else {
                let model = xml::tree(&String::from_utf8_lossy(&reply.raw));
                self.xml.root.set(Arc::new(model));
            }
        }
        let Some(root) = self.xml.root.poll().cloned() else {
            ui.centered_and_justified(|ui| ui.spinner());
            return None;
        };
        let (name, value) = match root.as_ref() {
            Ok(tree) => tree,
            Err(message) => {
                error_banner(ui, "Cannot preview as XML", message);
                return None;
            }
        };
        let rows = self
            .xml
            .rows
            .get_or_insert_with(|| Arc::new(tree::xml_rows(name, value, &self.xml.toggles)))
            .clone();
        let mut action = None;
        let mut toggled = None;
        ui.spacing_mut().item_spacing.y = 0.;
        ScrollArea::both()
            .id_salt("response-xml-tree")
            .auto_shrink([false, false])
            .show_rows(ui, 20., rows.len(), |ui, range| {
                for row in &rows[range] {
                    ui.horizontal(|ui| {
                        ui.set_height(20.);
                        ui.spacing_mut().item_spacing.x = 4.;
                        ui.add_space(8. + row.depth as f32 * 20.);
                        let name = row.name.clone().unwrap_or_default();
                        if let tree::Kind::Branch { open, array, len } = row.kind {
                            if chevron(ui, open).clicked() {
                                toggled = Some((row.pointer.clone(), !open));
                            }
                            ui.label(RichText::new(name).monospace().color(blue()));
                            let count = if array {
                                format!("[{len}]")
                            } else {
                                format!("{{{len}}}")
                            };
                            ui.label(RichText::new(count).size(11.).color(muted()));
                            return;
                        }
                        ui.add_space(14.);
                        ui.label(RichText::new(name).monospace().color(blue()));
                        ui.label(RichText::new(":").monospace().color(muted()));
                        let text = match value.pointer(&row.pointer) {
                            Some(Value::String(s)) => s.clone(),
                            Some(Value::Null) | None => "null".into(),
                            Some(other) => other.to_string(),
                        };
                        if text.is_empty() {
                            ui.label(RichText::new("value").monospace().color(muted()));
                        } else if format::is_http_url(&text) {
                            let clicked = link_label(ui, RichText::new(&text).monospace(), &text);
                            action = action.take().or(clicked);
                        } else {
                            ui.label(RichText::new(text).monospace());
                        }
                    });
                }
            });
        if let Some((pointer, open)) = toggled {
            self.xml.toggles.insert(pointer, open);
            self.xml.rows = None;
        }
        action
    }

    /// The preview of content this app cannot draw: the web page or media file
    /// opens outside, as project decision D3 settles.
    fn external(
        &mut self,
        ui: &mut Ui,
        reply: &Reply,
        detected: Option<&str>,
        web: bool,
        no_preview: bool,
    ) -> Option<Action> {
        let mut action = None;
        ui.add_space((ui.available_height() * 0.22).min(120.));
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(64., 64.), Sense::hover());
            if web {
                Icon::World.paint(ui, rect.center(), 54., edge());
            } else {
                paint_glyph(ui, rect.center(), 64., edge(), Glyph::Off);
            }
            ui.add_space(10.);
            if no_preview {
                ui.label(RichText::new("No Preview Available").font(bold(15.)));
                ui.label(
                    RichText::new("Sorry, no preview is available for this content type.")
                        .size(12.)
                        .color(muted()),
                );
            } else {
                let mime = detected
                    .map(str::to_owned)
                    .unwrap_or_else(|| format::extract_mime(&format::content_type(&reply.headers)));
                ui.label(RichText::new(mime).size(12.).color(muted()));
            }
            ui.add_space(12.);
            let label = if web {
                "Open in browser"
            } else {
                "Open in default app"
            };
            if ui.add(Button::new(label).min_size(vec2(0., 28.))).clicked() {
                match open_externally(reply, detected, web) {
                    Ok(path) => self.temp_files.push(path),
                    Err(e) => {
                        action = Some(Action::Toast(
                            ToastKind::Error,
                            format!("Could not open the response: {e:#}"),
                        ))
                    }
                }
            }
        });
        action
    }

    fn tests(&mut self, ui: &mut Ui, reply: &Reply) {
        let results = &reply.results;
        let empty = results.counts().iter().all(|n| *n == 0);
        ScrollArea::vertical()
            .id_salt("response-tests")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if empty && reply.errors.is_empty() && reply.logs.is_empty() {
                    ui.label("No tests found");
                    return;
                }
                for (i, (title, rows)) in results.groups().into_iter().enumerate() {
                    if rows.is_empty() {
                        continue;
                    }
                    let passed = rows.iter().filter(|r| r.passed).count();
                    let text = format!(
                        "{title} ({}), Passed: {passed}, Failed: {}",
                        rows.len(),
                        rows.len() - passed
                    );
                    if group_header(ui, &text, self.tests_open[i]) {
                        self.tests_open[i] = !self.tests_open[i];
                    }
                    if self.tests_open[i] {
                        for row in rows {
                            test_row(ui, row);
                        }
                    }
                    ui.add_space(10.);
                }
                for error in &reply.errors {
                    ui.add(
                        Label::new(RichText::new(error).monospace().color(red())).selectable(true),
                    );
                }
                if !reply.logs.is_empty() {
                    ui.add_space(6.);
                    let title = format!("Console ({})", reply.logs.len());
                    if group_header(ui, &title, self.console_open) {
                        self.console_open = !self.console_open;
                    }
                    if self.console_open {
                        for line in &reply.logs {
                            ui.horizontal(|ui| {
                                ui.add_space(26.);
                                ui.add(
                                    Label::new(RichText::new(line).monospace()).selectable(true),
                                );
                            });
                        }
                    }
                }
            });
    }
}

fn headers(ui: &mut Ui, reply: &Reply) {
    ScrollArea::both()
        .id_salt("response-headers")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Grid::new("response-headers")
                .striped(true)
                .num_columns(2)
                .spacing(vec2(24., 6.))
                .min_col_width(120.)
                .show(ui, |ui| {
                    ui.label(RichText::new("Name").font(bold(12.)).color(muted()));
                    ui.label(RichText::new("Value").font(bold(12.)).color(muted()));
                    ui.end_row();
                    for (name, value) in &reply.headers {
                        ui.add(Label::new(RichText::new(name)).selectable(true));
                        ui.add(
                            Label::new(RichText::new(value).monospace())
                                .selectable(true)
                                .wrap(),
                        );
                        ui.end_row();
                    }
                });
        });
}

fn chevron(ui: &mut Ui, open: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(14., 18.), Sense::click());
    let icon = if open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let color = if response.hovered() { ink() } else { muted() };
    icon.paint(ui, rect.center(), 13., color);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn json_value(ui: &mut Ui, value: &Value) -> Option<Action> {
    let (text, color) = match value {
        Value::String(s) => {
            if format::is_http_url(s) {
                let shown = RichText::new(format!("\"{s}\"")).monospace().color(green());
                return link_label(ui, shown, s);
            }
            (format!("\"{s}\""), green())
        }
        Value::Number(n) => (n.to_string(), accent()),
        Value::Bool(b) => (b.to_string(), blue()),
        Value::Null => ("null".into(), muted()),
        other => (other.to_string(), ink()),
    };
    ui.add(Label::new(RichText::new(text).monospace().color(color)).truncate());
    None
}

/// A collapsible group's header row; true when clicked.
fn group_header(ui: &mut Ui, text: &str, open: bool) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 4, lift());
    }
    let icon = if open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    icon.paint(ui, rect.left_center() + vec2(10., 0.), 15., muted());
    ui.painter().text(
        rect.left_center() + vec2(24., 0.),
        Align2::LEFT_CENTER,
        text,
        bold(13.),
        ink(),
    );
    response.widget_info(|| WidgetInfo::selected(WidgetType::CollapsingHeader, true, open, text));
    response.clicked()
}

fn test_row(ui: &mut Ui, row: &TestRow) {
    let color = if row.passed { green() } else { red() };
    ui.horizontal(|ui| {
        ui.add_space(22.);
        let (rect, _) = ui.allocate_exact_size(vec2(16., 22.), Sense::hover());
        let glyph = if row.passed { Glyph::Pass } else { Glyph::Fail };
        paint_glyph(ui, rect.center(), 14., color, glyph);
        ui.add(Label::new(RichText::new(&row.name).color(color)).selectable(true));
    });
    if let Some(error) = row.error.as_deref().filter(|e| !e.is_empty()) {
        ui.horizontal(|ui| {
            ui.add_space(42.);
            ui.add(
                Label::new(RichText::new(error).size(12.).color(red()))
                    .selectable(true)
                    .wrap(),
            );
        });
    }
}

/// Where the Save response to file dialog's outcome arrives.
fn download_id() -> Id {
    Id::new("response-download")
}

/// "Save response to file": a save dialog seeded like Bruno's, starting in
/// the request's folder or Downloads. The dialog and the write run off the
/// UI thread; the toast arrives through [`download_id`].
fn download(ctx: &Context, reply: &Reply, path: Option<&Path>) -> Option<Action> {
    let name = format::download_name(&reply.headers, &reply.url);
    let directory = path
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .or_else(|| {
            directories::UserDirs::new().and_then(|d| d.download_dir().map(Path::to_path_buf))
        });
    let mut dialog = rfd::FileDialog::new().set_file_name(&name);
    if let Some(directory) = directory {
        dialog = dialog.set_directory(directory);
    }
    let raw = reply.raw.clone();
    crate::picker::open(ctx, download_id(), move || {
        let target = dialog.save_file()?;
        let written =
            bruno_files::atomic::replace(&target, &raw, bruno_files::atomic::Access::Shared);
        Some(match written {
            Ok(()) => Action::Toast(ToastKind::Success, "Response downloaded to file".into()),
            Err(e) => Action::Toast(
                ToastKind::Error,
                format!("Could not save the response: {e:#}"),
            ),
        })
    });
    None
}

/// This session's folder for files opened outside the app, readable by
/// the current user only; `remove_temp_files` deletes it on exit.
static SESSION_DIR: Mutex<Option<tempfile::TempDir>> = Mutex::new(None);

fn session_dir() -> std::io::Result<PathBuf> {
    let mut dir = SESSION_DIR.lock().unwrap_or_else(PoisonError::into_inner);
    if dir.is_none() {
        let mut builder = tempfile::Builder::new();
        builder.prefix("bruno-native-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        *dir = Some(builder.tempdir()?);
    }
    Ok(dir
        .as_ref()
        .map(|d| d.path().to_path_buf())
        .unwrap_or_default())
}

/// Delete this session's temporary response files (on exit).
pub fn remove_temp_files() {
    let dir = SESSION_DIR
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    drop(dir);
}

/// Write the response to a temporary file and hand it to the browser (web
/// pages) or the system's default application (media). Returns the file,
/// which the viewer deletes when the response is cleared.
fn open_externally(reply: &Reply, detected: Option<&str>, web: bool) -> anyhow::Result<PathBuf> {
    use std::io::Write;
    let html;
    let (bytes, extension): (&[u8], &str) = if web {
        html = browser_document(&reply.raw, &reply.url);
        (html.as_bytes(), "html")
    } else {
        let mime = detected
            .map(str::to_owned)
            .unwrap_or_else(|| format::content_type(&reply.headers));
        (&reply.raw, format::mime_extension(&mime).unwrap_or("bin"))
    };
    let mut builder = tempfile::Builder::new();
    let suffix = format!(".{extension}");
    builder.prefix("response-").suffix(&suffix);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o600));
    }
    let mut file = builder.tempfile_in(session_dir()?)?;
    file.write_all(bytes)?;
    let (_, path) = file.keep()?;
    let opened = if web {
        webbrowser::open(&path.to_string_lossy()).map_err(anyhow::Error::from)
    } else {
        open_default(&path)
    };
    if let Err(e) = opened {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    Ok(path)
}

/// Open the file at `path` in the application the system associates with
/// its type. The launcher runs directly, without a shell.
fn open_default(path: &std::path::Path) -> anyhow::Result<()> {
    let launcher = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let mut child = std::process::Command::new(launcher).arg(path).spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// The panel while a request is on its way: Bruno's stopwatch, a spinner
/// and "Cancel Request". True when cancel is pressed.
pub fn sending(ui: &mut Ui, sent_at: Option<Instant>) -> bool {
    let elapsed = sent_at.map_or(Duration::ZERO, |at| at.elapsed());
    ui.ctx().request_repaint_after(Duration::from_millis(100));
    let mut cancel = false;
    ui.add_space((ui.available_height() * 0.3).min(180.));
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(stopwatch(elapsed)).size(20.));
        ui.add_space(12.);
        ui.add(Spinner::new().size(22.).color(muted()));
        ui.add_space(14.);
        cancel = ui
            .add(Button::new("Cancel Request").min_size(vec2(0., 28.)))
            .clicked();
    });
    cancel
}

/// The reply the pane shows its tabs with when a send failed.
fn empty_reply() -> &'static Reply {
    static EMPTY: OnceLock<Reply> = OnceLock::new();
    EMPTY.get_or_init(|| Reply {
        status: 0,
        elapsed: Duration::ZERO,
        headers: Vec::new(),
        raw: Arc::from(&[][..]),
        failed: false,
        reason: None,
        view: Arc::new(Body::new(&[])),
        url: String::new(),
        results: TestResults::default(),
        logs: Vec::new(),
        errors: Vec::new(),
        script_errors: Vec::new(),
    })
}

/// A request error in place of the response, as Bruno's QueryResult shows
/// it. Bruno's hint to turn off SSL verification is left out: this app has
/// no such preference yet.
pub fn request_error(ui: &mut Ui, error: &str) {
    ScrollArea::vertical().show(ui, |ui| {
        ui.add(
            Label::new(RichText::new(format::error_message(error)).color(red())).selectable(true),
        );
        if let Some(hint) = certificate_hint(error) {
            ui.add_space(18.);
            ui.label(RichText::new(hint).size(11.).color(muted()));
        }
    });
}

/// Bruno's hint under a self-signed certificate error. rustls reports a
/// self-signed certificate as an unknown issuer, so that counts too.
pub fn certificate_hint(error: &str) -> Option<&'static str> {
    let lower = error.to_lowercase();
    (lower.contains("self signed certificate") || lower.contains("unknownissuer")).then_some(
        "You can disable SSL verification in the Preferences.\nTo open the Preferences, click on the gear icon in the bottom left corner.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pretty_preserves_keys_and_number_lexemes() {
        let json = r#"{"a":[{},true],"a":1.2000000000000000001,"b":"\\\"{"}"#;
        assert_eq!(indent_json(json).unwrap().replace(['\n', ' '], ""), json);
        assert!(indent_json("[oops").is_none());
        assert_eq!(Body::new("文".repeat(1600).as_bytes()).offsets.len(), 5);
        assert_eq!(Body::text("a\nb\n".into(), Lang::Plain).offsets, [0, 2]);
    }

    #[test]
    fn formats_render_like_format_response() {
        let json = br#"{"a":{"b":[1,2]}}"#;
        assert_eq!(
            render(json, Format::Json, "").0,
            "{\n  \"a\": {\n    \"b\": [\n      1,\n      2\n    ]\n  }\n}"
        );
        assert_eq!(render(json, Format::Json, "$.a.b[1]").0, "[\n  2\n]");
        assert_eq!(render(json, Format::Raw, "$.a").0, r#"{"a":{"b":[1,2]}}"#);
        assert_eq!(
            render(b"<a><b>x</b></a>", Format::Xml, "").0,
            "<a>\n    <b>x</b>\n</a>"
        );
        assert_eq!(render(b"<p>unclosed", Format::Html, "").0, "<p>unclosed");
        assert_eq!(render(b"hi", Format::Base64, "").0, "aGk=");
        assert!(render(b"hi", Format::Hex, "")
            .0
            .starts_with("00000000: 68 69"));
        assert_eq!(render(b"x", Format::JavaScript, "").1, Lang::JavaScript);
        assert_eq!(
            copy_text(br#"{"a":1}"#, Format::Raw, true),
            "{\n  \"a\": 1\n}"
        );
        assert_eq!(
            copy_text(br#"{"a":1}"#, Format::Json, false),
            "{\n  \"a\": 1\n}"
        );
        assert_eq!(copy_text(b"plain", Format::Hex, true), "plain");
        assert_eq!(line_ranges("a\r\nbc\n"), [0..2, 3..5, 6..6]);
    }

    #[test]
    fn a_response_opened_in_the_browser_runs_no_scripts() {
        let csp =
            format!("<meta http-equiv=\"Content-Security-Policy\" content=\"{BROWSER_CSP}\">");
        // First, before a script that comes ahead of the head.
        assert_eq!(
            browser_document(b"<script>alert(1)</script><html><head></head></html>", "u"),
            format!("{csp}<script>alert(1)</script><html><head><base href=\"u\"></head></html>")
        );
        // After a doctype, so the page keeps its mode.
        assert_eq!(
            browser_document(b"<!DOCTYPE html><html><head></head></html>", "u"),
            format!("<!DOCTYPE html>{csp}<html><head><base href=\"u\"></head></html>")
        );
        assert!(BROWSER_CSP.contains("script-src 'none'"));
    }

    #[test]
    fn html_preview_gets_a_base() {
        assert_eq!(
            html_document(b"<html><head></head></html>", "https://x.test/a?b=1&c"),
            "<html><head><base href=\"https://x.test/a?b=1&amp;c\"></head></html>"
        );
        assert_eq!(
            html_document(b"<p>", "u"),
            "<head><base href=\"u\"></head><p>"
        );
    }

    #[test]
    fn results_group_by_phase_and_label_the_tab() {
        let row = |passed| TestRow {
            name: "t".into(),
            passed,
            error: None,
        };
        let mut results = TestResults::default();
        assert_eq!(results.mark(), Mark::None);
        for phase in [
            "Inherited pre-request",
            "Pre-request",
            "Post-response",
            "Inherited post-response",
            "Assertions",
            "Tests",
            "Inherited tests",
        ] {
            results.push(phase, row(true));
        }
        assert_eq!(results.counts(), [2, 2, 2, 1]);
        assert_eq!(results.mark(), Mark::Tinted(7, green()));
        results.push("Tests", row(false));
        assert_eq!(results.mark(), Mark::Tinted(1, red()));
    }

    fn reply(raw: &[u8], content_type: &str) -> Reply {
        Reply {
            status: 200,
            elapsed: Duration::ZERO,
            headers: vec![("content-type".into(), content_type.into())],
            raw: Arc::from(raw),
            reason: None,
            failed: false,
            view: Arc::new(Body::new(raw)),
            url: String::new(),
            results: Default::default(),
            logs: Vec::new(),
            errors: Vec::new(),
            script_errors: Vec::new(),
        }
    }

    #[test]
    fn a_tab_keeps_its_choices_until_the_content_type_changes() {
        let mut viewer = Viewer::default();
        viewer.on_reply(&reply(b"{}", "application/json"));
        assert_eq!((viewer.format(), viewer.preview), (Format::Json, false));
        viewer.format = Some(Format::Hex);
        viewer.preview = true;
        viewer.filter = "$.a".into();
        viewer.pane = Pane::Headers;
        viewer.on_reply(&reply(b"[]", "application/json"));
        assert_eq!((viewer.format(), viewer.preview), (Format::Hex, true));
        assert_eq!(viewer.filter, "$.a");
        assert_eq!(viewer.pane, Pane::Headers);
        viewer.on_reply(&reply(b"<html></html>", "text/html"));
        assert_eq!((viewer.format(), viewer.preview), (Format::Html, true));
        viewer.on_reply(&reply(&[0x89, b'P', b'N', b'G', 0, 0], "text/html"));
        assert_eq!(viewer.format(), Format::Raw);
        viewer.on_reply(&reply(b"", "image/png"));
        assert_eq!(viewer.format(), Format::Raw);
    }

    #[test]
    fn every_pane_and_format_draws() {
        let ctx = eframe::egui::Context::default();
        crate::theme::install(&ctx);
        let mut results = TestResults::default();
        results.push(
            "Tests",
            TestRow {
                name: "status".into(),
                passed: false,
                error: Some("expected 200".into()),
            },
        );
        let bodies: [(&[u8], &str); 6] = [
            (
                br#"{"a":[1,{"b":"https://usebruno.com"}]}"#,
                "application/json",
            ),
            (b"<a x=\"1\"><b>t</b><b/></a>", "application/xml"),
            (b"<html><body>hi</body></html>", "text/html"),
            (&[0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0], "image/png"),
            (b"see https://usebruno.com now", "text/plain"),
            (b"{broken", "application/json"),
        ];
        for (raw, content_type) in bodies {
            let mut reply = reply(raw, content_type);
            reply.results = results.clone();
            reply.logs = vec!["log line".into()];
            reply.errors = vec!["Tests script: boom".into()];
            let mut viewer = Viewer::default();
            viewer.on_reply(&reply);
            let formats = format::options(&reply.raw, &reply.headers).to_vec();
            for pane in [Pane::Response, Pane::Headers, Pane::Tests] {
                for &format in &formats {
                    for preview in [false, true] {
                        viewer.pane = pane;
                        viewer.format = Some(format);
                        viewer.preview = preview;
                        viewer.filter_open = true;
                        viewer.filter = "$..b".into();
                        for width in [380., 900.] {
                            let input = RawInput {
                                screen_rect: Some(Rect::from_min_size(
                                    Pos2::ZERO,
                                    vec2(width, 600.),
                                )),
                                ..Default::default()
                            };
                            let _ = ctx.run(input, |ctx| {
                                CentralPanel::default().show(ctx, |ui| {
                                    let host = Host {
                                        path: None,
                                        stacked: false,
                                    };
                                    assert!(viewer.show(ui, &reply, host).is_none());
                                });
                            });
                        }
                    }
                }
            }
        }
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                assert!(!sending(ui, Some(std::time::Instant::now())));
                request_error(ui, "self signed certificate in certificate chain");
            });
        });
    }

    #[test]
    fn b15_certificate_errors_get_the_preferences_hint() {
        assert!(certificate_hint("self signed certificate in certificate chain").is_some());
        assert!(certificate_hint("Self Signed Certificate").is_some());
        assert!(
            certificate_hint("error sending request: invalid peer certificate: UnknownIssuer")
                .is_some()
        );
        assert!(certificate_hint("connection refused").is_none());
        assert!(certificate_hint("invalid peer certificate: Expired").is_none());
        assert!(certificate_hint("").is_none());
    }

    #[test]
    fn text_rows_wrap_by_columns() {
        let source = TextLines::new("abcdef\n中文x\r\n\nhttps://a.test/x y".as_bytes());
        let rows = wrap_rows(&source, 4, 2);
        let texts: Vec<&str> = rows.iter().map(|r| &source.text[r.clone()]).collect();
        assert_eq!(
            texts,
            ["abcd", "ef", "中文", "x", "", "http", "s://", "a.te", "st/x", " y"]
        );
        assert_eq!(source.links, vec![17..33]);
    }

    #[test]
    fn text_preview_draws_only_rows_in_view() {
        // 460 KB in 9k lines (prepared on the UI thread): each frame after
        // the first lays out only the rows on screen.
        let line = "row with a link https://usebruno.com/docs and more\n";
        let raw = line.repeat(9_000);
        assert!(raw.len() <= BACKGROUND_BYTES);
        let r = reply(raw.as_bytes(), "text/plain");
        let mut viewer = Viewer::default();
        viewer.on_reply(&r);
        viewer.preview = true;
        viewer.format = Some(Format::Raw);
        let ctx = eframe::egui::Context::default();
        crate::theme::install(&ctx);
        let frame = |viewer: &mut Viewer| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
                ..Default::default()
            };
            let start = Instant::now();
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let host = Host {
                        path: None,
                        stacked: false,
                    };
                    let _ = viewer.show(ui, &r, host);
                });
            });
            start.elapsed()
        };
        frame(&mut viewer);
        let took = frame(&mut viewer);
        assert!(
            took < crate::test_time::scaled(Duration::from_millis(500)),
            "{took:?}"
        );
        let rows = viewer.text.rows.as_ref().unwrap().1.len();
        assert!(rows >= 9_000, "{rows}");
    }

    #[test]
    fn a_large_filter_runs_one_worker_at_a_time() {
        let item = r#"{"a":1,"b":"x"},"#;
        let raw = format!("[{}{{}}]", item.repeat(BACKGROUND_BYTES / item.len() + 1));
        let r = reply(raw.as_bytes(), "application/json");
        let mut viewer = Viewer::default();
        viewer.on_reply(&r);
        viewer.filter_open = true;
        let ctx = eframe::egui::Context::default();
        viewer.filter = "$[0]".into();
        let first = viewer.body(&ctx, &r);
        // Later keystrokes wait for the running worker instead of starting
        // their own.
        viewer.filter = "$[1]".into();
        let second = viewer.body(&ctx, &r);
        let pending = viewer.pending_body.as_ref().map(|(k, _)| k.1.clone());
        if first.is_none() && second.is_none() {
            assert_eq!(pending.as_deref(), Some("$[0]"));
        }
        let shared = r.raw.clone();
        // Wait for the newest filter: the first worker ends, then the newest
        // starts with the same shared body and parsed JSON.
        let start = Instant::now();
        let body = loop {
            if let Some(body) = viewer.body(&ctx, &r) {
                break body;
            }
            assert!(start.elapsed() < crate::test_time::scaled(Duration::from_secs(20)));
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(body.text, "[\n  {\n    \"a\": 1,\n    \"b\": \"x\"\n  }\n]");
        assert!(Arc::ptr_eq(&shared, &viewer.shared(&r)));
        assert!(viewer.parsed.get().is_some_and(Result::is_ok));
    }

    #[test]
    fn clearing_forgets_the_last_response() {
        let r = reply(br#"{"a":[1,2]}"#, "application/json");
        let mut viewer = Viewer::default();
        viewer.on_reply(&r);
        viewer.preview = true;
        frame_once(&mut viewer, &r);
        viewer.format = Some(Format::Raw);
        frame_once(&mut viewer, &r);
        assert!(viewer.parsed.get().is_some());
        assert!(viewer.text.rows.is_some());
        let file = tempfile::NamedTempFile::new().unwrap();
        let (_, path) = file.keep().unwrap();
        viewer.temp_files.push(path.clone());
        viewer.clear();
        assert!(viewer.parsed.get().is_none());
        assert!(viewer.body.is_none() && viewer.text.rows.is_none());
        assert!(viewer.json.rows.is_none());
        assert!(viewer.temp_files.is_empty() && !path.exists());
    }

    fn frame_once(viewer: &mut Viewer, reply: &Reply) {
        let ctx = eframe::egui::Context::default();
        crate::theme::install(&ctx);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let host = Host {
                    path: None,
                    stacked: false,
                };
                let _ = viewer.show(ui, reply, host);
            });
        });
    }

    #[test]
    fn the_pane_shows_its_timeline_alerts_and_failures() {
        use timeline::{Exchange, PaneError};
        let main = Exchange {
            id: 7,
            at: std::time::SystemTime::now(),
            kind: timeline::Kind::Main,
            method: "GET".into(),
            url: "http://example.org/a".into(),
            headers: vec![("accept".into(), "*/*".into())],
            body: Arc::from(&b""[..]),
            response: None,
            error: Some("connection refused".into()),
            network: vec![bruno_http::LogLine {
                kind: bruno_http::LogKind::Error,
                message: "connection refused".into(),
            }],
        };
        let outcome = Outcome {
            exchanges: vec![
                Arc::new(main),
                Arc::new(Exchange::oauth(
                    "POST",
                    "http://example.org/token",
                    Vec::new(),
                    b"a=1",
                    None,
                    None,
                )),
            ],
            unresolved: vec!["token".into()],
            errors: vec![PaneError::script(
                "pre-request",
                "ReferenceError: x is not defined",
            )],
        };
        let draw = |viewer: &mut Viewer, reply: Option<&Reply>, error: Option<&str>| {
            let ctx = eframe::egui::Context::default();
            crate::theme::install(&ctx);
            for _ in 0..2 {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let host = Host {
                            path: None,
                            stacked: false,
                        };
                        let _ = match reply {
                            Some(reply) => viewer.show(ui, reply, host),
                            None => viewer.show_failure(ui, error, host),
                        };
                    });
                });
            }
        };
        let mut viewer = Viewer::default();
        assert!(!viewer.has_timeline());
        viewer.on_outcome(&outcome);
        assert!(viewer.has_timeline());
        for pane in [Pane::Response, Pane::Headers, Pane::Timeline, Pane::Tests] {
            viewer.pane = pane;
            draw(&mut viewer, None, Some("connection refused"));
            draw(&mut viewer, Some(&reply(b"{}", "application/json")), None);
        }
        // Away from the Response tab the card counts as closed.
        assert!(viewer.alerts.card_closed(false));
        assert!(!viewer.alerts.card_closed(true));
        viewer.timeline.clear();
        assert!(!viewer.has_timeline());

        // The runner shows one result's entries and alerts, and none for a
        // result without them.
        let mut runner = Viewer::for_runner();
        runner.show_result(Some(&outcome));
        runner.pane = Pane::Timeline;
        draw(&mut runner, None, Some("connection refused"));
        assert!(runner.has_timeline() && runner.alerts.has_errors());
        runner.show_result(None);
        assert!(!runner.has_timeline() && !runner.alerts.has_errors());
    }

    #[test]
    fn the_session_folder_is_private_and_removed() {
        let dir = session_dir().unwrap();
        assert!(dir.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        remove_temp_files();
        assert!(!dir.exists());
    }

    #[test]
    #[ignore = "release-only headless drawing benchmark"]
    fn scroll_10_mib() {
        let row = r#"{"name":"Bruno","latency":123,"ok":true},"#;
        let count = 10 * 1024 * 1024 / row.len() + 1;
        let json = format!("[{}null]", row.repeat(count));
        let start = std::time::Instant::now();
        let body = Body::new(json.as_bytes());
        let preparation = start.elapsed();
        let ctx = eframe::egui::Context::default();
        crate::theme::install(&ctx);
        let mut samples = Vec::new();
        for frame in 0..220 {
            let now = std::time::Instant::now();
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 650.))),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    ScrollArea::both()
                        .vertical_scroll_offset(frame as f32 * 114.)
                        .show_rows(ui, ROW, body.offsets.len(), |ui, r| {
                            body.draw(ui, r, &[], 0)
                        });
                });
            });
            std::hint::black_box(ctx.tessellate(output.shapes, output.pixels_per_point));
            if frame >= 20 {
                samples.push(now.elapsed())
            }
        }
        samples.sort();
        println!(
            "{} bytes, {} rows, preparation {:?}, drawing p95 {:?} (CPU, no window or GPU)",
            json.len(),
            body.offsets.len(),
            preparation,
            samples[189]
        );
    }
}

#[cfg(test)]
#[path = "response_qa_tests.rs"]
mod qa_tests;

#[cfg(test)]
#[path = "response/b21_tests.rs"]
mod b21_tests;

#[cfg(test)]
#[path = "response/b21p2_qa_tests.rs"]
mod b21p2_qa_tests;
