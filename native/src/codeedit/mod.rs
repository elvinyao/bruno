//! Bruno's shared editors (`SingleLineEditor` and `CodeEditor`): text
//! coloured by language and by whether each `{{variable}}` resolves, a
//! hover card for a variable, `{{` completion and, in the code editor, a
//! find and replace bar.
//!
//! The request page hands the variables in scope to every editor drawn in
//! the same pass with [`set_known`]; an editor drawn without them colours
//! only its language.
#[cfg(test)]
mod b7a_qa_tests;
mod known;
mod layout;
mod marks;
#[cfg(test)]
mod tests;

pub use known::{Found, Known, Scope};
pub use layout::Mode;

use crate::theme::*;
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::*;
use layout::Marks;
use marks::{Completion, Insert};
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone)]
struct Current(u64, Arc<Known>);

fn known_id() -> Id {
    Id::new("codeedit-known")
}

/// The variables every editor drawn in this pass resolves against.
pub fn set_known(ctx: &Context, known: Arc<Known>) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(known_id(), Current(pass, known)));
}

/// The variables handed over for this pass, if any.
pub fn known(ctx: &Context) -> Option<Arc<Known>> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Current>(known_id()))
        .filter(|c| c.0 == pass)
        .map(|c| c.1)
}

/// The find bar marks at most this many matches; Replace all has no cap.
const MATCH_LIMIT: usize = 100_000;

/// Completion and hover state of one editor.
#[derive(Clone, Default)]
struct Assist {
    /// The completion list is showing.
    open: bool,
    selected: usize,
    /// Esc closed the list at this completion start; typing reopens it.
    dismissed: Option<usize>,
    /// Ctrl+Space asked for the list outside braces at this byte.
    manual: Option<usize>,
    /// The variable under the pointer: its inner text range and rect.
    hover: Option<(Range<usize>, Rect)>,
    /// Where the hover card was drawn last frame.
    card: Option<Rect>,
    /// Where the completion list was drawn last frame, and what it
    /// completed: kept while the pointer is over it, so a click picks.
    popup: Option<(Rect, Completion)>,
}

#[derive(Default)]
struct Keys {
    up: bool,
    down: bool,
    accept: bool,
    escape: bool,
}

/// Consume presses of `key` with exactly `modifiers` held (egui's own
/// `consume_key` also takes them with Shift or Alt added).
fn take_exact(i: &mut InputState, modifiers: Modifiers, key: Key) -> bool {
    let before = i.events.len();
    i.events.retain(|event| {
        !matches!(
            event,
            Event::Key { key: k, pressed: true, modifiers: m, .. }
                if *k == key && m.matches_exact(modifiers)
        )
    });
    i.events.len() != before
}

/// Take the keys the open completion list answers, before the text edit
/// would act on them.
fn take_keys(ui: &Ui, id: Id, assist: &mut Assist) -> Keys {
    let mut keys = Keys::default();
    if !ui.memory(|m| m.has_focus(id)) {
        return keys;
    }
    ui.input_mut(|i| {
        if take_exact(i, Modifiers::CTRL, Key::Space) || take_exact(i, Modifiers::ALT, Key::Space) {
            assist.manual = Some(usize::MAX);
            assist.dismissed = None;
            // The space the shortcut typed (a no-break space for
            // Option+Space on macOS) does not go into the text.
            i.events
                .retain(|e| !matches!(e, Event::Text(t) if t == " " || t == "\u{a0}"));
        }
        if assist.open {
            keys.down = take_exact(i, Modifiers::NONE, Key::ArrowDown);
            keys.up = take_exact(i, Modifiers::NONE, Key::ArrowUp);
            keys.accept = take_exact(i, Modifiers::NONE, Key::Enter)
                || take_exact(i, Modifiers::NONE, Key::Tab);
            keys.escape = take_exact(i, Modifiers::NONE, Key::Escape);
        }
    });
    keys
}

fn cursor_byte(text: &str, output: &text_edit::TextEditOutput) -> Option<(usize, bool)> {
    let range = output.cursor_range?;
    let empty = range.is_empty();
    Some((marks::byte_of_char(text, range.primary.index), empty))
}

