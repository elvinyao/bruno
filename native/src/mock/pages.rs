//! B17: the mock server dashboard (MockServerDashboard: name, source,
//! server bar, Responses, Routes and Request Log) and the mock response
//! page (MockResponse: top bar, URL and Try, Rules and Demo Request, the
//! response and its Try Result).
use super::file::{Condition, HttpRoute, Pair, Route};
use super::routes;
use super::server::{self, LogEntry, Status};
use super::store::{SourceType, DEFAULT_PORT};
use super::ui::{
    delay_input, description_error, response_name_error, server_name_error, Dialog, Host, Mocks,
};
use crate::theme::*;
use crate::toast::Kind;
use eframe::egui::{self, *};
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DashTab {
    #[default]
    Responses,
    Routes,
    Log,
}

pub struct Dashboard {
    pub uid: String,
    pub tab: DashTab,
    pub search: String,
    pub route_search: String,
    pub method: Option<String>,
    /// Matched (`true`) or unmatched requests only.
    pub matched: Option<bool>,
    pub status: Option<&'static str>,
    pub selected_log: Option<String>,
    pub collapsed_log: Option<String>,
    pub name_draft: Option<String>,
    pub delay_draft: Option<String>,
    port_check: Option<(Instant, u32, Option<String>)>,
    /// A connect probe of the configured port, off the UI thread: the
    /// port and whether it was free.
    port_probe: Option<(u32, std::sync::Arc<std::sync::Mutex<Option<bool>>>)>,
    /// The Request Log as last copied, with its version.
    log_copy: (u64, std::rc::Rc<Vec<server::LogEntry>>),
}

impl Dashboard {
    /// Why the configured port cannot be used, as last checked.
    pub fn port_error(&self) -> Option<&str> {
        self.port_check.as_ref().and_then(|(_, _, e)| e.as_deref())
    }

    pub fn new(uid: &str) -> Self {
        Self {
            uid: uid.into(),
            tab: DashTab::default(),
            search: String::new(),
            route_search: String::new(),
            method: None,
            matched: None,
            status: None,
            selected_log: None,
            collapsed_log: None,
            name_draft: None,
            delay_draft: None,
            port_check: None,
            port_probe: None,
            log_copy: (0, Default::default()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RequestTab {
    #[default]
    Rules,
    Demo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ResponseTab {
    #[default]
    Response,
    Headers,
    TryResult,
}

pub struct ResponsePage {
    pub server: String,
    pub uid: String,
    pub saved: HttpRoute,
    pub draft: HttpRoute,
    pub editing: bool,
    pub request_tab: RequestTab,
    pub response_tab: ResponseTab,
    pub trying: bool,
    /// The response is no longer in the file.
    pub missing: bool,
    headers_bulk: Option<crate::editor::bulk::Bulk>,
}

impl ResponsePage {
    pub fn new(server: &str, route: HttpRoute) -> Self {
        Self {
            server: server.into(),
            uid: route.uid.clone(),
            saved: route.clone(),
            draft: route,
            editing: false,
            request_tab: RequestTab::default(),
            response_tab: ResponseTab::default(),
            trying: false,
            missing: false,
            headers_bulk: None,
        }
    }

    pub fn dirty(&self) -> bool {
        !self.missing && self.draft != self.saved
    }

    pub fn cancel(&mut self) {
        self.draft = self.saved.clone();
        self.editing = false;
        self.headers_bulk = None;
    }
}

pub enum Page {
    Dashboard(Box<Dashboard>),
    Response(Box<ResponsePage>),
}

impl Page {
    pub fn server(&self) -> &str {
        match self {
            Page::Dashboard(d) => &d.uid,
            Page::Response(p) => &p.server,
        }
    }

    /// The files changed: the response page follows its stored response.
    pub fn follow(&mut self, responses: &HashMap<String, Vec<Route>>) {
        let Page::Response(page) = self else {
            return;
        };
        let stored = responses
            .get(&page.server)
            .and_then(|routes| routes.iter().find(|r| r.uid() == page.uid))
            .and_then(Route::http);
        match stored {
            Some(route) => {
                page.missing = false;
                if *route != page.saved {
                    let clean = page.draft == page.saved;
                    page.saved = route.clone();
                    if clean {
                        page.draft = route.clone();
                    }
                }
            }
            None => page.missing = true,
        }
    }
}

/// Bruno's FilterDropdown: `label` and the choice, a menu of options.
fn filter<T: Clone + PartialEq>(
    ui: &mut Ui,
    id: &str,
    label: &str,
    all: &str,
    options: &[(T, String)],
    value: &mut Option<T>,
) {
    let shown = value
        .as_ref()
        .and_then(|v| options.iter().find(|(o, _)| o == v))
        .map_or_else(|| all.to_owned(), |(_, l)| l.clone());
    ui.label(RichText::new(label).size(12.).color(muted()));
    ComboBox::from_id_salt(id)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            if ui.selectable_label(value.is_none(), all).clicked() {
                *value = None;
            }
            for (option, text) in options {
                if ui
                    .selectable_label(value.as_ref() == Some(option), text)
                    .clicked()
                {
                    *value = Some(option.clone());
                }
            }
        });
}

fn search_box(ui: &mut Ui, text: &mut String, hint: &str, width: f32) {
    ui.add(
        TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(width),
    );
}

fn method_badge(ui: &mut Ui, method: &str) {
    ui.label(
        RichText::new(method)
            .font(bold(11.))
            .color(method_color(method)),
    );
}

/// `getStatusBucket`.
pub fn status_bucket(code: i64) -> Option<&'static str> {
    match code {
        200..=299 => Some("2xx"),
        300..=399 => Some("3xx"),
        400..=499 => Some("4xx"),
        500..=599 => Some("5xx"),
        _ => None,
    }
}

/// The Request Log's time: `HH:MM:SS.mmm` local time.
pub fn log_time(at: std::time::SystemTime) -> String {
    let c = bruno_http::clock::local(at);
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        c.hour, c.minute, c.second, c.millis
    )
}

/// `formatConditionValue`.
pub fn condition_value(value: &super::rules::Js) -> String {
    match value {
        None | Some(serde_json::Value::Null) => "(missing)".into(),
        Some(serde_json::Value::String(s)) => format!("\"{s}\""),
        Some(v) => super::rules::text(&Some(v.clone())),
    }
}

/// `formatCondition`.
pub fn condition_text(c: &super::rules::ConditionResult) -> String {
    let Some(target) = &c.target else {
        return "No rules (fallback)".into();
    };
    let key = if c.key.is_empty() {
        String::new()
    } else {
        format!(" {}", c.key)
    };
    format!(
        "{target}{key} {} {}",
        c.operator,
        condition_value(&Some(serde_json::Value::String(c.expected.clone())))
    )
}

/// The log rows the filters keep, newest first.
pub fn shown_log(log: &[LogEntry], matched: Option<bool>, status: Option<&str>) -> Vec<LogEntry> {
    log.iter()
        .filter(|e| matched.is_none_or(|m| e.matched == m))
        .filter(|e| status.is_none_or(|s| status_bucket(e.status) == Some(s)))
        .rev()
        .cloned()
        .collect()
}

/// Which log row shows its trace: the selected one while it is in view,
/// else the newest one with a trace unless it was folded.
pub fn expanded_log(
    rows: &[LogEntry],
    selected: &Option<String>,
    collapsed: &Option<String>,
) -> Option<String> {
    let auto = rows
        .first()
        .filter(|e| e.trace.is_some())
        .map(|e| e.uid.clone());
    match selected {
        Some(uid) if rows.iter().any(|e| &e.uid == uid) => Some(uid.clone()),
        _ if collapsed.is_some() && *collapsed == auto => None,
        _ => auto,
    }
}

const RULES_DOCS: &str = "https://docs.usebruno.com/mock-servers/run-mock-server#rules";

/// Mock rule operators: Bruno's AssertionOperator list and `isNotNull`.
pub const RULE_OPERATORS: [&str; 29] = [
    "eq",
    "neq",
    "gt",
    "gte",
    "lt",
    "lte",
    "in",
    "notIn",
    "contains",
    "notContains",
    "length",
    "matches",
    "notMatches",
    "startsWith",
    "endsWith",
    "between",
    "isEmpty",
    "isNotEmpty",
    "isNull",
    "isUndefined",
    "isDefined",
    "isTruthy",
    "isFalsy",
    "isJson",
    "isNumber",
    "isString",
    "isBoolean",
    "isArray",
    "isNotNull",
];

/// `toAssertionOperator`: stored aliases shown as the menu's operator.
pub fn shown_operator(value: &str) -> &str {
    match value {
        "" | "equals" => "eq",
        "not_equals" | "notEquals" => "neq",
        "regex" => "matches",
        other => other,
    }
}

fn operator_label(op: &str) -> &str {
    match op {
        "eq" => "equals",
        "neq" => "notEquals",
        other => other,
    }
}

/// Operators without a value.
pub fn ignores_value(op: &str) -> bool {
    matches!(
        op,
        "isEmpty"
            | "isNotEmpty"
            | "isNull"
            | "isUndefined"
            | "isDefined"
            | "isTruthy"
            | "isFalsy"
            | "isJson"
            | "isNumber"
            | "isString"
            | "isBoolean"
            | "isArray"
            | "isNotNull"
    )
}

fn to_field(p: &Pair) -> bruno_files::Field {
    bruno_files::Field {
        name: p.name.clone(),
        value: p.value.clone(),
        enabled: p.enabled,
        description: p.description.clone(),
        data_type: String::new(),
    }
}

fn to_pair(f: &bruno_files::Field) -> Pair {
    Pair {
        name: f.name.clone(),
        value: f.value.clone(),
        enabled: f.enabled,
        description: f.description.clone(),
        kind: None,
    }
}

impl Mocks {
    /// The open page, in the main area.
    pub fn page_ui(&mut self, ui: &mut Ui, host: &Host<'_>) {
        match &self.page {
            Some(Page::Dashboard(_)) => self.dashboard(ui, host),
            Some(Page::Response(_)) => self.response_page(ui, host),
            None => {}
        }
    }

