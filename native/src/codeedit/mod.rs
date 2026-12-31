//! Bruno's shared editors (`SingleLineEditor` and `CodeEditor`): text
//! coloured by language and by whether each `{{variable}}` resolves, a
//! hover card for a variable, `{{` completion and, in the code editor, a
//! find and replace bar.
//!
//! The request page hands the variables in scope to every editor drawn in
//! the same pass with [`set_known`]; an editor drawn without them colours
//! only its language.
mod api;
mod api_manifest;
#[cfg(test)]
mod b13_tests;
#[cfg(test)]
mod b13b_qa_tests;
#[cfg(test)]
mod b15_qa_tests;
#[cfg(test)]
mod b15_tests;
#[cfg(test)]
mod b15d_tests;
#[cfg(test)]
mod b21_qa_tests;
#[cfg(test)]
mod b21p2_qa_tests;
#[cfg(test)]
mod b24_qa_tests;
#[cfg(test)]
mod b7a_qa_tests;
#[cfg(test)]
mod b7b_qa_tests;
#[cfg(test)]
mod b7b_tests;
mod edit;
mod fold;
mod gutter;
pub mod known;
mod layout;
mod lint;
mod marks;
mod service;
mod set_var;
mod statusbar;
#[cfg(test)]
mod tests;
pub mod words;

pub use api::Script;
mod card_edit;
pub use card_edit::{set_card_context, take_card_action, CardAction, CardContext};
pub use known::{Found, Known, Scope};
pub use layout::Mode;
pub use service::{Hint, HintList, Info, LintError, Service};
#[cfg(test)]
pub use set_var::take_answer as take_set_as_variable_answer;
pub use set_var::{answer as answer_set_as_variable, Saved as SetAsVariableSaved};

/// "Set as variable" for text selected in a read-only view (the response
/// body), as Bruno's openFromCodeMirror on its read-only editor: the
/// variable is written, nothing in the view changes.
pub fn read_only_set_var_hooks() -> crate::response::SetVarHooks {
    crate::response::SetVarHooks {
        open: |ui, id, text, range| {
            set_var::on_secondary_click(ui, id, text, Some(range), Mode::Plain)
        },
        show: |ui, id| {
            set_var::show(ui, id, None);
        },
    }
}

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
    /// The card is being edited and stays up without the pointer (B20).
    pinned: bool,
    /// Typing armed the field's own word list (B20).
    word_armed: bool,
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
fn take_keys(ui: &Ui, id: Id, assist: &mut Assist, api_open: bool) -> Keys {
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
        if assist.open || api_open {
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
        .fill(lift())
        .corner_radius(4)
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.).color(muted()));
        });
}

/// Where the last focused code editor is kept for [`code_editor_focused`].
fn focus_key() -> Id {
    Id::new("codeedit-focused")
}

fn mark_focus(ctx: &eframe::egui::Context, id: Id) {
    ctx.data_mut(|d| d.insert_temp(focus_key(), id));
}

/// Whether the keyboard is in a plain text field: one that is not a code
/// editor (Bruno's CodeMirror, whose input carries Mousetrap's
/// `mousetrap` class, so the app's shortcuts work there). Mousetrap
/// ignores shortcuts typed in a plain field.
pub fn plain_text_focused(ctx: &eframe::egui::Context) -> bool {
    let Some(focused) = ctx.memory(|m| m.focused()) else {
        return false;
    };
    let code = ctx.data(|d| d.get_temp::<Id>(focus_key())) == Some(focused);
    !code && TextEdit::load_state(ctx, focused).is_some()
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
    words: Option<&[&str]>,
) {
    if output.response.changed() {
        assist.dismissed = None;
        assist.word_armed = words.is_some();
    }
    if !output.response.has_focus() {
        assist.word_armed = false;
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
                    // The field's own words while one is typed (B20).
                    words
                        .filter(|_| assist.word_armed)
                        .and_then(|_| words::word_at(text, at))
                }
            }
        })
        .or(held);
    let Some(context) = context.filter(|c| assist.dismissed != Some(c.from)) else {
        assist.open = false;
        assist.selected = 0;
        return;
    };
    let hints: Vec<(String, Option<Scope>)> = if context.insert == Insert::Word {
        words::hints(words.unwrap_or_default(), &context.word)
            .into_iter()
            .map(|w| (w, None))
            .collect()
    } else {
        marks::filter_hints(&known.hints(), &context.word)
            .into_iter()
            .map(|(w, s)| (w, Some(s)))
            .collect()
    };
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
        assist.word_armed = false;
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
                                                .color(if selected { accent() } else { ink() }),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                    if let Some(scope) = scope {
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(scope.label())
                                                        .size(11.)
                                                        .color(muted()),
                                                );
                                            },
                                        );
                                    }
                                    label
                                })
                                .response;
                            let row = ui.interact(row.rect, id.with(("hint", i)), Sense::click());
                            if selected {
                                ui.painter().rect_filled(
                                    row.rect,
                                    3,
                                    accent().gamma_multiply(0.08),
                                );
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
        assist.word_armed = false;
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
        Some(t) if !assist.pinned => assist.hover = Some(t),
        _ if over_card || assist.pinned => {}
        _ => {
            assist.hover = None;
            assist.card = None;
            card_edit::clear(ui.ctx(), id);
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
            Frame::popup(ui.style())
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_max_width(340.);
                    card(ui, id, name, found, known)
                })
                .inner
        });
    assist.pinned = area.inner;
    // Escape closes a card that is not being typed in.
    if !assist.pinned && ui.input(|i| i.key_pressed(Key::Escape)) && over_card {
        assist.hover = None;
    }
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

