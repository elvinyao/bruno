//! The Runner tab: Bruno's RunnerResults. Before a run it shows the run
//! form beside the run configuration; after it, the results beside the
//! response of the result picked.

use super::{
    modal::delay_input,
    plan::{self, Filter, Item, Kind, Status, Verdict},
    tagpicker, Entry, Runner,
};
use crate::{
    engine::Engine,
    response::{self, Host},
    theme::*,
    workspace::Selection,
};
use eframe::egui::*;
use tokio::runtime::Runtime;

/// A run configuration row.
const ROW: f32 = 32.;

fn badge_color(item: &Item) -> Color32 {
    match item.kind {
        Kind::Graphql => palette().gql,
        Kind::WebSocket => palette().ws,
        Kind::Grpc => palette().grpc,
        Kind::Http => method_color(&item.method),
    }
}

enum Act {
    Run,
    RunAgain,
    Cancel,
    Reset,
}

/// A filled accent button, Bruno's primary Button.
fn filled(label: impl Into<WidgetText>, fill: Color32) -> Button<'static> {
    Button::new(label)
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(6)
        .min_size(vec2(0., 30.))
}

/// A two-pane row: `left` and `right` with a rule between them.
fn split<T>(
    ui: &mut Ui,
    state: &mut T,
    left: impl FnOnce(&mut Ui, &mut T),
    right: impl FnOnce(&mut Ui, &mut T),
) {
    let height = ui.available_height();
    let width = ui.available_width();
    let left_width = ((width - 33.) / 2.).floor().max(200.);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        ui.allocate_ui_with_layout(
            vec2(left_width, height),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(left_width);
                ui.set_min_height(height);
                left(ui, state);
            },
        );
        ui.add_space(16.);
        let x = ui.cursor().left();
        ui.painter()
            .vline(x, ui.max_rect().y_range(), Stroke::new(1_f32, edge()));
        ui.add_space(17.);
        let rest = ui.available_width();
        ui.allocate_ui_with_layout(vec2(rest, height), Layout::top_down(Align::Min), |ui| {
            ui.set_width(rest);
            ui.set_min_height(height);
            right(ui, state);
        });
    });
}

/// A circled mark: a check, a cross, or a slash for a skipped request.
fn paint_status(ui: &Ui, center: Pos2, size: f32, verdict: &Verdict) {
    let (glyph, color) = if verdict.passed() {
        (Glyph::CircleCheck, green())
    } else if verdict.failed() {
        (Glyph::CircleX, red())
    } else if verdict.skipped() {
        (Glyph::Ban, muted())
    } else {
        return;
    };
    paint_glyph(ui, glyph, center, size, color);
}

/// Bruno's status link: `{status} - {statusText}`, the server's reason
/// phrase or else the usual one; a status with neither stands alone.
pub(super) fn status_link(status: u16, reason: Option<&str>) -> String {
    let usual = response::status_text(status, false);
    match reason
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
        .or_else(|| usual.split_once(' ').map(|(_, phrase)| phrase))
    {
        Some(text) => format!("{status} - {text}"),
        None => status.to_string(),
    }
}

