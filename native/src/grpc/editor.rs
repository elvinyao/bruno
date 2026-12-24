use super::{
    document::{auth_keys, Request, PHASES},
    edit_metadata, theme, Workspace,
};
use crate::theme::Mark;
use eframe::egui::{ComboBox, ScrollArea, Ui};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Messages,
    Metadata,
    Auth,
    Scripts,
    Docs,
}

/// Bruno's `GrpcRequestPane` tabs.
pub(super) const TABS: [(Tab, &str); 5] = [
    (Tab::Messages, "Message"),
    (Tab::Metadata, "Metadata"),
    (Tab::Auth, "Auth"),
    (Tab::Scripts, "Script"),
    (Tab::Docs, "Docs"),
];

impl Workspace {
    pub(super) fn edit_request(
        &mut self,
        ui: &mut Ui,
        rt: &tokio::runtime::Runtime,
        root: Option<&std::path::Path>,
        selection: &crate::workspace::Selection,
    ) {
        let streaming = self.client_streaming();
        ui.horizontal_wrapped(|ui| {
            let request = &self.doc.request;
            for (tab, label) in TABS {
                let mark = match tab {
                    Tab::Messages if streaming => Mark::Count(request.messages.len()),
                    Tab::Messages if !request.messages.is_empty() => Mark::Dot,
                    Tab::Metadata => {
                        match request.metadata.iter().filter(|r| !r.disabled).count() {
                            0 => Mark::None,
                            n => Mark::Count(n),
                        }
                    }
                    Tab::Auth if !matches!(request.auth.as_str(), "" | "none") => Mark::Dot,
                    Tab::Scripts if !request.scripts.is_empty() => Mark::Dot,
                    Tab::Docs if !request.docs.is_empty() => Mark::Dot,
                    _ => Mark::None,
                };
                if theme::tab_marked(ui, label, self.tab == tab, mark).clicked() {
                    self.tab = tab;
                }
            }
            if self.tab == Tab::Docs {
                ui.with_layout(
                    eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                    |ui| crate::editor::docs_toggle(ui, &mut self.docs_editing),
                );
            }
        });
        ui.separator();
        if self.tab == Tab::Messages {
            self.edit_messages(ui);
            return;
        }
        if self.tab == Tab::Docs {
            // Docs do not touch the call: editable while it runs.
            ScrollArea::vertical()
                .id_salt("grpc-docs")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    crate::editor::docs_editor(
                        ui,
                        &mut self.doc.request.docs,
                        &mut self.docs_editing,
                    );
                });
            return;
        }
        let calling = self.job_is(super::JobKind::Call);
        let request = &mut self.doc.request;
        let oauth = &mut self.oauth;
        let engine = self.engine.as_ref();
        let path = self.doc.path.clone();
        ui.add_enabled_ui(!calling, |ui| match self.tab {
            Tab::Messages | Tab::Docs => {}
            Tab::Metadata => edit_metadata(ui, &mut request.metadata),
            Tab::Auth => {
                auth(ui, request);
                if request.auth == "oauth2" {
                    let vars = request
                        .vars
                        .iter()
                        .map(|(name, value)| bruno_files::Field {
                            name: name.clone(),
                            value: value.clone(),
                            ..Default::default()
                        })
                        .collect();
                    ScrollArea::vertical()
                        .id_salt("grpc-oauth2")
                        .show(ui, |ui| {
                            crate::oauth2::protocol_settings(
                                ui,
                                oauth,
                                engine,
                                rt,
                                root,
                                path.as_deref(),
                                selection,
                                &mut request.auth_fields,
                                vars,
                            );
                        });
                }
            }
            Tab::Scripts => scripts(ui, request, &mut self.script_phase),
        });
    }
}