/// The card's contents; true while an edit keeps it up.
fn card(ui: &mut Ui, id: Id, name: &str, found: Found<'_>, known: &Known) -> bool {
    let label = match found {
        Found::Var(var) => var.scope.label(),
        Found::ProcessEnv(_) | Found::NoProcessEnv => Scope::ProcessEnv.label(),
        Found::Dynamic(_) | Found::UnknownDynamic => Scope::Dynamic.label(),
        Found::Missing => card_edit::new_badge(ui.ctx(), id, name).unwrap_or("Undefined"),
    };
    let editable = match found {
        Found::Var(var) => card_edit::editable(var.scope).then_some(var.scope),
        _ => None,
    };
    ui.horizontal(|ui| {
        match editable {
            Some(scope) if known::valid_name(name) => card_edit::name_link(ui, name, scope),
            _ => {
                ui.label(RichText::new(name).monospace().strong().color(ink()));
            }
        }
        scope_badge(ui, label);
    });
    let warning = |ui: &mut Ui, text: String| {
        ui.add_space(4.);
        ui.label(RichText::new(text).size(12.).color(red()));
    };
    let note = |ui: &mut Ui, text: &str| {
        ui.add_space(4.);
        ui.label(RichText::new(text).size(11.).italics().color(muted()));
    };
    let process = matches!(found, Found::ProcessEnv(_) | Found::NoProcessEnv);
    let dynamic = matches!(found, Found::Dynamic(_) | Found::UnknownDynamic);
    if !process && !dynamic && !known::valid_name(name) {
        warning(
            ui,
            "Invalid variable name! Variables must only contain alpha-numeric characters, \"-\", \"_\", \".\"".into(),
        );
        return false;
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
            return false;
        }
        Found::UnknownDynamic => {
            warning(
                ui,
                format!("Unknown dynamic variable \"{name}\". Check the variable name."),
            );
            return false;
        }
        Found::Missing => {
            return card_edit::undefined_value(ui, id, name, known);
        }
        Found::Var(var) => shown_value(ui, id, name, &var.value, known),
        Found::ProcessEnv(value) => shown_value(ui, id, name, value, known),
        Found::NoProcessEnv => String::new(),
    };
    ui.add_space(6.);
    let mut keep = false;
    ui.horizontal_top(|ui| {
        match (editable, found) {
            (Some(scope), Found::Var(var)) => {
                keep = card_edit::defined_value(ui, id, name, scope, &var.value, &value);
            }
            _ => {
                let shown: String = value.chars().take(2000).collect();
                ui.add(
                    Label::new(RichText::new(shown).monospace().size(12.).color(ink()))
                        .wrap()
                        .selectable(true),
                );
            }
        }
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
    keep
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
    words: Option<&[&str]>,
) {
    if output.response.has_focus() {
        mark_focus(ui.ctx(), id);
    }
    let state = id.with("assist");
    if let Some(known) = known {
        complete(
            ui,
            id,
            text,
            output,
            known,
            &mut assist,
            keys,
            single_line,
            words,
        );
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
    style: TextStyle,
    words: Option<&'static [&'static str]>,
}

impl<'t> VarText<'t> {
    pub fn new(text: &'t mut String) -> Self {
        Self {
            text,
            id: None,
            hint: None,
            mode: Mode::Plain,
            style: TextStyle::Body,
            words: None,
        }
    }
    /// Offer these words while one is typed (Bruno's `autocomplete` list:
    /// header names, MIME types).
    pub fn words(mut self, words: &'static [&'static str]) -> Self {
        self.words = Some(words);
        self
    }
    /// In the code font, as an editor field whose text is code.
    pub fn monospace(mut self) -> Self {
        self.style = TextStyle::Monospace;
        self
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
        let keys = take_keys(ui, id, &mut state, false);
        let mode = self.mode;
        let font = self.style.resolve(ui.style());
        let marks = Marks {
            known: known.as_deref(),
            search: &[],
            current: None,
            hidden: &[],
        };
        let mut layouter = |ui: &Ui, buffer: &dyn TextBuffer, wrap: f32| {
            let text = buffer.as_str();
            if mode == Mode::Url && text.contains('\n') {
                // Bruno's showNewlineArrow: a line break shows as ↲, one
                // character for one, so the cursor stays where it is.
                let shown = newline_arrows(text);
                return layout::galley(ui, id, &shown, mode, &marks, font.clone(), wrap);
            }
            layout::galley(ui, id, text, mode, &marks, font.clone(), wrap)
        };
        let selected = selection(ui.ctx(), id, self.text);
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
        let before =
            text_edit::TextEditState::load(ui.ctx(), id).and_then(|s| s.cursor.char_range());
        let mut output = edit.show(ui);
        keep_selection_on_right_press(ui, id, before, &mut output);
        // Bruno's SingleLineEditor / MultiLineEditor offer "Set as
        // variable" on a right-click over a selection too.
        if output.response.secondary_clicked() {
            set_var::on_secondary_click(ui, id, self.text, selected, mode);
        }
        if set_var::show(ui, id, Some(self.text)) {
            output.response.mark_changed();
        }
        assist(
            ui,
            id,
            self.text,
            &mut output,
            known.as_deref(),
            state,
            keys,
            true,
            self.words,
        );
        // Bruno's setupLinkAware: Ctrl/Cmd+click on a link opens it.
        let pointer = output.response.hover_pos();
        let link = pointer.and_then(|p| {
            let cursor = output.galley.cursor_from_pos(p - output.galley_pos);
            link_at(self.text, cursor.index)
        });
        if let Some(url) = link {
            let command = ui.input(|i| i.modifiers.command);
            let hint = if cfg!(target_os = "macos") {
                "Hold Cmd and click to open link"
            } else {
                "Hold Ctrl and click to open link"
            };
            if command {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            let clicked = output.response.clicked() && command;
            if command && (clicked || output.response.is_pointer_button_down_on()) {
                // Bruno's capture-phase mousedown: the click opens the link
                // and leaves the cursor (and any selection) where it was.
                output.state.cursor.set_char_range(before);
                output.state.clone().store(ui.ctx(), id);
            }
            output.response = output.response.on_hover_text_at_pointer(hint);
            if clicked {
                open_link(ui.ctx(), url);
            }
        }
        output.response
    }
}

/// Open `url` in the system browser off the UI thread (a slow browser
/// start must not stall the frame); a failure shows as a toast.
fn open_link(ctx: &Context, url: String) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        if let Err(e) = webbrowser::open(&url) {
            crate::toast::post(
                &ctx,
                crate::toast::Kind::Error,
                format!("Could not open the link: {e}"),
            );
            ctx.request_repaint();
        }
    });
}