fn link(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let response = ui.add(
        Label::new(RichText::new(text).size(11.).color(color))
            .sense(Sense::click())
            .selectable(false),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

impl Runner {
    /// The Runner tab. `loading` while the collection is being read.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        runtime: &Runtime,
        session: &Engine,
        selection: &Selection,
        loading: bool,
    ) {
        self.poll();
        let act = if self.run.is_some() {
            self.results(ui)
        } else {
            let mut act = None;
            split(
                ui,
                self,
                |ui, runner| act = runner.form(ui, loading),
                |ui, runner| runner.configuration(ui, loading),
            );
            act
        };
        let ctx = ui.ctx().clone();
        match act {
            Some(Act::Run) => self.run_configured(&ctx, runtime, session, selection),
            Some(Act::RunAgain) => self.run_again(&ctx, runtime, session, selection),
            Some(Act::Cancel) => self.cancel(),
            Some(Act::Reset) => self.reset(),
            None => {}
        }
    }

    fn form(&mut self, ui: &mut Ui, loading: bool) -> Option<Act> {
        let mut act = None;
        ScrollArea::vertical()
            .id_salt("runner-form")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.;
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(22., 22.), Sense::hover());
                    Icon::Run.paint(ui, rect.center(), 18., ink());
                    ui.label(RichText::new("Runner").font(bold(16.)));
                });
                let total = self.items.len();
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    ui.label("You have ");
                    ui.label(RichText::new(total.to_string()).font(bold(12.)));
                    ui.label(if total == 1 {
                        " request in this collection."
                    } else {
                        " requests in this collection."
                    });
                    if loading {
                        ui.label(RichText::new("  (Loading...)").color(muted()));
                    }
                });
                if loading {
                    ui.colored_label(red(), "Requests in this collection are still loading.");
                }
                ui.add_space(18.);
                ui.label(RichText::new("Timings").font(bold(13.)));
                ui.label(
                    RichText::new("Delay between requests (ms)")
                        .size(12.)
                        .color(muted()),
                );
                delay_input(ui, &mut self.config.delay, ui.available_width().min(360.));
                ui.add_space(18.);
                ui.label(RichText::new("Filters").font(bold(13.)));
                if tagpicker::include_exclude(
                    ui,
                    &mut self.tags,
                    &self.available,
                    &mut self.pickers,
                ) {
                    self.tags_changed();
                }
                ui.add_space(22.);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    let count = self.config.selected.len();
                    let label = format!("Run {count} Request{}", if count == 1 { "" } else { "s" });
                    if ui
                        .add_enabled(
                            count > 0 && !loading,
                            filled(RichText::new(label).color(on_accent()), accent()),
                        )
                        .clicked()
                    {
                        act = Some(Act::Run);
                    }
                    if ui
                        .add(Button::new("Reset").frame(false).min_size(vec2(0., 30.)))
                        .clicked()
                    {
                        act = Some(Act::Reset);
                    }
                });
            });
        act
    }

    /// Bruno's RunConfigurationPanel: the requests to run, in order.
    fn configuration(&mut self, ui: &mut Ui, loading: bool) {
        ui.add_space(8.);
        let enabled = self.config.enabled_count(&self.items, &self.tags);
        ui.horizontal(|ui| {
            ui.set_height(26.);
            ui.label(
                RichText::new(format!(
                    "{} of {enabled} selected",
                    self.config.selected.len()
                ))
                .size(12.)
                .color(muted()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(Button::new("Reset").frame(false))
                    .on_hover_text("Reset selection and order")
                    .clicked()
                {
                    self.config.reset(&self.items, &self.tags);
                }
                let all = self.config.all_selected(&self.items, &self.tags);
                let label = if all { "Deselect All" } else { "Select All" };
                if ui.add(Button::new(label).frame(false)).clicked() {
                    self.config.select_all(&self.items, &self.tags);
                }
            });
        });
        let rule_rect = ui.available_rect_before_wrap();
        ui.painter().hline(
            rule_rect.x_range(),
            rule_rect.top(),
            Stroke::new(1_f32, edge()),
        );
        ui.add_space(4.);
        if loading && self.items.is_empty() {
            ui.add_space(16.);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Loading requests...").color(muted()))
            });
            return;
        }
        if self.items.is_empty() {
            ui.add_space(16.);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No requests found in this collection").color(muted()))
            });
            return;
        }
        // The rows in configured order, worked out again only when the
        // catalog or the order changes.
        let key = (self.catalog, self.config.revision());
        let ordered = match self.ordered.take() {
            Some((cached, ordered)) if cached == key => ordered,
            _ => self.config.ordered_indices(&self.items),
        };
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ScrollArea::vertical()
                .id_salt("runner-config")
                .auto_shrink([false, false])
                .show_rows(ui, ROW, ordered.len(), |ui, range| {
                    let mut rows = Vec::with_capacity(range.len());
                    for position in range {
                        let item = self.items[ordered[position]].clone();
                        rows.push((position, self.config_row(ui, &item)));
                    }
                    self.drag_rows(ui, &ordered, &rows);
                });
        });
        self.ordered = Some((key, ordered));
    }

    fn config_row(&mut self, ui: &mut Ui, item: &Item) -> Rect {
        let disabled = plan::disabled(item, &self.tags);
        let selected = self.config.is_selected(&item.path) && !disabled;
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(width, ROW), Sense::click_and_drag());
        let response = response.on_hover_cursor(if disabled {
            CursorIcon::Default
        } else {
            CursorIcon::Grab
        });
        let fade = |c: Color32| if disabled { c.gamma_multiply(0.4) } else { c };
        let dragged = self.dragging.as_ref() == Some(&item.path);
        if dragged {
            ui.painter().rect_filled(rect, 4, lift());
        } else if response.hovered() && !disabled && self.dragging.is_none() {
            ui.painter().rect_filled(rect, 4, rail());
        }
        let painter = ui.painter();
        paint_glyph(
            ui,
            Glyph::Grip,
            pos2(rect.left() + 12., rect.center().y),
            20.,
            fade(muted()),
        );
        let check =
            Rect::from_center_size(pos2(rect.left() + 34., rect.center().y), vec2(15., 15.));
        if selected {
            painter.rect_filled(check, 3, accent());
            Icon::Check.paint(ui, check.center(), 11., on_accent());
        } else {
            painter.rect_stroke(
                check,
                3,
                Stroke::new(1_f32, fade(palette().edge_strong)),
                StrokeKind::Inside,
            );
        }
        let badge = painter.layout_no_wrap(item.badge(), bold(11.), fade(badge_color(item)));
        let mut x = rect.left() + 52.;
        painter.galley(pos2(x, rect.center().y - badge.size().y / 2.), badge, ink());
        x += 44.;
        let name =
            painter.layout_no_wrap(item.name.clone(), FontId::proportional(13.), fade(ink()));
        let name_width = name.size().x;
        let clip = Rect::from_min_max(pos2(x, rect.top()), pos2(rect.right() - 8., rect.bottom()));
        painter.with_clip_rect(clip).galley(
            pos2(x, rect.center().y - name.size().y / 2.),
            name,
            ink(),
        );
        if !item.folder.is_empty() {
            let folder = painter.layout_no_wrap(
                item.folder.clone(),
                FontId::proportional(12.),
                fade(muted()),
            );
            painter.with_clip_rect(clip).galley(
                pos2(x + name_width + 8., rect.center().y - folder.size().y / 2.),
                folder,
                muted(),
            );
        }
        let label = format!("{} {}", item.badge(), item.name);
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, !disabled, selected, &label)
        });
        let on_check = response
            .interact_pointer_pos()
            .is_some_and(|pos| pos.x < rect.left() + 46.);
        if response.clicked() && on_check && !disabled {
            self.config.toggle(item, &self.tags);
        }
        if response.drag_started() && !disabled {
            self.dragging = Some(item.path.clone());
        }
        rect
    }

    /// Drop the dragged request above or below the row under the pointer,
    /// with Bruno's insertion line while dragging. `rows` are the shown
    /// rows with their positions in `ordered`.
    fn drag_rows(&mut self, ui: &mut Ui, ordered: &[usize], rows: &[(usize, Rect)]) {
        let Some(dragged) = self.dragging.clone() else {
            return;
        };
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        let released = ui.input(|i| i.pointer.any_released() || !i.pointer.any_down());
        let target = ui.ctx().pointer_interact_pos().and_then(|pos| {
            let &(index, rect) = rows
                .iter()
                .find(|(_, r)| pos.y < r.bottom())
                .or(rows.last())?;
            Some((index, rect, pos.y > rect.center().y))
        });
        if let Some((index, rect, below)) = target {
            if self.items[ordered[index]].path != dragged {
                let y = if below { rect.bottom() } else { rect.top() };
                ui.painter()
                    .hline(rect.x_range(), y, Stroke::new(2_f32, accent()));
            }
            if released {
                self.config.drop_at(&dragged, index, below);
            }
        }
        if released {
            self.dragging = None;
        }
    }

    fn results(&mut self, ui: &mut Ui) -> Option<Act> {
        let mut act = None;
        let Some(run) = &self.run else { return None };
        let verdicts: Vec<&Verdict> = run.entries.iter().map(|e| &e.verdict).collect();
        let counts = Filter::ALL.map(|f| f.count(verdicts.iter().copied()));
        let running = !run.ended;
        ui.horizontal(|ui| {
            ui.set_height(34.);
            let narrow = ui.available_width() < 560.;
            filter_bar(ui, &mut self.filter, counts, narrow);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                if running {
                    let cancel = ui.add(filled(
                        RichText::new("     Cancel Execution")
                            .size(12.)
                            .color(on_accent()),
                        red(),
                    ));
                    paint_glyph(
                        ui,
                        Glyph::Stop,
                        cancel.rect.left_center() + vec2(15., 0.),
                        10.,
                        bg(),
                    );
                    if cancel.clicked() {
                        act = Some(Act::Cancel);
                    }
                } else {
                    if ui
                        .add(Button::new(RichText::new("Reset").size(12.)).min_size(vec2(0., 30.)))
                        .clicked()
                    {
                        act = Some(Act::Reset);
                    }
                    let again = ui.add(
                        Button::new(RichText::new("     Run Again").size(12.))
                            .min_size(vec2(0., 30.)),
                    );
                    Icon::Refresh.paint(ui, again.rect.left_center() + vec2(15., 0.), 13., ink());
                    if again.clicked() {
                        act = Some(Act::RunAgain);
                    }
                }
            });
        });
        ui.add_space(10.);
        let filter = self.filter;
        let tags = self.tags.clone();
        let mut open = None;
        let mut close = false;
        let detail = self.detail;
        let Some(run) = &self.run else { return act };
        let viewer = &mut self.viewer;
        split(
            ui,
            &mut (),
            |ui, _| {
                if !tags.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.;
                        ui.label(RichText::new("Tags:").size(11.));
                        ui.label(
                            RichText::new(tags.include.join(", "))
                                .size(11.)
                                .color(green()),
                        );
                        ui.label(
                            RichText::new(tags.exclude.join(", "))
                                .size(11.)
                                .color(muted()),
                        );
                    });
                }
                if let Some(text) = &run.status_text {
                    // Bruno's runnerInfo.statusText, in red over the items.
                    ui.add(Label::new(RichText::new(text).strong().color(red())).wrap());
                    ui.add_space(4.);
                }
                ScrollArea::vertical()
                    .id_salt("runner-results")
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for (i, entry) in run.entries.iter().enumerate() {
                            if filter.shows(&entry.verdict) {
                                ui.push_id(i, |ui| {
                                    if result_row(ui, entry, &tags, filter) {
                                        open = Some(i);
                                    }
                                });
                            }
                        }
                    });
            },
            |ui, _| match detail.and_then(|i| run.entries.get(i)) {
                Some(entry) => close = details(ui, entry, viewer),
                None => placeholder(ui),
            },
        );
        if let Some(i) = open {
            self.detail = Some(i);
            if let Some(reply) = run.entries[i].reply.as_deref() {
                self.viewer.on_reply(reply);
            }
            self.viewer.show_result(run.entries[i].trace.as_deref());
        } else if close {
            self.detail = None;
        }
        act
    }
}