    fn dashboard(&mut self, ui: &mut Ui, host: &Host<'_>) {
        let Some(Page::Dashboard(mut dash)) = self.page.take() else {
            return;
        };
        let Some(instance) = self.instance(&dash.uid).cloned() else {
            return;
        };
        let uid = instance.uid.clone();
        let status = self.status(&uid);
        let running = self.servers.get(&uid).map(|r| (r.port, r.base_url.clone()));
        // Header: name, source and the settings icon.
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 40.).max(200.));
                let mut name = dash
                    .name_draft
                    .clone()
                    .unwrap_or_else(|| instance.name.clone());
                let edit = ui.add(
                    TextEdit::singleline(&mut name)
                        .font(bold(16.))
                        .frame(false)
                        .hint_text("Mock server name")
                        .desired_width(f32::INFINITY),
                );
                if edit.changed() {
                    dash.name_draft = Some(name.clone());
                }
                if edit.lost_focus() {
                    self.rename_from_dashboard(host, &instance, &mut dash);
                }
                let (label, path) = match instance.source_type {
                    SourceType::Manual => ("Standalone".to_owned(), None),
                    SourceType::Spec => (
                        instance
                            .spec_path
                            .as_deref()
                            .and_then(|p| p.rsplit(['/', '\\']).next())
                            .unwrap_or("API Spec")
                            .to_owned(),
                        instance.spec_path.clone(),
                    ),
                    SourceType::Collection => (
                        self.linked_collection(host, &uid)
                            .map_or_else(|| "Collection".to_owned(), |c| c.name),
                        instance.collection_path.clone(),
                    ),
                };
                ui.label(
                    RichText::new(format!("Source: {label}"))
                        .size(12.)
                        .color(muted()),
                );
                if let Some(path) = path {
                    ui.add(
                        Label::new(
                            RichText::new(format!("Path: {path}"))
                                .size(12.)
                                .color(muted()),
                        )
                        .truncate(),
                    );
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if Icon::Settings.button(ui, "Mock server settings").clicked() {
                    self.open_settings(&uid);
                }
            });
        });
        ui.add_space(8.);
        // The server bar.
        let configured_port = instance.port;
        let check_due = dash.port_check.as_ref().is_none_or(|(at, port, _)| {
            *port != configured_port || at.elapsed() > Duration::from_secs(5)
        });
        if check_due {
            let mut probe = false;
            let error = server::port_range_error(&configured_port.to_string())
                .map(str::to_owned)
                .or_else(|| {
                    match self.servers.check_port_known(
                        configured_port,
                        Some(&uid),
                        &self.configured_ports(Some(&uid)),
                    ) {
                        Ok(needs_probe) => {
                            probe = needs_probe;
                            None
                        }
                        Err(p) => Some(server::port_message(p, configured_port)),
                    }
                });
            // Whether something else listens there is asked off the UI
            // thread; the last answer stands until the new one comes.
            if probe && dash.port_probe.is_none() {
                let slot: std::sync::Arc<std::sync::Mutex<Option<bool>>> = Default::default();
                let out = slot.clone();
                let port = configured_port as u16;
                let notify = self.notify.clone();
                let spawned = std::thread::Builder::new()
                    .name("mock-port-probe".into())
                    .spawn(move || {
                        *out.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(server::port_free(port));
                        if let Some(notify) = notify {
                            notify();
                        }
                    });
                if spawned.is_ok() {
                    dash.port_probe = Some((configured_port, slot));
                }
            }
            let kept = dash
                .port_check
                .as_ref()
                .filter(|(_, port, _)| probe && *port == configured_port)
                .and_then(|(_, _, e)| e.clone());
            dash.port_check = Some((Instant::now(), configured_port, error.or(kept)));
        }
        let answered = dash.port_probe.as_ref().and_then(|(port, slot)| {
            Some((*port, (*slot.lock().unwrap_or_else(|e| e.into_inner()))?))
        });
        if let Some((port, free)) = answered {
            dash.port_probe = None;
            if let Some(check) = dash.port_check.as_mut().filter(|c| c.1 == port) {
                check.2 = (!free).then(|| server::port_message(server::PortProblem::System, port));
            }
        }
        let port_error = dash.port_error().map(str::to_owned);
        let routes = self.routes_of(&uid).to_vec();
        let route_count = routes::route_table(&routes).len();
        let error = self.errors.get(&uid).cloned();
        Frame::new()
            .stroke(Stroke::new(1_f32, edge()))
            .corner_radius(6)
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let (label, color) = match (&status, &running, &error) {
                        (Status::Running, Some((port, _)), _) => (format!("Running on port {port}"), green()),
                        (Status::Stopping, _, _) => ("Stopping...".into(), warning()),
                        (_, _, Some(_)) => ("Error".into(), red()),
                        _ => ("Stopped".into(), muted()),
                    };
                    let (dot, _) = ui.allocate_exact_size(vec2(10., 10.), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4., color);
                    ui.label(RichText::new(label).strong());
                    if let Some((_, base)) = &running {
                        let copy = ui
                            .add(Button::new(RichText::new(base).monospace().size(12.)))
                            .on_hover_text("Copy mock server URL");
                        if copy.clicked() {
                            self.copy(ui.ctx(), base.clone());
                        }
                        ui.label(RichText::new(format!("{route_count} routes")).size(12.).color(muted()));
                        ui.label(RichText::new(format!("{} responses", routes.len())).size(12.).color(muted()));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if running.is_none() && status != Status::Stopping {
                            let start = ui.add_enabled(
                                port_error.is_none(),
                                Button::new(RichText::new("Start Server").color(on_accent()))
                                    .fill(accent())
                                    .stroke(Stroke::NONE),
                            );
                            if start.clicked() {
                                self.start(host, &uid);
                            }
                        } else {
                            if status != Status::Stopping
                                && Icon::Refresh.button(ui, "Refresh routes").clicked()
                            {
                                self.refresh(host, &uid);
                            }
                            let label = if status == Status::Stopping {
                                "Stopping..."
                            } else {
                                "Stop Server"
                            };
                            if ui
                                .add_enabled(
                                    status != Status::Stopping,
                                    Button::new(RichText::new(label).color(red())),
                                )
                                .clicked()
                            {
                                self.stop(&uid);
                            }
                        }
                        let active_delay = self.servers.delay(&uid).unwrap_or(instance.global_delay);
                        let mut delay = dash.delay_draft.clone().unwrap_or_else(|| active_delay.to_string());
                        let field = ui.add_enabled(
                            running.is_none() && status != Status::Stopping,
                            TextEdit::singleline(&mut delay).desired_width(60.),
                        );
                        if field.changed() {
                            dash.delay_draft = Some(delay_input(&delay));
                        }
                        if field.lost_focus() {
                            let value: u64 = dash.delay_draft.take().and_then(|d| d.parse().ok()).unwrap_or(0);
                            if value != active_delay {
                                let mut input = instance.input();
                                input.global_delay = value;
                                if let Err(e) = self.save_instance(host, &input) {
                                    self.toasts.push((Kind::Error, e.to_string()));
                                }
                            }
                        }
                        ui.label(RichText::new("Delay (ms)").size(12.));
                    });
                });
                if let Some((port, _)) = &running {
                    if u32::from(*port) != configured_port && !self.servers.ephemeral {
                        ui.label(
                            RichText::new(format!(
                                "Configured port {configured_port} differs from the running port {port}."
                            ))
                            .size(12.)
                            .color(warning()),
                        );
                    }
                }
                if let Some(error) = &error {
                    ui.colored_label(red(), error);
                }
            });
        ui.add_space(8.);
        // The log is copied only when it changed.
        let version = self.servers.log_version(&uid);
        if dash.log_copy.0 != version {
            dash.log_copy = (version, std::rc::Rc::new(self.servers.log(&uid)));
        }
        let log = dash.log_copy.1.clone();
        let header = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.;
            for (tab, title, mark) in [
                (DashTab::Responses, "Responses", Mark::None),
                (
                    DashTab::Routes,
                    "Routes",
                    if route_count > 0 {
                        Mark::Count(route_count)
                    } else {
                        Mark::None
                    },
                ),
                (
                    DashTab::Log,
                    "Request Log",
                    if log.is_empty() {
                        Mark::None
                    } else {
                        Mark::Count(log.len())
                    },
                ),
            ] {
                if tab_marked(ui, title, dash.tab == tab, mark).clicked() {
                    dash.tab = tab;
                }
            }
        });
        rule(ui, header.response.rect);
        ui.add_space(10.);
        ScrollArea::vertical()
            .id_salt("mock-dashboard")
            .auto_shrink([false, false])
            .show(ui, |ui| match dash.tab {
                DashTab::Responses => self.responses_list(ui, host, &instance, &routes, &mut dash),
                DashTab::Routes => self.routes_tab(
                    ui,
                    &routes,
                    &log,
                    running.as_ref().map(|(_, b)| b.clone()),
                    &mut dash,
                ),
                DashTab::Log => self.log_tab(ui, &uid, &log, &mut dash),
            });
        if self.page.is_none() {
            self.page = Some(Page::Dashboard(dash));
        }
    }

    fn rename_from_dashboard(
        &mut self,
        host: &Host<'_>,
        instance: &super::store::Instance,
        dash: &mut Dashboard,
    ) {
        let Some(name) = dash.name_draft.take() else {
            return;
        };
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed == instance.name {
            return;
        }
        if let Some(error) = server_name_error(trimmed) {
            self.toasts.push((Kind::Error, error));
            return;
        }
        let n = trimmed.to_lowercase();
        if self
            .instances
            .iter()
            .any(|i| i.uid != instance.uid && i.name.trim().to_lowercase() == n)
        {
            self.toasts.push((
                Kind::Error,
                "A mock server with this name already exists".into(),
            ));
            return;
        }
        let mut input = instance.input();
        input.name = trimmed.into();
        if self.save_instance(host, &input).is_err() {
            self.toasts
                .push((Kind::Error, "Failed to save mock server name".into()));
        }
    }

    fn responses_list(
        &mut self,
        ui: &mut Ui,
        host: &Host<'_>,
        instance: &super::store::Instance,
        routes: &[Route],
        dash: &mut Dashboard,
    ) {
        let uid = instance.uid.clone();
        ui.horizontal(|ui| {
            if primary(ui, "New Mock Response").clicked() {
                self.open_create_response(host, &uid);
            }
            match instance.source_type {
                SourceType::Collection => {
                    let linked = self.linked_collection(host, &uid).is_some();
                    if ui
                        .add_enabled(
                            linked,
                            Button::new("Sync with Examples").min_size(vec2(0., 30.)),
                        )
                        .clicked()
                    {
                        // Read the examples afresh while the dialog asks.
                        if let Some(c) = self.linked_collection(host, &uid) {
                            self.rescan(&c.root);
                        }
                        self.dialog = Some(Dialog::SyncExamples {
                            server: uid.clone(),
                        });
                    }
                }
                SourceType::Spec => {
                    let linked = self.linked_spec(host, &uid).is_some();
                    if ui
                        .add_enabled(
                            linked,
                            Button::new("Sync with Spec").min_size(vec2(0., 30.)),
                        )
                        .clicked()
                    {
                        self.dialog = Some(Dialog::SyncSpec {
                            server: uid.clone(),
                            syncing: false,
                        });
                    }
                }
                SourceType::Manual => {}
            }
            if !routes.is_empty() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    search_box(
                        ui,
                        &mut dash.search,
                        "Search by name, method, or endpoint",
                        260.,
                    );
                });
            }
        });
        ui.add_space(8.);
        let query = dash.search.trim().to_lowercase();
        let shown: Vec<&Route> = routes
            .iter()
            .filter(|r| {
                if query.is_empty() {
                    return true;
                }
                let name = r.name().to_lowercase();
                let (method, url) = r.http().map_or(("get".to_owned(), String::new()), |h| {
                    (
                        if h.request.method.is_empty() {
                            "get".into()
                        } else {
                            h.request.method.to_lowercase()
                        },
                        h.request.url.to_lowercase(),
                    )
                });
                name.contains(&query) || method.contains(&query) || url.contains(&query)
            })
            .collect();
        if shown.is_empty() {
            let (title, text) = if routes.is_empty() {
                (
                    "No mock responses yet",
                    if instance.source_type == SourceType::Spec {
                        "Sync them from your API spec, or create one manually and add rules to match requests."
                    } else {
                        "Create one to define the routes and responses this mock server serves."
                    },
                )
            } else {
                (
                    "No matching mock responses",
                    "No mock response matches your search.",
                )
            };
            ui.add_space(20.);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(title).strong());
                ui.label(RichText::new(text).size(12.).color(muted()));
            });
            return;
        }
        for route in shown {
            let frame = Frame::new()
                .stroke(Stroke::new(1_f32, edge()))
                .corner_radius(6)
                .inner_margin(Margin::symmetric(10, 6));
            let mut open = false;
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 60.).max(120.));
                        match route {
                            Route::Http(h) => {
                                let name = ui.add(
                                    Label::new(RichText::new(&h.name).strong())
                                        .sense(Sense::click()),
                                );
                                let method = if h.request.method.is_empty() {
                                    "GET".into()
                                } else {
                                    h.request.method.to_uppercase()
                                };
                                let endpoint = ui.add(
                                    Label::new(
                                        RichText::new(format!("{method} {}", h.request.url))
                                            .monospace()
                                            .size(12.)
                                            .color(muted()),
                                    )
                                    .sense(Sense::click()),
                                );
                                let rules = if h.rules.conditions.is_empty() {
                                    "No rules (default match)".to_owned()
                                } else {
                                    format!(
                                        "{} rule(s), {}",
                                        h.rules.conditions.len(),
                                        h.rules.operator()
                                    )
                                };
                                let summary = ui.add(
                                    Label::new(RichText::new(rules).size(11.).color(muted()))
                                        .sense(Sense::click()),
                                );
                                open = name.clicked() || endpoint.clicked() || summary.clicked();
                            }
                            Route::Unsupported { name, .. } => {
                                ui.label(RichText::new(name).strong());
                                ui.label(
                                    RichText::new(route.unsupported_label().unwrap_or_default())
                                        .size(12.)
                                        .color(muted()),
                                );
                                ui.label(
                                    RichText::new("Kept in the file, not served")
                                        .size(11.)
                                        .color(muted()),
                                );
                            }
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if Icon::Trash.button(ui, "Delete mock response").clicked() {
                            self.open_delete_response(&uid, route.uid());
                        }
                        if let Route::Http(h) = route {
                            let copy = ui
                                .add(Button::new("⧉").frame(false))
                                .on_hover_text("Copy mock URL");
                            if copy.clicked() {
                                self.copy_response_url(ui.ctx(), &uid, h);
                            }
                        }
                    });
                });
            });
            if open {
                self.open_response(&uid, route.uid());
            }
            ui.add_space(4.);
        }
    }

    fn routes_tab(
        &mut self,
        ui: &mut Ui,
        routes: &[Route],
        log: &[LogEntry],
        base: Option<String>,
        dash: &mut Dashboard,
    ) {
        let table = routes::route_table(routes);
        if table.is_empty() {
            ui.label(
                RichText::new("No routes registered yet. Create mock responses to define routes for this server.")
                    .size(12.)
                    .color(muted()),
            );
            return;
        }
        let mut methods: Vec<String> = table.iter().map(|r| r.method.clone()).collect();
        methods.sort();
        methods.dedup();
        ui.horizontal(|ui| {
            search_box(
                ui,
                &mut dash.route_search,
                "Search routes",
                (ui.available_width() - 220.).max(160.),
            );
            let options: Vec<(String, String)> =
                methods.iter().map(|m| (m.clone(), m.clone())).collect();
            filter(
                ui,
                "mock-route-method",
                "Method",
                "All Methods",
                &options,
                &mut dash.method,
            );
        });
        ui.add_space(8.);
        let hits = routes::hit_counts(log);
        let search = dash.route_search.to_lowercase();
        let rows: Vec<&routes::RouteRow> = table
            .iter()
            .filter(|r| dash.method.as_ref().is_none_or(|m| *m == r.method))
            .filter(|r| search.is_empty() || r.path.to_lowercase().contains(&search))
            .collect();
        egui::Grid::new("mock-routes")
            .num_columns(6)
            .striped(true)
            .spacing([16., 6.])
            .show(ui, |ui| {
                for heading in ["Method", "Path", "Responses", "Default", "Source", "Hits"] {
                    ui.label(RichText::new(heading).font(bold(11.)));
                }
                ui.end_row();
                for row in &rows {
                    method_badge(ui, &row.method);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&row.path).monospace().size(12.));
                        if let Some(base) = &base {
                            if ui
                                .add(Button::new("⧉").frame(false))
                                .on_hover_text("Copy route URL")
                                .clicked()
                            {
                                let path = if row.path.starts_with('/') {
                                    row.path.clone()
                                } else {
                                    format!("/{}", row.path)
                                };
                                self.copy(ui.ctx(), format!("{base}{path}"));
                            }
                        }
                    });
                    ui.label(row.response_count.to_string());
                    ui.label(row.default_response.as_deref().unwrap_or("-"));
                    ui.label(RichText::new(&row.source).color(muted()));
                    ui.label(
                        hits.get(&format!("{} {}", row.method, row.path))
                            .copied()
                            .unwrap_or(0)
                            .to_string(),
                    );
                    ui.end_row();
                }
            });
        if rows.is_empty() {
            ui.add_space(8.);
            ui.label(
                RichText::new("No routes match your filter.")
                    .size(12.)
                    .color(muted()),
            );
        }
    }

    fn log_tab(&mut self, ui: &mut Ui, uid: &str, log: &[LogEntry], dash: &mut Dashboard) {
        if log.is_empty() {
            ui.label(
                RichText::new(
                    "No requests logged yet. Send requests to the mock server to see them here.",
                )
                .size(12.)
                .color(muted()),
            );
            return;
        }
        ui.horizontal(|ui| {
            filter(
                ui,
                "mock-log-match",
                "Match",
                "All Requests",
                &[(true, "Matched".into()), (false, "Unmatched".into())],
                &mut dash.matched,
            );
            filter(
                ui,
                "mock-log-status",
                "Status",
                "All Status",
                &[
                    ("2xx", "2xx Success".into()),
                    ("3xx", "3xx Redirect".into()),
                    ("4xx", "4xx Client Error".into()),
                    ("5xx", "5xx Server Error".into()),
                ],
                &mut dash.status,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Clear").clicked() {
                    self.servers.clear_log(uid);
                    dash.selected_log = None;
                    dash.collapsed_log = None;
                }
                ui.label(
                    RichText::new(format!("{} requests", log.len()))
                        .size(12.)
                        .color(muted()),
                );
            });
        });
        ui.add_space(8.);
        let rows = shown_log(log, dash.matched, dash.status);
        let expanded = expanded_log(&rows, &dash.selected_log, &dash.collapsed_log);
        let widths = [90., 60., 0., 150., 50., 50., 60.];
        let header = [
            "Time",
            "Method",
            "Path",
            "Mock Response",
            "Status",
            "Delay",
            "Duration",
        ];
        let path_width = (ui.available_width() - widths.iter().sum::<f32>() - 7. * 8.).max(120.);
        let cell = |ui: &mut Ui, i: usize, text: RichText| {
            let w = if i == 2 { path_width } else { widths[i] };
            ui.add_sized([w, 20.], Label::new(text).truncate());
        };
        ui.horizontal(|ui| {
            for (i, h) in header.iter().enumerate() {
                cell(ui, i, RichText::new(*h).font(bold(11.)));
            }
        });
        for entry in &rows {
            let line = ui.horizontal(|ui| {
                cell(ui, 0, RichText::new(log_time(entry.timestamp)).size(12.));
                cell(
                    ui,
                    1,
                    RichText::new(&entry.method)
                        .font(bold(11.))
                        .color(method_color(&entry.method)),
                );
                cell(ui, 2, RichText::new(&entry.path).monospace().size(12.));
                let name = entry.matched_name.clone().or_else(|| {
                    entry
                        .trace
                        .as_ref()
                        .and_then(|t| t.selected_response_name.clone())
                });
                if entry.matched {
                    cell(
                        ui,
                        3,
                        RichText::new(name.unwrap_or_else(|| "-".into())).size(12.),
                    );
                } else {
                    cell(ui, 3, RichText::new("No Match").size(12.).color(red()));
                }
                let color = if !entry.matched {
                    red()
                } else {
                    match status_bucket(entry.status) {
                        Some("2xx") => green(),
                        Some("3xx") => warning(),
                        Some(_) => red(),
                        None => ink(),
                    }
                };
                cell(
                    ui,
                    4,
                    RichText::new(entry.status.to_string())
                        .size(12.)
                        .color(color),
                );
                let delay = if entry.delay > 0 {
                    format!("{}ms", entry.delay)
                } else {
                    "-".into()
                };
                cell(ui, 5, RichText::new(delay).size(12.));
                cell(
                    ui,
                    6,
                    RichText::new(format!("{}ms", entry.duration)).size(12.),
                );
            });
            let click = ui.interact(
                line.response.rect,
                ui.id().with(("log", &entry.uid)),
                Sense::click(),
            );
            if click.hovered() {
                ui.painter()
                    .rect_filled(line.response.rect, 3, tint(lift(), 0.4));
            }
            if click.clicked() {
                let open = expanded.as_deref() == Some(entry.uid.as_str());
                dash.selected_log = (!open).then(|| entry.uid.clone());
                dash.collapsed_log = open.then(|| entry.uid.clone());
            }
            if expanded.as_deref() == Some(entry.uid.as_str()) {
                trace_panel(ui, entry);
            }
        }
    }

    fn response_page(&mut self, ui: &mut Ui, host: &Host<'_>) {
        let Some(Page::Response(mut page)) = self.page.take() else {
            return;
        };
        if page.missing {
            ui.label(RichText::new("Mock response not found").strong());
            ui.label(
                RichText::new("It may have been deleted. Return to the mock server dashboard and refresh responses.")
                    .size(12.)
                    .color(muted()),
            );
            self.page = Some(Page::Response(page));
            return;
        }
        let uid = page.server.clone();
        let running_port = self.servers.get(&uid).map(|r| r.port);
        let port = running_port
            .map(u32::from)
            .or_else(|| self.instance(&uid).map(|i| i.port))
            .unwrap_or(DEFAULT_PORT);
        enum Act {
            Save,
            Delete,
            Close,
            Try,
            Start,
            OpenRequest,
        }
        let mut act = None;
        // Top bar.
        ui.add_space(6.);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 200.).max(200.));
                if page.editing {
                    ui.add(
                        TextEdit::singleline(&mut page.draft.name)
                            .hint_text("Mock response name")
                            .desired_width(f32::INFINITY),
                    );
                    let name = page.draft.name.trim();
                    if let Some(error) = (!name.is_empty())
                        .then(|| response_name_error(name))
                        .flatten()
                    {
                        ui.colored_label(red(), RichText::new(error).size(11.));
                    }
                    ui.add(
                        TextEdit::multiline(&mut page.draft.description)
                            .hint_text("Description")
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                    if let Some(error) = description_error(&page.draft.description) {
                        ui.colored_label(red(), RichText::new(error).size(11.));
                    }
                } else {
                    ui.label(RichText::new(&page.saved.name).font(bold(15.)));
                    if !page.saved.description.trim().is_empty() {
                        ui.label(
                            RichText::new(&page.saved.description)
                                .size(13.)
                                .color(muted()),
                        );
                    }
                }
                if let Some(example) = page
                    .saved
                    .origin
                    .as_ref()
                    .and_then(|o| o.get("example"))
                    .and_then(|v| v.as_str())
                {
                    ui.label(
                        RichText::new(format!("Copied from example: {example}"))
                            .size(11.)
                            .color(muted()),
                    );
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if Icon::X.button(ui, "Close").clicked() {
                    act = Some(Act::Close);
                }
                if page.editing {
                    let name = page.draft.name.trim();
                    let invalid = (!name.is_empty() && response_name_error(name).is_some())
                        || description_error(&page.draft.description).is_some();
                    if primary_enabled(ui, "Save", !invalid)
                        .on_hover_text(crate::editor::save_tip())
                        .clicked()
                    {
                        act = Some(Act::Save);
                    }
                    if ui.button("Cancel").clicked() {
                        page.cancel();
                    }
                } else {
                    if ui
                        .add(Button::new(RichText::new("Delete").color(red())))
                        .clicked()
                    {
                        act = Some(Act::Delete);
                    }
                    if ui.button("Edit").clicked() {
                        page.editing = true;
                    }
                }
            });
        });
        if page.editing && ui.input_mut(|i| crate::prefs::keymap::consume(i, "save")) {
            act = Some(Act::Save);
        }
        ui.add_space(8.);
        let editing = page.editing;
        // URL bar and Try.
        ui.horizontal(|ui| {
            ui.set_height(32.);
            let area = Rect::from_min_size(
                ui.cursor().min,
                vec2((ui.available_width() - 170.).max(200.), 32.),
            );
            ui.painter()
                .rect_stroke(area, 6, Stroke::new(1_f32, edge()), StrokeKind::Inside);
            ui.add_space(8.);
            let method = routes::method_of(&page.draft.request);
            if editing {
                ComboBox::from_id_salt("mock-response-method")
                    .width(80.)
                    .selected_text(
                        RichText::new(&method)
                            .font(bold(12.))
                            .color(method_color(&method)),
                    )
                    .show_ui(ui, |ui| {
                        for m in ["GET", "POST", "PUT", "DELETE", "PATCH", "OPTIONS", "HEAD"] {
                            if ui.selectable_label(method == m, m).clicked() {
                                page.draft.request.method = m.into();
                            }
                        }
                    });
            } else {
                method_badge(ui, &method);
            }
            ui.label(
                RichText::new(format!("localhost:{port}"))
                    .monospace()
                    .size(12.)
                    .color(muted()),
            );
            let width = (area.right() - ui.cursor().min.x - 8.).max(80.);
            ui.add_enabled(
                editing,
                TextEdit::singleline(&mut page.draft.request.url)
                    .frame(false)
                    .hint_text("Enter URL")
                    .desired_width(width),
            );
            if !editing {
                ui.add_space(8.);
                if running_port.is_some() {
                    let text = if page.trying || self.trying() {
                        "Trying..."
                    } else {
                        "Try"
                    };
                    if ui
                        .add_enabled(!page.trying, Button::new(text).min_size(vec2(66., 30.)))
                        .clicked()
                    {
                        act = Some(Act::Try);
                    }
                } else if ui
                    .add(Button::new("▶ Start Server").min_size(vec2(0., 30.)))
                    .on_hover_text("Start the mock server to try this response")
                    .clicked()
                {
                    act = Some(Act::Start);
                }
                let more = ui
                    .add(Button::new("⌄").min_size(vec2(24., 30.)))
                    .on_hover_text("More try options");
                Popup::menu(&more).show(|ui| {
                    if ui.button("Open as New Request").clicked() {
                        act = Some(Act::OpenRequest);
                    }
                });
            }
        });
        ui.add_space(8.);
        let height = ui.available_height();
        let width = ui.available_width();
        let stacked = width < 730.;
        if stacked {
            TopBottomPanel::bottom("mock-response-response")
                .resizable(true)
                .default_height(height * 0.5)
                .height_range(150.0..=(height - 150.).max(150.))
                .frame(Frame::new().fill(bg()).inner_margin(6))
                .show_inside(ui, |ui| self.mock_response_pane(ui, &mut page));
        } else {
            SidePanel::right("mock-response-side")
                .resizable(true)
                .default_width(width * 0.54)
                .width_range(350.0..=(width - 300.).max(350.))
                .frame(Frame::new().fill(bg()).inner_margin(Margin {
                    left: 16,
                    ..Default::default()
                }))
                .show_inside(ui, |ui| self.mock_response_pane(ui, &mut page));
        }
        CentralPanel::default()
            .frame(Frame::new().inner_margin(Margin {
                right: 16,
                ..Default::default()
            }))
            .show_inside(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("mock-response-request")
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.request_pane(ui, &mut page));
            });
        self.page = Some(Page::Response(page));
        match act {
            Some(Act::Save) => {
                self.save_page(host);
            }
            Some(Act::Delete) => {
                let response = match &self.page {
                    Some(Page::Response(p)) => p.uid.clone(),
                    _ => return,
                };
                self.open_delete_response(&uid, &response);
            }
            Some(Act::Close) => {
                if self.page_dirty() {
                    self.dialog = Some(Dialog::CloseResponse);
                } else {
                    self.page = None;
                    self.shown = false;
                }
            }
            Some(Act::Try) => self.try_page(host),
            Some(Act::Start) => self.start(host, &uid),
            Some(Act::OpenRequest) => self.open_as_request(host),
            None => {}
        }
    }

    fn request_pane(&mut self, ui: &mut Ui, page: &mut ResponsePage) {
        let editing = page.editing;
        let count = page.draft.rules.conditions.len();
        let header = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.;
            let mark = if count > 0 {
                Mark::Count(count)
            } else {
                Mark::None
            };
            if tab_marked(
                ui,
                "Rules",
                page.request_tab == RequestTab::Rules || editing,
                mark,
            )
            .clicked()
            {
                page.request_tab = RequestTab::Rules;
            }
            if !editing && tab(ui, "Demo Request", page.request_tab == RequestTab::Demo).clicked() {
                page.request_tab = RequestTab::Demo;
            }
        });
        rule(ui, header.response.rect);
        ui.add_space(8.);
        if editing || page.request_tab == RequestTab::Rules {
            rules_editor(ui, page);
        } else {
            demo_view(ui, &page.draft);
        }
    }

    fn mock_response_pane(&mut self, ui: &mut Ui, page: &mut ResponsePage) {
        let editing = page.editing;
        let try_result = self.try_results.get(&page.uid).cloned();
        if try_result.is_none() && page.response_tab == ResponseTab::TryResult {
            page.response_tab = ResponseTab::Response;
        }
        let header = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.;
            let count = page.draft.response.headers.len();
            if tab(ui, "Expected", page.response_tab == ResponseTab::Response).clicked() {
                page.response_tab = ResponseTab::Response;
            }
            if tab_marked(
                ui,
                "Headers",
                page.response_tab == ResponseTab::Headers,
                if count > 0 {
                    Mark::Count(count)
                } else {
                    Mark::None
                },
            )
            .clicked()
            {
                page.response_tab = ResponseTab::Headers;
            }
            if try_result.is_some()
                && tab(
                    ui,
                    "Try Result",
                    page.response_tab == ResponseTab::TryResult,
                )
                .clicked()
            {
                page.response_tab = ResponseTab::TryResult;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let res = &mut page.draft.response;
                if editing {
                    let current = res.status;
                    let shown = format!(
                        "{current} {}",
                        crate::response::format::status_phrase(current as u16).unwrap_or("")
                    );
                    ComboBox::from_id_salt("mock-response-status-edit")
                        .width(200.)
                        .selected_text(shown.trim_end().to_owned())
                        .show_ui(ui, |ui| {
                            for code in 100u16..600 {
                                if let Some(phrase) = crate::response::format::status_phrase(code) {
                                    if ui
                                        .selectable_label(
                                            i64::from(code) == current,
                                            format!("{code} {phrase}"),
                                        )
                                        .clicked()
                                    {
                                        res.status = i64::from(code);
                                        res.status_text = phrase.into();
                                    }
                                }
                            }
                        });
                } else {
                    let phrase = if res.status_text.is_empty() {
                        crate::response::format::status_phrase(res.status as u16)
                            .unwrap_or("")
                            .to_owned()
                    } else {
                        res.status_text.clone()
                    };
                    let color = match res.status {
                        300..=399 => warning(),
                        400.. => red(),
                        _ => green(),
                    };
                    ui.label(
                        RichText::new(format!("{} {phrase}", res.status).trim_end().to_owned())
                            .font(bold(12.))
                            .color(color),
                    );
                }
            });
        });
        rule(ui, header.response.rect);
        ui.add_space(6.);
        match page.response_tab {
            ResponseTab::Response => {
                let res = &mut page.draft.response;
                let mode = match res.body_type.as_str() {
                    "json" => crate::codeedit::Mode::Json,
                    "xml" | "html" => crate::codeedit::Mode::Xml,
                    _ => crate::codeedit::Mode::Plain,
                };
                let mut content = res.content.clone();
                let changed = ui
                    .push_id("mock-response-body", |ui| {
                        ScrollArea::both()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.add_enabled_ui(editing, |ui| {
                                    crate::editor::code(ui, &mut content, "", mode)
                                })
                                .inner
                            })
                            .inner
                    })
                    .inner;
                if changed && editing {
                    res.content = content;
                }
            }
            ResponseTab::Headers => {
                ui.push_id("mock-response-headers", |ui| {
                    if editing {
                        let mut fields: Vec<bruno_files::Field> =
                            page.draft.response.headers.iter().map(to_field).collect();
                        if crate::editor::headers_inline(ui, &mut fields, &mut page.headers_bulk) {
                            page.draft.response.headers = fields.iter().map(to_pair).collect();
                        }
                    } else if page.draft.response.headers.is_empty() {
                        ui.weak("No headers");
                    } else {
                        egui::Grid::new("mock-response-headers-view")
                            .num_columns(2)
                            .striped(true)
                            .spacing([16., 6.])
                            .show(ui, |ui| {
                                ui.label(RichText::new("Key").font(bold(11.)));
                                ui.label(RichText::new("Value").font(bold(11.)));
                                ui.end_row();
                                for h in &page.draft.response.headers {
                                    ui.label(&h.name);
                                    ui.label(&h.value);
                                    ui.end_row();
                                }
                            });
                    }
                });
            }
            ResponseTab::TryResult => {
                let Some(result) = try_result else {
                    return;
                };
                let content_type = result
                    .headers
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case("content-type"))
                    .map(|(_, v)| v.to_lowercase())
                    .unwrap_or_default();
                let mode = if content_type.contains("xml") || content_type.contains("html") {
                    crate::codeedit::Mode::Xml
                } else if content_type.contains("text/plain") {
                    crate::codeedit::Mode::Plain
                } else {
                    crate::codeedit::Mode::Json
                };
                let mut body = result.body.clone();
                ui.push_id("mock-try-result", |ui| {
                    ScrollArea::both()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add_enabled_ui(false, |ui| {
                                crate::editor::code(ui, &mut body, "", mode)
                            });
                        });
                });
            }
        }
    }
}

