use crate::theme::*;
use bruno_files::{Field, Request};
use eframe::egui::*;

mod oauth1;

#[derive(Default, Copy, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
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

#[derive(Default)]
struct TableEdit {
    data: bool,
    description: bool,
}

impl TableEdit {
    fn changed(&self) -> bool {
        self.data || self.description
    }
}

fn table(ui: &mut Ui, rows: &mut Vec<Field>, descriptions: bool) -> TableEdit {
    let mut edit_result = TableEdit::default();
    let mut remove = None;
    let width = ui
        .available_width()
        .max(if descriptions { 324. } else { 265. });
    let key_width = (width - 64.) * if descriptions { 0.23 } else { 0.4 };
    let mut blank = Field::default();
    let count = rows.len();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let (header, _) = ui.allocate_exact_size(vec2(width, 30.), Sense::hover());
        let painter = ui.painter().clone();
        painter.rect_filled(
            header,
            CornerRadius {
                nw: 5,
                ne: 5,
                ..Default::default()
            },
            RAIL,
        );
        let key_x = header.left() + 30.;
        let value_x = key_x + key_width;
        let end = header.right() - 34.;
        let description_x = if descriptions {
            end - (width - 64.) * 0.32
        } else {
            end
        };
        let headings = [
            (key_x, "Name"),
            (value_x, "Value"),
            (description_x, "Description"),
        ];
        for &(x, label) in &headings[..if descriptions { 3 } else { 2 }] {
            painter.text(
                pos2(x + 6., header.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(13.),
                MUTED,
            );
        }
        let mut area = header;
        for (i, field) in rows
            .iter_mut()
            .chain(std::iter::once(&mut blank))
            .enumerate()
        {
            let (rect, _) = ui.allocate_exact_size(vec2(width, 34.), Sense::hover());
            area = area.union(rect);
            painter.hline(rect.x_range(), rect.top(), Stroke::new(1_f32, LIFT));
            if i < count {
                let checkbox =
                    Rect::from_center_size(rect.left_center() + vec2(15., 0.), vec2(18., 20.));
                edit_result.data |= ui
                    .put(checkbox, Checkbox::without_text(&mut field.enabled))
                    .changed();
                let del =
                    Rect::from_center_size(rect.right_center() - vec2(17., 0.), vec2(25., 26.));
                let response = ui.interact(del, ui.id().with(("delete", i)), Sense::click());
                Icon::Trash.paint(
                    ui,
                    del.center(),
                    15.,
                    if response.hovered() { RED } else { MUTED },
                );
                if response.on_hover_text("Remove row").clicked() {
                    remove = Some(i);
                }
            }
            for (x, end, hint, value) in [
                (key_x, value_x, "Name", &mut field.name),
                (value_x, description_x, "Value", &mut field.value),
                (description_x, end, "Description", &mut field.description),
            ] {
                if x >= end {
                    continue;
                }
                let cell = Rect::from_x_y_ranges(x + 5. ..=end - 5., rect.y_range());
                let edit = TextEdit::singleline(value)
                    .id(ui.id().with((hint, i)))
                    .frame(false)
                    .margin(0.)
                    .vertical_align(Align::Center)
                    .hint_text(RichText::new(hint).color(Color32::from_gray(185)));
                let response = ui.put(cell, edit);
                if hint == "Description" {
                    edit_result.description |= response.changed();
                } else {
                    edit_result.data |= response.changed();
                }
                if hint == "Description" && !value.is_empty() {
                    response.on_hover_text(value.as_str());
                }
            }
        }
        if descriptions {
            painter.vline(description_x, area.y_range(), Stroke::new(1_f32, LIFT));
        }
        for x in [value_x, end] {
            painter.vline(x, area.y_range(), Stroke::new(1_f32, LIFT));
        }
        painter.rect_stroke(area, 6, Stroke::new(1_f32, LIFT), StrokeKind::Inside);
    });
    if let Some(i) = remove {
        rows.remove(i);
        edit_result.data = true;
    }
    if !blank.name.is_empty() || !blank.value.is_empty() || !blank.description.is_empty() {
        rows.push(blank);
    }
    edit_result
}

pub(crate) fn variables(ui: &mut Ui, pre: &mut Vec<Field>, post: &mut Vec<Field>) -> bool {
    let mut changed = false;
    for (title, fields) in [("Pre Request", pre), ("Post Response", post)] {
        ui.push_id(title, |ui| {
            ui.weak(title);
            ui.add_space(5.);
            changed |= table(ui, fields, true).changed();
        });
        ui.add_space(12.);
    }
    changed
}