/// The URL bar's text with each `\n` shown as `↲`.
pub(crate) fn newline_arrows(text: &str) -> String {
    text.chars()
        .map(|c| if c == '\n' { '↲' } else { c })
        .collect()
}

/// The http(s) link that the character at `char_index` is part of.
pub(crate) fn link_at(text: &str, char_index: usize) -> Option<String> {
    let at = marks::byte_of_char(text, char_index);
    // Bruno's markUrls skips every link that overlaps a `{{variable}}`
    // (`/\{\{[^}]*\}\}/` on the link's line), so it never opens one.
    let vars = variable_spans(text);
    crate::response::links(text)
        .into_iter()
        .filter(|r| !vars.iter().any(|v| r.start < v.end && v.start < r.end))
        .find(|r| r.start <= at && at < r.end)
        .map(|r| text[r].to_owned())
}

/// Byte ranges of `{{…}}` (no `}` or line break inside), as markUrls finds
/// them per line.
fn variable_spans(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find("{{") {
        let start = from + i;
        let inner = &text[start + 2..];
        match inner.find(['}', '\n']) {
            Some(j) if inner[j..].starts_with("}}") => {
                let end = start + 2 + j + 2;
                spans.push(start..end);
                from = end;
            }
            _ => from = start + 1,
        }
    }
    spans
}

/// A [`VarText`] in a field frame `width` wide, for forms whose other
/// fields are framed text edits.
pub fn var_field(ui: &mut Ui, field: VarText<'_>, width: f32) -> Response {
    let stroke = ui.visuals().widgets.inactive.bg_stroke;
    Frame::new()
        .stroke(stroke)
        .corner_radius(4)
        .inner_margin(Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.set_width((width - 12.).max(24.));
            ui.add(field)
        })
        .inner
}

