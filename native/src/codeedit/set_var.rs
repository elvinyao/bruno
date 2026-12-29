//! Bruno's "Set as variable" (SetAsVariableMenu and SetAsVariablePopover):
//! right-click on selected text in an editor or the response, name a
//! variable, pick where it goes, and the selection becomes `{{name}}`.
use super::card_edit::{card_context, push, CardAction};
use super::layout::Mode;
use super::Known;
use crate::theme::*;
use crate::varpanel::{AddScope, AddTarget};
use eframe::egui::*;
use std::ops::Range;

/// Bruno's `INVALID_VARIABLE_NAME_ERROR`.
pub const INVALID_NAME: &str =
    "Variable contains invalid characters. Must only contain alphanumeric characters, \"-\", \"_\", \".\"";

/// The menu or the popover for one selection, kept while it shows.
#[derive(Clone, Debug, Default)]
pub(super) struct SetVar {
    /// The selected bytes of the text.
    pub range: Range<usize>,
    pub value: String,
    pub at: Pos2,
    /// The popover is open (else the one-item menu).
    pub popover: bool,
    pub name: String,
    pub scope: Option<AddScope>,
    pub list_open: bool,
    pub focus: bool,
    pub copied: Option<f64>,
    /// The variable is being written; the selection is replaced once that
    /// succeeds.
    pub saving: bool,
    /// The pass it was last drawn in: an editor that went out of view (its
    /// tab left) closes it, as Bruno closes it when the active tab changes.
    pub seen: u64,
    /// The editor's language: a script takes a `bru.get…Var` accessor.
    pub mode: Mode,
}

/// How the app's write of a "Set as variable" went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Saved {
    /// Written; `save_request` when the request itself took the variable,
    /// so the request is saved once the selection is replaced.
    Done { save_request: bool },
    /// Not written: the popover stays open (the app shows why).
    #[default]
    Failed,
}

fn answer_id(id: Id) -> Id {
    state_id(id).with("answer")
}

/// The answer waiting for editor `id`, taken (for tests).
#[cfg(test)]
pub fn take_answer(ctx: &Context, id: Id) -> Option<Saved> {
    let saved = ctx.data(|d| d.get_temp::<Saved>(answer_id(id)));
    ctx.data_mut(|d| d.remove::<Saved>(answer_id(id)));
    saved
}

/// The app's answer to the [CardAction::SetFromSelection] of editor `id`.
pub fn answer(ctx: &Context, id: Id, saved: Saved) {
    ctx.data_mut(|d| d.insert_temp(answer_id(id), saved));
    ctx.request_repaint();
}

/// Bruno's `summariseValue`: the first line and the line count.
pub fn summarise(text: &str) -> String {
    let lines = text.matches('\n').count() + 1;
    if lines > 1 {
        format!(
            "{} … ({lines} lines)",
            text.split('\n').next().unwrap_or_default()
        )
    } else {
        text.to_owned()
    }
}

/// Bruno's `pickDefaultScope`: the request when it can take one, else the
/// first scope that can.
pub fn default_scope(targets: &[AddTarget]) -> Option<AddScope> {
    targets
        .iter()
        .find(|t| t.scope == AddScope::Request && t.enabled)
        .or_else(|| targets.iter().find(|t| t.enabled))
        .map(|t| t.scope)
}

/// Bruno's SCOPE_LABEL for the scope badge.
pub fn scope_label(scope: AddScope) -> &'static str {
    match scope {
        AddScope::Request => "Request",
        AddScope::Folder => "Folder",
        AddScope::Collection => "Collection",
        AddScope::Environment => "Environment",
        AddScope::Global => "Global",
    }
}

/// Whether `name` already has a value in `scope`, so saving overwrites it.
fn overwrites(known: Option<&Known>, name: &str, scope: AddScope) -> bool {
    use super::Scope;
    let Some(var) = known.and_then(|k| k.vars.get(name)) else {
        return false;
    };
    matches!(
        (scope, var.scope),
        (AddScope::Request, Scope::Request)
            | (AddScope::Folder, Scope::Folder)
            | (AddScope::Collection, Scope::Collection)
            | (AddScope::Environment, Scope::Environment)
            | (AddScope::Global, Scope::Global)
    )
}