pub(crate) fn headers(ui: &mut Ui, rows: &mut Vec<Field>) -> bool {
    let edited = table(ui, rows, true).changed();
    bulk(ui, rows) || edited
}

fn bulk(ui: &mut Ui, rows: &mut Vec<Field>) -> bool {
    let id = ui.id().with("bulk");
    let mut changed = false;
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 24.),
        Layout::right_to_left(Align::Center),
        |ui| {
            if ui
                .link(RichText::new("Bulk Edit").size(12.).color(BLUE))
                .clicked()
            {
                let text = rows
                    .iter()
                    .filter(|f| f.enabled)
                    .map(|f| format!("{}: {}", f.name, f.value))
                    .collect::<Vec<_>>()
                    .join("\n");
                ui.data_mut(|d| d.insert_temp(id, text));
            }
        },
    );
    let Some(mut text) = ui.data(|d| d.get_temp::<String>(id)) else {
        return false;
    };
    let mut close = false;
    let dialog = Modal::new(id).show(ui.ctx(), |ui| {
        ui.set_width(435.);
        ui.heading("Bulk Edit");
        ui.weak("One enabled parameter per line. Disabled rows are kept.");
        ui.add(
            TextEdit::multiline(&mut text)
                .code_editor()
                .desired_width(f32::INFINITY)
                .desired_rows(10)
                .hint_text("name: value"),
        );
        let parsed: Option<Vec<Field>> = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                let (name, value) = l.split_once(':')?;
                if name.trim().is_empty() {
                    return None;
                }
                Some(Field {
                    description: String::new(),
                    name: name.trim().into(),
                    value: value.strip_prefix(' ').unwrap_or(value).into(),
                    enabled: true,
                })
            })
            .collect();
        if parsed.is_none() {
            ui.colored_label(RED, "Enter a name and colon on each line.");
        }
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                close = true;
            }
            if ui
                .add_enabled(parsed.is_some(), Button::new("Apply"))
                .clicked()
            {
                if let Some(mut fields) = parsed {
                    crate::query::preserve_descriptions(rows, &mut fields);
                    let mut enabled = fields.into_iter();
                    rows.retain_mut(|row| {
                        if !row.enabled {
                            return true;
                        }
                        if let Some(next) = enabled.next() {
                            *row = next;
                            true
                        } else {
                            false
                        }
                    });
                    rows.extend(enabled);
                    changed = true;
                    close = true;
                }
            }
        });
    });
    ui.data_mut(|d| {
        if close || dialog.should_close() {
            d.remove::<String>(id);
        } else {
            d.insert_temp(id, text);
        }
    });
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