fn set_cursor(ctx: &Context, id: Id, text: &str, select: Range<usize>) {
    if let Some(mut state) = TextEdit::load_state(ctx, id) {
        let start = CCursor::new(marks::char_of_byte(text, select.start));
        let end = CCursor::new(marks::char_of_byte(text, select.end));
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(start, end)));
        state.store(ctx, id);
    }
}

fn scope_badge(ui: &mut Ui, label: &str) {
    Frame::new()
        .fill(LIFT)
        .corner_radius(4)
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.).color(MUTED));
        });
}

/// The `{{` completion list: what it offers, keys and clicks, inserting.
#[allow(clippy::too_many_arguments)]
fn complete(
    ui: &Ui,
    id: Id,
    text: &mut String,
    output: &mut text_edit::TextEditOutput,
    known: &Known,
    assist: &mut Assist,
    keys: Keys,
    single_line: bool,
) {
    if output.response.changed() {
        assist.dismissed = None;
    }
    // A press on the list takes focus from the text; the list stays, with
    // what it completed, while the pointer is over it.
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let held = assist
        .popup
        .take()
        .filter(|(rect, _)| assist.open && pointer.is_some_and(|p| rect.contains(p)))
        .map(|(_, context)| context)
        .filter(|c| {
            c.to <= text.len() && text.is_char_boundary(c.from) && text.is_char_boundary(c.to)
        });
    let focused = output.response.has_focus();
    let context = focused
        .then(|| cursor_byte(text, output))
        .flatten()
        .filter(|(_, empty)| *empty)
        .and_then(|(at, _)| {
            if let Some(found) = marks::completion_at(text, at, single_line) {
                assist.manual = None;
                return Some(found);
            }
            match assist.manual {
                Some(m) if m == usize::MAX || m == at => {
                    assist.manual = Some(at);
                    // Asked for by hand, a lone `{` counts as an opening
                    // brace in any editor, as Bruno's trigger does.
                    Some(marks::completion_at(text, at, true).unwrap_or(Completion {
                        from: at,
                        to: at,
                        word: String::new(),
                        insert: Insert::Whole,
                    }))
                }
                _ => {
                    assist.manual = None;
                    None
                }
            }
        })
        .or(held);
    let Some(context) = context.filter(|c| assist.dismissed != Some(c.from)) else {
        assist.open = false;
        assist.selected = 0;
        return;
    };
    let hints = marks::filter_hints(&known.hints(), &context.word);
    if hints.is_empty() {
        assist.open = false;
        return;
    }
    if !assist.open {
        assist.selected = 0;
    }
    assist.open = true;
    let count = hints.len();
    assist.selected = assist.selected.min(count - 1);
    if keys.down {
        assist.selected = (assist.selected + 1) % count;
    }
    if keys.up {
        assist.selected = (assist.selected + count - 1) % count;
    }
    if keys.escape {
        assist.open = false;
        assist.manual = None;
        assist.dismissed = Some(context.from);
        return;
    }
    let mut chosen = keys.accept.then_some(assist.selected);
    let caret = output
        .galley
        .pos_from_cursor(CCursor::new(marks::char_of_byte(text, context.from)))
        .translate(output.galley_pos.to_vec2());
    let scroll_to = keys.up || keys.down;
    let pressed = ui.input(|i| i.pointer.primary_pressed());
    let area = Area::new(id.with("complete"))
        .order(Order::Foreground)
        .fixed_pos(caret.left_bottom() + vec2(-4., 2.))
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).inner_margin(4).show(ui, |ui| {
                ui.set_width(300.);
                ScrollArea::vertical()
                    .max_height(220.)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (i, (name, scope)) in hints.iter().enumerate() {
                            let selected = i == assist.selected;
                            let row = ui
                                .horizontal(|ui| {
                                    ui.set_min_height(22.);
                                    let label = ui.add(
                                        Label::new(
                                            RichText::new(name)
                                                .monospace()
                                                .size(12.)
                                                .color(if selected { ACCENT } else { INK }),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(scope.label()).size(11.).color(MUTED),
                                        );
                                    });
                                    label
                                })
                                .response;
                            let row = ui.interact(row.rect, id.with(("hint", i)), Sense::click());
                            if selected {
                                ui.painter()
                                    .rect_filled(row.rect, 3, ACCENT.gamma_multiply(0.08));
                                if scroll_to {
                                    row.scroll_to_me(None);
                                }
                            }
                            // Picked on press, before the text would lose focus.
                            if pressed && row.contains_pointer() {
                                chosen = Some(i);
                            }
                        }
                    });
            });
        });
    assist.popup = Some((area.response.rect, context.clone()));
    if let Some(i) = chosen {
        let cursor = marks::apply_completion(text, &context, &hints[i].0);
        set_cursor(ui.ctx(), id, text, cursor..cursor);
        output.response.mark_changed();
        ui.memory_mut(|m| m.request_focus(id));
        assist.open = false;
        assist.manual = None;
        assist.popup = None;
    }
}