/// Bruno's SCOPE_ACCESSOR: how a script reads a variable of `scope`.
pub fn accessor(scope: AddScope) -> &'static str {
    match scope {
        AddScope::Request => "getRequestVar",
        AddScope::Folder => "getFolderVar",
        AddScope::Collection => "getCollectionVar",
        AddScope::Environment => "getEnvVar",
        AddScope::Global => "getGlobalEnvVar",
    }
}

/// Bruno's `expandOverWrappingBraces`: a selection just inside `{{` and
/// `}}` stands for the whole reference.
fn over_braces(text: &str, range: Range<usize>) -> Range<usize> {
    let opens = range.start >= 2 && text.get(range.start - 2..range.start) == Some("{{");
    let closes = text.get(range.end..range.end + 2) == Some("}}");
    if opens && closes {
        range.start - 2..range.end + 2
    } else {
        range
    }
}

/// Bruno's `resolveSelectionValue`: the value saved for the selection.
pub fn resolve_value(text: &str, range: Range<usize>, mode: Mode) -> String {
    let range = if mode == Mode::JavaScript {
        range
    } else {
        over_braces(text, range)
    };
    text.get(range).unwrap_or_default().to_owned()
}

/// A string token of CodeMirror's javascript mode: a quoted string
/// (`string`) or a piece of a template literal (`string-2`), cut at line
/// ends as CodeMirror's tokens are.
#[derive(Debug, PartialEq)]
struct StringToken {
    range: Range<usize>,
    template: bool,
}

/// Where the tokenizer is between tokens; it carries over line ends as
/// CodeMirror's mode state does.
#[derive(Clone, Copy, PartialEq)]
enum TokenState {
    Base,
    Block,
    Quoted(char),
    Quasi,
}

/// Words after which a `/` starts a regex literal, not a division.
const BEFORE_EXPRESSION: &[&str] = &[
    "return",
    "typeof",
    "case",
    "in",
    "of",
    "new",
    "delete",
    "void",
    "throw",
    "instanceof",
    "await",
    "yield",
    "else",
    "do",
];

