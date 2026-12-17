//! The request Settings sub-tab: tags, toggles, redirects and timeout.
use super::logic::{tag_hints, validate_tag};
use super::Context;
use crate::theme::*;
use bruno_files::Request;
use eframe::egui::*;

/// Bruno's Toggle: a switch beside a label and its description.
fn toggle(ui: &mut Ui, on: &mut bool, label: &str, description: &str) -> bool {
    let mut changed = false;
    ui.horizontal_top(|ui| {
        let (rect, response) = ui.allocate_exact_size(vec2(30., 18.), Sense::click());
        if response.clicked() {
            *on = !*on;
            changed = true;
        }
        response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *on, label));
        let how = ui.ctx().animate_bool(response.id, *on);
        let track = if *on { ACCENT } else { Color32::from_gray(205) };
        ui.painter().rect_filled(rect, 9, track);
        let x = lerp(rect.left() + 9.0..=rect.right() - 9., how);
        ui.painter().circle_filled(pos2(x, rect.center().y), 7., BG);
        ui.add_space(4.);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            let title = ui.add(
                Label::new(RichText::new(label).font(bold(13.)))
                    .sense(Sense::click())
                    .selectable(false),
            );
            if title.clicked() {
                *on = !*on;
                changed = true;
            }
            ui.label(RichText::new(description).size(12.).color(MUTED));
        });
    });
    changed
}

fn field_label(ui: &mut Ui, label: &str, description: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.;
        ui.label(RichText::new(label).font(bold(13.)));
        ui.label(RichText::new(description).size(12.).color(MUTED));
    });
}

/// A digits-only input: empty reads as 0, like Bruno's settings inputs.
fn digits(ui: &mut Ui, id: &str, value: &mut u64, enabled: bool, hint: &str) -> bool {
    let key = ui.id().with(("digits", id));
    let mut text = ui
        .data(|d| d.get_temp::<(u64, String)>(key))
        .filter(|(shown, _)| shown == value)
        .map_or_else(|| value.to_string(), |(_, text)| text);
    if !enabled {
        text.clear();
    }
    let response = ui.add_enabled(
        enabled,
        TextEdit::singleline(&mut text)
            .desired_width(88.)
            .hint_text(hint),
    );
    let mut changed = false;
    if response.changed() {
        if text.is_empty() {
            changed = *value != 0;
            *value = 0;
        } else if text.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(parsed) = text.parse::<u64>() {
                changed = *value != parsed;
                *value = parsed;
            }
        }
        if !text.bytes().all(|b| b.is_ascii_digit()) {
            text = value.to_string();
        }
    }
    if enabled {
        ui.data_mut(|d| d.insert_temp(key, (*value, text)));
    }
    changed
}

/// Bruno's TagList for the request's own tags.
fn tags(ui: &mut Ui, req: &mut Request, context: &Context) -> bool {
    tag_list(
        ui,
        &mut req.tags,
        &context.all_tags,
        &context.inherited_tags,
        context.bru,
    )
}

/// Bruno's TagList: an input with suggestions from the collection's tags,
/// removable chips for `own` tags and the tags inherited from parent folders.
pub(crate) fn tag_list(
    ui: &mut Ui,
    own: &mut Vec<String>,
    all_tags: &[String],
    inherited_tags: &[(String, String)],
    bru: bool,
) -> bool {
    let input_id = ui.id().with("tag-input");
    let error_id = ui.id().with("tag-error");
    let open_id = ui.id().with("inherited-open");
    let mut text = ui
        .data(|d| d.get_temp::<String>(input_id))
        .unwrap_or_default();
    let mut error = ui
        .data(|d| d.get_temp::<String>(error_id))
        .unwrap_or_default();
    let mut changed = false;
    let response = ui.add(
        TextEdit::singleline(&mut text)
            .id(input_id.with("edit"))
            .hint_text("e.g. Production ready")
            .desired_width(ui.available_width().min(420.)),
    );
    if response.changed() {
        error.clear();
    }
    if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !text.trim().is_empty() {
        match validate_tag(&text, own, inherited_tags, bru) {
            Ok(()) => {
                let tag = text.trim().to_owned();
                if !own.contains(&tag) {
                    own.push(tag);
                    changed = true;
                }
                text.clear();
            }
            Err(message) => error = message,
        }
        response.request_focus();
    }
    let hints = tag_hints(all_tags, own, inherited_tags, &text);
    let hover_id = ui.id().with("tag-hints-hovered");
    let hovered = ui.data(|d| d.get_temp::<bool>(hover_id)).unwrap_or(false);
    let mut over = false;
    if !hints.is_empty() {
        let shown = Popup::from_response(&response)
            .open(response.has_focus() || hovered)
            .width(response.rect.width())
            .show(|ui| {
                ScrollArea::vertical().max_height(180.).show(ui, |ui| {
                    for hint in hints {
                        if ui.selectable_label(false, hint).clicked() {
                            text = hint.to_owned();
                            error.clear();
                            response.request_focus();
                        }
                    }
                });
            });
        over = shown.is_some_and(|shown| shown.response.contains_pointer());
    }
    ui.data_mut(|d| d.insert_temp(hover_id, over));
    if !error.is_empty() {
        ui.label(RichText::new(&error).size(12.).color(RED));
    }
    let mut remove = None;
    if !own.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4., 4.);
            for (index, tag) in own.iter().enumerate() {
                if chip(ui, tag, None, Some(index)) {
                    remove = Some(index);
                }
            }
        });
    }
    if let Some(index) = remove {
        own.remove(index);
        changed = true;
    }
    if !inherited_tags.is_empty() {
        let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
        let toggle = ui.add(
            Label::new(
                RichText::new(format!(
                    "{}  {} Inherited from parent",
                    char::from_u32(if open {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    } as u32)
                    .unwrap(),
                    inherited_tags.len()
                ))
                .size(12.)
                .color(MUTED),
            )
            .sense(Sense::click())
            .selectable(false),
        );
        if toggle.clicked() {
            open = !open;
        }
        ui.data_mut(|d| d.insert_temp(open_id, open));
        if open {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4., 4.);
                for (tag, folder) in inherited_tags.iter() {
                    chip(ui, tag, Some(folder), None);
                }
            });
        }
    }
    ui.data_mut(|d| {
        d.insert_temp(input_id, text);
        d.insert_temp(error_id, error);
    });
    changed
}