/// The variable card shown while the pointer rests on a `{{variable}}`.
fn hover(
    ui: &Ui,
    id: Id,
    text: &str,
    output: &text_edit::TextEditOutput,
    known: &Known,
    assist: &mut Assist,
) {
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let busy = ui.input(|i| i.pointer.any_down());
    let over_card = pointer
        .zip(assist.card)
        .is_some_and(|(p, r)| r.expand(2.).contains(p));
    let mut target = None;
    if let Some(pos) = pointer.filter(|p| output.text_clip_rect.contains(*p)) {
        if output.response.contains_pointer() && !busy {
            let galley = &output.galley;
            let char_index = galley.cursor_from_pos(pos - output.galley_pos).index;
            let byte = marks::byte_of_char(text, char_index);
            let near = [byte, marks::prev_boundary(text, byte)];
            if let Some(found) = near.iter().find_map(|b| marks::placeholder_at(text, *b)) {
                let at = |b: usize| {
                    galley
                        .pos_from_cursor(CCursor::new(marks::char_of_byte(text, b)))
                        .translate(output.galley_pos.to_vec2())
                };
                let rect = at(found.whole.start).union(at(found.whole.end));
                if rect.expand2(vec2(0., 1.)).contains(pos) {
                    target = Some((found.inner, rect));
                }
            }
        }
    }
    match target {
        Some(t) => assist.hover = Some(t),
        None if over_card => {}
        None => {
            assist.hover = None;
            assist.card = None;
        }
    }
    let Some((inner, rect)) = assist.hover.clone() else {
        return;
    };
    // The text may have changed since the pointer found the variable.
    let still = marks::placeholder_at(text, inner.start).is_some_and(|p| p.inner == inner);
    if !still {
        assist.hover = None;
        assist.card = None;
        return;
    }
    let raw = &text[inner];
    let name = raw.trim();
    let found = known.find(raw);
    let area = Area::new(id.with("var-card"))
        .order(Order::Tooltip)
        .fixed_pos(rect.left_bottom() + vec2(0., 4.))
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).inner_margin(10).show(ui, |ui| {
                ui.set_max_width(340.);
                card(ui, id, name, found, known);
            });
        });
    assist.card = Some(area.response.rect);
}

