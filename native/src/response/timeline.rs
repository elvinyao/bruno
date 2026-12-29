//! Bruno's Timeline: the response pane's history of sends of a request
//! (ResponsePane/Timeline) and the runner's view of one run result
//! (ResponsePane/RunnerTimeline). Each entry expands into its Request,
//! Response and Network tabs.

use super::*;
use bruno_http::trace::{iso8601, LogKind, LogLine};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

/// The theme's purple and yellow text colours, for TLS and info lines and
/// the badges of script requests.
fn purple() -> Color32 {
    crate::theme::palette().purple
}
fn yellow() -> Color32 {
    crate::theme::palette().yellow
}
/// The body bytes an entry shows in its Body blocks; a token call keeps
/// no more.
const BODY_BYTES: usize = 2 * 1024 * 1024;
/// Sends a request tab keeps in its timeline.
const ENTRIES: usize = 100;
/// The body bytes a timeline holds; older entries beyond it keep their
/// metadata only.
const KEPT_BYTES: usize = 32 * 1024 * 1024;

/// Bruno's entry kinds (entryMeta.js). This app's scripts cannot send
/// requests, so only the main request and OAuth 2.0 token calls occur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Main,
    OAuth,
}

impl Kind {
    fn badge(self) -> (&'static str, Color32) {
        match self {
            Kind::Main => ("request", green()),
            Kind::OAuth => ("oauth2.0", blue()),
        }
    }
}

/// The response half of an exchange.
#[derive(Clone, Debug)]
pub struct Answer {
    pub status: u16,
    pub reason: Option<String>,
    pub headers: Vec<(String, String)>,
    /// The body, shared with the reply; a token call's keeps at most
    /// [`BODY_BYTES`].
    pub body: Arc<[u8]>,
    /// The whole body's size.
    pub size: usize,
    pub elapsed: Option<Duration>,
}

/// One request and what came back, as a timeline entry shows it.
#[derive(Clone, Debug)]
pub struct Exchange {
    pub id: u64,
    pub at: SystemTime,
    pub kind: Kind,
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Arc<[u8]>,
    pub response: Option<Answer>,
    pub error: Option<String>,
    /// The network log; the Network tab shows only when it has lines.
    pub network: Vec<LogLine>,
}

fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn kept(body: &[u8]) -> Arc<[u8]> {
    Arc::from(&body[..body.len().min(BODY_BYTES)])
}

impl Answer {
    /// A response as a token call saw it; `elapsed` is filled in later.
    pub fn new(status: u16, headers: Vec<(String, String)>, body: &[u8]) -> Self {
        Self {
            status,
            reason: None,
            headers,
            body: kept(body),
            size: body.len(),
            elapsed: None,
        }
    }
}

impl Exchange {
    /// An OAuth 2.0 token call, as Bruno's `debugInfo` records it.
    pub fn oauth(
        method: &str,
        url: &str,
        headers: Vec<(String, String)>,
        body: &[u8],
        response: Option<Answer>,
        error: Option<String>,
    ) -> Self {
        Self {
            id: next_id(),
            at: SystemTime::now(),
            kind: Kind::OAuth,
            method: method.into(),
            url: url.into(),
            headers,
            body: kept(body),
            response,
            error,
            network: Vec::new(),
        }
    }

    /// Bruno's `code` column: the status, the failure's status text or
    /// "Error".
    fn code(&self) -> Option<String> {
        match (&self.response, &self.error) {
            (Some(answer), _) if answer.status > 0 => Some(answer.status.to_string()),
            (_, Some(error)) => Some(failure_code(error).unwrap_or("Error").into()),
            _ => None,
        }
    }

    fn body_bytes(&self) -> usize {
        self.body.len() + self.response.as_ref().map_or(0, |answer| answer.body.len())
    }
}

/// The status text Bruno gives a failed send: REQUEST_CANCELLED for a
/// cancel, otherwise the Node error code (`error.code`) of what failed.
pub fn failure_code(error: &str) -> Option<&'static str> {
    const CODES: [(&str, &str); 20] = [
        ("request cancelled", "REQUEST_CANCELLED"),
        // axios rejects its own timeout with ECONNABORTED.
        ("request timed out", "ECONNABORTED"),
        ("connection refused", "ECONNREFUSED"),
        // Windows' socket errors, by number: their text is translated.
        ("os error 10061)", "ECONNREFUSED"),
        ("os error 10054)", "ECONNRESET"),
        ("os error 10053)", "ECONNABORTED"),
        ("os error 10051)", "ENETUNREACH"),
        ("os error 10065)", "EHOSTUNREACH"),
        ("os error 10060)", "ETIMEDOUT"),
        ("dns error", "ENOTFOUND"),
        ("failed to lookup address", "ENOTFOUND"),
        ("connection reset", "ECONNRESET"),
        ("connection aborted", "ECONNABORTED"),
        ("broken pipe", "EPIPE"),
        ("network is unreachable", "ENETUNREACH"),
        ("no route to host", "EHOSTUNREACH"),
        ("host is unreachable", "EHOSTUNREACH"),
        ("timed out", "ETIMEDOUT"),
        ("expired", "CERT_HAS_EXPIRED"),
        ("unknownissuer", "UNABLE_TO_GET_ISSUER_CERT_LOCALLY"),
    ];
    let lower = error.to_ascii_lowercase();
    if lower.contains("notvalidforname") {
        return Some("ERR_TLS_CERT_ALTNAME_INVALID");
    }
    CODES
        .iter()
        .find(|(text, _)| lower.contains(text))
        .map(|(_, code)| *code)
}