fn primary_enabled(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    ui.add_enabled(
        enabled,
        Button::new(RichText::new(label).color(on_accent()))
            .fill(accent())
            .stroke(Stroke::NONE)
            .corner_radius(6)
            .min_size(vec2(66., 30.)),
    )
}

/// The Request Log's match trace (MatchTracePanel).
pub fn trace_panel(ui: &mut Ui, entry: &LogEntry) {
    Frame::new()
        .fill(tint(lift(), 0.5))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(error) = &entry.error {
                ui.colored_label(red(), error);
            }
            let Some(trace) = &entry.trace else {
                if entry.error.is_none() {
                    ui.label(
                        RichText::new("No match trace for this entry.")
                            .size(12.)
                            .color(muted()),
                    );
                }
                return;
            };
            ui.horizontal(|ui| {
                let route = if trace.route_key.is_empty() {
                    format!("{} {}", entry.method, entry.path)
                } else {
                    trace.route_key.clone()
                };
                ui.label(RichText::new(route).monospace().size(12.));
                if entry.matched {
                    let name = trace
                        .selected_response_name
                        .clone()
                        .or_else(|| entry.matched_name.clone())
                        .unwrap_or_default();
                    ui.label(
                        RichText::new(format!("Matched: {name}"))
                            .color(green())
                            .size(12.),
                    );
                } else {
                    let text = match trace.failure_reason {
                        Some("no_route") => "No route matched this request",
                        Some("no_rule_match") => "Route matched, but no response rules passed",
                        _ => "No match",
                    };
                    ui.label(RichText::new(text).color(red()).size(12.));
                }
            });
            if !trace.available_routes.is_empty() {
                ui.label(RichText::new("Available routes").font(bold(11.)));
                for route in &trace.available_routes {
                    ui.label(RichText::new(format!("• {route}")).monospace().size(11.));
                }
            }
            if !trace.candidates.is_empty() {
                ui.label(RichText::new("Responses considered").font(bold(11.)));
                for candidate in &trace.candidates {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&candidate.response_name).strong().size(12.));
                        if candidate.is_fallback {
                            ui.label(RichText::new("fallback").size(10.).color(muted()));
                        }
                        if candidate.selected {
                            ui.label(RichText::new("selected").size(10.).color(green()));
                        }
                        if candidate.matched && !candidate.selected {
                            ui.label(
                                RichText::new("matched, not selected")
                                    .size(10.)
                                    .color(warning()),
                            );
                        }
                    });
                    for c in &candidate.conditions {
                        ui.horizontal(|ui| {
                            ui.add_space(12.);
                            ui.label(
                                RichText::new(if c.pass { "pass" } else { "fail" })
                                    .size(10.)
                                    .color(if c.pass { green() } else { red() }),
                            );
                            ui.label(RichText::new(condition_text(c)).monospace().size(11.));
                            if !c.pass {
                                ui.label(
                                    RichText::new(format!("got {}", condition_value(&c.actual)))
                                        .size(11.)
                                        .color(muted()),
                                );
                            }
                        });
                    }
                    if !candidate.matched && !candidate.conditions.is_empty() {
                        ui.label(
                            RichText::new(format!("Rule group: {}", candidate.rule_operator))
                                .size(11.)
                                .color(muted()),
                        );
                    }
                }
            }
        });
}