/// The find and replace bar of one code editor.
#[derive(Clone, Default)]
struct Find {
    open: bool,
    query: String,
    replace: String,
    show_replace: bool,
    /// Treat the query as a regular expression.
    regex: bool,
    case_sensitive: bool,
    whole_word: bool,
    current: usize,
    /// Text fingerprint, query and options the matches were found for.
    key: u64,
    matches: Arc<Vec<Range<usize>>>,
    /// The regex query does not compile (or uses syntax this engine
    /// lacks, D17).
    invalid: bool,
    focus: bool,
    /// Focus the replace field next frame.
    focus_replace: bool,
    /// Select the current match in the editor and scroll to it.
    jump: bool,
    /// After a Replace: the next matches found start at the first one at
    /// or after this byte, past the text just put in.
    resume: Option<usize>,
    /// The text as it was before a replace this frame, for the editor's
    /// undo (copied only when one happens).
    before: Option<String>,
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
        (
            self.open,
            &self.query,
            self.regex,
            self.case_sensitive,
            self.whole_word,
        )
            .hash(&mut hasher);
        let key = hasher.finish();
        if key != self.key {
            self.key = key;
            self.invalid = self.regex
                && !self.query.is_empty()
                && marks::search_regex(&self.query, self.case_sensitive).is_err();
            self.matches = Arc::new(if self.open {
                marks::search(
                    text,
                    &self.query,
                    self.regex,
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
        self.before = Some(text.clone());
        text.replace_range(range.clone(), &self.replace);
        self.resume = Some(range.start + self.replace.len());
        self.jump = true;
        true
    }

    /// Replace every match, however many (the marks stop at a cap).
    fn replace_all(&mut self, text: &mut String) -> bool {
        let all = marks::search(
            text,
            &self.query,
            self.regex,
            self.case_sensitive,
            self.whole_word,
            usize::MAX,
        );
        if all.is_empty() {
            return false;
        }
        self.before = Some(text.clone());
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

    /// Bruno's search bar: query, result count, regex, match case and whole word,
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
                } else if self.invalid {
                    "Invalid regex".into()
                } else {
                    "0 results".into()
                })
                .size(12.)
                .color(if self.invalid { red() } else { muted() }),
            );
            let toggle = |ui: &mut Ui, on: &mut bool, label: &str, tip: &str| {
                let text =
                    RichText::new(label)
                        .size(12.)
                        .color(if *on { accent() } else { muted() });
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
            if toggle(ui, &mut self.regex, ".*", "Regex search")
                | toggle(ui, &mut self.case_sensitive, "Aa", "Case sensitive")
                | toggle(ui, &mut self.whole_word, "W", "Whole word")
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
                // Bruno disables both for a blank search.
                let any = !self.matches.is_empty() && !self.query.trim().is_empty();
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

/// The selection of a text edit, as sorted byte offsets.
/// A right press inside the selection leaves it selected, as CodeMirror
/// does for its context menu (egui's text edit moves the cursor to the
/// press of any button). `before` is the selection before the text edit ran.
fn keep_selection_on_right_press(
    ui: &Ui,
    id: Id,
    before: Option<CCursorRange>,
    output: &mut text_edit::TextEditOutput,
) {
    if !ui.input(|i| i.pointer.button_pressed(PointerButton::Secondary)) {
        return;
    }
    let Some(before) = before else {
        return;
    };
    let kept = before.as_sorted_char_range();
    if kept.is_empty() {
        return;
    }
    let Some(now) = output.state.cursor.char_range() else {
        return;
    };
    let at = now.primary.index;
    if now.as_sorted_char_range().is_empty() && kept.start <= at && at <= kept.end {
        output.state.cursor.set_char_range(Some(before));
        output.state.clone().store(ui.ctx(), id);
    }
}

fn selection(ctx: &Context, id: Id, text: &str) -> Option<Range<usize>> {
    let range = TextEdit::load_state(ctx, id)?.cursor.char_range()?;
    let chars = range.as_sorted_char_range();
    Some(marks::byte_of_char(text, chars.start)..marks::byte_of_char(text, chars.end))
}

/// Tab, Shift+Tab and Ctrl/Cmd+/ in a focused code editor, taken before
/// the text edit would put in a tab. Returns whether the text changed.
fn editing_keys(ui: &Ui, id: Id, text: &mut String, mode: Mode) -> bool {
    if !ui.memory(|m| m.has_focus(id)) {
        return false;
    }
    let (tab, untab, comment) = ui.input_mut(|i| {
        (
            take_exact(i, Modifiers::NONE, Key::Tab),
            take_exact(i, Modifiers::SHIFT, Key::Tab),
            take_exact(i, Modifiers::COMMAND, Key::Slash),
        )
    });
    if !(tab || untab || comment) {
        return false;
    }
    let Some(select) = selection(ui.ctx(), id, text) else {
        return false;
    };
    let before = text.len();
    let fingerprint = marks::fingerprint(text.as_bytes());
    let after = if tab {
        Some(edit::tab(text, select))
    } else if untab {
        Some(edit::indent_less(text, select))
    } else {
        edit::toggle_comment(text, select, mode)
    };
    if let Some(range) = after {
        set_cursor(ui.ctx(), id, text, range);
    }
    text.len() != before || marks::fingerprint(text.as_bytes()) != fingerprint
}

/// Bruno's code editor: line numbers, the language's colours, variables,
/// hover card, `{{` completion and the find and replace bar (Ctrl/Cmd+F;
/// Ctrl+H or Cmd+Alt+F opens it with replace). Returns whether the text
/// changed.
pub fn code(ui: &mut Ui, text: &mut String, hint: &str, mode: Mode) -> bool {
    code_in(ui, text, hint, mode, None, None).0
}

/// The code editor with a language service: its completion list,
/// information card, lint and brackets. Returns whether the text changed
/// and the jump of a Ctrl/Cmd+click on a name.
pub fn code_service(
    ui: &mut Ui,
    text: &mut String,
    hint: &str,
    mode: Mode,
    service: &dyn Service,
) -> (bool, Option<String>) {
    code_in(ui, text, hint, mode, None, Some(service))
}

/// A script editor: the code editor in JavaScript, with hints for the
/// `bru`, `req` and `res` members that `script` can use.
pub fn script(ui: &mut Ui, text: &mut String, hint: &str, script: Script) -> bool {
    code_in(ui, text, hint, Mode::JavaScript, Some(script), None).0
}

/// The editor and, when a line is very long, Bruno's status bar: the
/// language features stay off in long-line mode.
fn code_in(
    ui: &mut Ui,
    text: &mut String,
    hint: &str,
    mode: Mode,
    script: Option<Script>,
    service: Option<&dyn Service>,
) -> (bool, Option<String>) {
    let id = ui.id().with("code");
    let (mut long, mut degraded) = statusbar::long_line_mode(ui, id, text);
    let out = if degraded {
        code_editor(ui, text, hint, Mode::Plain, None, None)
    } else {
        code_editor(ui, text, hint, mode, script, service)
    };
    if out.0 {
        // Only an edit can add or remove a long line.
        (long, degraded) = statusbar::long_line_mode(ui, id, text);
    }
    if long {
        statusbar::show(ui, id, text, mode, degraded);
    }
    out
}

fn code_editor(
    ui: &mut Ui,
    text: &mut String,
    hint: &str,
    mode: Mode,
    script: Option<Script>,
    service: Option<&dyn Service>,
) -> (bool, Option<String>) {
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
        find.before = None;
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
        if let (true, Some(before)) = (area.inner, find.before.take()) {
            // A replace is one step of the editor's undo, as CodeMirror's
            // replace and replaceAll are.
            let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let cursor = state
                .cursor
                .char_range()
                .unwrap_or_else(|| CCursorRange::one(CCursor::new(0)));
            let mut undoer = state.undoer();
            undoer.add_undo(&(cursor, before));
            state.set_undoer(undoer);
            state.store(ui.ctx(), id);
        }
        changed |= area.inner;
    }
    find.refresh(text);
    let mut state: Assist = ui
        .data(|d| d.get_temp(id.with("assist")))
        .unwrap_or_default();
    let api_id = id.with("api");
    let mut api_state: ApiAssist = ui.data(|d| d.get_temp(api_id)).unwrap_or_default();
    let svc_id = id.with("svc");
    let mut svc: service::State = ui.data(|d| d.get_temp(svc_id)).unwrap_or_default();
    let keys = take_keys(
        ui,
        id,
        &mut state,
        (script.is_some() && api_state.open) || (service.is_some() && svc.is_open()),
    );
    let mut svc_manual = false;
    if service.is_some() && state.manual == Some(usize::MAX) {
        state.manual = None;
        svc_manual = true;
    }
    if service.is_some() {
        changed |= service::before_edit(ui, id, text, mode, &mut svc);
    }
    if let Some(script) = script {
        if state.manual == Some(usize::MAX) {
            // Ctrl+Space in a script: the API's globals where no word is
            // being typed, the API hints for a word that starts one.
            match api_word(ui.ctx(), id, text) {
                None => {
                    api_state.open = true;
                    api_state.root = true;
                    state.manual = None;
                }
                Some(word) if api::is_api_word(&word, script) => {
                    api_state.open = true;
                    api_state.root = false;
                    state.manual = None;
                }
                Some(_) => {}
            }
            api_state.dismissed = false;
        }
    }
    if !state.open && !api_state.open && !svc.is_open() {
        changed |= editing_keys(ui, id, text, mode);
    }
    let gutter_id = id.with("gutter");
    let mut gutter: gutter::Gutter = ui.data(|d| d.get_temp(gutter_id)).unwrap_or_default();
    let focused = ui.memory(|m| m.has_focus(id));
    let mut blocks = gutter.blocks(text, mode);
    gutter.folds.follow(text);
    gutter.folds.keep(&blocks, text);
    if focused {
        let (all, none) = ui.input_mut(|i| {
            (
                take_exact(i, Modifiers::COMMAND, Key::Y),
                take_exact(i, Modifiers::COMMAND, Key::I),
            )
        });
        if all {
            gutter.folds.fold_all(&blocks, text);
        }
        if none {
            gutter.folds.unfold_all();
        }
    }
    let mut hidden = gutter.folds.hidden(text, &blocks);
    let lint_of = |gutter: &mut gutter::Gutter, text: &str| match service {
        Some(service) => gutter.lint_service(text, mode, service),
        None => gutter.lint(text, mode),
    };
    let mut lint = lint_of(&mut gutter, text);
    // The text the hidden ranges belong to: a keystroke in this frame's
    // text edit lays out other text, whose ranges are found again.
    let hidden_for =
        (!hidden.is_empty()).then(|| (text.len(), marks::fingerprint(text.as_bytes())));
    let moved = ui.input(|i| {
        if i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::PageDown) {
            Some(true)
        } else if i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::PageUp) {
            Some(false)
        } else {
            None
        }
    });
    let height = ui.available_height().max(84.);
    let width = ui.available_width();
    let current = (find.open && !find.matches.is_empty()).then_some(find.current);
    let matches = find.matches.clone();
    let mut output = ui
        .horizontal_top(|ui| {
            let left = ui.cursor().min.x;
            ui.add_space(gutter::WIDTH);
            let font = TextStyle::Monospace.resolve(ui.style());
            let folds = &gutter.folds;
            let hidden_now = &hidden;
            let mut layouter = |ui: &Ui, buffer: &dyn TextBuffer, wrap: f32| {
                let buffer = buffer.as_str();
                let derived;
                let hidden: &[Range<usize>] = match hidden_for {
                    Some(key) if key != (buffer.len(), marks::fingerprint(buffer.as_bytes())) => {
                        derived = folds.hidden_after(buffer, mode);
                        &derived
                    }
                    _ => hidden_now,
                };
                let marks = Marks {
                    known: known.as_deref(),
                    search: matches.as_slice(),
                    current,
                    hidden,
                };
                layout::galley(ui, id, buffer, mode, &marks, font.clone(), wrap)
            };
            let selected = selection(ui.ctx(), id, text);
            let before =
                text_edit::TextEditState::load(ui.ctx(), id).and_then(|s| s.cursor.char_range());
            let mut output = TextEdit::multiline(text)
                .id(id)
                .code_editor()
                .frame(false)
                .hint_text(hint)
                .desired_width(f32::INFINITY)
                .min_size(vec2((width - gutter::WIDTH - 12.).max(100.), height))
                .layouter(&mut layouter)
                .show(ui);
            keep_selection_on_right_press(ui, id, before, &mut output);
            if output.response.secondary_clicked() {
                set_var::on_secondary_click(ui, id, text, selected, mode);
            }
            if output.response.changed() {
                // The blocks and folds found before the text edit belong
                // to the text before its keystroke: carry them over.
                blocks = gutter.blocks(text, mode);
                gutter.folds.follow(text);
                gutter.folds.keep(&blocks, text);
                hidden = gutter.folds.hidden(text, &blocks);
                lint = lint_of(&mut gutter, text);
            }
            gutter.draw(
                ui,
                gutter_id,
                left,
                text,
                mode,
                &output,
                &blocks,
                lint.as_ref(),
            );
            output
        })
        .inner;
    // A cursor that lands in a folded block opens it, as CodeMirror's
    // folds clear on enter; the arrow keys step over it instead.
    if let Some((at, _)) = cursor_byte(text, &output) {
        if let Some(range) = hidden.iter().find(|r| r.start < at && at < r.end) {
            match moved {
                Some(down) => {
                    let to = if down { range.end } else { range.start };
                    set_cursor(ui.ctx(), id, text, to..to);
                }
                None => gutter.folds.open_at(text, &blocks, at),
            }
            ui.ctx().request_repaint();
        }
    }
    ui.data_mut(|d| d.insert_temp(gutter_id, gutter));
    changed |= set_var::show(ui, id, Some(text));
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
    let mut jump = None;
    let keys = match service {
        Some(service) if !state.open => {
            service::paint_brackets(ui, text, &output);
            let keys = service::complete(
                ui,
                id,
                text,
                &mut output,
                service,
                &mut svc,
                keys,
                svc_manual,
            );
            jump = service::hover(ui, id, text, &output, service, &mut svc);
            keys
        }
        _ => keys,
    };
    ui.data_mut(|d| d.insert_temp(svc_id, svc));
    let variables_open = state.open;
    let keys = if let Some(script) = script.filter(|_| !variables_open) {
        api_complete(ui, id, text, &mut output, script, &mut api_state, keys)
    } else {
        api_state.open = false;
        keys
    };
    ui.data_mut(|d| d.insert_temp(api_id, api_state));
    assist(
        ui,
        id,
        text,
        &mut output,
        known.as_deref(),
        state,
        keys,
        false,
        None,
    );
    (changed || output.response.changed(), jump)
}

