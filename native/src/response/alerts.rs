//! Bruno's ResponseAlertsSection: the script errors card
//! (ResponseErrorsCard), the icon that reopens it (ResponseErrorsIcon) and
//! the unresolved variables notice (UnresolvedVariablesInfo).

use super::timeline::PaneError;
use super::*;
use std::collections::{HashMap, HashSet};

/// Bruno's `useCopyToClipboard(1500)`.
const COPIED_FOR: Duration = Duration::from_millis(1500);
/// Longer name lists fold into a "{n} variables" button.
const MAX_INLINE_NAMES_LENGTH: usize = 40;
/// The card body's height until it fills the pane (10rem).
const CARD_BODY_HEIGHT: f32 = 160.;

#[derive(Default)]
pub struct Alerts {
    errors: Vec<PaneError>,
    unresolved: Vec<String>,
    /// Closed for this send; the next send opens the card again.
    closed: bool,
    full_pane: bool,
    expanded: HashSet<&'static str>,
    copied: HashMap<&'static str, Instant>,
    names_copied: Option<Instant>,
    /// The unresolved variables notice was dismissed.
    dismissed: bool,
    /// Errors whose stack trace is shown.
    stacks: HashSet<&'static str>,
    /// The source location clicked: the kind of script to open.
    jump: Option<&'static str>,
    /// Source locations open their script (not in the runner).
    navigable: bool,
}

impl Alerts {
    /// A new send's errors and unresolved variables; everything closed,
    /// expanded or dismissed for the last send starts over.
    pub fn set(&mut self, errors: Vec<PaneError>, unresolved: Vec<String>) {
        *self = Self {
            errors,
            unresolved,
            ..Self::default()
        };
    }

    /// Bruno's responseCleared: the notice goes, the errors card stays.
    /// One more error of this send, unless one of its kind is shown
    /// already (Bruno keeps one message per script kind).
    /// One error per script type, the latest kept (Bruno stores one
    /// message per type on the request), listed in Bruno's order.
    pub fn add_error(&mut self, error: PaneError) {
        match self.errors.iter_mut().find(|e| e.id == error.id) {
            Some(slot) => *slot = error,
            None => self.errors.push(error),
        }
        let order = |id: &str| {
            PaneError::SCRIPT_KINDS
                .iter()
                .position(|(kind, _)| *kind == id)
                .unwrap_or(usize::MAX)
        };
        self.errors.sort_by_key(|e| order(e.id));
    }