/// A tag chip. Own tags have a remove button; inherited ones show a folder.
fn chip(ui: &mut Ui, tag: &str, folder: Option<&str>, index: Option<usize>) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(tag.into(), FontId::proportional(12.), INK);
    let lead = if folder.is_some() { 18. } else { 8. };
    let trail = if index.is_some() { 22. } else { 8. };
    let size = vec2(lead + galley.size().x.min(220.) + trail, 22.);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 11, LIFT);
    ui.painter()
        .rect_stroke(rect, 11, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
    if folder.is_some() {
        Icon::Folder.paint(ui, rect.left_center() + vec2(11., 0.), 12., MUTED);
    }
    let text_rect = Rect::from_min_size(
        rect.left_top() + vec2(lead, (22. - galley.size().y) / 2.),
        vec2(galley.size().x.min(220.), galley.size().y),
    );
    ui.painter()
        .with_clip_rect(text_rect)
        .galley(text_rect.min, galley, INK);
    let mut removed = false;
    if let Some(index) = index {
        let x = Rect::from_center_size(rect.right_center() - vec2(12., 0.), vec2(16., 16.));
        let remove = ui.interact(x, ui.id().with(("remove-tag", index)), Sense::click());
        Icon::X.paint(
            ui,
            x.center(),
            12.,
            if remove.hovered() { RED } else { MUTED },
        );
        remove.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Remove tag"));
        removed = remove.on_hover_text("Remove tag").clicked();
        response.on_hover_text(tag);
    } else if let Some(folder) = folder {
        response.on_hover_text(format!("Inherited from folder \"{folder}\""));
    }
    removed
}

pub(super) fn panel(ui: &mut Ui, req: &mut Request, context: &Context) -> bool {
    let mut changed = false;
    ui.label(
        RichText::new("Configure request settings for this item.")
            .size(12.)
            .color(MUTED),
    );
    ui.add_space(12.);
    ui.spacing_mut().item_spacing.y = 8.;
    ui.label(RichText::new("Tags").font(bold(13.)));
    changed |= tags(ui, req, context);
    ui.add_space(8.);
    let settings = &mut req.settings;
    changed |= toggle(
        ui,
        &mut settings.encode_url,
        "URL Encoding",
        "Automatically encode query parameters in the URL",
    );
    changed |= toggle(
        ui,
        &mut settings.follow_redirects,
        "Automatically Follow Redirects",
        "Follow HTTP redirects automatically",
    );
    changed |= toggle(
        ui,
        &mut settings.forward_authorization,
        "Forward Authorization on Redirect",
        "Send Authorization and Proxy-Authorization headers when a redirect points to a different origin.",
    );
    ui.add_space(4.);
    ui.horizontal(|ui| {
        ui.set_min_width(420.);
        field_label(
            ui,
            "Max Redirects",
            "Set a limit for the number of redirects to follow",
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut value = settings.max_redirects as u64;
            if digits(ui, "maxRedirects", &mut value, true, "") {
                settings.max_redirects = value.min(usize::MAX as u64) as usize;
                changed = true;
            }
        });
    });
    ui.horizontal(|ui| {
        ui.set_min_width(420.);
        field_label(
            ui,
            "Timeout (ms)",
            "Set maximum time to wait before aborting the request",
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let inherited = crate::engine::INHERITED_TIMEOUT_MS;
            match settings.timeout_ms {
                None => {
                    info_tip(ui, "Inherited from Preferences");
                    if ui
                        .link(RichText::new("Override").size(12.).color(BLUE))
                        .on_hover_text(format!(
                            "Override the Preferences timeout ({inherited} ms) for this request"
                        ))
                        .clicked()
                    {
                        settings.timeout_ms = Some(inherited);
                        changed = true;
                    }
                    let mut shown = inherited;
                    digits(ui, "timeout", &mut shown, false, &inherited.to_string());
                }
                Some(mut ms) => {
                    if ui
                        .link(RichText::new("Inherit").size(12.).color(BLUE))
                        .on_hover_text(format!("Inherit from Preferences ({inherited} ms)"))
                        .clicked()
                    {
                        settings.timeout_ms = None;
                        changed = true;
                    } else if digits(ui, "timeout", &mut ms, true, "") {
                        settings.timeout_ms = Some(ms);
                        changed = true;
                    }
                }
            }
        });
    });
    changed
}