fn auth(ui: &mut Ui, request: &mut Request) {
    const MODES: [(&str, &str); 8] = [
        ("none", "None"),
        ("inline", "Inline metadata"),
        ("inherit", "Inherit"),
        ("basic", "Basic"),
        ("bearer", "Bearer"),
        ("apikey", "API key (header)"),
        ("oauth2", "OAuth 2.0"),
        ("wsse", "WSSE Auth"),
    ];
    let current = match request.auth.as_str() {
        "" => "none",
        "apiKey" => "apikey",
        other => other,
    };
    let label = MODES
        .iter()
        .find(|(key, _)| *key == current)
        .map_or(current, |(_, label)| *label);
    let mut choice = None;
    ComboBox::from_id_salt("grpc-auth-mode")
        .selected_text(label)
        .show_ui(ui, |ui| {
            for (mode, label) in MODES {
                if ui.selectable_label(mode == current, label).clicked() && mode != current {
                    choice = Some(mode);
                }
            }
        });
    if let Some(mode) = choice {
        request.set_auth(mode);
    }
    match request.auth.as_str() {
        "inline" => {
            ui.weak("Set authorization in Metadata.");
        }
        "inherit" => {
            ui.weak("Use the nearest folder or collection authorization.");
        }
        "" | "none" => {}
        other if auth_keys(other).is_empty() => {
            ui.weak("This saved authorization mode is unsupported.");
        }
        _ => {}
    }
    if request.auth == "oauth2" {
        // The OAuth 2.0 pane draws its own settings.
        return;
    }
    ScrollArea::vertical()
        .id_salt("grpc-auth-fields")
        .show(ui, |ui| {
            for &name in auth_keys(&request.auth) {
                let field = request.auth_fields.iter().find(|f| f.name == name);
                let mut value = field.map(|f| f.value.clone()).unwrap_or_default();
                if name == "placement" {
                    if !matches!(value.as_str(), "" | "header" | "headers") {
                        ui.label("gRPC supports header placement only.");
                        if ui.button("Use header").clicked() {
                            request.set_auth_field(name, "header".into());
                        }
                    }
                    continue;
                }
                let label = match name {
                    "username" => "Username",
                    "password" => "Password",
                    "key" => "Header name",
                    "value" => "Header value",
                    _ => "Token",
                };
                ui.label(label);
                if field.is_some_and(|f| !f.enabled) {
                    ui.weak("Disabled in source. Editing enables this field.");
                }
                let response = if matches!(name, "password" | "token" | "value") {
                    let width = ui.available_width();
                    crate::theme::secret_edit(
                        ui,
                        ("grpc-auth", name),
                        &mut value,
                        "{{variable}}",
                        width,
                    )
                } else {
                    let width = ui.available_width();
                    crate::codeedit::var_field(
                        ui,
                        crate::codeedit::VarText::new(&mut value)
                            .id(ui.id().with(("grpc-auth", name)))
                            .hint("{{variable}}"),
                        width,
                    )
                };
                if response.changed() {
                    request.set_auth_field(name, value);
                }
            }
        });
}

fn scripts(ui: &mut Ui, request: &mut Request, index: &mut usize) {
    ui.horizontal_wrapped(|ui| {
        ComboBox::from_id_salt("grpc-hook-phase")
            .selected_text(PHASES[*index].1)
            .show_ui(ui, |ui| {
                for (i, (phase, label)) in PHASES.iter().enumerate() {
                    let text = if request.scripts.contains_key(*phase) {
                        format!("{label}  •")
                    } else {
                        label.to_string()
                    };
                    ui.selectable_value(index, i, text);
                }
            });
        let phase = PHASES[*index].0;
        if request.scripts.contains_key(phase) && ui.button("Remove").clicked() {
            request.scripts.remove(phase);
        }
    });
    let phase = PHASES[*index].0;
    let mut draft = String::new();
    let source = request.scripts.get_mut(phase).unwrap_or(&mut draft);
    let script = crate::codeedit::Script::grpc(phase)
        .unwrap_or(crate::codeedit::Script::GrpcBeforeCallStart);
    ScrollArea::vertical()
        .id_salt(("grpc-script", phase))
        .show(ui, |ui| {
            ui.push_id(("grpc-code", phase), |ui| {
                crate::codeedit::script(ui, source, "Write a JavaScript hook here…", script);
            });
        });
    if !draft.is_empty() {
        request.scripts.insert(phase.into(), draft);
    }
}