    pub fn clear_unresolved(&mut self) {
        self.unresolved.clear();
    }

    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }

    /// Bruno's `isCardClosed`: away from the Response tab the card counts
    /// as closed and its icon shows.
    pub fn card_closed(&self, response_tab: bool) -> bool {
        self.has_errors() && (!response_tab || self.closed)
    }

    pub fn full_pane(&self, response_tab: bool) -> bool {
        self.has_errors() && !self.card_closed(response_tab) && self.full_pane
    }

    /// Bruno's ResponseErrorsIcon: an alert icon and the count. True when
    /// pressed, to show the Response tab and open the card again.
    pub fn icon(&mut self, ui: &mut Ui) -> bool {
        let count = self.errors.len();
        let number = ui
            .painter()
            .layout_no_wrap(count.to_string(), bold(9.), red());
        let (rect, response) =
            ui.allocate_exact_size(vec2(22. + number.size().x, 24.), Sense::click());
        if response.hovered() {
            ui.painter().rect_filled(rect, 3, lift());
        }
        paint_glyph(
            ui,
            rect.left_center() + vec2(11., 0.),
            16.,
            red(),
            Glyph::Alert,
        );
        ui.painter()
            .galley(pos2(rect.left() + 19., rect.top() + 3.), number, red());
        let word = if count == 1 { "error" } else { "errors" };
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, true, format!("Show {count} {word}"))
        });
        if response.on_hover_text(format!("Show {word}")).clicked() {
            self.closed = false;
            return true;
        }
        false
    }

    /// The section above the Response tab's content: the card unless it
    /// is closed and the notice unless the card fills the pane.
    pub fn show(&mut self, ui: &mut Ui, navigable: bool) {
        self.navigable = navigable;
        let card = self.has_errors() && !self.closed;
        let notice = !self.full_pane(true) && !self.unresolved.is_empty() && !self.dismissed;
        if card {
            self.card(ui);
            ui.add_space(8.);
        }
        if notice {
            self.notice(ui);
            ui.add_space(8.);
        }
    }

    fn copy_button(&mut self, ui: &mut Ui, error: &PaneError) {
        let copied = self
            .copied
            .get(error.id)
            .is_some_and(|at| at.elapsed() < COPIED_FOR);
        let response = if copied {
            let (rect, response) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
            Icon::Check.paint(ui, rect.center(), 16., green());
            ui.ctx().request_repaint_after(Duration::from_millis(200));
            response.on_hover_text("Copy error")
        } else {
            glyph_button(ui, Glyph::Copy, "Copy error", true)
        };
        if response.clicked() {
            ui.ctx().copy_text(error.clipboard());
            self.copied.insert(error.id, Instant::now());
        }
    }

    fn card(&mut self, ui: &mut Ui) {
        let single = self.errors.len() == 1;
        let title = if single {
            self.errors[0].title.clone()
        } else {
            format!("{} errors", self.errors.len())
        };
        let fill = self.full_pane;
        Frame::new()
            .stroke(Stroke::new(1_f32, edge()))
            .corner_radius(4)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.set_height(38.);
                    ui.add_space(8.);
                    let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                    paint_glyph(ui, rect.center(), 16., red(), Glyph::Alert);
                    ui.add(
                        Label::new(RichText::new(&title).font(bold(13.)).color(red())).truncate(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(6.);
                        ui.spacing_mut().item_spacing.x = 2.;
                        if Icon::X.button(ui, "Close").clicked() {
                            self.closed = true;
                            self.full_pane = false;
                        }
                        let (glyph, tip) = if self.full_pane {
                            (Glyph::Shrink, "Restore height")
                        } else {
                            (Glyph::Grow, "Expand to full pane")
                        };
                        if glyph_button(ui, glyph, tip, true).clicked() {
                            self.full_pane = !self.full_pane;
                        }
                        if single {
                            let error = self.errors[0].clone();
                            self.copy_button(ui, &error);
                        } else {
                            let all = self.errors.iter().all(|e| self.expanded.contains(e.id));
                            let (glyph, tip) = if all {
                                (Glyph::Fold, "Collapse all")
                            } else {
                                (Glyph::Unfold, "Expand all")
                            };
                            if glyph_button(ui, glyph, tip, true).clicked() {
                                for error in &self.errors {
                                    if all {
                                        self.expanded.remove(error.id);
                                    } else {
                                        self.expanded.insert(error.id);
                                    }
                                }
                            }
                        }
                    });
                });
                let mut scroll = ScrollArea::vertical()
                    .id_salt("response-errors-body")
                    .auto_shrink([false, true]);
                if !fill {
                    scroll = scroll.max_height(CARD_BODY_HEIGHT);
                }
                scroll.show(ui, |ui| {
                    if single {
                        let error = self.errors[0].clone();
                        self.details(ui, &error);
                        return;
                    }
                    for error in self.errors.clone() {
                        self.row(ui, &error);
                    }
                });
            });
    }

    /// Bruno's CollapsibleError: chevron, label and, folded, the first line.
    fn row(&mut self, ui: &mut Ui, error: &PaneError) {
        let open = self.expanded.contains(error.id);
        let top = ui.cursor().top();
        ui.painter()
            .hline(ui.max_rect().x_range(), top, Stroke::new(1_f32, edge()));
        ui.horizontal(|ui| {
            ui.set_height(30.);
            let width = ui.available_width() - 30.;
            let (rect, response) = ui.allocate_exact_size(vec2(width, 30.), Sense::click());
            if response.hovered() || open {
                ui.painter().rect_filled(rect, 0, lift());
            }
            let icon = if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            icon.paint(ui, rect.left_center() + vec2(18., 0.), 14., muted());
            let label = ui
                .painter()
                .layout_no_wrap(error.label.into(), bold(12.), ink());
            let label_width = label.size().x;
            ui.painter().galley(
                pos2(rect.left() + 32., rect.center().y - label.size().y / 2.),
                label,
                ink(),
            );
            if !open {
                let room = (rect.right() - rect.left() - 32. - label_width - 12.).max(0.);
                let preview = ui.painter().layout(
                    error.preview().to_owned(),
                    FontId::monospace(12.),
                    muted(),
                    f32::INFINITY,
                );
                let clip = Rect::from_min_size(
                    pos2(rect.left() + 32. + label_width + 8., rect.top()),
                    vec2(room, rect.height()),
                );
                ui.painter().with_clip_rect(clip).galley(
                    pos2(clip.left(), rect.center().y - preview.size().y / 2.),
                    preview,
                    muted(),
                );
            }
            response.widget_info(|| {
                WidgetInfo::selected(WidgetType::CollapsingHeader, true, open, error.label)
            });
            let response = if open {
                response
            } else {
                response.on_hover_text(&error.message)
            };
            if response.clicked() {
                if open {
                    self.expanded.remove(error.id);
                } else {
                    self.expanded.insert(error.id);
                }
            }
            self.copy_button(ui, error);
        });
        if open {
            self.details(ui, error);
        }
    }

    /// The source location clicked since the last call, as the kind of
    /// script to open (Bruno's `useJumpToErrorSource`).
    pub fn take_jump(&mut self) -> Option<&'static str> {
        self.jump.take()
    }

    /// Bruno's ErrorDetails: the source label and `file:line` (a link to
    /// the script), the code around the line, `{type}: {message}` and the
    /// "Show/Hide stack trace" toggle; without a location, the message.
    fn details(&mut self, ui: &mut Ui, error: &PaneError) {
        let Some(context) = error.context.clone() else {
            details(ui, error);
            return;
        };
        Frame::new()
            .inner_margin(Margin {
                left: 12,
                right: 12,
                top: 2,
                bottom: 12,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(context.source_label())
                            .size(12.)
                            .color(muted()),
                    );
                    let location = context.location();
                    // A request's own scripts open in its tab.
                    if self.navigable && context.source_label() == "Request" {
                        let link = ui
                            .link(RichText::new(&location).monospace().size(12.).color(blue()))
                            .on_hover_text(format!("Open {location}"));
                        if link.clicked() {
                            self.jump = Some(error.id);
                        }
                    } else {
                        ui.label(RichText::new(&location).monospace().size(12.));
                    }
                });
                ui.add_space(4.);
                Frame::new()
                    .fill(lift())
                    .corner_radius(4)
                    .inner_margin(6)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (number, text, is_error) in &context.lines {
                            let marker = if *is_error { "> " } else { "  " };
                            let color = if *is_error { red() } else { ink() };
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    vec2(28., 16.),
                                    Label::new(
                                        RichText::new(number.to_string())
                                            .monospace()
                                            .size(11.)
                                            .color(muted()),
                                    ),
                                );
                                ui.label(
                                    RichText::new(format!("{marker}{text}"))
                                        .monospace()
                                        .size(12.)
                                        .color(color),
                                );
                            });
                        }
                    });
                ui.add_space(4.);
                ui.add(
                    Label::new(
                        RichText::new(format!("{}: {}", context.error_type, error.message))
                            .monospace()
                            .size(12.)
                            .color(red()),
                    )
                    .wrap()
                    .selectable(true),
                );
                if let Some(stack) = &context.stack {
                    let open = self.stacks.contains(error.id);
                    let label = if open {
                        "Hide stack trace"
                    } else {
                        "Show stack trace"
                    };
                    let toggle = ui.horizontal(|ui| {
                        let (rect, icon) = ui.allocate_exact_size(vec2(14., 16.), Sense::click());
                        let chevron = if open {
                            Icon::ChevronDown
                        } else {
                            Icon::ChevronRight
                        };
                        chevron.paint(ui, rect.center(), 12., muted());
                        let button = ui.add(
                            Button::new(RichText::new(label).size(12.).color(muted())).frame(false),
                        );
                        icon.clicked() || button.clicked()
                    });
                    if toggle.inner {
                        if open {
                            self.stacks.remove(error.id);
                        } else {
                            self.stacks.insert(error.id);
                        }
                    }
                    if open {
                        ui.add(
                            Label::new(RichText::new(stack).monospace().size(11.).color(muted()))
                                .selectable(true),
                        );
                    }
                }
            });
    }

    /// Bruno's UnresolvedVariablesInfo.
    fn notice(&mut self, ui: &mut Ui) {
        let names = self.unresolved.clone();
        let inline = names.join(", ").chars().count() <= MAX_INLINE_NAMES_LENGTH;
        Frame::new()
            .stroke(Stroke::new(1_f32, edge()))
            .corner_radius(4)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(16., 18.), Sense::hover());
                    paint_glyph(ui, rect.center(), 16., muted(), Glyph::Info);
                    let width = ui.available_width() - 28.;
                    ui.allocate_ui_with_layout(
                        vec2(width, 18.),
                        Layout::left_to_right(Align::Center).with_main_wrap(true),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 0.;
                            if inline {
                                ui.label(
                                    "This request uses variables that could not be resolved: ",
                                );
                                for (i, name) in names.iter().enumerate() {
                                    if i > 0 {
                                        ui.label(", ");
                                    }
                                    code(ui, name);
                                }
                                ui.label(".");
                            } else {
                                ui.label("This request uses ");
                                self.count(ui, &names);
                                ui.label(" that could not be resolved.");
                            }
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if Icon::X
                            .button(ui, "Dismiss unresolved variables info")
                            .clicked()
                        {
                            self.dismissed = true;
                        }
                    });
                });
            });
    }

    /// The "{n} variables" button and its popover of names.
    fn count(&mut self, ui: &mut Ui, names: &[String]) {
        let word = if names.len() == 1 {
            "variable"
        } else {
            "variables"
        };
        let button = ui
            .add(
                Label::new(RichText::new(format!("{} {word}", names.len())).color(blue()))
                    .sense(Sense::click()),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let copied = self
            .names_copied
            .is_some_and(|at| at.elapsed() < COPIED_FOR);
        let mut copy = false;
        button.on_hover_ui(|ui| {
            ui.set_max_width(260.);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Unresolved variables").font(bold(12.)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let tip = if copied {
                        "Copied"
                    } else {
                        "Copy variable names"
                    };
                    let response = if copied {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(22., 22.), Sense::click());
                        Icon::Check.paint(ui, rect.center(), 14., green());
                        response.on_hover_text(tip)
                    } else {
                        glyph_button(ui, Glyph::Copy, tip, true)
                    };
                    response.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            true,
                            "Copy unresolved variable names",
                        )
                    });
                    copy = response.clicked();
                });
            });
            ScrollArea::vertical().max_height(200.).show(ui, |ui| {
                for name in names {
                    code(ui, name);
                }
            });
        });
        if copy {
            ui.ctx().copy_text(names.join("\n"));
            self.names_copied = Some(Instant::now());
        }
        if copied {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
    }
}