/// The script API list of one editor.
#[derive(Clone, Default)]
struct ApiAssist {
    open: bool,
    /// Listing the globals, as Ctrl+Space with no word does.
    root: bool,
    selected: usize,
    /// Esc closed the list; typing opens it again.
    dismissed: bool,
    /// Where the list was drawn last frame: kept open while the pointer
    /// is over it or its docs, so a click picks.
    popup: Option<Rect>,
    /// The entry of each listed hint, for the list and word it was found
    /// for: looked up once per list, not every frame.
    entries: Option<ApiEntries>,
}

#[derive(Clone)]
struct ApiEntries {
    script: Script,
    typed: String,
    items: Vec<String>,
    entries: Vec<Option<&'static api::Entry>>,
}

impl ApiAssist {
    /// The entries of `items`, looked up again only when the list changed.
    fn entries(
        &mut self,
        script: Script,
        typed: &str,
        items: &[String],
    ) -> Vec<Option<&'static api::Entry>> {
        match &self.entries {
            Some(c) if c.script == script && c.typed == typed && c.items == items => {
                c.entries.clone()
            }
            _ => {
                let entries: Vec<_> = items
                    .iter()
                    .map(|hint| api::entry_for(script, typed, hint))
                    .collect();
                self.entries = Some(ApiEntries {
                    script,
                    typed: typed.to_owned(),
                    items: items.to_vec(),
                    entries: entries.clone(),
                });
                entries
            }
        }
    }
}