/// MockResponseRules.
fn rules_editor(ui: &mut Ui, page: &mut ResponsePage) {
    let editing = page.editing;
    let rules = &mut page.draft.rules;
    if rules.conditions.is_empty() && !editing {
        ui.add_space(10.);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("No rules yet").strong());
            ui.label(
                RichText::new("Every request to this route gets this response. Add rules to return it only when the request's headers, query params, path params or body match.")
                    .size(12.)
                    .color(muted()),
            );
            ui.horizontal(|ui| {
                if ui.button("+ Add Rule").clicked() {
                    page.editing = true;
                }
                if ui.button("Learn more ↗").clicked() {
                    let _ = webbrowser::open(RULES_DOCS);
                }
            });
        });
        return;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("Match").strong().size(12.));
        ui.add_enabled_ui(editing, |ui| {
            ComboBox::from_id_salt("mock-rule-operator")
                .selected_text(if rules.any {
                    "Any rule (OR)"
                } else {
                    "All rules (AND)"
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut rules.any, false, "All rules (AND)");
                    ui.selectable_value(&mut rules.any, true, "Any rule (OR)");
                });
        });
        if !editing {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("+ Add Rule").clicked() {
                    page.editing = true;
                }
            });
        }
    });
    let rules = &mut page.draft.rules;
    ui.add_space(6.);
    let params = routes::path_param_names(&page.draft.request.url);
    let mut remove = None;
    egui::Grid::new("mock-rules")
        .num_columns(if editing { 5 } else { 4 })
        .spacing([10., 6.])
        .show(ui, |ui| {
            for h in ["Target", "Key", "Operator", "Value"] {
                ui.label(RichText::new(h).font(bold(11.)));
            }
            if editing {
                ui.label("");
            }
            ui.end_row();
            for (i, c) in rules.conditions.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    ui.add_enabled_ui(editing, |ui| {
                        let targets = [("header", "Header"), ("query", "Query"), ("body", "Body"), ("path", "Path")];
                        let shown = targets
                            .iter()
                            .find(|(v, _)| *v == c.target)
                            .map_or("Header", |(_, l)| l);
                        ComboBox::from_id_salt("target")
                            .width(80.)
                            .selected_text(shown)
                            .show_ui(ui, |ui| {
                                for (value, text) in targets {
                                    if ui.selectable_label(c.target == value, text).clicked() {
                                        c.target = value.into();
                                    }
                                }
                            });
                    });
                });
                ui.push_id(("key", i), |ui| {
                    ui.vertical(|ui| {
                        if c.target == "path" {
                            ui.add_enabled_ui(editing, |ui| {
                                let shown = if c.key.is_empty() {
                                    if params.is_empty() {
                                        "No path params in URL".to_owned()
                                    } else {
                                        "Select path param".to_owned()
                                    }
                                } else {
                                    c.key.clone()
                                };
                                ComboBox::from_id_salt("path-key")
                                    .width(140.)
                                    .selected_text(shown)
                                    .show_ui(ui, |ui| {
                                        for name in &params {
                                            if ui.selectable_label(c.key == *name, name).clicked() {
                                                c.key = name.clone();
                                            }
                                        }
                                    });
                            });
                            if !c.key.is_empty() && !params.contains(&c.key) {
                                ui.colored_label(
                                    warning(),
                                    RichText::new(format!(
                                        "The URL has no :{} path param, so this rule always sees it as undefined.",
                                        c.key
                                    ))
                                    .size(10.),
                                );
                            }
                        } else {
                            let hint = match c.target.as_str() {
                                "body" => "$.user.type",
                                "query" => "page",
                                _ => "x-api-key",
                            };
                            ui.add_enabled(
                                editing,
                                TextEdit::singleline(&mut c.key).hint_text(hint).desired_width(140.),
                            );
                        }
                    });
                });
                ui.push_id(("op", i), |ui| {
                    ui.add_enabled_ui(editing, |ui| {
                        let op = shown_operator(&c.operator).to_owned();
                        ComboBox::from_id_salt("operator")
                            .width(110.)
                            .selected_text(operator_label(&op))
                            .show_ui(ui, |ui| {
                                for candidate in RULE_OPERATORS {
                                    if ui.selectable_label(op == candidate, operator_label(candidate)).clicked() {
                                        c.operator = candidate.into();
                                    }
                                }
                            });
                    });
                });
                let unary = ignores_value(shown_operator(&c.operator));
                if unary {
                    let mut empty = String::new();
                    ui.add_enabled(false, TextEdit::singleline(&mut empty).desired_width(160.));
                } else {
                    ui.add_enabled(
                        editing,
                        TextEdit::singleline(&mut c.value)
                            .hint_text("Value")
                            .desired_width(160.),
                    );
                }
                if editing && Icon::Trash.button(ui, "Delete rule").clicked() {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
    if let Some(i) = remove {
        rules.conditions.remove(i);
    }
    if editing && ui.button("+ Add Rule").clicked() {
        rules.conditions.push(Condition {
            target: "header".into(),
            key: String::new(),
            operator: "eq".into(),
            value: String::new(),
        });
    }
}