/// A script that threw, as Bruno's response pane errors card lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneError {
    pub id: &'static str,
    pub title: String,
    pub label: &'static str,
    pub message: String,
    /// Where the script threw, when known (Bruno's `errorContext`).
    pub context: Option<Arc<ErrorContext>>,
}

/// Bruno's `formatErrorWithContextV2` result for a script error: the file
/// (relative to the collection, `/`-separated), the line in the script
/// (as its editor counts them), the lines around it, the error's type and
/// its stack frames.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorContext {
    pub file: String,
    pub line: u32,
    /// `(line number, text, is the error line)`, three lines either side.
    pub lines: Vec<(u32, String, bool)>,
    pub error_type: String,
    pub stack: Option<String>,
}

impl ErrorContext {
    /// Bruno's `getErrorSourceInfo` label: Collection, Folder or Request.
    pub fn source_label(&self) -> &'static str {
        let name = self.file.rsplit('/').next().unwrap_or_default();
        if matches!(self.file.as_str(), "collection.bru" | "opencollection.yml") {
            "Collection"
        } else if matches!(name, "folder.bru" | "folder.yml") {
            "Folder"
        } else {
            "Request"
        }
    }

    /// `{file}:{line}`.
    pub fn location(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
}

impl PaneError {
    /// What "Copy error" copies: Bruno's `clipboardText`.
    pub fn clipboard(&self) -> String {
        match &self.context {
            None => self.message.clone(),
            Some(context) => {
                let mut parts = vec![
                    format!("File: {}", context.location()),
                    format!("{}: {}", context.error_type, self.message),
                ];
                if let Some(stack) = &context.stack {
                    parts.push(format!("Stack trace:\n{stack}"));
                }
                parts.join("\n\n")
            }
        }
    }
}

impl PaneError {
    /// Bruno's SCRIPT_ERROR_LABELS, in its order: the kind (script type)
    /// and its label.
    pub const SCRIPT_KINDS: [(&'static str, &'static str); 7] = [
        ("pre-request", "Pre-Request"),
        ("post-response", "Post-Response"),
        ("test", "Test"),
        ("grpc:before-call-start", "Before Call Start"),
        ("grpc:before-message-send", "Before Message Send"),
        ("grpc:after-message-receive", "After Message Receive"),
        ("grpc:after-call-end", "After Call End"),
    ];

    /// A script error of `kind` (one of [Self::SCRIPT_KINDS]; anything
    /// else counts as a test).
    pub fn script(kind: &str, message: &str) -> Self {
        let (kind, label) = Self::SCRIPT_KINDS
            .into_iter()
            .find(|(k, _)| *k == kind)
            .unwrap_or(("test", "Test"));
        Self {
            id: kind,
            title: format!("{label} Script Error"),
            label,
            message: message.to_owned(),
            context: None,
        }
    }

    /// The first line, shown beside a collapsed row.
    pub fn preview(&self) -> &str {
        self.message.lines().next().unwrap_or_default()
    }
}

/// Where finished sends also go (the Devtools' Network list).
static SINK: std::sync::OnceLock<fn(&[Arc<Exchange>])> = std::sync::OnceLock::new();

/// Send every finished send's entries to `sink` as well.
pub fn set_sink(sink: fn(&[Arc<Exchange>])) {
    let _ = SINK.set(sink);
}

/// What one send left for the response pane besides the reply.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// Shared, so a pane and the runner's result hold one copy.
    pub exchanges: Vec<Arc<Exchange>>,
    /// Bruno's `unresolved-variables` event.
    pub unresolved: Vec<String>,
    pub errors: Vec<PaneError>,
}

#[derive(Default)]
struct Side {
    oauth: Vec<Exchange>,
    unresolved: Vec<String>,
    /// Where each kind of script threw, by its kind (`pre-request`, …).
    contexts: Vec<(&'static str, Arc<ErrorContext>)>,
}

/// Collects a send's trace; clones write to the same record.
#[derive(Clone, Default)]
pub struct Recorder {
    pub http: bruno_http::Trace,
    side: Arc<Mutex<Side>>,
}

impl Recorder {
    fn side(&self) -> std::sync::MutexGuard<'_, Side> {
        self.side.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_unresolved(&self, names: Vec<String>) {
        self.side().unresolved = names;
    }

    /// Add names found later in the send (by its post-response and test
    /// scripts), keeping each once.
    pub fn add_unresolved(&self, names: &[String]) {
        let mut side = self.side();
        for name in names {
            if !side.unresolved.contains(name) {
                side.unresolved.push(name.clone());
            }
        }
    }

    /// The send was cancelled: its entries so far, the main request marked
    /// as Bruno's REQUEST_CANCELLED.
    pub fn cancelled(&self) -> Outcome {
        const CANCELLED: &str = "request cancelled";
        self.http.push(LogKind::Error, CANCELLED);
        self.finish(Err(CANCELLED), None)
    }

    pub fn oauth(&self, exchange: Exchange) {
        self.side().oauth.push(exchange);
    }