/// CodeMirror's `getTokenAt(to)` when that token is a string: the string
/// token with `start < to <= end`. Comments (also over several lines),
/// regex literals and code are no strings; a `${…}` substitution inside a
/// template is code again, so a literal inside it is its own token.
fn string_token_at(text: &str, to: usize) -> Option<StringToken> {
    let mut state = TokenState::Base;
    // Open `${` substitutions, each with its depth of `{` inside.
    let mut substitutions: Vec<usize> = Vec::new();
    // Whether a `/` here starts a regex literal.
    let mut expression = true;
    let mut line_start = 0;
    for raw in text.split_inclusive('\n') {
        if line_start >= to {
            break;
        }
        let line = raw.trim_end_matches(['\r', '\n']);
        let hit = |start: usize, end: usize, template: bool| {
            let range = line_start + start..line_start + end;
            (range.start < to && to <= range.end).then_some(StringToken { range, template })
        };
        let mut i = 0;
        // Where the token being read began on this line (its opening quote).
        let mut opened: Option<usize> = None;
        while i < line.len() {
            match state {
                TokenState::Block => match line[i..].find("*/") {
                    Some(e) => {
                        i += e + 2;
                        state = TokenState::Base;
                    }
                    None => i = line.len(),
                },
                TokenState::Quoted(quote) => {
                    let start = opened.take().unwrap_or(i);
                    let mut escaped = false;
                    let mut closed = false;
                    let mut end = line.len();
                    for (j, ch) in line[i..].char_indices() {
                        if escaped {
                            escaped = false;
                        } else if ch == '\\' {
                            escaped = true;
                        } else if ch == quote {
                            end = i + j + 1;
                            closed = true;
                            break;
                        }
                    }
                    if let Some(token) = hit(start, end, false) {
                        return Some(token);
                    }
                    i = end;
                    // An unclosed string ends with its line, unless the line
                    // ends in a backslash.
                    if closed || !escaped {
                        state = TokenState::Base;
                    }
                    expression = false;
                }
                TokenState::Quasi => {
                    let start = opened.take().unwrap_or(i);
                    let mut escaped = false;
                    let mut end = line.len();
                    let mut next = TokenState::Quasi;
                    let mut chars = line[i..].char_indices().peekable();
                    while let Some((j, ch)) = chars.next() {
                        if escaped {
                            escaped = false;
                        } else if ch == '\\' {
                            escaped = true;
                        } else if ch == '`' {
                            end = i + j + 1;
                            next = TokenState::Base;
                            expression = false;
                            break;
                        } else if ch == '$' && chars.peek().is_some_and(|(_, c)| *c == '{') {
                            end = i + j + 2;
                            substitutions.push(0);
                            next = TokenState::Base;
                            expression = true;
                            break;
                        }
                    }
                    if let Some(token) = hit(start, end, true) {
                        return Some(token);
                    }
                    i = end;
                    state = next;
                }
                TokenState::Base => {
                    let rest = &line[i..];
                    let c = rest.chars().next()?;
                    if c.is_whitespace() {
                        i += c.len_utf8();
                    } else if rest.starts_with("//") {
                        i = line.len();
                    } else if rest.starts_with("/*") {
                        i += 2;
                        state = TokenState::Block;
                    } else if c == '"' || c == '\'' {
                        opened = Some(i);
                        i += 1;
                        state = TokenState::Quoted(c);
                    } else if c == '`' {
                        opened = Some(i);
                        i += 1;
                        state = TokenState::Quasi;
                    } else if c == '/' && expression {
                        // A regex literal up to its closing `/` outside a
                        // class, then its flags; Bruno skips regex tokens.
                        i += regex_len(rest).unwrap_or(1);
                        expression = false;
                    } else if c == '{' {
                        if let Some(depth) = substitutions.last_mut() {
                            *depth += 1;
                        }
                        i += 1;
                        expression = true;
                    } else if c == '}' {
                        i += 1;
                        expression = false;
                        match substitutions.last_mut() {
                            Some(0) => {
                                // CodeMirror marks the substitution's `}` as
                                // template text and goes on in the template.
                                substitutions.pop();
                                if let Some(token) = hit(i - 1, i, true) {
                                    return Some(token);
                                }
                                state = TokenState::Quasi;
                            }
                            Some(depth) => *depth -= 1,
                            None => {}
                        }
                    } else if c.is_alphanumeric() || c == '_' || c == '$' {
                        let len = rest
                            .find(|ch: char| !(ch.is_alphanumeric() || ch == '_' || ch == '$'))
                            .unwrap_or(rest.len());
                        expression = BEFORE_EXPRESSION.contains(&&rest[..len]);
                        i += len;
                    } else {
                        i += c.len_utf8();
                        expression = !matches!(c, ')' | ']');
                    }
                }
            }
        }
        // A token opened at the line's very end (a lone quote) is one char.
        if let Some(start) = opened {
            if let Some(token) = hit(start, line.len(), state == TokenState::Quasi) {
                return Some(token);
            }
            if matches!(state, TokenState::Quoted(_)) {
                state = TokenState::Base;
            }
        }
        line_start += raw.len();
    }
    None
}

/// The length of the regex literal `rest` starts with (`/…/flags`), or
/// None when it does not close on this line.
fn regex_len(rest: &str) -> Option<usize> {
    let mut escaped = false;
    let mut class = false;
    for (j, ch) in rest.char_indices().skip(1) {
        match ch {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '[' => class = true,
            ']' => class = false,
            '/' if !class => {
                let flags = rest[j + 1..]
                    .find(|c: char| !c.is_ascii_alphabetic())
                    .unwrap_or(rest.len() - j - 1);
                return Some(j + 1 + flags);
            }
            _ => {}
        }
    }
    None
}

