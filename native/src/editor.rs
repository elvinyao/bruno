use crate::theme::*;
use bruno_files::{Field, Request};
use eframe::egui::*;

mod oauth1;

#[derive(Default, Copy, Clone, PartialEq, Eq, Hash)]
pub enum Section {
    #[default]
    Params,
    Headers,
    Auth,
    Vars,
    Body,
    Pre,
    Post,
    Assertions,
    Tests,
    Settings,
}

fn table(ui: &mut Ui, rows: &mut Vec<Field>) -> bool {
    let mut changed = false;
    let mut remove = None;
    let width = (ui.available_width() - 78.).max(170.);
    ui.horizontal(|ui| {
        ui.add_space(24.);
        ui.allocate_ui(vec2(width * 0.37, 20.), |ui| {
            ui.set_min_width(width * 0.37);
            section(ui, "NAME");
        });
        section(ui, "VALUE");
    });
    for (i, field) in rows.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                changed |= ui.checkbox(&mut field.enabled, "").changed();
                changed |= ui
                    .add(
                        TextEdit::singleline(&mut field.name)
                            .desired_width(width * 0.37 - 8.)
                            .hint_text("Key"),
                    )
                    .changed();
                changed |= ui
                    .add(
                        TextEdit::singleline(&mut field.value)
                            .desired_width(width * 0.63 - 8.)
                            .hint_text("Value or {{variable}}"),
                    )
                    .changed();
                if ui.small_button("×").on_hover_text("Remove row").clicked() {
                    remove = Some(i);
                }
            })
        });
    }
    if let Some(i) = remove {
        rows.remove(i);
        changed = true;
    }
    if ui.button("+  Add row").clicked() {
        rows.push(Field::default());
        changed = true;
    }
    changed
}

pub(crate) fn code(ui: &mut Ui, text: &mut String, hint: &str) -> bool {
    let height = ui.available_height().max(84.);
    let width = ui.available_width();
    ui.horizontal_top(|ui| {
        let lines = text.bytes().filter(|c| *c == b'\n').count() + 1;
        let line_height = ui.text_style_height(&TextStyle::Monospace);
        let origin = ui.cursor().min + vec2(35., 2.);
        let visible = ui.clip_rect();
        let first = ((visible.top() - origin.y) / line_height).max(0.) as usize;
        let last = (((visible.bottom() - origin.y) / line_height).ceil() as usize).min(lines);
        for i in first..last {
            ui.painter().text(
                origin + vec2(0., line_height * i as f32),
                Align2::RIGHT_TOP,
                (i + 1).to_string(),
                FontId::monospace(13.),
                MUTED,
            );
        }
        ui.add_space(42.);
        ui.add(
            TextEdit::multiline(text)
                .code_editor()
                .frame(false)
                .hint_text(hint)
                .desired_width(f32::INFINITY)
                .min_size(vec2((width - 54.).max(100.), height)),
        )
        .changed()
    })
    .inner
}

fn auth_panel(ui: &mut Ui, req: &mut Request, oauth: &mut crate::oauth2::Controls<'_>) -> bool {
    let mut changed = false;
    let before = req.auth_type.clone();
    ComboBox::from_id_salt("authorization")
        .selected_text(&before)
        .show_ui(ui, |ui| {
            for mode in [
                "none", "inherit", "basic", "bearer", "apikey", "oauth1", "oauth2",
            ] {
                changed |= ui
                    .selectable_value(&mut req.auth_type, mode.into(), mode)
                    .changed();
            }
        });
    if before != req.auth_type {
        let names: &[&str] = match req.auth_type.as_str() {
            "basic" => &["username", "password"],
            "bearer" => &["token"],
            "apikey" => &["key", "value", "placement"],
            _ => &[],
        };
        req.auth = names
            .iter()
            .map(|&name| Field {
                name: name.into(),
                value: if name == "placement" {
                    "header".into()
                } else {
                    String::new()
                },
                enabled: true,
            })
            .collect();
        if req.auth_type == "oauth2" {
            req.auth = crate::oauth2::defaults();
        }
    }
    if matches!(req.auth_type.as_str(), "oauth2" | "inherit") {
        return oauth.show(ui, req) || changed;
    }
    if req.auth_type == "oauth1" {
        return oauth1::panel(ui, &mut req.auth) || changed;
    }
    Grid::new("auth").show(ui, |ui| {
        for field in &mut req.auth {
            ui.label(&field.name);
            if field.name == "placement" {
                ui.horizontal(|ui| {
                    for mode in ["header", "query"] {
                        changed |= ui
                            .selectable_value(&mut field.value, mode.into(), mode)
                            .changed();
                    }
                });
            } else {
                let mask = matches!(field.name.as_str(), "password" | "token" | "value")
                    && !field.value.starts_with("{{");
                changed |= ui
                    .add(
                        TextEdit::singleline(&mut field.value)
                            .password(mask)
                            .hint_text("Value or {{variable}}")
                            .desired_width(350.),
                    )
                    .changed();
            }
            ui.end_row();
        }
    });
    changed
}

