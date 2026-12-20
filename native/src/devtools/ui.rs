//! The Devtools panel at the bottom of the window.

use super::perf::{self, Monitor};
use super::{
    domain, duration_text, filter_summary, next_sort, path, size_text, sort, store, Column, Level,
    LogEntry, METHODS,
};
use crate::response::timeline::Exchange;
use crate::theme::*;
use eframe::egui::*;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Console,
    Network,
    Performance,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Detail {
    #[default]
    Request,
    Response,
    Network,
}

/// Bruno's devtools height limits: at least 150, at most 70% of the window.
const MIN_HEIGHT: f32 = 150.;
const DEFAULT_HEIGHT: f32 = 300.;
const ROW: f32 = 22.;
/// Bodies shown in the details panel are cut at this many bytes.
const SHOWN_BODY: usize = 64 * 1024;

pub struct Panel {
    pub open: bool,
    pub tab: Tab,
    /// Shown levels, in [`Level::ALL`] order.
    pub filters: [bool; 5],
    /// Shown methods, in [`METHODS`] order.
    pub methods: [bool; 7],
    pub sort: Option<(Column, bool)>,
    widths: [f32; 7],
    pub(super) selected: Option<u64>,
    detail: Detail,
    /// The cached store at `generation`.
    generation: u64,
    logs: Vec<Arc<LogEntry>>,
    requests: Vec<Arc<Exchange>>,
    /// The newest line last shown, to scroll down when newer ones arrive.
    newest_shown: Option<u64>,
    monitor: Monitor,
    /// The selected entry's bodies as text.
    bodies: Option<(u64, String, String)>,
    /// The filtered, sorted Network list and what it was made for.
    sorted: Option<(SortKey, Vec<Arc<Exchange>>)>,
}

type SortKey = (u64, [bool; 7], Option<(Column, bool)>);

impl Default for Panel {
    fn default() -> Self {
        Self {
            open: false,
            tab: Tab::Console,
            filters: [true; 5],
            methods: [true; 7],
            sort: None,
            widths: Column::ALL.map(Column::width),
            selected: None,
            detail: Detail::Request,
            generation: u64::MAX,
            logs: Vec::new(),
            requests: Vec::new(),
            newest_shown: None,
            monitor: Monitor::default(),
            bodies: None,
            sorted: None,
        }
    }
}

fn level_color(level: Level) -> Color32 {
    match level {
        Level::Error => red(),
        Level::Warn => warning(),
        Level::Info => blue(),
        Level::Debug => palette().purple,
        Level::Log => muted(),
    }
}

/// Bruno's LogIcon, drawn: a circle for errors, a triangle for warnings
/// and info, `</>` for the rest.
fn paint_level(ui: &Ui, level: Level, center: Pos2) {
    let color = level_color(level);
    let stroke = Stroke::new(1.3_f32, color);
    let painter = ui.painter();
    match level {
        Level::Error => {
            painter.circle_stroke(center, 5.5, stroke);
            painter.line_segment([center + vec2(0., -3.), center + vec2(0., 0.8)], stroke);
            painter.circle_filled(center + vec2(0., 2.8), 0.8, color);
        }
        Level::Warn | Level::Info => {
            let top = center + vec2(0., -5.5);
            let left = center + vec2(-6., 4.5);
            let right = center + vec2(6., 4.5);
            painter.line_segment([top, left], stroke);
            painter.line_segment([left, right], stroke);
            painter.line_segment([right, top], stroke);
            painter.line_segment([center + vec2(0., -2.), center + vec2(0., 1.)], stroke);
            painter.circle_filled(center + vec2(0., 2.9), 0.7, color);
        }
        _ => {
            painter.line_segment([center + vec2(-2.5, -3.5), center + vec2(-6., 0.)], stroke);
            painter.line_segment([center + vec2(-6., 0.), center + vec2(-2.5, 3.5)], stroke);
            painter.line_segment([center + vec2(2.5, -3.5), center + vec2(6., 0.)], stroke);
            painter.line_segment([center + vec2(6., 0.), center + vec2(2.5, 3.5)], stroke);
        }
    }
}

fn header_tab(ui: &mut Ui, label: &str, active: bool) -> bool {
    let text = RichText::new(label)
        .size(12.)
        .color(if active { ink() } else { muted() });
    let response = ui.add(Button::new(text).frame(false).min_size(vec2(0., 26.)));
    if active {
        let r = response.rect;
        ui.painter().line_segment(
            [r.left_bottom(), r.right_bottom()],
            Stroke::new(2_f32, accent()),
        );
    }
    response.clicked()
}