pub(crate) fn auth_panel(
    ui: &mut Ui,
    req: &mut Request,
    oauth: &mut crate::oauth2::Controls<'_>,
    collection: bool,
) -> bool {
    let mut changed = false;
    let before = req.auth_type.clone();
    ComboBox::from_id_salt("authorization")
        .selected_text(&before)
        .show_ui(ui, |ui| {
            for mode in [
                "none", "inherit", "basic", "bearer", "apikey", "oauth1", "oauth2",
            ] {
                if collection && mode == "inherit" {
                    continue;
                }
                changed |= ui
                    .selectable_value(&mut req.auth_type, mode.into(), mode)
                    .changed();
            }
        });
    if before != req.auth_type || collection {
        let names: &[&str] = match req.auth_type.as_str() {
            "basic" => &["username", "password"],
            "bearer" => &["token"],
            "apikey" => &["key", "value", "placement"],
            _ => &[],
        };
        if before != req.auth_type {
            req.auth.clear();
            if req.auth_type == "oauth2" {
                req.auth = crate::oauth2::defaults();
            }
        }
        for &name in names {
            if req.auth.iter().any(|f| f.name == name) {
                continue;
            }
            req.auth.push(Field {
                description: String::new(),
                name: name.into(),
                value: if name == "placement" {
                    "header".into()
                } else {
                    String::new()
                },
                enabled: true,
            });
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
    let sections = [
        (Params, "Params"),
        (
            Body,
            if req.body_type == "graphql" {
                "GraphQL"
            } else {
                "Body"
            },
        ),
        (Headers, "Headers"),
        (Auth, "Auth"),
        (Vars, "Vars"),
        (Pre, "Script"),
        (Assertions, "Assert"),
        (Tests, "Tests"),
        (Settings, "Settings"),
    ];
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.;
        let shown = if ui.available_width() >= 540. {
            9
        } else if ui.available_width() >= 350. {
            6
        } else {
            4
        };
        for &(s, title) in &sections[..shown] {
            if tab(ui, title, *selected == s || (s == Pre && *selected == Post)).clicked() {
                *selected = s;
            }
        }
        if shown < sections.len() {
            let more = Icon::ChevronsRight.button(ui, "More request tabs");
            Popup::menu(&more).width(140.).show(|ui| {
                for &(s, title) in &sections[shown..] {
                    ui.selectable_value(selected, s, title);
                }
            });
            if let Some((_, title)) = sections[shown..].iter().find(|(s, _)| *s == *selected) {
                ui.label(RichText::new(*title).color(ACCENT).size(12.));
            }
        }
    });
    ui.add_space(12.);
    if matches!(selected, Pre | Post) {
        ui.horizontal(|ui| {
            ui.selectable_value(selected, Pre, "Pre Request");
            ui.selectable_value(selected, Post, "Post Response");
        });
    }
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
                        ui.label(RichText::new("Query").color(MUTED).size(12.));
                        ui.add_space(5.);
                        let query = ui.push_id("query", |ui| {
                            let mut edits = table(ui, &mut req.params, true);
                            edits.data |= bulk(ui, &mut req.params);
                            edits
                        }).inner;
                        if query.data {
                            crate::query::from_table(req);
                        }
                        let path_changed = ui.push_id("path", |ui| {
                            if req.path_params.is_empty() {
                                CollapsingHeader::new("Path")
                                    .show(ui, |ui| table(ui, &mut req.path_params, true).changed())
                                    .body_returned.unwrap_or(false)
                            } else {
                                ui.label(RichText::new("Path").size(12.).color(MUTED));
                                table(ui, &mut req.path_params, true).changed()
                            }
                        }).inner;
                        query.changed() || path_changed
                    }
                    Headers => headers(ui, &mut req.headers),
                    Auth => auth_panel(ui, req, oauth, false),
                    Vars => variables(ui, &mut req.vars, &mut req.post_vars),
                    Settings => {
                        let settings = &mut req.settings;
                        let mut changed = false;
                        ui.horizontal(|ui|{
                            ui.label("Timeout");
                            changed |= ui.add(DragValue::new(&mut settings.timeout_ms)
                                .suffix(" ms").speed(100)).changed();
                            ui.weak("0 disables the timeout");
                        });
                        changed |= ui.checkbox(&mut settings.encode_url, "Encode URL").changed();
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
                        table(ui, &mut req.assertions, false).changed()
                    }
                    Body if req.body_type == "none" => {
                        ui.weak("Select a format to add a request body.");
                        false
                    }
                    Body if req.body_type == "formUrlEncoded" => table(ui, &mut req.form, false).changed(),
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

/// HTTP methods in Bruno's method dropdown order.
pub const METHODS: [&str; 9] = [
    "GET", "POST", "PUT", "DELETE", "PATCH", "OPTIONS", "HEAD", "TRACE", "CONNECT",
];

pub fn request_bar(
    ui: &mut Ui,
    req: &mut Request,
    running: bool,
    dirty: bool,
) -> (bool, bool, bool) {
    let mut edited = false;
    let mut save = false;
    let mut send = false;
    ui.horizontal(|ui| {
        ui.set_height(34.);
        ui.spacing_mut().item_spacing.x = 8.;
        let area = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width() - 74., 34.));
        ui.painter()
            .rect_stroke(area, 6, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
        ui.add_space(10.);
        let method = ui.add(
            Label::new(
                RichText::new(&req.method)
                    .size(12.)
                    .color(method_color(&req.method)),
            )
            .sense(Sense::click())
            .selectable(false),
        );
        Popup::menu(&method).show(|ui| {
            for method in METHODS {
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
        let width = ui.available_width() - 104.;
        let url = ui.add_sized(
            [width, 31.],
            TextEdit::singleline(&mut req.url)
                .hint_text("https://api.example.com/users")
                .frame(false)
                .margin(0.)
                .vertical_align(Align::Center),
        );
        edited |= url.changed();
        if url.changed() {
            crate::query::from_url(req);
        }
        let button = Icon::DeviceFloppy.button(ui, "Save request");
        save = button.clicked() && (dirty || edited);
        send = primary(ui, if running { "Cancel" } else { "Send" })
            .on_hover_text("Ctrl / Cmd + Enter")
            .clicked()
            || (url.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
    });
    (edited, send, save)
}