    /// Where the `kind` script of the send threw (the first one counts).
    pub fn error_context(&self, kind: &'static str, context: ErrorContext) {
        let mut side = self.side();
        if !side.contexts.iter().any(|(k, _)| *k == kind) {
            side.contexts.push((kind, Arc::new(context)));
        }
    }

    /// The send ended: its timeline entries, unresolved variables and
    /// script errors. `pre_request` is the pre-request script error that
    /// stopped the send, if one did.
    pub fn finish(&self, reply: Result<&Reply, &str>, pre_request: Option<&str>) -> Outcome {
        let data = self.http.take();
        let side = std::mem::take(&mut *self.side());
        let mut exchanges: Vec<Arc<Exchange>> = side.oauth.into_iter().map(Arc::new).collect();
        if let Some(sent) = data.sent {
            let response = match reply {
                Ok(reply) => Some(Answer {
                    status: reply.status,
                    reason: reply.reason.clone(),
                    headers: reply.headers.clone(),
                    body: reply.raw.clone(),
                    size: reply.raw.len(),
                    elapsed: Some(reply.elapsed),
                }),
                Err(_) => data.received.map(|received| Answer {
                    status: received.status,
                    reason: None,
                    headers: received.headers,
                    body: Arc::from(&[][..]),
                    size: 0,
                    elapsed: None,
                }),
            };
            exchanges.push(Arc::new(Exchange {
                id: next_id(),
                at: data.started.unwrap_or_else(SystemTime::now),
                kind: Kind::Main,
                method: sent.method,
                url: sent.url,
                headers: sent.headers,
                body: sent.body,
                response,
                error: reply.err().map(str::to_owned),
                network: data.log,
            }));
        }
        if let Some(sink) = SINK.get() {
            sink(&exchanges);
        }
        let mut errors = Vec::new();
        if let Some(message) = pre_request {
            errors.push(PaneError::script("pre-request", message));
        }
        if let Ok(reply) = reply {
            for kind in [ScriptKind::PostResponse, ScriptKind::Tests] {
                if let Some((_, message)) = reply.script_errors.iter().find(|(k, _)| *k == kind) {
                    let id = match kind {
                        ScriptKind::PostResponse => "post-response",
                        ScriptKind::Tests => "test",
                    };
                    errors.push(PaneError::script(id, message));
                }
            }
        }
        for error in &mut errors {
            error.context = side
                .contexts
                .iter()
                .find(|(kind, _)| *kind == error.id)
                .map(|(_, context)| context.clone());
        }
        Outcome {
            exchanges,
            unresolved: side.unresolved,
            errors,
        }
    }
}

/// Bruno's filter chips; the ids match `getEntryKind`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Main,
    Pre,
    Post,
    OAuth,
}