/// A variable's value as the card shows and copies it: interpolated
/// against every variable, as Bruno's card does. Kept while the card shows
/// the same value, so a dynamic value inside it does not change each frame.
fn shown_value(ui: &Ui, id: Id, name: &str, raw: &str, known: &Known) -> String {
    use std::hash::{Hash, Hasher};
    if !raw.contains("{{") {
        return raw.to_owned();
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (name, raw, known.stamp(), known as *const Known as usize).hash(&mut hasher);
    let key = hasher.finish();
    let slot = id.with("shown");
    if let Some((at, value)) = ui.data(|d| d.get_temp::<(u64, String)>(slot)) {
        if at == key {
            return value;
        }
    }
    let value = known.interpolate(raw);
    ui.data_mut(|d| d.insert_temp(slot, (key, value.clone())));
    value
}

fn card(ui: &mut Ui, id: Id, name: &str, found: Found<'_>, known: &Known) {
    let label = match found {
        Found::Var(var) => var.scope.label(),
        Found::ProcessEnv(_) | Found::NoProcessEnv => Scope::ProcessEnv.label(),
        Found::Dynamic(_) | Found::UnknownDynamic => Scope::Dynamic.label(),
        Found::Missing => "Undefined",
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).monospace().strong().color(INK));
        scope_badge(ui, label);
    });
    let warning = |ui: &mut Ui, text: String| {
        ui.add_space(4.);
        ui.label(RichText::new(text).size(12.).color(RED));
    };
    let note = |ui: &mut Ui, text: &str| {
        ui.add_space(4.);
        ui.label(RichText::new(text).size(11.).italics().color(MUTED));
    };
    let process = matches!(found, Found::ProcessEnv(_) | Found::NoProcessEnv);
    let dynamic = matches!(found, Found::Dynamic(_) | Found::UnknownDynamic);
    if !process && !dynamic && !known::valid_name(name) {
        warning(
            ui,
            "Invalid variable name! Variables must only contain alpha-numeric characters, \"-\", \"_\", \".\"".into(),
        );
        return;
    }
    let value = match found {
        Found::Dynamic(time) => {
            note(
                ui,
                if time {
                    "Generates current timestamp on each request"
                } else {
                    "Generates random value on each request"
                },
            );
            return;
        }
        Found::UnknownDynamic => {
            warning(
                ui,
                format!("Unknown dynamic variable \"{name}\". Check the variable name."),
            );
            return;
        }
        Found::Missing => {
            if known.environment().is_none() {
                note(ui, "No active environment");
            }
            return;
        }
        Found::Var(var) => shown_value(ui, id, name, &var.value, known),
        Found::ProcessEnv(value) => shown_value(ui, id, name, value, known),
        Found::NoProcessEnv => String::new(),
    };
    ui.add_space(6.);
    ui.horizontal_top(|ui| {
        let shown: String = value.chars().take(2000).collect();
        ui.add(
            Label::new(RichText::new(shown).monospace().size(12.).color(INK))
                .wrap()
                .selectable(true),
        );
        let copied = id.with("copied");
        let recently = ui
            .data(|d| d.get_temp::<f64>(copied))
            .is_some_and(|at| ui.input(|i| i.time) - at < 1.);
        let tip = if recently { "Copied" } else { "Copy" };
        if glyph_button(
            ui,
            if recently {
                Glyph::CircleCheck
            } else {
                Glyph::Copy
            },
            tip,
        )
        .clicked()
        {
            ui.ctx().copy_text(value.clone());
            let now = ui.input(|i| i.time);
            ui.data_mut(|d| d.insert_temp(copied, now));
        }
    });
    match found {
        Found::ProcessEnv(_) | Found::NoProcessEnv => note(ui, "read-only"),
        Found::Var(var) if var.scope == Scope::Runtime => note(ui, "Set by scripts (read-only)"),
        _ => {}
    }
}

/// Hover card and completion around a drawn text edit.
#[allow(clippy::too_many_arguments)]
fn assist(
    ui: &Ui,
    id: Id,
    text: &mut String,
    output: &mut text_edit::TextEditOutput,
    known: Option<&Known>,
    mut assist: Assist,
    keys: Keys,
    single_line: bool,
) {
    let state = id.with("assist");
    if let Some(known) = known {
        complete(ui, id, text, output, known, &mut assist, keys, single_line);
        if assist.open {
            assist.hover = None;
            assist.card = None;
        } else {
            hover(ui, id, text, output, known, &mut assist);
        }
    }
    if assist.open && output.response.has_focus() {
        // Keep the keys the list answers from moving or dropping focus.
        let filter = EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
    }
    ui.data_mut(|d| d.insert_temp(state, assist));
}

/// A one-line editor that colours `{{variables}}` (and, for a URL,
/// `:pathParams`), shows the variable card on hover and completes after
/// `{{`. Unframed, for the URL bar and table cells.
pub struct VarText<'t> {
    text: &'t mut String,
    id: Option<Id>,
    hint: Option<WidgetText>,
    mode: Mode,
}

impl<'t> VarText<'t> {
    pub fn new(text: &'t mut String) -> Self {
        Self {
            text,
            id: None,
            hint: None,
            mode: Mode::Plain,
        }
    }
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }
    pub fn hint(mut self, hint: impl Into<WidgetText>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    pub fn url(mut self) -> Self {
        self.mode = Mode::Url;
        self
    }
}