/// Bruno's RunnerFilter: "Filter by:" and a button for each filter with its
/// count; a dropdown when the toolbar is narrow.
fn filter_bar(ui: &mut Ui, active: &mut Filter, counts: [usize; 4], narrow: bool) {
    if narrow {
        let index = Filter::ALL.iter().position(|f| f == active).unwrap_or(0);
        let label = format!("{}  {}", active.label(), counts[index]);
        let trigger = dropdown(ui, &label, 110., true);
        trigger.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::ComboBox,
                true,
                format!("Filter by: {}", active.label()),
            )
        });
        Popup::menu(&trigger).width(170.).show(|ui| {
            for (filter, count) in Filter::ALL.into_iter().zip(counts) {
                let tick = if filter == *active { "✓" } else { " " };
                let item = Button::new(format!("{tick}   {}", filter.label()))
                    .frame(false)
                    .right_text(RichText::new(count.to_string()).color(muted()))
                    .min_size(vec2(ui.available_width(), 24.));
                if ui.add(item).clicked() {
                    *active = filter;
                    ui.close();
                }
            }
        });
        return;
    }
    ui.label(RichText::new("Filter by:").size(12.).color(muted()));
    ui.add_space(2.);
    let frame = Frame::new()
        .fill(rail())
        .stroke(Stroke::new(1_f32, edge()))
        .corner_radius(7)
        .inner_margin(Margin::same(2));
    frame.show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        for (filter, count) in Filter::ALL.into_iter().zip(counts) {
            let selected = filter == *active;
            let text = ui.painter().layout_no_wrap(
                filter.label().into(),
                FontId::proportional(12.),
                if selected { ink() } else { muted() },
            );
            let number = ui
                .painter()
                .layout_no_wrap(count.to_string(), bold(10.), muted());
            let size = vec2(text.size().x + number.size().x + 28., 24.);
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            if selected {
                ui.painter().rect(
                    rect,
                    5,
                    bg(),
                    Stroke::new(1_f32, edge()),
                    StrokeKind::Inside,
                );
            } else if response.hovered() {
                ui.painter().rect_filled(rect, 5, lift());
            }
            let y = rect.center().y;
            let text_width = text.size().x;
            ui.painter()
                .galley(pos2(rect.left() + 10., y - text.size().y / 2.), text, ink());
            let pill = Rect::from_min_size(
                pos2(rect.left() + 14. + text_width, y - 8.),
                vec2(number.size().x + 8., 16.),
            );
            ui.painter()
                .rect_filled(pill, 8, if selected { lift() } else { edge() });
            ui.painter().galley(
                pos2(pill.left() + 4., y - number.size().y / 2.),
                number,
                muted(),
            );
            let label = format!("{} {count}", filter.label());
            response.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, &label)
            });
            if response.clicked() {
                *active = filter;
            }
        }
    });
}