impl Filter {
    const CHIPS: [(Filter, &'static str); 5] = [
        (Filter::All, "All"),
        (Filter::Main, "Request"),
        (Filter::Pre, "Pre-Request"),
        (Filter::Post, "Post-Response"),
        (Filter::OAuth, "OAuth"),
    ];

    fn shows(self, kind: Kind) -> bool {
        matches!(
            (self, kind),
            (Filter::All, _) | (Filter::Main, Kind::Main) | (Filter::OAuth, Kind::OAuth)
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Detail {
    #[default]
    Request,
    Response,
    Network,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Block {
    RequestHeaders,
    RequestBody,
    ResponseHeaders,
    ResponseBody,
}

/// What a timeline takes: shared entries, which cost a reference count,
/// or plain ones, which are copied once.
pub trait Entry: Clone + Into<Arc<Exchange>> + std::borrow::Borrow<Exchange> {}

impl<E: Clone + Into<Arc<Exchange>> + std::borrow::Borrow<Exchange>> Entry for E {}

/// A request tab's timeline and how it is shown.
#[derive(Default)]
pub struct Timeline {
    entries: Vec<Arc<Exchange>>,
    /// Entries whose bodies were dropped to keep [`KEPT_BYTES`].
    trimmed: HashSet<u64>,
    filter: Filter,
    expanded: HashSet<u64>,
    details: HashMap<u64, Detail>,
    closed: HashSet<(u64, Block)>,
    formats: HashMap<u64, Format>,
    bodies: HashMap<(u64, bool), (Format, Arc<Body>)>,
}

impl Timeline {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Add a send's entries, keeping the newest [`ENTRIES`] and the
    /// bodies of the newest that fit in [`KEPT_BYTES`].
    pub fn push<E: Entry>(&mut self, exchanges: &[E]) {
        self.entries
            .extend(exchanges.iter().cloned().map(Into::into));
        if self.entries.len() > ENTRIES {
            let excess = self.entries.len() - ENTRIES;
            self.entries.sort_by_key(|e| e.at);
            let gone: Vec<u64> = self.entries.drain(..excess).map(|e| e.id).collect();
            for id in gone {
                self.forget(id);
            }
        }
        self.trim();
    }

    /// Drop the bodies of the oldest entries once the newest hold
    /// [`KEPT_BYTES`]; their metadata and network log stay.
    fn trim(&mut self) {
        let mut total = 0usize;
        let mut drop = Vec::new();
        for index in self.order() {
            let bytes = self.entries[index].body_bytes();
            if bytes == 0 {
                continue;
            }
            total = total.saturating_add(bytes);
            if total > KEPT_BYTES {
                drop.push(index);
            }
        }
        let empty: Arc<[u8]> = Arc::from(&[][..]);
        for index in drop {
            let entry = Arc::make_mut(&mut self.entries[index]);
            entry.body = empty.clone();
            if let Some(answer) = &mut entry.response {
                answer.body = empty.clone();
            }
            let id = entry.id;
            self.trimmed.insert(id);
            self.bodies.retain(|(known, _), _| *known != id);
        }
    }

    /// Show only these entries, as the runner does for one result.
    pub fn replace<E: Entry>(&mut self, exchanges: &[E]) {
        if self
            .entries
            .iter()
            .map(|e| e.id)
            .eq(exchanges.iter().map(|e| e.borrow().id))
        {
            return;
        }
        *self = Self {
            filter: self.filter,
            ..Self::default()
        };
        self.entries = exchanges.iter().cloned().map(Into::into).collect();
        self.trim();
    }

    /// Bruno's "Clear Timeline".
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn forget(&mut self, id: u64) {
        self.trimmed.remove(&id);
        self.expanded.remove(&id);
        self.details.remove(&id);
        self.formats.remove(&id);
        self.closed.retain(|(known, _)| *known != id);
        self.bodies.retain(|(known, _), _| *known != id);
    }

    /// Entry indices newest first, as `buildTimelineEntries` sorts them.
    fn order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.entries.len()).collect();
        order.sort_by(|&a, &b| {
            let (a, b) = (&self.entries[a], &self.entries[b]);
            b.at.cmp(&a.at).then(b.id.cmp(&a.id))
        });
        order
    }

    /// Newest first, as `buildTimelineEntries` sorts them.
    #[cfg(test)]
    fn sorted(&self) -> Vec<&Exchange> {
        self.order()
            .into_iter()
            .map(|i| &*self.entries[i])
            .collect()
    }

    /// Bruno's `countByKind`: all, main, pre, post, oauth.
    fn counts(&self) -> [usize; 5] {
        let main = self.entries.iter().filter(|e| e.kind == Kind::Main).count();
        let oauth = self.entries.len() - main;
        [self.entries.len(), main, 0, 0, oauth]
    }

    pub fn show(&mut self, ui: &mut Ui, runner: bool) {
        let counts = self.counts();
        let visible: Vec<Filter> = Filter::CHIPS
            .iter()
            .enumerate()
            .filter(|(i, (chip, _))| *chip == Filter::All || counts[*i] > 0)
            .map(|(_, (chip, _))| *chip)
            .collect();
        if !visible.contains(&self.filter) {
            self.filter = Filter::All;
        }
        let filter = self.filter;
        let order: Vec<usize> = self
            .order()
            .into_iter()
            .filter(|&i| filter.shows(self.entries[i].kind))
            .collect();
        if !runner {
            // Bruno refreshes relative times every second; repaint only
            // while a shown label changes that often.
            let now = SystemTime::now();
            let newest = order
                .iter()
                .filter_map(|&i| now.duration_since(self.entries[i].at).ok())
                .min();
            match newest {
                Some(age) if age < Duration::from_secs(60) => {
                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                }
                Some(age) if age < Duration::from_secs(3_600) => {
                    ui.ctx().request_repaint_after(Duration::from_secs(15));
                }
                _ => {}
            }
        }
        ScrollArea::vertical()
            .id_salt("response-timeline")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let others = counts[2] + counts[3] + counts[4];
                if !runner && !self.entries.is_empty() && others > 0 {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        for (i, (chip, label)) in Filter::CHIPS.iter().enumerate() {
                            if visible.contains(chip)
                                && filter_chip(ui, label, counts[i], self.filter == *chip)
                            {
                                self.filter = *chip;
                            }
                        }
                    });
                    ui.add_space(6.);
                }
                for &index in &order {
                    // A shared handle, so drawing can update the view state.
                    let entry = self.entries[index].clone();
                    ui.push_id(entry.id, |ui| self.entry(ui, &entry, runner));
                }
            });
    }

    fn entry(&mut self, ui: &mut Ui, entry: &Exchange, runner: bool) {
        let open = self.expanded.contains(&entry.id);
        if entry_row(ui, entry, open, runner).clicked() {
            if open {
                self.expanded.remove(&entry.id);
            } else {
                self.expanded.insert(entry.id);
            }
        }
        if !open {
            return;
        }
        Frame::new()
            .inner_margin(Margin {
                left: 22,
                right: 8,
                top: 6,
                bottom: 10,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&entry.method)
                            .font(bold(12.))
                            .color(method_color(&entry.method.to_ascii_uppercase())),
                    );
                    ui.add(
                        Label::new(RichText::new(&entry.url).size(12.))
                            .truncate()
                            .selectable(true),
                    )
                    .on_hover_text(format!("{} {}", entry.method, entry.url));
                });
                let detail = self.details.entry(entry.id).or_default();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.;
                    let mut tabs =
                        vec![(Detail::Request, "Request"), (Detail::Response, "Response")];
                    if !entry.network.is_empty() {
                        tabs.push((Detail::Network, "Network"));
                    }
                    for (tab, title) in tabs {
                        if crate::theme::tab(ui, title, *detail == tab).clicked() {
                            *detail = tab;
                        }
                    }
                });
                let detail = *detail;
                ui.add_space(4.);
                match detail {
                    Detail::Request => self.request(ui, entry),
                    Detail::Response => self.response(ui, entry),
                    Detail::Network => network(ui, &entry.network),
                }
            });
    }

    fn block(&mut self, ui: &mut Ui, id: u64, block: Block, title: &str) -> bool {
        let open = !self.closed.contains(&(id, block));
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::click());
        let icon = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        icon.paint(ui, rect.left_center() + vec2(7., 0.), 12., muted());
        ui.painter().text(
            rect.left_center() + vec2(18., 0.),
            Align2::LEFT_CENTER,
            title,
            bold(12.),
            ink(),
        );
        response
            .widget_info(|| WidgetInfo::selected(WidgetType::CollapsingHeader, true, open, title));
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            if open {
                self.closed.insert((id, block));
            } else {
                self.closed.remove(&(id, block));
            }
        }
        open
    }

    fn headers(&mut self, ui: &mut Ui, id: u64, block: Block, headers: &[(String, String)]) {
        let title = format!("Headers ({})", headers.len());
        if !self.block(ui, id, block, &title) {
            return;
        }
        if headers.is_empty() {
            empty(ui, "No Headers");
            return;
        }
        Grid::new(("tl-headers", id, block as u8))
            .num_columns(2)
            .striped(true)
            .spacing(vec2(16., 4.))
            .show(ui, |ui| {
                for (name, value) in headers {
                    ui.add(
                        Label::new(RichText::new(name).size(12.).color(muted())).selectable(true),
                    );
                    ui.add(
                        Label::new(RichText::new(value).size(12.).monospace())
                            .wrap()
                            .selectable(true),
                    );
                    ui.end_row();
                }
            });
    }

    fn request(&mut self, ui: &mut Ui, entry: &Exchange) {
        self.headers(ui, entry.id, Block::RequestHeaders, &entry.headers);
        ui.add_space(4.);
        if self.block(ui, entry.id, Block::RequestBody, "Body") {
            if entry.body.is_empty() {
                self.no_body(ui, entry.id);
            } else {
                // The request side has no format selector.
                self.body(
                    ui,
                    entry.id,
                    false,
                    &entry.body,
                    &entry.headers,
                    entry.body.len(),
                );
            }
        }
    }

    fn response(&mut self, ui: &mut Ui, entry: &Exchange) {
        let Some(answer) = &entry.response else {
            if let Some(error) = &entry.error {
                ui.add(
                    Label::new(RichText::new(format::error_message(error)).color(red()))
                        .wrap()
                        .selectable(true),
                );
                ui.add_space(4.);
            }
            self.headers(ui, entry.id, Block::ResponseHeaders, &[]);
            if self.block(ui, entry.id, Block::ResponseBody, "Body") {
                empty(ui, "No Body");
            }
            return;
        };
        response_meta(ui, answer);
        self.headers(ui, entry.id, Block::ResponseHeaders, &answer.headers);
        ui.add_space(4.);
        if self.block(ui, entry.id, Block::ResponseBody, "Body") {
            if answer.body.is_empty() {
                self.no_body(ui, entry.id);
            } else {
                self.body(
                    ui,
                    entry.id,
                    true,
                    &answer.body,
                    &answer.headers,
                    answer.size,
                );
            }
        }
    }

    fn no_body(&self, ui: &mut Ui, id: u64) {
        if self.trimmed.contains(&id) {
            empty(ui, "Body not kept for older entries");
        } else {
            empty(ui, "No Body");
        }
    }

    /// Bruno's BodyBlock: the body in its format, the response side with a
    /// format selector, in a box 384 points high.
    fn body(
        &mut self,
        ui: &mut Ui,
        id: u64,
        response: bool,
        raw: &[u8],
        headers: &[(String, String)],
        size: usize,
    ) {
        let raw = &raw[..raw.len().min(BODY_BYTES)];
        let (initial, _) = format::initial_format(raw, headers);
        let mut chosen = if response {
            *self.formats.entry(id).or_insert(initial)
        } else {
            initial
        };
        if response {
            let options = format::options(raw, headers);
            ui.horizontal(|ui| {
                ComboBox::from_id_salt(("tl-format", id))
                    .selected_text(chosen.label())
                    .width(110.)
                    .show_ui(ui, |ui| {
                        for &option in options {
                            ui.selectable_value(&mut chosen, option, option.label());
                        }
                    });
            });
            self.formats.insert(id, chosen);
        }
        let key = (id, response);
        let body = match self.bodies.get(&key) {
            Some((format, body)) if *format == chosen => body.clone(),
            _ => {
                let (text, lang) = render_with(raw, chosen, "", &OnceLock::new());
                let body = Arc::new(Body::text(text, lang));
                self.bodies.insert(key, (chosen, body.clone()));
                body
            }
        };
        if raw.len() < size {
            ui.label(
                RichText::new(format!(
                    "Showing the first {} of {}",
                    format_size(raw.len() as u64, 2),
                    format_size(size as u64, 2)
                ))
                .size(11.)
                .color(muted()),
            );
        }
        Frame::new()
            .stroke(Stroke::new(1_f32, edge()))
            .corner_radius(4)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ScrollArea::both()
                    .id_salt(("tl-body", id, response))
                    .max_height(384.)
                    .auto_shrink([false, true])
                    .show_rows(ui, ROW, body.offsets.len(), |ui, range| {
                        body.draw(ui, range, &[], 0)
                    });
            });
    }
}