impl Widget for VarText<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let id = self.id.unwrap_or_else(|| ui.next_auto_id());
        let known = known(ui.ctx());
        let mut state: Assist = ui
            .data(|d| d.get_temp(id.with("assist")))
            .unwrap_or_default();
        let keys = take_keys(ui, id, &mut state);
        let mode = self.mode;
        let font = TextStyle::Body.resolve(ui.style());
        let marks = Marks {
            known: known.as_deref(),
            search: &[],
            current: None,
        };
        let mut layouter = |ui: &Ui, buffer: &dyn TextBuffer, wrap: f32| {
            layout::galley(ui, id, buffer.as_str(), mode, &marks, font.clone(), wrap)
        };
        let mut edit = TextEdit::singleline(self.text)
            .id(id)
            .frame(false)
            .margin(0.)
            .vertical_align(Align::Center)
            .desired_width(f32::INFINITY)
            .layouter(&mut layouter);
        if let Some(hint) = self.hint {
            edit = edit.hint_text(hint);
        }
        let mut output = edit.show(ui);
        assist(
            ui,
            id,
            self.text,
            &mut output,
            known.as_deref(),
            state,
            keys,
            true,
        );
        output.response
    }
}

/// The find and replace bar of one code editor.
#[derive(Clone, Default)]
struct Find {
    open: bool,
    query: String,
    replace: String,
    show_replace: bool,
    case_sensitive: bool,
    whole_word: bool,
    current: usize,
    /// Text fingerprint, query and options the matches were found for.
    key: u64,
    matches: Arc<Vec<Range<usize>>>,
    focus: bool,
    /// Focus the replace field next frame.
    focus_replace: bool,
    /// Select the current match in the editor and scroll to it.
    jump: bool,
    /// After a Replace: the next matches found start at the first one at
    /// or after this byte, past the text just put in.
    resume: Option<usize>,
}

impl Find {
    fn refresh(&mut self, text: &str) {
        use std::hash::{Hash, Hasher};
        if !self.open {
            if !self.matches.is_empty() {
                self.matches = Default::default();
                self.key = 0;
            }
            return;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        marks::fingerprint(text.as_bytes()).hash(&mut hasher);
        (self.open, &self.query, self.case_sensitive, self.whole_word).hash(&mut hasher);
        let key = hasher.finish();
        if key != self.key {
            self.key = key;
            self.matches = Arc::new(if self.open {
                marks::find_matches(
                    text,
                    &self.query,
                    self.case_sensitive,
                    self.whole_word,
                    MATCH_LIMIT,
                )
            } else {
                Vec::new()
            });
            if let Some(from) = self.resume.take() {
                self.current = self
                    .matches
                    .iter()
                    .position(|m| m.start >= from)
                    .unwrap_or(0);
            }
            if self.current >= self.matches.len() {
                self.current = 0;
            }
        }
    }

    /// Replace the current match and move past what went in.
    fn replace_one(&mut self, text: &mut String) -> bool {
        let Some(range) = self.matches.get(self.current).cloned() else {
            return false;
        };
        if range.end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            return false;
        }
        if text[range.clone()] == self.replace {
            // Nothing changes, so the matches stay: just move on.
            self.step(true);
            return false;
        }
        text.replace_range(range.clone(), &self.replace);
        self.resume = Some(range.start + self.replace.len());
        self.jump = true;
        true
    }

    /// Replace every match, however many (the marks stop at a cap).
    fn replace_all(&mut self, text: &mut String) -> bool {
        let all = marks::find_matches(
            text,
            &self.query,
            self.case_sensitive,
            self.whole_word,
            usize::MAX,
        );
        if all.is_empty() {
            return false;
        }
        marks::replace_ranges(text, &all, &self.replace);
        true
    }

    fn step(&mut self, forward: bool) {
        let count = self.matches.len();
        if count > 0 {
            self.current = if forward {
                (self.current + 1) % count
            } else {
                (self.current + count - 1) % count
            };
            self.jump = true;
        }
    }