/// Bruno's DevToolsFilterDropdown. Returns whether anything changed.
fn filter_dropdown(
    ui: &mut Ui,
    title: &str,
    header: &str,
    keys: &[&str],
    enabled: &mut [bool],
    counts: &[usize],
    levels: Option<&[Level]>,
) {
    let summary = filter_summary(enabled);
    let trigger = dropdown(ui, &summary, 52., false)
        .on_hover_text(title)
        .on_hover_cursor(CursorIcon::PointingHand);
    Popup::menu(&trigger).width(200.).show(|ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(header).strong().size(12.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let all = enabled.iter().all(|e| *e);
                if ui
                    .add(Button::new(if all { "Hide All" } else { "Show All" }).frame(false))
                    .clicked()
                {
                    enabled.iter_mut().for_each(|e| *e = !all);
                }
            });
        });
        ui.separator();
        for (i, key) in keys.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.checkbox(&mut enabled[i], "");
                if let Some(levels) = levels {
                    let (rect, _) = ui.allocate_exact_size(vec2(14., 14.), Sense::hover());
                    paint_level(ui, levels[i], rect.center());
                }
                ui.label(*key);
                ui.label(RichText::new(format!("({})", counts[i])).color(muted()));
            });
        }
    });
}

fn trash(ui: &mut Ui, tip: &str) -> bool {
    Icon::Trash.button(ui, tip).clicked()
}

impl Panel {
    /// The status bar's error badge count.
    pub fn error_count() -> usize {
        store().errors()
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }

    fn refresh(&mut self) {
        let store = store();
        if store.generation == self.generation {
            return;
        }
        self.generation = store.generation;
        self.logs = store.logs.iter().cloned().collect();
        self.requests = store.requests.iter().cloned().collect();
        drop(store);
        if let Some(id) = self.selected {
            if !self.requests.iter().any(|r| r.id == id) {
                self.selected = None;
            }
        }
    }