fn empty(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(18.);
        ui.label(RichText::new(text).size(12.).color(muted()));
    });
}

/// A filter chip: its label and count, the active one underlined.
fn filter_chip(ui: &mut Ui, label: &str, count: usize, active: bool) -> bool {
    let color = if active { ink() } else { muted() };
    let text = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::proportional(12.), color);
    let tint = if active {
        accent()
    } else {
        muted().gamma_multiply(0.6)
    };
    let number = ui
        .painter()
        .layout_no_wrap(count.to_string(), FontId::proportional(11.), tint);
    let width = text.size().x + number.size().x + 26.;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 26.), Sense::click());
    if active || response.hovered() {
        ui.painter().rect_filled(rect, 4, lift());
    }
    let left = rect.left() + 10.;
    let y = rect.center().y;
    ui.painter()
        .galley(pos2(left, y - text.size().y / 2.), text.clone(), color);
    ui.painter().galley(
        pos2(left + text.size().x + 6., y - number.size().y / 2.),
        number,
        tint,
    );
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, label));
    response.clicked()
}

/// Bruno's Status column: coloured by class on a light tint of its colour.
fn status_color(code: Option<u16>) -> Color32 {
    match code {
        Some(200..=299) => green(),
        Some(300..=399) => crate::theme::warning(),
        Some(400..=599) => red(),
        _ => muted(),
    }
}