/// The word at the cursor of the editor `id`, if the cursor is a caret.
fn api_word(ctx: &Context, id: Id, text: &str) -> Option<String> {
    let select = selection(ctx, id, text).filter(|r| r.is_empty())?;
    let at = select.start;
    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    let word = api::word_at(&text[line_start..line_end], at - line_start)?;
    Some(text[line_start + word.start..line_start + word.end].to_owned())
}

/// Bruno's script API hints: what is listed, keys and clicks, the docs of
/// the highlighted member, and inserting the pick. Returns the keys the
/// variable list may still use.
fn api_complete(
    ui: &Ui,
    id: Id,
    text: &mut String,
    output: &mut text_edit::TextEditOutput,
    script: Script,
    api_state: &mut ApiAssist,
    keys: Keys,
) -> Keys {
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let held = api_state
        .popup
        .zip(pointer)
        .is_some_and(|(r, p)| api_state.open && r.contains(p));
    let focused = output.response.has_focus();
    let caret = TextEdit::load_state(ui.ctx(), id)
        .and_then(|s| s.cursor.char_range())
        .filter(|r| r.is_empty())
        .map(|r| marks::byte_of_char(text, r.primary.index));
    let Some(at) = caret.filter(|_| focused || held) else {
        api_state.open = false;
        api_state.popup = None;
        return keys;
    };
    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    let word = api::word_at(&text[line_start..line_end], at - line_start)
        .map(|r| line_start + r.start..line_start + r.end);
    let word_text = word.clone().map(|r| text[r].to_owned());
    let api_word = word_text
        .as_deref()
        .is_some_and(|w| api::is_api_word(w, script));
    if output.response.changed() {
        api_state.dismissed = false;
        api_state.root = false;
        api_state.open = api_word;
    }
    if word.is_some() {
        api_state.root = false;
    }
    let (items, replace): (Vec<String>, Range<usize>) = match (&word, &word_text) {
        (None, _) if api_state.root => (
            ["bru", "req", "res"]
                .iter()
                .filter(|r| script.roots().contains(r))
                .map(|r| r.to_string())
                .collect(),
            at..at,
        ),
        (Some(range), Some(w)) if api_word => {
            (api::suggestions(script, w), api::replaced(w, range.clone()))
        }
        _ => (Vec::new(), at..at),
    };
    if !api_state.open || api_state.dismissed || items.is_empty() {
        api_state.open = false;
        api_state.popup = None;
        return keys;
    }
    let typed = word_text.unwrap_or_default();
    let count = items.len();
    api_state.selected = api_state.selected.min(count - 1);
    if keys.down {
        api_state.selected = (api_state.selected + 1) % count;
    }
    if keys.up {
        api_state.selected = (api_state.selected + count - 1) % count;
    }
    if keys.escape {
        api_state.open = false;
        api_state.dismissed = true;
        api_state.popup = None;
        return Keys::default();
    }
    if focused {
        let filter = EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
    }
    let mut chosen = keys.accept.then_some(api_state.selected);
    let caret = output
        .galley
        .pos_from_cursor(CCursor::new(marks::char_of_byte(text, replace.start)))
        .translate(output.galley_pos.to_vec2());
    let scroll_to = keys.up || keys.down;
    let pressed = ui.input(|i| i.pointer.primary_pressed());
    let entries = api_state.entries(script, &typed, &items);
    let area = Area::new(id.with("api-complete"))
        .order(Order::Foreground)
        .fixed_pos(caret.left_bottom() + vec2(-4., 2.))
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).inner_margin(4).show(ui, |ui| {
                ui.set_width(380.);
                ScrollArea::vertical()
                    .max_height(220.)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (i, hint) in items.iter().enumerate() {
                            let selected = i == api_state.selected;
                            let row = ui
                                .horizontal(|ui| {
                                    ui.set_min_height(22.);
                                    ui.add(
                                        Label::new(
                                            RichText::new(hint)
                                                .monospace()
                                                .size(12.)
                                                .color(if selected { accent() } else { ink() }),
                                        )
                                        .selectable(false),
                                    );
                                    if let Some(entry) =
                                        entries[i].filter(|e| !e.summary.is_empty())
                                    {
                                        ui.add(
                                            Label::new(
                                                RichText::new(entry.summary)
                                                    .size(11.)
                                                    .color(muted()),
                                            )
                                            .truncate()
                                            .selectable(false),
                                        );
                                    }
                                })
                                .response;
                            let row =
                                ui.interact(row.rect, id.with(("api-hint", i)), Sense::click());
                            if selected {
                                ui.painter().rect_filled(
                                    row.rect,
                                    3,
                                    accent().gamma_multiply(0.08),
                                );
                                if scroll_to {
                                    row.scroll_to_me(None);
                                }
                            }
                            if pressed && row.contains_pointer() {
                                chosen = Some(i);
                            }
                        }
                    });
            });
        });
    let mut rect = area.response.rect;
    if let Some(entry) = entries[api_state.selected] {
        let details = Area::new(id.with("api-details"))
            .order(Order::Foreground)
            .fixed_pos(rect.right_top() + vec2(4., 0.))
            .show(ui.ctx(), |ui| {
                Frame::popup(ui.style())
                    .inner_margin(10)
                    .show(ui, |ui| api_doc(ui, id, entry));
            });
        rect = rect.union(details.response.rect);
    }
    api_state.popup = Some(rect);
    if let Some(i) = chosen {
        let hint = &items[i];
        let replace = replace.start.min(text.len())..replace.end.min(text.len());
        if text.is_char_boundary(replace.start) && text.is_char_boundary(replace.end) {
            text.replace_range(replace.clone(), hint);
            let cursor = replace.start + hint.len();
            set_cursor(ui.ctx(), id, text, cursor..cursor);
            output.response.mark_changed();
        }
        ui.memory_mut(|m| m.request_focus(id));
        api_state.open = false;
        api_state.root = false;
        api_state.popup = None;
        return Keys::default();
    }
    // The list answered the keys; the variable list gets none of them.
    Keys::default()
}