    /// Bruno's search bar: query, result count, match case and whole word,
    /// previous / next / close, and the replace row. Returns whether the
    /// text changed.
    fn bar(&mut self, ui: &mut Ui, id: Id, text: &mut String) -> bool {
        let mut changed = false;
        let mut close = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let (arrow, tip) = if self.show_replace {
                (Glyph::ArrowDown, "Hide replace")
            } else {
                (Glyph::ArrowUp, "Show replace")
            };
            if glyph_button(ui, arrow, tip).clicked() {
                self.show_replace = !self.show_replace;
            }
            let query = ui.add(
                TextEdit::singleline(&mut self.query)
                    .id(id.with("query"))
                    .hint_text("Search...")
                    .desired_width(170.),
            );
            if self.focus {
                query.request_focus();
                if let Some(mut state) = TextEdit::load_state(ui.ctx(), query.id) {
                    let end = CCursor::new(self.query.chars().count());
                    state
                        .cursor
                        .set_char_range(Some(CCursorRange::two(CCursor::new(0), end)));
                    state.store(ui.ctx(), query.id);
                }
                self.focus = false;
            }
            if query.changed() {
                self.jump = true;
            }
            if query.has_focus() || query.lost_focus() {
                let (all, shift_enter, enter, escape) = ui.input_mut(|i| {
                    (
                        take_exact(i, Modifiers::COMMAND, Key::Enter),
                        take_exact(i, Modifiers::SHIFT, Key::Enter),
                        take_exact(i, Modifiers::NONE, Key::Enter),
                        take_exact(i, Modifiers::NONE, Key::Escape),
                    )
                });
                if all && self.show_replace {
                    changed |= self.replace_all(text);
                } else if shift_enter {
                    self.step(false);
                } else if enter {
                    self.step(true);
                }
                if all || shift_enter || enter {
                    query.request_focus();
                }
                close |= escape;
            }
            let count = self.matches.len();
            ui.label(
                RichText::new(if count > 0 {
                    format!("{} / {count}", self.current + 1)
                } else {
                    "0 results".into()
                })
                .size(12.)
                .color(MUTED),
            );
            let toggle = |ui: &mut Ui, on: &mut bool, label: &str, tip: &str| {
                let text = RichText::new(label)
                    .size(12.)
                    .color(if *on { ACCENT } else { MUTED });
                if ui
                    .add(Button::new(text).frame(false).selected(*on))
                    .on_hover_text(tip)
                    .clicked()
                {
                    *on = !*on;
                    true
                } else {
                    false
                }
            };
            if toggle(ui, &mut self.case_sensitive, "Aa", "Match case")
                | toggle(ui, &mut self.whole_word, "W", "Match whole word")
            {
                self.jump = true;
            }
            if glyph_button(ui, Glyph::ArrowUp, "Previous (Shift+Enter)").clicked() {
                self.step(false);
            }
            if glyph_button(ui, Glyph::ArrowDown, "Next (Enter)").clicked() {
                self.step(true);
            }
            if Icon::X.button(ui, "Close").clicked() {
                close = true;
            }
        });
        if self.show_replace {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                ui.add_space(24.);
                let replace = ui.add(
                    TextEdit::singleline(&mut self.replace)
                        .id(id.with("replace"))
                        .hint_text("Replace...")
                        .desired_width(170.),
                );
                if self.focus_replace {
                    replace.request_focus();
                    self.focus_replace = false;
                }
                let (all, enter, escape) = if replace.has_focus() || replace.lost_focus() {
                    ui.input_mut(|i| {
                        (
                            take_exact(i, Modifiers::COMMAND, Key::Enter),
                            take_exact(i, Modifiers::NONE, Key::Enter),
                            take_exact(i, Modifiers::NONE, Key::Escape),
                        )
                    })
                } else {
                    (false, false, false)
                };
                close |= escape;
                if all || enter {
                    replace.request_focus();
                }
                let any = !self.matches.is_empty();
                if ui
                    .add_enabled(any, Button::new(RichText::new("Replace").size(12.)))
                    .clicked()
                    || (enter && any)
                {
                    changed |= self.replace_one(text);
                }
                if ui
                    .add_enabled(any, Button::new(RichText::new("Replace all").size(12.)))
                    .clicked()
                    || (all && any)
                {
                    changed |= self.replace_all(text);
                }
            });
        }
        if close {
            self.open = false;
            ui.memory_mut(|m| m.request_focus(id));
        }
        changed
    }
}