fn status_chip(ui: &mut Ui, entry: &Exchange) {
    let Some(code) = entry.code() else {
        ui.allocate_exact_size(vec2(40., 18.), Sense::hover());
        return;
    };
    let color = status_color(code.parse().ok());
    let galley = ui.painter().layout_no_wrap(code, bold(11.), color);
    let (rect, _) =
        ui.allocate_exact_size(vec2(galley.size().x.max(24.) + 16., 18.), Sense::hover());
    ui.painter()
        .rect_filled(rect, 3, color.gamma_multiply(0.12));
    ui.painter()
        .galley(rect.center() - galley.size() / 2., galley, color);
}

/// The entry's header row; clicking it, or Enter or Space on it, toggles it.
fn entry_row(ui: &mut Ui, entry: &Exchange, open: bool, runner: bool) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.), Sense::click());
    if response.hovered() || open {
        ui.painter().rect_filled(rect, 4, lift());
    }
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(vec2(6., 0.)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 8.;
    let icon = if open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let (chev, _) = row.allocate_exact_size(vec2(14., 14.), Sense::hover());
    icon.paint(&row, chev.center(), 14., muted());
    status_chip(&mut row, entry);
    row.label(
        RichText::new(entry.method.to_ascii_uppercase())
            .font(bold(11.))
            .color(method_color(&entry.method.to_ascii_uppercase())),
    );
    let (badge, tint) = entry.kind.badge();
    let badge_text = row.painter().layout_no_wrap(badge.into(), bold(10.), tint);
    let time = (!runner).then(|| {
        row.painter().layout_no_wrap(
            relative_time(entry.at, SystemTime::now()),
            FontId::proportional(11.),
            muted(),
        )
    });
    let trailing = badge_text.size().x + 16. + time.as_ref().map_or(0., |t| t.size().x + 10.) + 8.;
    let url_width = (row.available_width() - trailing).max(40.);
    row.add_sized(
        vec2(url_width, 18.),
        Label::new(RichText::new(&entry.url).size(12.))
            .truncate()
            .sense(Sense::hover()),
    )
    .on_hover_text(&entry.url);
    let (pill, _) = row.allocate_exact_size(badge_text.size() + vec2(16., 4.), Sense::hover());
    row.painter()
        .rect_filled(pill, 9, tint.gamma_multiply(0.14));
    row.painter()
        .galley(pill.center() - badge_text.size() / 2., badge_text, tint);
    if let Some(time) = time {
        let (at, hover) = row.allocate_exact_size(time.size(), Sense::hover());
        row.painter().galley(at.min, time, muted());
        hover.on_hover_text(iso8601(entry.at));
    }
    let label = format!("{} {}", entry.method, entry.url);
    response.widget_info(|| WidgetInfo::selected(WidgetType::CollapsingHeader, true, open, &label));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Bruno's ResponseMeta: the coloured status, "{n}ms" and the size.
fn response_meta(ui: &mut Ui, answer: &Answer) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.;
        let reason = answer
            .reason
            .clone()
            .unwrap_or_else(|| status_text(answer.status, false));
        let text = if reason.starts_with(&answer.status.to_string()) {
            reason
        } else {
            format!("{} {reason}", answer.status)
        };
        ui.label(
            RichText::new(text.trim_end())
                .font(bold(12.))
                .color(status_color(Some(answer.status))),
        );
        if let Some(elapsed) = answer.elapsed {
            ui.label(
                RichText::new(format!("{}ms", elapsed.as_millis()))
                    .size(12.)
                    .color(muted()),
            );
        }
        ui.label(
            RichText::new(format_size(answer.size as u64, 2))
                .size(12.)
                .color(muted()),
        );
    });
}