/// A variable name set like Bruno's `<code>`.
fn code(ui: &mut Ui, name: &str) {
    ui.label(
        RichText::new(name)
            .monospace()
            .size(11.)
            .background_color(lift()),
    );
}

/// Bruno's ErrorDetails for an error without a source location: the
/// message in red. This app's script engine reports no file, line or
/// stack, so the source link, code snippet and stack toggle never show.
fn details(ui: &mut Ui, error: &PaneError) {
    Frame::new()
        .inner_margin(Margin {
            left: 12,
            right: 12,
            top: 2,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.add(
                Label::new(
                    RichText::new(&error.message)
                        .monospace()
                        .size(12.)
                        .color(red()),
                )
                .wrap()
                .selectable(true),
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn errors() -> Vec<PaneError> {
        vec![
            PaneError::script("pre-request", "boom\nat line 2"),
            PaneError::script("test", "bad"),
        ]
    }

    #[test]
    fn the_card_closes_per_send_and_counts_as_closed_off_the_response_tab() {
        let mut alerts = Alerts::default();
        assert!(!alerts.card_closed(true) && !alerts.card_closed(false));
        alerts.set(errors(), vec![]);
        assert!(!alerts.card_closed(true));
        assert!(alerts.card_closed(false), "other tabs show the icon");
        alerts.full_pane = true;
        assert!(alerts.full_pane(true) && !alerts.full_pane(false));
        alerts.closed = true;
        alerts.full_pane = false;
        assert!(alerts.card_closed(true));
        alerts.set(errors(), vec!["a".into()]);
        assert!(!alerts.card_closed(true) && !alerts.dismissed);
        assert_eq!(errors()[0].preview(), "boom");
        assert_eq!(errors()[1].title, "Test Script Error");
    }

    #[test]
    fn every_alert_draws() {
        let ctx = Context::default();
        crate::theme::install(&ctx);
        for (errors, names) in [
            (errors(), vec!["a".to_owned(), "b".to_owned()]),
            (
                errors()[..1].to_vec(),
                vec!["a_very_long_variable_name".to_owned(); 3],
            ),
            (vec![], vec!["x".to_owned()]),
        ] {
            let mut alerts = Alerts::default();
            alerts.set(errors, names);
            alerts.expanded.insert("test");
            for full in [false, true] {
                alerts.full_pane = full;
                let _ = ctx.run(RawInput::default(), |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        alerts.show(ui, true);
                        let _ = alerts.icon(ui);
                    });
                });
            }
        }
    }
}

#[cfg(test)]
#[path = "alerts_qa_tests.rs"]
mod qa_tests;