/// The docs of one API member: signature, summary, description, the
/// first example with a copy button, and a link to the reference.
fn api_doc(ui: &mut Ui, id: Id, entry: &api::Entry) {
    ui.set_max_width(360.);
    let parent = entry.path.rfind('.').map_or("", |dot| &entry.path[..=dot]);
    ui.label(
        RichText::new(format!("{parent}{}", entry.signature))
            .monospace()
            .size(12.)
            .color(ink()),
    );
    if !entry.summary.is_empty() {
        ui.add_space(4.);
        ui.label(RichText::new(entry.summary).size(12.).color(ink()));
    }
    for paragraph in entry
        .description
        .split("\n\n")
        .filter(|p| !p.trim().is_empty())
    {
        ui.add_space(4.);
        let flat: Vec<&str> = paragraph.split_whitespace().collect();
        ui.label(RichText::new(flat.join(" ")).size(12.).color(muted()));
    }
    if !entry.example.is_empty() {
        ui.add_space(6.);
        Frame::new()
            .fill(lift())
            .corner_radius(4)
            .inner_margin(6)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.label(
                        RichText::new(entry.example)
                            .monospace()
                            .size(11.)
                            .color(ink()),
                    );
                    let copied = id.with("api-copied");
                    let recently = ui
                        .data(|d| d.get_temp::<f64>(copied))
                        .is_some_and(|at| ui.input(|i| i.time) - at < 1.);
                    let (glyph, tip) = if recently {
                        (Glyph::CircleCheck, "Copied")
                    } else {
                        (Glyph::Copy, "Copy")
                    };
                    if glyph_button(ui, glyph, tip).clicked() {
                        ui.ctx().copy_text(entry.example.to_owned());
                        let now = ui.input(|i| i.time);
                        ui.data_mut(|d| d.insert_temp(copied, now));
                    }
                });
            });
    }
    ui.add_space(6.);
    ui.hyperlink_to(RichText::new("Docs").size(12.), api::reference_url(entry));
}

/// A read-only code view in `mode`'s syntax colours, without variable
/// marks: for replies such as gRPC response messages.
pub fn view(ui: &mut Ui, text: &str, mode: Mode) {
    // Bruno's StatusBar shows under read-only editors too: a very long
    // line turns the colours off until "enable full editor".
    let id = ui.next_auto_id().with("code-view");
    let (long, degraded) = statusbar::long_line_mode(ui, id, text);
    let shown = if degraded { Mode::Plain } else { mode };
    let font = TextStyle::Monospace.resolve(ui.style());
    let mut layouter = |ui: &Ui, buffer: &dyn TextBuffer, wrap: f32| {
        let marks = Marks {
            known: None,
            search: &[],
            current: None,
            hidden: &[],
        };
        let job = layout::job(buffer.as_str(), shown, &marks, font.clone(), wrap);
        ui.fonts(|f| f.layout_job(job))
    };
    let mut shown_text = text;
    ui.add(
        TextEdit::multiline(&mut shown_text)
            .code_editor()
            .desired_width(f32::INFINITY)
            .layouter(&mut layouter),
    );
    if long {
        statusbar::show(ui, id, text, mode, degraded);
    }
}