fn log_color(kind: LogKind) -> Color32 {
    match kind {
        LogKind::Request => blue(),
        LogKind::Response => green(),
        LogKind::Error => red(),
        LogKind::Tls => purple(),
        LogKind::Info => yellow(),
        LogKind::Timing => ink(),
        _ => muted(),
    }
}

/// Bruno's Network tab: the log in its colours, a rule for each hop after
/// the first and a gap where the kind of line changes.
pub(crate) fn network(ui: &mut Ui, log: &[LogLine]) {
    Frame::new().inner_margin(Margin::same(4)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.;
        for (i, line) in log.iter().enumerate() {
            if line.kind == LogKind::Separator {
                if i > 0 {
                    ui.add_space(6.);
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
                    ui.painter()
                        .hline(rect.x_range(), rect.center().y, Stroke::new(1_f32, edge()));
                    ui.add_space(6.);
                }
                continue;
            }
            ui.add(
                Label::new(
                    RichText::new(&line.message)
                        .monospace()
                        .size(12.)
                        .color(log_color(line.kind)),
                )
                .wrap()
                .selectable(true),
            );
            if log.get(i + 1).is_some_and(|next| next.kind != line.kind) {
                ui.add_space(6.);
            }
        }
    });
}

/// `Math.round` in JavaScript: halves round up.
fn js_round(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

/// Bruno's RelativeTime: `Intl.RelativeTimeFormat('en', { numeric: 'auto' })`
/// in the largest unit the difference reaches.
pub fn relative_time(at: SystemTime, now: SystemTime) -> String {
    let diff = match at.duration_since(now) {
        Ok(ahead) => ahead.as_secs_f64(),
        Err(behind) => -behind.duration().as_secs_f64(),
    };
    const UNITS: [(&str, f64); 7] = [
        ("year", 31_536_000.),
        ("month", 2_592_000.),
        ("week", 604_800.),
        ("day", 86_400.),
        ("hour", 3_600.),
        ("minute", 60.),
        ("second", 1.),
    ];
    let (unit, seconds) = UNITS
        .into_iter()
        .find(|(unit, seconds)| diff.abs() >= *seconds || *unit == "second")
        .unwrap_or(("second", 1.));
    let n = js_round(diff / seconds);
    if unit == "second" && n == 0 {
        return "now".into();
    }
    if n.abs() == 1 && !matches!(unit, "second" | "minute" | "hour") {
        return match (unit, n < 0) {
            ("day", true) => "yesterday".into(),
            ("day", false) => "tomorrow".into(),
            (unit, true) => format!("last {unit}"),
            (unit, false) => format!("next {unit}"),
        };
    }
    let plural = if n.abs() == 1 { "" } else { "s" };
    if n < 0 {
        format!("{} {unit}{plural} ago", -n)
    } else {
        format!("in {n} {unit}{plural}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exchange(kind: Kind, secs: u64) -> Exchange {
        Exchange {
            id: next_id(),
            at: SystemTime::UNIX_EPOCH + Duration::from_secs(secs),
            kind,
            method: "get".into(),
            url: "http://example.org/a".into(),
            headers: vec![("accept".into(), "*/*".into())],
            body: Arc::from(&b"{\"a\":1}"[..]),
            response: Some(Answer {
                status: 404,
                reason: None,
                headers: vec![("content-type".into(), "application/json".into())],
                body: Arc::from(&b"{\"b\":2}"[..]),
                size: 7,
                elapsed: Some(Duration::from_millis(12)),
            }),
            error: None,
            network: vec![
                LogLine {
                    kind: LogKind::Separator,
                    message: String::new(),
                },
                LogLine {
                    kind: LogKind::Request,
                    message: "GET http://example.org/a".into(),
                },
            ],
        }
    }

    #[test]
    fn relative_times_read_like_intl() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000_000);
        let ago = |secs: u64| relative_time(now - Duration::from_secs(secs), now);
        assert_eq!(relative_time(now, now), "now");
        assert_eq!(ago(1), "1 second ago");
        assert_eq!(ago(45), "45 seconds ago");
        assert_eq!(ago(60), "1 minute ago");
        // Math.round(-2.5) is -2.
        assert_eq!(ago(150), "2 minutes ago");
        assert_eq!(ago(3_600), "1 hour ago");
        assert_eq!(ago(86_400), "yesterday");
        assert_eq!(ago(3 * 86_400), "3 days ago");
        assert_eq!(ago(604_800), "last week");
        assert_eq!(ago(2_592_000), "last month");
        assert_eq!(ago(31_536_000 * 2), "2 years ago");
    }

    #[test]
    fn entries_sort_newest_first_and_count_by_kind() {
        let mut timeline = Timeline::default();
        timeline.push(&[exchange(Kind::OAuth, 5), exchange(Kind::Main, 6)]);
        timeline.push(&[exchange(Kind::Main, 9)]);
        let order: Vec<_> = timeline.sorted().iter().map(|e| e.at).collect();
        assert!(order.windows(2).all(|w| w[0] >= w[1]));
        assert_eq!(timeline.counts(), [3, 2, 0, 0, 1]);
        assert!(Filter::OAuth.shows(Kind::OAuth) && !Filter::OAuth.shows(Kind::Main));
        timeline.clear();
        assert!(timeline.is_empty());
    }

    #[test]
    fn the_timeline_keeps_the_newest_sends() {
        let mut timeline = Timeline::default();
        for i in 0..(ENTRIES as u64 + 5) {
            timeline.push(&[exchange(Kind::Main, i)]);
        }
        assert_eq!(timeline.entries.len(), ENTRIES);
        assert!(timeline
            .entries
            .iter()
            .all(|e| e.at >= SystemTime::UNIX_EPOCH + Duration::from_secs(5)));
    }

    #[test]
    fn every_entry_part_draws() {
        let ctx = Context::default();
        crate::theme::install(&ctx);
        let mut timeline = Timeline::default();
        let mut failed = exchange(Kind::Main, 2);
        failed.response = None;
        failed.error = Some("Cannot connect to proxy or host".into());
        let first = exchange(Kind::Main, 3);
        let oauth = exchange(Kind::OAuth, 1);
        let ids = [first.id, failed.id, oauth.id];
        timeline.push(&[first, failed, oauth]);
        for id in ids {
            timeline.expanded.insert(id);
        }
        for detail in [Detail::Request, Detail::Response, Detail::Network] {
            for id in ids {
                timeline.details.insert(id, detail);
            }
            for runner in [false, true] {
                let _ = ctx.run(RawInput::default(), |ctx| {
                    CentralPanel::default().show(ctx, |ui| timeline.show(ui, runner));
                });
            }
        }
        assert!(timeline.bodies.contains_key(&(ids[0], true)));
        assert_eq!(timeline.formats.get(&ids[0]), Some(&Format::Json));
    }

    #[test]
    fn failures_map_to_node_error_codes() {
        let cases = [
            ("Send request: request cancelled", Some("REQUEST_CANCELLED")),
            ("request timed out", Some("ECONNABORTED")),
            (
                "error sending request: client error (Connect): tcp connect error: Connection refused (os error 111)",
                Some("ECONNREFUSED"),
            ),
            (
                "client error (Connect): dns error: failed to lookup address information: Name or service not known",
                Some("ENOTFOUND"),
            ),
            ("tcp connect error: Connection timed out (os error 110)", Some("ETIMEDOUT")),
            (
                "error sending request: client error (Connect): tcp connect error: No connection could be made because the target machine actively refused it. (os error 10061)",
                Some("ECONNREFUSED"),
            ),
            (
                "tcp connect error: Une connexion existante a dû être fermée par l’hôte distant. (os error 10054)",
                Some("ECONNRESET"),
            ),
            ("connection reset by peer", Some("ECONNRESET")),
            ("invalid peer certificate: NotValidForName", Some("ERR_TLS_CERT_ALTNAME_INVALID")),
            ("Cannot connect to proxy or host", None),
            ("invalid HTTP method", None),
        ];
        for (error, code) in cases {
            assert_eq!(failure_code(error), code, "{error}");
        }
    }

    #[test]
    fn older_bodies_beyond_the_cap_are_dropped() {
        let big = |secs: u64| {
            let mut e = exchange(Kind::Main, secs);
            e.body = Arc::from(vec![b'a'; KEPT_BYTES / 2].as_slice());
            e
        };
        let mut timeline = Timeline::default();
        let (old, middle, new) = (big(1), big(2), big(3));
        let ids = [old.id, middle.id, new.id];
        timeline.push(&[old, middle, new]);
        // The two newest fit (with their small response bodies just over).
        let kept: Vec<bool> = ids
            .iter()
            .map(|id| {
                let entry = timeline.entries.iter().find(|e| e.id == *id).unwrap();
                !entry.body.is_empty()
            })
            .collect();
        assert_eq!(kept, [false, false, true]);
        assert!(timeline.trimmed.contains(&ids[0]));
        let old = timeline.entries.iter().find(|e| e.id == ids[0]).unwrap();
        assert_eq!(old.network.len(), 2, "metadata stays");
        assert_eq!(old.response.as_ref().map(|r| r.size), Some(7));
        let ctx = Context::default();
        crate::theme::install(&ctx);
        timeline.expanded.insert(ids[0]);
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| timeline.show(ui, false));
        });
    }

    #[test]
    fn the_recorder_builds_entries_and_script_errors() {
        let recorder = Recorder::default();
        recorder.set_unresolved(vec!["token".into()]);
        recorder.oauth(Exchange::oauth(
            "POST",
            "https://auth.example/token",
            vec![],
            b"grant_type=client_credentials",
            Some(Answer::new(200, vec![], b"{}")),
            None,
        ));
        // A send that never reached the network leaves no main entry.
        let outcome = recorder.finish(Err("Pre-request script: boom"), Some("boom"));
        assert_eq!(outcome.exchanges.len(), 1);
        assert_eq!(outcome.exchanges[0].kind, Kind::OAuth);
        assert_eq!(outcome.unresolved, ["token"]);
        assert_eq!(outcome.errors[0].title, "Pre-Request Script Error");
        assert_eq!(outcome.errors[0].preview(), "boom");
        // The side record is taken once.
        assert!(recorder.finish(Err("x"), None).unresolved.is_empty());
    }
}

#[cfg(test)]
#[path = "timeline_qa_tests.rs"]
mod qa_tests;