/// One request's result; true when its status link is clicked.
fn result_row(ui: &mut Ui, entry: &Entry, tags: &plan::Tags, filter: Filter) -> bool {
    let mut open = false;
    let verdict = &entry.verdict;
    ui.add_space(6.);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        let (rect, _) = ui.allocate_exact_size(vec2(20., 20.), Sense::hover());
        paint_status(ui, rect.center(), 18., verdict);
        let color = if verdict.skipped() {
            muted()
        } else if verdict.failed() {
            red()
        } else {
            ink()
        };
        ui.label(RichText::new(entry.item.display_name()).color(color));
        match &verdict.status {
            _ if verdict.pending() => {
                ui.add(Spinner::new().size(13.).color(muted()));
            }
            Status::Completed => {
                let text = entry.reply.as_ref().map_or_else(String::new, |reply| {
                    status_link(reply.status, reply.reason.as_deref())
                });
                open = link(ui, &text, blue()).clicked();
            }
            Status::Skipped(text) => {
                open = link(ui, &format!("skipped - {text}"), blue()).clicked();
            }
            Status::Error(_) | Status::Queued | Status::Running => {
                open = link(ui, "(request failed)", red()).clicked();
            }
        }
    });
    let indent = |ui: &mut Ui, width: f32, add: &mut dyn FnMut(&mut Ui)| {
        ui.horizontal_top(|ui| {
            ui.add_space(width);
            ui.vertical(|ui| add(ui));
        });
    };
    let matched = tags.matched(&entry.item.tags);
    if !tags.include.is_empty() && !matched.is_empty() {
        indent(ui, 26., &mut |ui| {
            ui.label(
                RichText::new(format!("Tags: {}", matched.join(", ")))
                    .size(11.)
                    .color(muted()),
            );
        });
    }
    if let Status::Error(error) = &verdict.status {
        indent(ui, 26., &mut |ui| {
            ui.add(
                Label::new(RichText::new(error).size(11.).color(red()))
                    .wrap()
                    .selectable(true),
            );
        });
    }
    let rows: Vec<&crate::response::TestRow> = match &entry.reply {
        Some(reply) => {
            let r = &reply.results;
            [&r.pre, &r.post, &r.tests, &r.assertions]
                .into_iter()
                .flatten()
                .collect()
        }
        None => entry.skipped_tests.iter().collect(),
    };
    if !rows.is_empty() {
        indent(ui, 26., &mut |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            for row in rows
                .iter()
                .copied()
                .filter(|row| filter.shows_test(row.passed))
            {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(16., 18.), Sense::hover());
                    let (icon, color) = if row.passed {
                        (Icon::Check, green())
                    } else {
                        (Icon::X, red())
                    };
                    icon.paint(ui, rect.center(), 14., color);
                    ui.add(Label::new(RichText::new(&row.name).color(color)).wrap());
                });
                if let Some(error) = row.error.as_deref().filter(|_| !row.passed) {
                    ui.horizontal(|ui| {
                        ui.add_space(22.);
                        ui.add(
                            Label::new(RichText::new(error).size(11.).color(muted()))
                                .wrap()
                                .selectable(true),
                        );
                    });
                }
            }
        });
    }
    open
}

