//! New Request › From cURL: Bruno's cURL text box with its HTTP / GraphQL
//! type, detected from the command and changeable, and the request name.
use super::{detect_graphql, is_curl, request_from_curl};
use crate::theme::*;
use bruno_files::Request;
use eframe::egui::*;

#[derive(Default)]
pub struct Dialog {
    pub open: bool,
    command: String,
    name: String,
    graphql: bool,
    detect: Detect,
    /// Create was pressed with an invalid command.
    invalid: bool,
    focus: bool,
}

impl Dialog {
    /// Open the dialog, with `text` in the box when it is a cURL command.
    pub fn open_with(&mut self, text: Option<String>) {
        *self = Self {
            open: true,
            name: "Untitled".into(),
            focus: true,
            ..Default::default()
        };
        if let Some(text) = text.filter(|t| is_curl(t)) {
            self.command = text;
            if let Some(graphql) = detect_graphql(&self.command) {
                self.graphql = graphql;
            }
        }
    }

    /// Draw the dialog; the new request when Create succeeds.
    pub fn show(&mut self, ctx: &Context) -> Option<Request> {
        if !self.open {
            return None;
        }
        // Bruno's `identifyCurlRequestType` on every change, once typing
        // rests, so a long command never parses on each key.
        if self.detect.due(ctx) {
            if let Some(graphql) = detect_graphql(&self.command) {
                self.graphql = graphql;
            }
        }
        let mut created = None;
        let mut close = false;
        let modal = Modal::new(Id::new("new-request-curl")).show(ctx, |ui| {
            ui.set_width(520.);
            ui.heading("New Request");
            ui.add_space(8.);
            ui.label(RichText::new("Request Name").strong());
            ui.add(
                TextEdit::singleline(&mut self.name)
                    .desired_width(f32::INFINITY)
                    .id(Id::new("curl-request-name")),
            );
            ui.add_space(8.);
            ui.horizontal(|ui| {
                ui.label(RichText::new("cURL Command").strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ComboBox::from_id_salt("curl-request-type")
                        .selected_text(if self.graphql { "GraphQL" } else { "HTTP" })
                        .width(96.)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.graphql, false, "HTTP");
                            ui.selectable_value(&mut self.graphql, true, "GraphQL");
                        });
                });
            });
            let text = ui.add(
                TextEdit::multiline(&mut self.command)
                    .id(Id::new("curl-command"))
                    .code_editor()
                    .hint_text("Enter cURL request here..")
                    .desired_rows(8)
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut self.focus) {
                text.request_focus();
            }
            if text.changed() {
                self.invalid = false;
                self.detect.changed(ui.ctx());
            }
            if self.invalid {
                ui.colored_label(red(), invalid_message(&self.command));
            }
            ui.add_space(8.);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary(ui, "Create").clicked() {
                        match request_from_curl(&self.command, self.graphql) {
                            Some(mut req) => {
                                let name = self.name.trim();
                                req.name = if name.is_empty() {
                                    "Untitled".into()
                                } else {
                                    name.to_owned()
                                };
                                created = Some(req);
                            }
                            None => self.invalid = true,
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        });
        if modal.should_close() || close || created.is_some() {
            self.open = false;
        }
        created
    }
}

/// The error under a cURL box whose command did not import.
pub fn invalid_message(command: &str) -> &'static str {
    if command.trim().is_empty() {
        "curlCommand is required"
    } else if command.len() > super::MAX_COMMAND {
        "cURL command is too long (over 1 MiB)"
    } else {
        "Invalid cURL Command"
    }
}

/// How long the cURL box rests before its type is detected again.
pub const DETECT_DELAY: f64 = 0.25;

/// Debounced type detection for a cURL text box.
#[derive(Default)]
pub struct Detect {
    changed_at: Option<f64>,
}

impl Detect {
    /// The text changed now.
    pub fn changed(&mut self, ctx: &Context) {
        self.changed_at = Some(ctx.input(|i| i.time));
    }

    /// True once the text has rested for [`DETECT_DELAY`] since its last
    /// change; until then a repaint is asked for.
    pub fn due(&mut self, ctx: &Context) -> bool {
        let Some(at) = self.changed_at else {
            return false;
        };
        let rested = ctx.input(|i| i.time) - at;
        if rested >= DETECT_DELAY {
            self.changed_at = None;
            true
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(DETECT_DELAY - rested));
            false
        }
    }
}

#[cfg(test)]
impl Dialog {
    pub fn graphql_for_test(&self) -> bool {
        self.graphql
    }
}