/// Bruno's code editor: line numbers, the language's colours, variables,
/// hover card, `{{` completion and the find and replace bar (Ctrl/Cmd+F;
/// Ctrl+H or Cmd+Alt+F opens it with replace). Returns whether the text
/// changed.
pub fn code(ui: &mut Ui, text: &mut String, hint: &str, mode: Mode) -> bool {
    let id = ui.id().with("code");
    let known = known(ui.ctx());
    let find_id = id.with("find");
    let mut find: Find = ui.data(|d| d.get_temp(find_id)).unwrap_or_default();
    let ours = ui.memory(|m| {
        m.has_focus(id)
            || m.has_focus(find_id.with("query"))
            || m.has_focus(find_id.with("replace"))
    });
    if ours {
        let (replace, search) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::CTRL, Key::H)
                    || i.consume_key(Modifiers::COMMAND | Modifiers::ALT, Key::F),
                i.consume_key(Modifiers::COMMAND, Key::F),
            )
        });
        if replace || search {
            find.open = true;
            find.focus = search || !find.show_replace;
            find.focus_replace = replace && !find.focus;
            find.show_replace |= replace;
            if let Some(range) = TextEdit::load_state(ui.ctx(), id)
                .and_then(|s| s.cursor.char_range())
                .filter(|r| !r.is_empty())
            {
                let chars = range.as_sorted_char_range();
                let start = marks::byte_of_char(text, chars.start);
                let end = marks::byte_of_char(text, chars.end);
                if !text[start..end].contains('\n') {
                    find.query = text[start..end].to_owned();
                }
            }
        }
    }
    let mut changed = false;
    if find.open {
        find.refresh(text);
        let clip = ui.clip_rect();
        let area = Area::new(find_id.with("bar"))
            .order(Order::Middle)
            .fixed_pos(pos2(clip.right() - 8., clip.top() + 4.))
            .pivot(Align2::RIGHT_TOP)
            .show(ui.ctx(), |ui| {
                Frame::popup(ui.style())
                    .inner_margin(6)
                    .show(ui, |ui| find.bar(ui, find_id, text))
                    .inner
            });
        changed |= area.inner;
    }
    find.refresh(text);
    let mut state: Assist = ui
        .data(|d| d.get_temp(id.with("assist")))
        .unwrap_or_default();
    let keys = take_keys(ui, id, &mut state);
    let height = ui.available_height().max(84.);
    let width = ui.available_width();
    let current = (find.open && !find.matches.is_empty()).then_some(find.current);
    let matches = find.matches.clone();
    let mut output = ui
        .horizontal_top(|ui| {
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
                    TextStyle::Monospace.resolve(ui.style()),
                    MUTED,
                );
            }
            ui.add_space(42.);
            let marks = Marks {
                known: known.as_deref(),
                search: matches.as_slice(),
                current,
            };
            let font = TextStyle::Monospace.resolve(ui.style());
            let mut layouter = |ui: &Ui, buffer: &dyn TextBuffer, wrap: f32| {
                layout::galley(ui, id, buffer.as_str(), mode, &marks, font.clone(), wrap)
            };
            TextEdit::multiline(text)
                .id(id)
                .code_editor()
                .frame(false)
                .hint_text(hint)
                .desired_width(f32::INFINITY)
                .min_size(vec2((width - 54.).max(100.), height))
                .layouter(&mut layouter)
                .show(ui)
        })
        .inner;
    if find.jump {
        find.jump = false;
        if let Some(range) = find.matches.get(find.current).cloned() {
            set_cursor(ui.ctx(), id, text, range.clone());
            let rect = output
                .galley
                .pos_from_cursor(CCursor::new(marks::char_of_byte(text, range.start)))
                .translate(output.galley_pos.to_vec2());
            ui.scroll_to_rect(rect.expand(24.), Some(Align::Center));
        }
    }
    ui.data_mut(|d| d.insert_temp(find_id, find));
    assist(
        ui,
        id,
        text,
        &mut output,
        known.as_deref(),
        state,
        keys,
        false,
    );
    changed || output.response.changed()
}