pub fn editor(
    ui: &mut Ui,
    req: &mut Request,
    selected: &mut Section,
    uploads: &mut crate::uploads::Uploads,
    oauth: &mut crate::oauth2::Controls<'_>,
    graphql: &mut crate::graphql::Panel,
    running: bool,
) -> bool {
    use Section::*;
    ui.horizontal_wrapped(|ui| {
        let tabs = [
            (Params, "Params", req.params.len()),
            (Headers, "Headers", req.headers.len()),
            (Auth, "Auth", 0),
            (
                Body,
                if req.body_type == "graphql" {
                    "GraphQL"
                } else {
                    "Body"
                },
                0,
            ),
            (Vars, "Vars", 0),
            (Pre, "Pre", 0),
            (Post, "Post", 0),
            (Assertions, "Assert", req.assertions.len()),
            (Tests, "Tests", 0),
            (Settings, "Settings", 0),
        ];
        for (s, title, count) in tabs {
            let label = if count == 0 {
                title.into()
            } else {
                format!("{title}  {count}")
            };
            if tab(ui, &label, *selected == s).clicked() {
                *selected = s;
            }
        }
    });
    ui.separator();
    let mut edited = false;
    if *selected == Body {
        ui.horizontal_wrapped(|ui| {
            section(ui, "FORMAT");
            ComboBox::from_id_salt("format")
                .selected_text(&req.body_type)
                .show_ui(ui, |ui| {
                    for kind in [
                        "none",
                        "json",
                        "text",
                        "xml",
                        "formUrlEncoded",
                        "multipartForm",
                        "file",
                        "sparql",
                    ] {
                        edited |= ui
                            .selectable_value(&mut req.body_type, kind.into(), kind)
                            .changed();
                    }
                    edited |= graphql_choice(ui, req);
                });
            if req.body_type == "graphql" {
                edited |= graphql.toolbar(ui, req, running);
            }
        });
        if req.body_type == "graphql" {
            return graphql.show(ui, req) || edited;
        }
    }
    ui.push_id(*selected, |ui| {
        ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                edited |= match selected {
                    Params => {
                        section(ui, "QUERY");
                        let changed = ui.push_id("query", |ui| table(ui, &mut req.params)).inner;
                        if changed {
                            crate::query::from_table(req);
                        }
                        ui.separator();
                        section(ui, "PATH");
                        let path_changed = ui
                            .push_id("path", |ui| table(ui, &mut req.path_params))
                            .inner;
                        changed || path_changed
                    }
                    Headers => table(ui, &mut req.headers),
                    Auth => auth_panel(ui, req, oauth),
                    Vars => table(ui, &mut req.vars),
                    Settings => {
                        let settings = &mut req.settings;
                        let mut changed = false;
                        ui.horizontal(|ui|{
                            ui.label("Timeout");
                            changed |= ui.add(DragValue::new(&mut settings.timeout_ms)
                                .suffix(" ms").speed(100)).changed();
                            ui.weak("0 disables the timeout");
                        });
                        changed |= ui.checkbox(&mut settings.follow_redirects,"Follow redirects").changed();
                        ui.add_enabled_ui(settings.follow_redirects,|ui|{
                            ui.horizontal(|ui|{
                                ui.label("Maximum redirects");
                                changed |= ui.add(DragValue::new(&mut settings.max_redirects)).changed();
                            });
                            changed |= ui.checkbox(&mut settings.forward_authorization,
                                "Keep Authorization on same-origin redirects").changed();
                        });
                        changed
                    }
                    Assertions => {
                        ui.weak("Enter a response expression and condition, e.g. res.status and eq 200.");
                        table(ui, &mut req.assertions)
                    }
                    Body if req.body_type == "none" => {
                        ui.weak("Select a format to add a request body.");
                        false
                    }
                    Body if req.body_type == "formUrlEncoded" => table(ui, &mut req.form),
                    Body if matches!(req.body_type.as_str(), "multipartForm" | "file") => uploads.editor(ui, req, oauth.root),
                    Body => code(ui, &mut req.body, "Request body"),
                    Pre => code(
                        ui,
                        &mut req.pre_script,
                        "// Runs before sending the request",
                    ),
                    Post => code(
                        ui,
                        &mut req.post_script,
                        "// Runs after receiving the response",
                    ),
                    Tests => code(
                        ui,
                        &mut req.tests,
                        "// test(\"Status\", () => expect(res.getStatus()).to.equal(200))",
                    ),
                };
            });
    });
    edited
}

fn graphql_choice(ui: &mut Ui, req: &mut Request) -> bool {
    let active = req.body_type == "graphql";
    if ui.selectable_label(active, "GraphQL").clicked() && !active {
        req.body_type = "graphql".into();
        req.method = "POST".into();
        return true;
    }
    false
}

pub fn request_bar(ui: &mut Ui, req: &mut Request, running: bool) -> (bool, bool) {
    let mut edited = false;
    let mut send = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 31.;
        ComboBox::from_id_salt("method")
            .width(90.)
            .selected_text(
                RichText::new(&req.method)
                    .color(method_color(&req.method))
                    .strong(),
            )
            .show_ui(ui, |ui| {
                for method in ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"] {
                    if req.body_type == "graphql" && !matches!(method, "GET" | "POST") {
                        continue;
                    }
                    edited |= ui
                        .selectable_value(
                            &mut req.method,
                            method.into(),
                            RichText::new(method).color(method_color(method)),
                        )
                        .changed();
                }
                if req.body_type != "graphql" {
                    ui.separator();
                    edited |= graphql_choice(ui, req);
                }
            });
        let width = ui.available_width() - 90.;
        let url = ui.add_sized(
            [width, 31.],
            TextEdit::singleline(&mut req.url)
                .hint_text("https://api.example.com/users")
                .font(TextStyle::Monospace)
                .vertical_align(Align::Center),
        );
        edited |= url.changed();
        if url.changed() {
            crate::query::from_url(req);
        }
        send = primary(ui, if running { "Cancel" } else { "Send" })
            .on_hover_text("Ctrl / Cmd + Enter")
            .clicked()
            || (url.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
    });
    (edited, send)
}
