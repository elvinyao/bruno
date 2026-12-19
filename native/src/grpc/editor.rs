use super::{
    document::{auth_keys, Request, PHASES},
    edit_messages, edit_metadata, theme, Workspace,
};
use eframe::egui::{ComboBox, ScrollArea, Ui};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Messages,
    Metadata,
    Auth,
    Scripts,
}

pub(super) const TABS: [(Tab, &str); 4] = [
    (Tab::Messages, "Messages"),
    (Tab::Metadata, "Metadata"),
    (Tab::Auth, "Auth"),
    (Tab::Scripts, "Scripts"),
];

impl Workspace {
    pub(super) fn edit_request(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for (tab, label) in TABS {
                if theme::tab(ui, label, self.tab == tab).clicked() {
                    self.tab = tab;
                }
            }
        });
        ui.separator();
        let request = &mut self.doc.request;
        ui.add_enabled_ui(
            self.job.is_none() || self.tab == Tab::Messages,
            |ui| match self.tab {
                Tab::Messages => edit_messages(ui, &mut request.messages, &mut self.selected),
                Tab::Metadata => edit_metadata(ui, &mut request.metadata),
                Tab::Auth => auth(ui, request),
                Tab::Scripts => scripts(ui, request, &mut self.script_phase),
            },
        );
    }
}

fn auth(ui: &mut Ui, request: &mut Request) {
    const MODES: [(&str, &str); 7] = [
        ("none", "None"),
        ("inline", "Inline metadata"),
        ("inherit", "Inherit"),
        ("basic", "Basic"),
        ("bearer", "Bearer"),
        ("apikey", "API key (header)"),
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