/// Bruno's `replaceSelectionWithVariable`: what replaces the selection
/// (and where), or None where Bruno leaves the text alone. Outside
/// scripts the selection becomes `{{name}}` (over any braces around it);
/// in a script it becomes `bru.getRequestVar('name')` and its kin,
/// spliced into a string literal the way Bruno does.
pub fn replacement(
    text: &str,
    range: Range<usize>,
    name: &str,
    scope: AddScope,
    mode: Mode,
) -> Option<(Range<usize>, String)> {
    if mode != Mode::JavaScript {
        return Some((over_braces(text, range), format!("{{{{{name}}}}}")));
    }
    let reference = format!("bru.{}('{name}')", accessor(scope));
    let line_end = text[range.start..]
        .find('\n')
        .map_or(text.len(), |i| range.start + i);
    if range.end > line_end {
        return Some((range, reference));
    }
    let Some(token) = string_token_at(text, range.end).filter(|t| range.start >= t.range.start)
    else {
        return Some((range, reference));
    };
    let interpolation = format!("${{{reference}}}");
    let literal = &text[token.range.clone()];
    // Bruno: the token's first character is its quote, and the token is
    // the whole literal when it is two characters or more and ends with it.
    let quote = literal.chars().next()?;
    let spans_whole = literal.chars().count() >= 2 && literal.ends_with(quote);
    if spans_whole {
        let inner = token.range.start + quote.len_utf8()..token.range.end - quote.len_utf8();
        let before = text
            .get(inner.start..range.start.max(inner.start))
            .unwrap_or_default();
        let after = text
            .get(range.end.min(inner.end)..inner.end)
            .unwrap_or_default();
        if before.is_empty() && after.is_empty() {
            return Some((token.range, reference));
        }
        if token.template {
            return Some((range, interpolation));
        }
        if before.contains('\\') || after.contains('\\') {
            return None;
        }
        let escape = |s: &str| s.replace('`', "\\`").replace("${", "\\${");
        return Some((
            token.range,
            format!("`{}{interpolation}{}`", escape(before), escape(after)),
        ));
    }
    if token.template {
        return Some((range, interpolation));
    }
    // An unclosed quoted string: Bruno's splice fails on it.
    None
}

fn state_id(id: Id) -> Id {
    id.with("set-as-variable")
}

/// Open the menu at the pointer for the selected `range` of `text` after a
/// right-click, when something is selected and variables can be added.
pub(crate) fn on_secondary_click(
    ui: &Ui,
    id: Id,
    text: &str,
    range: Option<Range<usize>>,
    mode: Mode,
) {
    let Some(range) = range.filter(|r| !r.is_empty() && r.end <= text.len()) else {
        return;
    };
    if !card_context(ui.ctx()).is_some_and(|c| c.set_as_variable) {
        return;
    }
    let Some(at) = ui.ctx().pointer_interact_pos() else {
        return;
    };
    // An answer to an earlier popover that closed while it was saving.
    ui.ctx().data_mut(|d| d.remove_temp::<Saved>(answer_id(id)));
    let state = SetVar {
        value: text[range.clone()].to_owned(),
        range,
        at,
        seen: ui.ctx().cumulative_pass_nr(),
        mode,
        ..Default::default()
    };
    ui.data_mut(|d| d.insert_temp(state_id(id), state));
}