/// The Demo Request tab.
fn demo_view(ui: &mut Ui, route: &HttpRoute) {
    let demo = routes::demo_request(&route.request, &route.rules);
    let has_details = !demo.headers.is_empty()
        || !demo.params.is_empty()
        || demo.body.is_some()
        || !demo.path_params.is_empty();
    if !has_details {
        ui.label(
            RichText::new(format!(
                "No rules defined - any {} {} request matches this response. Add rules to see the matching headers, query params, path params, or body here.",
                demo.method, demo.url
            ))
            .size(12.)
            .color(muted()),
        );
        return;
    }
    ui.label(
        RichText::new(
            "Auto-generated from the rules - a request like this matches this mock response.",
        )
        .size(12.)
        .color(muted()),
    );
    let table = |ui: &mut Ui, title: &str, rows: &[(String, String)]| {
        ui.add_space(6.);
        ui.label(RichText::new(title).font(bold(12.)));
        egui::Grid::new(title)
            .num_columns(2)
            .striped(true)
            .spacing([16., 4.])
            .show(ui, |ui| {
                ui.label(RichText::new("Name").font(bold(11.)));
                ui.label(RichText::new("Value").font(bold(11.)));
                ui.end_row();
                for (n, v) in rows {
                    ui.label(n);
                    ui.label(v);
                    ui.end_row();
                }
            });
    };
    if !demo.headers.is_empty() {
        table(ui, "Headers", &demo.headers);
    }
    if !demo.params.is_empty() {
        table(ui, "Query Params", &demo.params);
    }
    if !demo.path_params.is_empty() {
        ui.add_space(6.);
        ui.label(RichText::new("URL").font(bold(12.)));
        ui.label(RichText::new(format!("{} {}", demo.method, demo.url)).monospace());
        table(ui, "Path Params", &demo.path_params);
    }
    if let Some(body) = &demo.body {
        ui.add_space(6.);
        ui.label(RichText::new("Body").font(bold(12.)));
        ui.label(RichText::new(body).monospace().size(12.));
    }
}