/// The picked result: its name and mark with a close button over the
/// runner's response pane. True when closed.
fn details(ui: &mut Ui, entry: &Entry, viewer: &mut crate::response::Viewer) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.set_height(28.);
        ui.label(RichText::new(entry.item.display_name()).font(bold(13.)));
        let (rect, _) = ui.allocate_exact_size(vec2(20., 20.), Sense::hover());
        paint_status(ui, rect.center(), 18., &entry.verdict);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let button = Icon::X.button(ui, "Close");
            button.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, "Close response view")
            });
            close = button.clicked();
        });
    });
    ui.add_space(6.);
    match (&entry.verdict.status, entry.reply.as_deref()) {
        (Status::Skipped(_), _) => skipped(ui),
        // The runner's viewer offers no actions; nothing comes back.
        (Status::Error(error), None) => {
            let host = Host {
                path: Some(&entry.item.path),
                stacked: false,
            };
            let _ = viewer.show_failure(ui, Some(error), host);
        }
        (_, Some(reply)) => {
            let host = Host {
                path: Some(&entry.item.path),
                stacked: false,
            };
            let _ = viewer.show(ui, reply, host);
        }
        _ => {
            ui.add_space(40.);
            ui.vertical_centered(|ui| ui.add(Spinner::new().size(20.).color(muted())));
        }
    }
    close
}

/// Bruno's SkippedRequest, in place of the whole pane.
fn skipped(ui: &mut Ui) {
    ui.add_space((ui.available_height() * 0.2).min(120.));
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(110., 110.), Sense::hover());
        paint_status(
            ui,
            rect.center(),
            104.,
            &Verdict {
                status: Status::Skipped(String::new()),
                tests_failed: false,
            },
        );
        ui.add_space(14.);
        ui.label(RichText::new("Request skipped").size(20.).color(muted()));
    });
}

fn placeholder(ui: &mut Ui) {
    ui.add_space((ui.available_height() * 0.3).min(180.));
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(64., 64.), Sense::hover());
        paint_glyph(ui, Glyph::External, rect.center(), 56., palette().faint);
        ui.add_space(14.);
        ui.label(RichText::new("Click on the status code to view the response").color(muted()));
    });
}