    /// The panel, when open.
    pub fn show(&mut self, ctx: &Context) {
        if !self.open {
            return;
        }
        self.refresh();
        let max = (ctx.screen_rect().height() * 0.7).max(MIN_HEIGHT);
        TopBottomPanel::bottom("devtools")
            .resizable(true)
            .default_height(DEFAULT_HEIGHT)
            .height_range(MIN_HEIGHT..=max)
            .frame(Frame::new().fill(bg()).stroke(Stroke::new(1_f32, edge())))
            .show(ctx, |ui| {
                self.header(ui);
                ui.separator();
                match self.tab {
                    Tab::Console => self.console(ui),
                    Tab::Network => self.network(ui),
                    Tab::Performance => self.performance(ui),
                }
            });
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.add_space(8.);
            for (tab, label) in [
                (Tab::Console, "Console"),
                (Tab::Network, "Network"),
                (Tab::Performance, "Performance"),
            ] {
                if header_tab(ui, label, self.tab == tab) {
                    self.tab = tab;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(6.);
                if Icon::X.button(ui, "Close console").clicked() {
                    self.open = false;
                }
                match self.tab {
                    Tab::Console => {
                        if trash(ui, "Clear all logs") {
                            store().clear_logs();
                        }
                        let counts = store().counts();
                        filter_dropdown(
                            ui,
                            "Filter logs by type",
                            "Filter by Type",
                            &Level::ALL.map(Level::key),
                            &mut self.filters,
                            &counts,
                            Some(&Level::ALL),
                        );
                    }
                    Tab::Network => {
                        if trash(ui, "Clear all network requests") {
                            store().clear_requests();
                            self.selected = None;
                        }
                        let mut counts = [0; 7];
                        for request in &self.requests {
                            let method = request.method.to_uppercase();
                            if let Some(i) = METHODS.iter().position(|m| *m == method) {
                                counts[i] += 1;
                            }
                        }
                        filter_dropdown(
                            ui,
                            "Filter requests by method",
                            "Filter by Method",
                            &METHODS,
                            &mut self.methods,
                            &counts,
                            None,
                        );
                    }
                    Tab::Performance => {}
                }
            });
        });
    }

    fn console(&mut self, ui: &mut Ui) {
        let shown: Vec<&Arc<LogEntry>> = self
            .logs
            .iter()
            .filter(|e| {
                let i = Level::ALL.iter().position(|l| *l == e.level).unwrap_or(4);
                self.filters[i]
            })
            .collect();
        if shown.is_empty() {
            self.newest_shown = None;
            empty(
                ui,
                "No logs to display",
                "Logs will appear here as your application runs",
            );
            return;
        }
        // By id, as the count stops growing once the console is full.
        let grew = super::arrived(&mut self.newest_shown, shown.last().map(|e| e.id));
        let mut area = ScrollArea::vertical()
            .id_salt("devtools-console")
            .auto_shrink([false, false]);
        if grew {
            area = area.vertical_scroll_offset(shown.len() as f32 * ROW);
        }
        area.show_rows(ui, ROW, shown.len(), |ui, range| {
            for entry in &shown[range] {
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                if entry.level == Level::Error {
                    ui.painter().rect_filled(rect, 0, tint(red(), 0.08));
                } else if entry.level == Level::Warn {
                    ui.painter().rect_filled(rect, 0, tint(warning(), 0.08));
                }
                let mut x = rect.left() + 10.;
                let y = rect.center().y;
                let time = bruno_http::clock::time_millis(entry.at);
                let galley = ui
                    .painter()
                    .layout_no_wrap(time, FontId::monospace(11.), muted());
                ui.painter()
                    .galley(pos2(x, y - galley.size().y / 2.), galley.clone(), muted());
                x += galley.size().x + 10.;
                paint_level(ui, entry.level, pos2(x + 6., y));
                x += 20.;
                let first = entry.text.lines().next().unwrap_or_default();
                let clipped: String = first.chars().take(400).collect();
                let galley = ui
                    .painter()
                    .layout_no_wrap(clipped, FontId::monospace(12.), ink());
                let clip = Rect::from_min_max(pos2(x, rect.top()), rect.right_bottom());
                ui.painter().with_clip_rect(clip).galley(
                    pos2(x, y - galley.size().y / 2.),
                    galley,
                    ink(),
                );
                if entry.text.contains('\n') || first.chars().count() > 400 {
                    response.on_hover_ui(|ui| {
                        ui.set_max_width(640.);
                        let preview: String = entry.text.chars().take(4000).collect();
                        ui.label(RichText::new(preview).monospace());
                    });
                }
            }
        });
    }

    fn network(&mut self, ui: &mut Ui) {
        let key = (self.generation, self.methods, self.sort);
        if self.sorted.as_ref().map(|(k, _)| *k) != Some(key) {
            let mut requests: Vec<Arc<Exchange>> = self
                .requests
                .iter()
                .filter(|r| {
                    let method = r.method.to_uppercase();
                    METHODS
                        .iter()
                        .position(|m| *m == method)
                        .is_some_and(|i| self.methods[i])
                })
                .cloned()
                .collect();
            if let Some((column, ascending)) = self.sort {
                sort(&mut requests, column, ascending);
            }
            self.sorted = Some((key, requests));
        }
        let requests = self
            .sorted
            .as_ref()
            .map(|(_, r)| r.clone())
            .unwrap_or_default();
        if requests.is_empty() {
            empty(
                ui,
                "No network requests",
                "Requests will appear here as you make API calls",
            );
            return;
        }
        let selected = self
            .selected
            .and_then(|id| self.requests.iter().find(|r| r.id == id).cloned());
        if let Some(entry) = &selected {
            let width = ui.available_width();
            SidePanel::right("devtools-details")
                .resizable(true)
                .default_width(400.)
                .width_range(280.0..=(width * 0.7).max(280.))
                .frame(Frame::new().inner_margin(Margin::same(8)))
                .show_inside(ui, |ui| self.details(ui, entry));
        }
        CentralPanel::default()
            .frame(Frame::new())
            .show_inside(ui, |ui| self.table(ui, &requests));
    }

    fn table(&mut self, ui: &mut Ui, requests: &[Arc<Exchange>]) {
        ScrollArea::horizontal()
            .id_salt("devtools-network-h")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = vec2(0., 0.);
                    // Header with sort arrows and resize handles.
                    ui.horizontal(|ui| {
                        for (i, column) in Column::ALL.into_iter().enumerate() {
                            let (rect, response) = ui.allocate_exact_size(
                                vec2(self.widths[i], ROW + 4.),
                                Sense::click(),
                            );
                            let mut label = column.label().to_owned();
                            if let Some((c, asc)) = self.sort {
                                if c == column {
                                    label.push_str(if asc { " ↑" } else { " ↓" });
                                }
                            }
                            let align = if column.right() {
                                Align2::RIGHT_CENTER
                            } else {
                                Align2::LEFT_CENTER
                            };
                            let pos = if column.right() {
                                rect.right_center() - vec2(8., 0.)
                            } else {
                                rect.left_center() + vec2(8., 0.)
                            };
                            ui.painter().text(pos, align, label, bold(12.), muted());
                            if response.clicked() {
                                self.sort = next_sort(self.sort, column);
                            }
                            let handle = Rect::from_center_size(
                                rect.right_center(),
                                vec2(6., rect.height()),
                            );
                            let drag = ui.interact(
                                handle,
                                ui.id().with(("devtools-col", i)),
                                Sense::drag(),
                            );
                            if drag.hovered() || drag.dragged() {
                                ui.ctx().set_cursor_icon(CursorIcon::ResizeColumn);
                            }
                            if drag.dragged() {
                                self.widths[i] = (self.widths[i] + drag.drag_delta().x).max(60.);
                            }
                            ui.painter().vline(
                                rect.right(),
                                rect.y_range(),
                                Stroke::new(1_f32, edge()),
                            );
                        }
                    });
                    let total: f32 = self.widths.iter().sum();
                    ScrollArea::vertical()
                        .id_salt("devtools-network-v")
                        .auto_shrink([false, false])
                        .show_rows(ui, ROW, requests.len(), |ui, range| {
                            for entry in &requests[range] {
                                self.row(ui, entry, total);
                            }
                        });
                });
            });
    }

    fn row(&mut self, ui: &mut Ui, entry: &Arc<Exchange>, total: f32) {
        let (rect, response) = ui.allocate_exact_size(vec2(total, ROW), Sense::click());
        let selected = self.selected == Some(entry.id);
        if selected {
            ui.painter().rect_filled(rect, 0, tint(accent(), 0.15));
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 0, lift());
        }
        if response.clicked() {
            self.selected = Some(entry.id);
            self.bodies = None;
        }
        let answer = entry.response.as_ref();
        let status = match (answer, &entry.error) {
            (Some(a), _) if a.status > 0 => a.status.to_string(),
            (_, Some(error)) => crate::response::timeline::failure_code(error)
                .unwrap_or("Error")
                .to_owned(),
            _ => String::new(),
        };
        let cells = [
            entry.method.to_uppercase(),
            status,
            domain(&entry.url),
            path(&entry.url),
            bruno_http::clock::time_millis(entry.at),
            answer.and_then(|a| a.elapsed).map_or_else(
                || "-".to_owned(),
                |d| duration_text(d.as_secs_f64() * 1000.),
            ),
            size_text(answer.map_or(0, |a| a.size)),
        ];
        let mut x = rect.left();
        for (i, (column, text)) in Column::ALL.into_iter().zip(cells).enumerate() {
            let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(self.widths[i], ROW));
            let color = match column {
                Column::Method => method_color(&entry.method.to_uppercase()),
                Column::Status => match answer.map(|a| a.status) {
                    Some(200..=299) => green(),
                    Some(300..=399) => warning(),
                    _ => red(),
                },
                _ => ink(),
            };
            let painter = ui.painter().with_clip_rect(cell.shrink2(vec2(6., 0.)));
            if column.right() {
                painter.text(
                    cell.right_center() - vec2(8., 0.),
                    Align2::RIGHT_CENTER,
                    text,
                    FontId::proportional(12.),
                    color,
                );
            } else {
                painter.text(
                    cell.left_center() + vec2(8., 0.),
                    Align2::LEFT_CENTER,
                    text,
                    FontId::proportional(12.),
                    color,
                );
            }
            x += self.widths[i];
        }
    }

    fn details(&mut self, ui: &mut Ui, entry: &Arc<Exchange>) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Request Details").strong());
            ui.label(
                RichText::new(format!("({})", bruno_http::clock::locale_string(entry.at)))
                    .color(muted())
                    .size(11.),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if Icon::X.button(ui, "Close details panel").clicked() {
                    self.selected = None;
                }
            });
        });
        ui.horizontal(|ui| {
            for (detail, label) in [
                (Detail::Request, "Request"),
                (Detail::Response, "Response"),
                (Detail::Network, "Network"),
            ] {
                if header_tab(ui, label, self.detail == detail) {
                    self.detail = detail;
                }
            }
        });
        ui.separator();
        if self.bodies.as_ref().map(|(id, _, _)| *id) != Some(entry.id) {
            let text = |bytes: &[u8]| {
                let cut = &bytes[..bytes.len().min(SHOWN_BODY)];
                String::from_utf8_lossy(cut).into_owned()
            };
            self.bodies = Some((
                entry.id,
                text(&entry.body),
                entry
                    .response
                    .as_ref()
                    .map_or_else(String::new, |a| text(&a.body)),
            ));
        }
        let (_, request_body, response_body) = self.bodies.as_ref().unwrap();
        ScrollArea::vertical()
            .id_salt("devtools-details-body")
            .auto_shrink([false, false])
            .show(ui, |ui| match self.detail {
                Detail::Request => {
                    section(ui, "General");
                    Grid::new("devtools-general").num_columns(2).show(ui, |ui| {
                        ui.label(RichText::new("Request URL:").color(muted()));
                        ui.add(Label::new(&entry.url).wrap());
                        ui.end_row();
                        ui.label(RichText::new("Request Method:").color(muted()));
                        ui.label(&entry.method);
                        ui.end_row();
                    });
                    ui.add_space(8.);
                    section(ui, "Request Headers");
                    headers(ui, "devtools-req-headers", &entry.headers);
                    if !request_body.is_empty() {
                        ui.add_space(8.);
                        section(ui, "Request Body");
                        ui.label(RichText::new(request_body.as_str()).monospace());
                    }
                }
                Detail::Response => {
                    section(ui, "Response Headers");
                    match &entry.response {
                        Some(answer) => headers(ui, "devtools-res-headers", &answer.headers),
                        None => {
                            ui.label(RichText::new("No headers").color(muted()));
                        }
                    }
                    ui.add_space(8.);
                    section(ui, "Response Body");
                    if response_body.is_empty() {
                        ui.label(RichText::new("No response data").color(muted()));
                    } else {
                        ui.label(RichText::new(response_body.as_str()).monospace());
                    }
                }
                Detail::Network => {
                    section(ui, "Network Logs");
                    if entry.network.is_empty() {
                        ui.label(RichText::new("No network logs available").color(muted()));
                    } else {
                        crate::response::timeline::network(ui, &entry.network);
                    }
                }
            });
    }

    fn performance(&mut self, ui: &mut Ui) {
        let sample = self.monitor.sample();
        ui.ctx().request_repaint_after(perf::INTERVAL);
        ui.add_space(6.);
        ui.label(RichText::new("System Resources").size(15.).strong());
        ui.add_space(8.);
        let cpu_color = if sample.cpu > 80. {
            red()
        } else if sample.cpu > 60. {
            warning()
        } else {
            green()
        };
        let memory_color = if sample.memory > 500 * 1024 * 1024 {
            red()
        } else {
            ink()
        };
        ui.horizontal_wrapped(|ui| {
            card(
                ui,
                "CPU Usage",
                &format!("{:.1}%", sample.cpu),
                "Total CPU usage",
                cpu_color,
            );
            card(
                ui,
                "Memory Usage",
                &perf::bytes(sample.memory),
                "Total memory usage",
                memory_color,
            );
            card(
                ui,
                "Uptime",
                &perf::uptime(sample.uptime),
                "Process runtime",
                blue(),
            );
            card(
                ui,
                "Process ID",
                &sample.pid.to_string(),
                "Main process PID",
                ink(),
            );
        });
    }
}

fn card(ui: &mut Ui, title: &str, value: &str, subtitle: &str, color: Color32) {
    Frame::new()
        .fill(rail())
        .stroke(Stroke::new(1_f32, edge()))
        .corner_radius(6)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(170.);
            ui.label(RichText::new(title).color(muted()).size(12.));
            ui.label(RichText::new(value).size(20.).strong().color(color));
            ui.label(RichText::new(subtitle).color(muted()).size(11.));
        });
}

fn headers(ui: &mut Ui, id: &str, headers: &[(String, String)]) {
    if headers.is_empty() {
        ui.label(RichText::new("No headers").color(muted()));
        return;
    }
    Grid::new(id).num_columns(2).striped(true).show(ui, |ui| {
        ui.label(RichText::new("Name").strong());
        ui.label(RichText::new("Value").strong());
        ui.end_row();
        for (name, value) in headers {
            ui.label(name);
            ui.add(Label::new(value).wrap());
            ui.end_row();
        }
    });
}

fn empty(ui: &mut Ui, title: &str, text: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(30.);
        ui.label(RichText::new(title).strong());
        ui.label(RichText::new(text).color(muted()));
    });
}
