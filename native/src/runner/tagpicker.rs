//! Bruno's IncludeExcludeTags: an "Include Tags" and an "Exclude Tags"
//! TagPicker side by side, each with suggestions from the collection's tags
//! and removable chips.

use super::plan::{check_tag, js_trim, Side, Tags};
use crate::theme::*;
use eframe::egui::*;

/// One picker's input between frames.
#[derive(Default)]
pub struct Picker {
    text: String,
    error: String,
    /// The suggestion the arrow keys moved to.
    highlighted: Option<usize>,
    /// Whether the pointer is over the suggestions, which keeps them open
    /// while a click moves focus away from the input.
    over_menu: bool,
}

/// Both pickers; true when the tags changed.
pub fn include_exclude(
    ui: &mut Ui,
    tags: &mut Tags,
    available: &[String],
    pickers: &mut [Picker; 2],
) -> bool {
    let mut changed = false;
    let gap = 16.;
    let width = ((ui.available_width() - gap) / 2.).max(120.);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (picker, (side, label, hint)) in pickers.iter_mut().zip([
            (Side::Include, "Include Tags", "e.g. Production ready"),
            (Side::Exclude, "Exclude Tags", "e.g. Work in progress"),
        ]) {
            ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 6.;
                ui.label(RichText::new(label).size(12.).color(muted()));
                ui.push_id(label, |ui| {
                    changed |= picker.show(ui, tags, side, available, hint, label);
                });
            });
        }
    });
    changed
}

impl Picker {
    fn add(&mut self, tags: &mut Tags, side: Side, available: &[String], text: &str) -> bool {
        let own = tags.list(side).clone();
        let tag = match check_tag(text, &own) {
            Ok(tag) => tag,
            Err(error) => {
                self.error = error;
                return false;
            }
        };
        if let Err(error) = tags.validate(&tag, available) {
            self.error = error.into();
            return false;
        }
        tags.add(&tag, side, available);
        self.text.clear();
        self.error.clear();
        self.highlighted = None;
        true
    }

    fn show(
        &mut self,
        ui: &mut Ui,
        tags: &mut Tags,
        side: Side,
        available: &[String],
        hint: &str,
        label: &str,
    ) -> bool {
        let mut changed = false;
        let edit_id = ui.id().with("input");
        let needle = js_trim(&self.text).to_lowercase();
        let suggestions: Vec<String> = tags
            .hints(available)
            .into_iter()
            .filter(|tag| tag.to_lowercase().contains(&needle))
            .map(str::to_owned)
            .collect();
        let focused = ui.memory(|m| m.has_focus(edit_id));
        if focused && !suggestions.is_empty() {
            let last = suggestions.len() - 1;
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                self.highlighted = Some(self.highlighted.map_or(0, |i| (i + 1).min(last)));
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                self.highlighted = Some(self.highlighted.map_or(0, |i| i.saturating_sub(1)));
            }
        }
        if focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.highlighted = None;
            self.over_menu = false;
            ui.memory_mut(|m| m.surrender_focus(edit_id));
        }
        let response = ui.add(
            TextEdit::singleline(&mut self.text)
                .id(edit_id)
                .hint_text(hint)
                .desired_width(ui.available_width()),
        );
        response.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label));
        if response.changed() {
            self.error.clear();
            self.highlighted = (!js_trim(&self.text).is_empty()).then_some(0);
        }
        let entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if entered {
            let chosen = self
                .highlighted
                .and_then(|i| suggestions.get(i).cloned())
                .unwrap_or_else(|| self.text.clone());
            if !js_trim(&chosen).is_empty() {
                if self.add(tags, side, available, &chosen) {
                    changed = true;
                } else {
                    response.request_focus();
                }
            }
        }
        let open = (response.has_focus() || self.over_menu) && !suggestions.is_empty() && !entered;
        let mut over = false;
        let mut picked = None;
        let shown = Popup::from_response(&response)
            .open(open)
            .width(response.rect.width())
            .show(|ui| {
                ScrollArea::vertical().max_height(180.).show(ui, |ui| {
                    for (i, suggestion) in suggestions.iter().enumerate() {
                        let item = ui.add(
                            Button::selectable(self.highlighted == Some(i), suggestion.as_str())
                                .min_size(vec2(ui.available_width(), 22.)),
                        );
                        if item.hovered() {
                            self.highlighted = Some(i);
                        }
                        if item.clicked() {
                            picked = Some(suggestion.clone());
                        }
                    }
                });
            });
        if let Some(shown) = shown {
            over = shown.response.contains_pointer();
        }
        self.over_menu = over && picked.is_none();
        if let Some(tag) = picked {
            changed |= self.add(tags, side, available, &tag);
        }
        if !self.error.is_empty() {
            ui.label(RichText::new(&self.error).size(12.).color(red()));
        }
        let list = tags.list(side).clone();
        if !list.is_empty() {
            let mut remove = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4., 4.);
                for tag in &list {
                    if chip(ui, tag) {
                        remove = Some(tag.clone());
                    }
                }
            });
            if let Some(tag) = remove {
                changed |= tags.remove(&tag, side);
            }
        }
        changed
    }
}

/// A tag chip with its icon and a remove button; true when removed.
fn chip(ui: &mut Ui, tag: &str) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(tag.into(), FontId::proportional(12.), ink());
    let text_width = galley.size().x.min(200.);
    let size = vec2(22. + text_width + 24., 24.);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 6, lift());
    ui.painter()
        .rect_stroke(rect, 6, Stroke::new(1_f32, edge()), StrokeKind::Inside);
    paint_glyph(
        ui,
        Glyph::Tag,
        rect.left_center() + vec2(12., 0.),
        12.,
        muted(),
    );
    let text_rect = Rect::from_min_size(
        pos2(rect.left() + 22., rect.center().y - galley.size().y / 2.),
        vec2(text_width, galley.size().y),
    );
    ui.painter()
        .with_clip_rect(text_rect)
        .galley(text_rect.min, galley, ink());
    let x = Rect::from_center_size(rect.right_center() - vec2(12., 0.), vec2(16., 16.));
    let remove = ui.interact(x, ui.id().with(("remove", tag)), Sense::click());
    if remove.hovered() {
        ui.painter().rect_filled(x, 4, edge());
    }
    Icon::X.paint(
        ui,
        x.center(),
        11.,
        if remove.hovered() { ink() } else { muted() },
    );
    let tip = format!("Remove {tag}");
    remove.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &tip));
    let removed = remove.on_hover_text(tip).clicked();
    if text_width < galley_width(ui, tag) {
        response.on_hover_text(tag);
    }
    removed
}

fn galley_width(ui: &Ui, text: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(text.into(), FontId::proportional(12.), ink())
        .size()
        .x
}