/// Draw the menu or popover for `id`. With `text`, the selection is
/// replaced by `{{name}}` once saved; returns whether `text` changed.
pub(crate) fn show(ui: &Ui, id: Id, text: Option<&mut String>) -> bool {
    let Some(mut state) = ui.data(|d| d.get_temp::<SetVar>(state_id(id))) else {
        return false;
    };
    let ctx = ui.ctx().clone();
    let pass = ctx.cumulative_pass_nr();
    let Some(context) = card_context(&ctx).filter(|_| pass <= state.seen + 1) else {
        ctx.data_mut(|d| d.remove_temp::<SetVar>(state_id(id)));
        return false;
    };
    state.seen = pass;
    let mut close = false;
    let mut saved = None;
    let mut changed = false;
    // The app wrote the variable (or could not): Bruno replaces the
    // selection only after `updateVariableInScope` succeeded.
    if let Some(outcome) = ctx.data_mut(|d| d.remove_temp::<Saved>(answer_id(id))) {
        state.saving = false;
        if let Saved::Done { save_request } = outcome {
            if let Some(text) = text {
                let reference = state.scope.and_then(|scope| {
                    (text.get(state.range.clone()) == Some(state.value.as_str()))
                        .then(|| {
                            replacement(text, state.range.clone(), &state.name, scope, state.mode)
                        })
                        .flatten()
                });
                if let Some((range, with)) = reference {
                    text.replace_range(range, &with);
                    changed = true;
                    if save_request {
                        push(&ctx, CardAction::SaveRequest);
                    }
                }
            }
            ctx.data_mut(|d| d.remove_temp::<SetVar>(state_id(id)));
            return changed;
        }
    }
    let area = Area::new(state_id(id).with("area"))
        .order(Order::Foreground)
        .fixed_pos(state.at)
        .show(&ctx, |ui| {
            Frame::popup(ui.style()).inner_margin(8).show(ui, |ui| {
                if !state.popover {
                    if ui.button("Set as variable").clicked() {
                        state.popover = true;
                        state.focus = true;
                        state.scope = default_scope(&context.targets);
                    }
                    return;
                }
                ui.set_width(300.);
                let selected = state
                    .scope
                    .and_then(|s| context.targets.iter().find(|t| t.scope == s && t.enabled));
                ui.horizontal(|ui| {
                    ui.add(
                        Label::new(RichText::new(summarise(&state.value)).monospace().size(12.))
                            .truncate(),
                    )
                    .on_hover_text(&state.value);
                    if let Some(target) = selected {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(scope_label(target.scope))
                                    .size(11.)
                                    .color(accent()),
                            );
                        });
                    }
                });
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    let edit = ui.add(
                        TextEdit::singleline(&mut state.name)
                            .id(state_id(id).with("name"))
                            .hint_text("Variable name")
                            .desired_width(250.),
                    );
                    if state.focus {
                        edit.request_focus();
                        state.focus = false;
                    }
                    let now = ui.input(|i| i.time);
                    let copied = state.copied.is_some_and(|at| now - at < 1.);
                    let tip = if copied { "Copied" } else { "Copy name" };
                    if ui
                        .add_enabled(
                            !state.name.is_empty(),
                            Button::new(if copied { "✓" } else { "⧉" }).frame(false),
                        )
                        .on_hover_text(tip)
                        .clicked()
                    {
                        ui.ctx().copy_text(state.name.clone());
                        state.copied = Some(now);
                    }
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        saved = Some(());
                    }
                });
                let name_error = !state.name.is_empty() && !super::known::valid_name(&state.name);
                let overwrite = !state.name.is_empty()
                    && selected.is_some_and(|t| {
                        overwrites(super::known(ui.ctx()).as_deref(), &state.name, t.scope)
                    });
                if name_error {
                    ui.colored_label(red(), INVALID_NAME);
                } else if let (true, Some(target)) = (overwrite, selected) {
                    ui.colored_label(
                        accent(),
                        format!(
                            "Replaces the existing \"{}\" in {}",
                            state.name, target.label
                        ),
                    );
                }
                let arrow = if state.list_open { "⏶" } else { "⏷" };
                if ui
                    .add(
                        Button::new(RichText::new(format!("Add to {arrow}")).size(12.))
                            .frame(false),
                    )
                    .clicked()
                {
                    state.list_open = !state.list_open;
                }
                if state.list_open {
                    for target in &context.targets {
                        let current = Some(target.scope) == state.scope;
                        if ui
                            .add_enabled(target.enabled, Button::selectable(current, &target.label))
                            .clicked()
                        {
                            state.scope = Some(target.scope);
                            state.list_open = false;
                        }
                    }
                }
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let can_save = !state.name.is_empty()
                            && !name_error
                            && selected.is_some()
                            && !state.saving;
                        let label = if state.saving {
                            "Saving..."
                        } else if overwrite {
                            "Overwrite"
                        } else {
                            "Set Variable"
                        };
                        if ui
                            .add_enabled(
                                can_save,
                                Button::new(RichText::new(label).color(on_accent())).fill(accent()),
                            )
                            .clicked()
                        {
                            saved = Some(());
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
                if saved.is_some()
                    && (state.name.is_empty() || name_error || selected.is_none() || state.saving)
                {
                    saved = None;
                }
            });
        });
    let escape = ui.input(|i| i.key_pressed(Key::Escape));
    if escape {
        if state.list_open {
            state.list_open = false;
        } else {
            close = true;
        }
    }
    // A click outside closes it, as Bruno's onClickOutside.
    if ctx.input(|i| i.pointer.any_pressed())
        && ctx
            .pointer_interact_pos()
            .is_some_and(|p| !area.response.rect.contains(p))
        && !area.response.hovered()
    {
        let fresh = ui.input(|i| i.pointer.secondary_pressed());
        if !fresh {
            close = true;
        }
    }
    if saved.is_some() {
        if let Some(scope) = state.scope {
            // The popover waits for the app's answer (see [answer]).
            // Bruno's resolveSelectionValue: a selection inside `{{…}}`
            // takes the braces too, outside scripts.
            let value = match text.as_deref() {
                Some(text) if text.get(state.range.clone()) == Some(state.value.as_str()) => {
                    resolve_value(text, state.range.clone(), state.mode)
                }
                _ => state.value.clone(),
            };
            push(
                &ctx,
                CardAction::SetFromSelection {
                    id,
                    name: state.name.clone(),
                    scope,
                    value,
                },
            );
            state.saving = true;
        } else {
            close = true;
        }
    }
    if close {
        ctx.data_mut(|d| d.remove_temp::<SetVar>(state_id(id)));
    } else {
        ctx.data_mut(|d| d.insert_temp(state_id(id), state));
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bruno's `replaceSelectionWithVariable` on `text`, with the selection
    /// given as the substring `selected` (its first occurrence).
    fn replaced(text: &str, selected: &str, scope: AddScope, mode: Mode) -> Option<String> {
        let start = text.find(selected).unwrap();
        let (range, with) = replacement(text, start..start + selected.len(), "tok", scope, mode)?;
        let mut out = text.to_owned();
        out.replace_range(range, &with);
        Some(out)
    }

    #[test]
    fn b21_scripts_take_bruno_accessors_and_strings_are_spliced() {
        use AddScope::*;
        let js = Mode::JavaScript;
        // Bare code: the accessor of the chosen scope.
        for (scope, accessor) in [
            (Request, "getRequestVar"),
            (Folder, "getFolderVar"),
            (Collection, "getCollectionVar"),
            (Environment, "getEnvVar"),
            (Global, "getGlobalEnvVar"),
        ] {
            assert_eq!(
                replaced("const t = abc;", "abc", scope, js).unwrap(),
                format!("const t = bru.{accessor}('tok');")
            );
        }
        // The whole string literal, with or without its quotes selected.
        assert_eq!(
            replaced("const t = 'abc';", "abc", Request, js).unwrap(),
            "const t = bru.getRequestVar('tok');"
        );
        assert_eq!(
            replaced("const t = \"abc\";", "\"abc\"", Request, js).unwrap(),
            "const t = bru.getRequestVar('tok');"
        );
        // Part of a quoted string: rebuilt as a template literal.
        assert_eq!(
            replaced("u = 'Bearer abc!';", "abc", Request, js).unwrap(),
            "u = `Bearer ${bru.getRequestVar('tok')}!`;"
        );
        // Backticks and `${` in the kept parts are escaped.
        assert_eq!(
            replaced("u = 'a`${b abc';", "abc", Request, js).unwrap(),
            "u = `a\\`\\${b ${bru.getRequestVar('tok')}`;"
        );
        // A template literal is changed in place.
        assert_eq!(
            replaced("u = `x abc y`;", "abc", Request, js).unwrap(),
            "u = `x ${bru.getRequestVar('tok')} y`;"
        );
        // An escape in the kept parts: Bruno leaves the text alone.
        assert_eq!(replaced("u = 'a\\n abc';", "abc", Request, js), None);
        // Inside a comment there is no string: the accessor goes in as is.
        assert_eq!(
            replaced("// 'abc'", "abc", Request, js).unwrap(),
            "// 'bru.getRequestVar('tok')'"
        );
        // Over several lines: the accessor, no string splice.
        assert_eq!(
            replaced("a('x\ny')", "x\ny", Request, js).unwrap(),
            "a('bru.getRequestVar('tok')')"
        );
        // Scripts keep the braces around a selection; values too.
        assert_eq!(
            replaced("x = {{abc}};", "abc", Request, js).unwrap(),
            "x = {{bru.getRequestVar('tok')}};"
        );
    }

    #[test]
    fn b21_outside_scripts_braces_around_the_selection_are_taken_in() {
        let text = "url/{{abc}}/x";
        let start = text.find("abc").unwrap();
        assert_eq!(
            replaced(text, "abc", AddScope::Request, Mode::Url).unwrap(),
            "url/{{tok}}/x"
        );
        assert_eq!(resolve_value(text, start..start + 3, Mode::Url), "{{abc}}");
        assert_eq!(
            resolve_value(text, start..start + 3, Mode::JavaScript),
            "abc"
        );
        assert_eq!(
            replaced("a abc b", "abc", AddScope::Global, Mode::Json).unwrap(),
            "a {{tok}} b"
        );
        assert_eq!(resolve_value("a abc b", 2..5, Mode::Plain), "abc");
    }

    #[test]
    fn helpers_follow_bruno() {
        assert_eq!(summarise("one"), "one");
        assert_eq!(summarise("first\nsecond\nthird"), "first … (3 lines)");
        let target = |scope, enabled| AddTarget {
            scope,
            label: String::new(),
            enabled,
        };
        assert_eq!(
            default_scope(&[
                target(AddScope::Global, true),
                target(AddScope::Request, true)
            ]),
            Some(AddScope::Request)
        );
        assert_eq!(
            default_scope(&[
                target(AddScope::Global, false),
                target(AddScope::Collection, true)
            ]),
            Some(AddScope::Collection)
        );
        assert_eq!(default_scope(&[target(AddScope::Global, false)]), None);
    }

    fn frame(
        ctx: &Context,
        text: &mut String,
        events: Vec<Event>,
        open: Option<Range<usize>>,
    ) -> (bool, Vec<(String, Rect)>) {
        let mut changed = false;
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
                events,
                ..Default::default()
            },
            |ctx| {
                super::super::set_card_context(
                    ctx,
                    std::sync::Arc::new(super::super::CardContext {
                        targets: vec![
                            AddTarget {
                                scope: AddScope::Global,
                                label: "Global Environment".into(),
                                enabled: false,
                            },
                            AddTarget {
                                scope: AddScope::Collection,
                                label: "Collection Variable".into(),
                                enabled: true,
                            },
                            AddTarget {
                                scope: AddScope::Request,
                                label: "Request Variable".into(),
                                enabled: true,
                            },
                        ],
                        initial: Some(AddScope::Request),
                        set_as_variable: true,
                    }),
                );
                CentralPanel::default().show(ctx, |ui| {
                    if let Some(range) = open.clone() {
                        on_secondary_click(ui, Id::new("ed"), text, Some(range), Mode::Plain);
                    }
                    changed = show(ui, Id::new("ed"), Some(text));
                });
            },
        );
        let painted = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
                _ => None,
            })
            .collect();
        (changed, painted)
    }

    fn click(ctx: &Context, text: &mut String, label: &str) -> bool {
        let (_, painted) = frame(ctx, text, vec![], None);
        let at = painted
            .iter()
            .find(|(t, _)| t == label)
            .unwrap_or_else(|| panic!("{label:?} not painted: {painted:?}"))
            .1
            .center();
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(ctx, text, vec![Event::PointerMoved(at)], None);
        let a = frame(ctx, text, vec![press(true)], None).0;
        let b = frame(ctx, text, vec![press(false)], None).0;
        a || b
    }

    #[test]
    fn menu_popover_and_save_replace_the_selection() {
        let ctx = Context::default();
        let mut text = String::from("{\"token\": \"abc123\"}");
        let start = text.find("abc123").unwrap();
        // The pointer stands where the right-click was.
        frame(
            &ctx,
            &mut text,
            vec![Event::PointerMoved(pos2(40., 40.))],
            None,
        );
        frame(&ctx, &mut text, vec![], Some(start..start + 6));
        assert!(!click(&ctx, &mut text, "Set as variable"));
        let (_, painted) = frame(&ctx, &mut text, vec![], None);
        let shown: Vec<&str> = painted.iter().map(|(t, _)| t.as_str()).collect();
        for want in [
            "abc123",
            "Request",
            "Variable name",
            "Cancel",
            "Set Variable",
        ] {
            assert!(shown.contains(&want), "{want} missing: {shown:?}");
        }
        // An invalid name is refused with Bruno's message.
        frame(&ctx, &mut text, vec![Event::Text("bad name".into())], None);
        let (_, painted) = frame(&ctx, &mut text, vec![], None);
        assert!(painted.iter().any(|(t, _)| t == INVALID_NAME));
        assert!(!click(&ctx, &mut text, "Set Variable"));
        assert!(super::super::take_card_action(&ctx).is_none());
        // "Add to" lists the scopes; one that cannot take it is disabled.
        assert!(!click(&ctx, &mut text, "Add to ⏷"));
        let (_, painted) = frame(&ctx, &mut text, vec![], None);
        assert!(painted.iter().any(|(t, _)| t == "Collection Variable"));
        assert!(!click(&ctx, &mut text, "Collection Variable"));
        // A good name: the variable is defined and the selection replaced.
        let mut state = ctx
            .data(|d| d.get_temp::<SetVar>(state_id(Id::new("ed"))))
            .unwrap();
        state.name = "apiToken".into();
        ctx.data_mut(|d| d.insert_temp(state_id(Id::new("ed")), state));
        // Saving asks the app; the text waits for its answer.
        assert!(!click(&ctx, &mut text, "Set Variable"));
        assert_eq!(text, "{\"token\": \"abc123\"}");
        assert_eq!(
            super::super::take_card_action(&ctx),
            Some(CardAction::SetFromSelection {
                id: Id::new("ed"),
                name: "apiToken".into(),
                scope: AddScope::Collection,
                value: "abc123".into(),
            })
        );
        let (_, painted) = frame(&ctx, &mut text, vec![], None);
        assert!(painted.iter().any(|(t, _)| t == "Saving..."));
        // The write failed: the popover stays, the text is untouched and
        // Set Variable can be pressed again.
        answer(&ctx, Id::new("ed"), Saved::Failed);
        assert!(!frame(&ctx, &mut text, vec![], None).0);
        assert_eq!(text, "{\"token\": \"abc123\"}");
        assert!(!click(&ctx, &mut text, "Set Variable"));
        assert!(super::super::take_card_action(&ctx).is_some());
        // Written: now the selection becomes {{name}} and the popover goes.
        answer(&ctx, Id::new("ed"), Saved::Done { save_request: true });
        assert!(frame(&ctx, &mut text, vec![], None).0);
        assert_eq!(text, "{\"token\": \"{{apiToken}}\"}");
        assert_eq!(
            super::super::take_card_action(&ctx),
            Some(CardAction::SaveRequest)
        );
        assert!(ctx
            .data(|d| d.get_temp::<SetVar>(state_id(Id::new("ed"))))
            .is_none());
    }

    #[test]
    fn escape_and_nothing_selected_close_or_skip() {
        let ctx = Context::default();
        let mut text = String::from("abc");
        frame(
            &ctx,
            &mut text,
            vec![Event::PointerMoved(pos2(40., 40.))],
            None,
        );
        frame(&ctx, &mut text, vec![], Some(1..1));
        assert!(ctx
            .data(|d| d.get_temp::<SetVar>(state_id(Id::new("ed"))))
            .is_none());
        frame(&ctx, &mut text, vec![], Some(0..3));
        let key = |pressed| Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut text, vec![key(true), key(false)], None);
        assert!(ctx
            .data(|d| d.get_temp::<SetVar>(state_id(Id::new("ed"))))
            .is_none());
        assert_eq!(text, "abc");
        // The editor goes out of view (another tab) for a frame: Bruno
        // closes the menu when the active tab changes.
        frame(&ctx, &mut text, vec![], Some(0..3));
        frame(&ctx, &mut text, vec![], None);
        assert!(ctx
            .data(|d| d.get_temp::<SetVar>(state_id(Id::new("ed"))))
            .is_some());
        let _ = ctx.run(RawInput::default(), |_| {});
        frame(&ctx, &mut text, vec![], None);
        assert!(ctx
            .data(|d| d.get_temp::<SetVar>(state_id(Id::new("ed"))))
            .is_none());
    }
}
