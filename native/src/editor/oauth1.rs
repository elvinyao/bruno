use bruno_files::{Field, OAUTH1_FIELDS};
use bruno_http::OAuth1;
use eframe::egui::{ComboBox, Grid, TextEdit, Ui};

// Sparse files can omit every optional field. Add a row only on an actual edit.
pub(super) fn panel(ui: &mut Ui, fields: &mut Vec<Field>) -> bool {
    let mut changed = false;
    Grid::new("oauth1").show(ui, |ui| {
        for &name in OAUTH1_FIELDS {
            let mut missing = Field {
                description: String::new(),
                name: name.into(),
                ..Default::default()
            };
            let field = fields
                .iter_mut()
                .find(|f| f.name == name)
                .unwrap_or(&mut missing);
            ui.label(name);
            let edited = edit(ui, name, &mut field.value);
            ui.end_row();
            if edited {
                changed = true;
                if !fields.iter().any(|field| field.name == name) {
                    fields.push(missing);
                }
            }
        }
    });
    changed
}

fn edit(ui: &mut Ui, name: &str, value: &mut String) -> bool {
    match name {
        "signatureMethod" | "placement" => {
            let options = if name == "signatureMethod" {
                OAuth1::METHODS
            } else {
                &["header", "query", "body"]
            };
            let selected = if value.is_empty() {
                options[0]
            } else {
                value.as_str()
            };
            let mut changed = false;
            ComboBox::from_id_salt(name)
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for &option in options {
                        changed |= ui
                            .selectable_value(value, option.to_owned(), option)
                            .changed();
                    }
                });
            if name == "placement" && value == "body" {
                ui.end_row();
                ui.label("");
                ui.weak("Replaces a non-form body with an OAuth form.");
            }
            changed
        }
        "includeBodyHash" => {
            let mut checked = value == "true";
            let changed = ui.checkbox(&mut checked, "Hash non-form bodies").changed();
            if changed {
                *value = checked.to_string();
            }
            changed
        }
        _ => {
            let hint = match name {
                "timestamp" | "nonce" => "Generated on send",
                "privateKey" => "PEM, {{variable}} or @file(path)",
                "version" => "1.0",
                _ => "Value or {{variable}}",
            };
            let mask = matches!(
                name,
                "consumerSecret" | "accessToken" | "accessTokenSecret" | "privateKey" | "verifier"
            ) && !(name == "privateKey"
                && (value.starts_with("{{") || value.starts_with("@file(")));
            if name == "privateKey" {
                ui.horizontal(|ui| {
                    let input = TextEdit::multiline(value).desired_rows(2);
                    let mut changed = ui
                        .add(input.hint_text(hint).password(mask).desired_width(350.))
                        .changed();
                    // A file reference (Bruno's privateKeyType 'file') shows
                    // no SensitiveFieldWarning.
                    if !is_file_reference(value) {
                        changed |= crate::sensitive::icon(ui, value);
                    }
                    changed
                })
                .inner
            } else if matches!(name, "accessToken" | "verifier") {
                // Masked, but not among Bruno's sensitive OAuth 1 fields.
                crate::theme::masked_edit(ui, name, value, hint, 350.).changed()
            } else if mask {
                crate::theme::secret_edit(ui, name, value, hint, 350.).changed()
            } else {
                ui.add(
                    TextEdit::singleline(value)
                        .hint_text(hint)
                        .desired_width(350.),
                )
                .changed()
            }
        }
    }
}

/// `@file(path)`, as bru-lang reads a private key file reference.
fn is_file_reference(value: &str) -> bool {
    value.starts_with("@file(") && value.ends_with(')')
}
