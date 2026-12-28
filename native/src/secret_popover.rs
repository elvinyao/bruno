//! Bruno's SensitiveWarningPopover (B20): the warning triangle beside a
//! sensitive field or a variable row, its message and action, and the
//! "Save as a secret variable" form.
//!
//! Bruno Native keeps secret values only in `.env` files (D10), so a
//! secret here is an environment variable whose value is
//! `{{process.env.NAME}}`, with the value itself in the `.env` file (D37).
use crate::codeedit::{Known, Scope};
use crate::sensitive::Warning;
use crate::theme::*;
use crate::varpanel::{AddScope, AddTarget};
use eframe::egui::*;

/// What the popover asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum SecretAction {
    /// Move an environment variable's value into the `.env` file: of the
    /// environment `file`, or the active one.
    MarkAsSecret {
        id: Id,
        scope: AddScope,
        name: String,
        file: Option<String>,
    },
    /// Save `value` as a secret of the environment of `target`; with
    /// `moved`, remove that plain variable once saved.
    SaveSecret {
        id: Id,
        name: String,
        value: String,
        target: AddScope,
        moved: Option<(Scope, String)>,
    },
    /// Create and select an environment for a scope with none.
    CreateEnvironment { scope: AddScope, name: String },
}

fn action_id() -> Id {
    Id::new("secret-popover-action")
}

fn result_id(id: Id) -> Id {
    id.with("secret-popover-result")
}

fn push(ctx: &Context, action: SecretAction) {
    ctx.data_mut(|d| d.insert_temp(action_id(), Some(action)));
}

fn held_id() -> Id {
    Id::new("b20-keyboard-held")
}

/// A popover or card is typing this pass: the app's global shortcuts hold
/// back, as they do for a dialog (B20: the Save as a secret variable form
/// and the hover card's value editor).
pub fn hold_keys(ctx: &Context) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(held_id(), frame));
}

/// Whether a popover or card typed this pass or the one before.
pub fn keys_held(ctx: &Context) -> bool {
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<u64>(held_id()))
        .is_some_and(|at| at + 1 >= frame)
}

/// The popover's request of this frame, if any.
pub fn take_action(ctx: &Context) -> Option<SecretAction> {
    ctx.data_mut(|d| d.remove_temp::<Option<SecretAction>>(action_id()))
        .flatten()
}

/// The app's answer to a save: the secret's name, or why it failed.
pub fn answer(ctx: &Context, id: Id, result: Result<String, String>) {
    ctx.data_mut(|d| d.insert_temp(result_id(id), result));
}

/// The answer waiting for the popover `id`, left in place (tests).
#[cfg(test)]
pub fn peek_answer(ctx: &Context, id: Id) -> Option<Result<String, String>> {
    ctx.data(|d| d.get_temp::<Result<String, String>>(result_id(id)))
}

fn take_answer(ctx: &Context, id: Id) -> Option<Result<String, String>> {
    ctx.data_mut(|d| {
        let answer = d.get_temp::<Result<String, String>>(result_id(id));
        d.remove::<Result<String, String>>(result_id(id));
        answer
    })
}

/// Where a secret can be saved this pass: the environment targets of
/// Bruno's `buildAddToScopes`.
#[derive(Clone, Debug, Default)]
pub struct Targets(pub Vec<AddTarget>);

#[derive(Clone)]
struct Current(u64, std::sync::Arc<Targets>);

fn targets_id() -> Id {
    Id::new("secret-popover-targets")
}

pub fn set_targets(ctx: &Context, targets: std::sync::Arc<Targets>) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(targets_id(), Current(pass, targets)));
}

fn targets(ctx: &Context) -> Vec<AddTarget> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Current>(targets_id()))
        .filter(|c| c.0 == pass)
        .map(|c| c.1 .0.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|t| matches!(t.scope, AddScope::Global | AddScope::Environment))
        .collect()
}

/// Bruno's `ACTION_LABELS`.
pub fn action_label(scope: &str) -> &'static str {
    match scope {
        "plaintext" => "Save as secret variable",
        "environment" | "global" => "Mark as secret",
        _ => "Move to environment",
    }
}

/// Bruno's `SCOPE_DISPLAY_NAME`, for the form's "from" badge.
pub fn source_label(scope: &str) -> &'static str {
    match scope {
        "request" => "Request Vars",
        "folder" => "Folder Vars",
        "collection" => "Collection Vars",
        "environment" => "Collection Environment",
        _ => "Global Environment",
    }
}

/// `validateSecretForm`: an error per field.
pub fn validate(name: &str, value: &str) -> (Option<&'static str>, Option<&'static str>) {
    let name_error = if name.is_empty() {
        Some("Name cannot be empty")
    } else if !crate::codeedit::known::valid_name(name) {
        Some("Variable contains invalid characters. Must only contain alphanumeric characters, \"-\", \"_\", \".\"")
    } else {
        None
    };
    (
        name_error,
        value.is_empty().then_some("Value cannot be empty"),
    )
}

/// `renameVariableReference`: `{{from}}` becomes `{{to}}` in a value.
pub fn rename_reference(text: &str, from: &str, to: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        let after = &rest[open + 2..];
        match after.find('}') {
            Some(close) if close > 0 && after[close..].starts_with("}}") => {
                out.push_str(&rest[..open]);
                if after[..close].trim() == from {
                    out.push_str(&format!("{{{{{to}}}}}"));
                } else {
                    out.push_str(&rest[open..open + 2 + close + 2]);
                }
                rest = &after[close + 2..];
            }
            _ => {
                out.push_str(&rest[..open + 1]);
                rest = &rest[open + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The form's state.
#[derive(Clone, Debug, Default)]
struct Form {
    name: String,
    value: String,
    target: Option<AddScope>,
    /// The plain variable it moves, with where it was.
    moved: Option<(Scope, String)>,
    errors: (Option<&'static str>, Option<&'static str>, Option<String>),
    saving: bool,
    /// An environment being named for a target with none.
    creating: Option<(AddScope, String, Option<String>)>,
    focus: bool,
}

#[derive(Clone, Debug, Default)]
struct State {
    pinned: bool,
    form: Option<Form>,
    /// The popover stays up after the pointer leaves until this time
    /// (Bruno's 150 ms hover close delay).
    hover_until: f64,
    popup: Option<Rect>,
}

/// The triangle and its popover. `value` is the field the warning is
/// about (replaced once a secret is saved); `secret_name` is the form's
/// first name; `file` is the environment a row belongs to (else the
/// active one). True when `value` changed.
pub fn show(
    ui: &mut Ui,
    id: Id,
    warning: &Warning,
    mut value: Option<&mut String>,
    secret_name: &str,
    known: Option<&Known>,
    file: Option<&str>,
) -> bool {
    let mut changed = false;
    let mut state: State = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    // The app answered a save.
    if let Some(answer) = take_answer(ui.ctx(), id) {
        match answer {
            Ok(name) => {
                if let Some(value) = value.as_deref_mut() {
                    let moved = state.form.as_ref().and_then(|f| f.moved.clone());
                    let next = match (&moved, &warning.variable) {
                        (None, _) => format!("{{{{{name}}}}}"),
                        (Some(_), Some(from)) if *from != name => {
                            rename_reference(value, from, &name)
                        }
                        _ => value.clone(),
                    };
                    if *value != next {
                        *value = next;
                        changed = true;
                    }
                }
                state = State::default();
            }
            Err(message) => {
                if let Some(form) = &mut state.form {
                    form.errors.2 = Some(message);
                    form.saving = false;
                }
            }
        }
    }
    let (rect, response) = ui.allocate_exact_size(vec2(18., 22.), Sense::click());
    Icon::AlertTriangle.paint(ui, rect.center(), 14., warning_color());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &warning.message));
    if response.clicked() {
        state.pinned = true;
    }
    let now = ui.input(|i| i.time);
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let over = pointer.is_some_and(|p| {
        rect.expand(2.).contains(p) || state.popup.is_some_and(|r| r.expand(4.).contains(p))
    });
    if over {
        state.hover_until = now + 0.15;
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(160));
    }
    let hovered = over || now < state.hover_until;
    let open = hovered || state.pinned || state.form.is_some();
    if state.form.is_some() {
        hold_keys(ui.ctx());
    }
    if !open {
        state.popup = None;
        ui.data_mut(|d| d.insert_temp(id, state));
        return changed;
    }
    // `replaceWithVariableValues`: the field's value with its variables
    // resolved, which the form starts with.
    let field_text: Option<String> = value
        .as_deref()
        .map(|v| known.map_or_else(|| v.clone(), |k| k.interpolate(v)));
    let escape = (state.pinned || state.form.is_some()) && ui.input(|i| i.key_pressed(Key::Escape));
    let mut close = escape;
    let area = Area::new(id.with("popover"))
        .order(Order::Foreground)
        .fixed_pos(rect.left_bottom() + vec2(0., 2.))
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).inner_margin(10).show(ui, |ui| {
                ui.set_max_width(320.);
                match &mut state.form {
                    Some(form) => {
                        if form_ui(ui, id, form, warning) {
                            close = true;
                        }
                    }
                    None => {
                        ui.label(RichText::new(&warning.message).size(12.));
                        let label = action_label(warning.scope);
                        if ui.link(label).clicked() {
                            match warning.scope {
                                "environment" | "global" => {
                                    let scope = if warning.scope == "global" {
                                        AddScope::Global
                                    } else {
                                        AddScope::Environment
                                    };
                                    push(
                                        ui.ctx(),
                                        SecretAction::MarkAsSecret {
                                            id,
                                            scope,
                                            name: warning.variable.clone().unwrap_or_default(),
                                            file: file.map(str::to_owned),
                                        },
                                    );
                                    close = true;
                                }
                                "plaintext" => {
                                    state.form = Some(Form {
                                        name: secret_name.to_owned(),
                                        value: field_text.clone().unwrap_or_default(),
                                        focus: true,
                                        ..Default::default()
                                    });
                                }
                                scope => {
                                    let name = warning.variable.clone().unwrap_or_default();
                                    let moved_scope = match scope {
                                        "request" => Scope::Request,
                                        "folder" => Scope::Folder,
                                        _ => Scope::Collection,
                                    };
                                    state.form = Some(Form {
                                        value: value_text(known, Some(&name)),
                                        name: name.clone(),
                                        moved: Some((moved_scope, name)),
                                        focus: true,
                                        ..Default::default()
                                    });
                                }
                            }
                        }
                    }
                }
            });
        });
    state.popup = Some(area.response.rect);
    // A click elsewhere saves the form, or closes it with no target.
    let clicked_outside = ui.input(|i| i.pointer.any_pressed())
        && pointer.is_some_and(|p| !area.response.rect.contains(p) && !rect.contains(p));
    if clicked_outside {
        match &mut state.form {
            Some(form) if form.target.is_some() => submit(ui.ctx(), id, form),
            Some(_) => close = true,
            None => state.pinned = false,
        }
    }
    if close {
        state = State::default();
    }
    ui.data_mut(|d| d.insert_temp(id, state));
    changed
}

fn warning_color() -> Color32 {
    crate::theme::warning()
}

fn value_text(known: Option<&Known>, name: Option<&str>) -> String {
    match (known, name) {
        (Some(known), Some(name)) => match known.find(name) {
            crate::codeedit::Found::Var(var) => known.interpolate(&var.value),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

fn submit(ctx: &Context, id: Id, form: &mut Form) {
    if form.saving {
        return;
    }
    let Some(target) = form.target else {
        return;
    };
    let name = form.name.trim().to_owned();
    let (name_error, value_error) = validate(&name, &form.value);
    form.errors = (name_error, value_error, None);
    if name_error.is_some() || value_error.is_some() {
        return;
    }
    form.saving = true;
    push(
        ctx,
        SecretAction::SaveSecret {
            id,
            name,
            value: form.value.clone(),
            target,
            moved: form.moved.clone(),
        },
    );
}

/// Bruno's SecretVariableForm; true when it is closed.
fn form_ui(ui: &mut Ui, id: Id, form: &mut Form, warning: &Warning) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Save as a secret variable").font(bold(13.)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if Icon::X.button(ui, "Close").clicked() {
                close = true;
            }
            if form.moved.is_some() {
                ui.label(
                    RichText::new(format!("from {}", source_label(warning.scope)))
                        .size(11.)
                        .color(muted()),
                );
            }
        });
    });
    let enter = ui.input(|i| i.key_pressed(Key::Enter));
    ui.label(RichText::new("Name").size(12.));
    let name = ui.add(TextEdit::singleline(&mut form.name).desired_width(290.));
    if form.focus && form.moved.is_none() {
        name.request_focus();
    }
    if let Some(error) = form.errors.0 {
        ui.label(RichText::new(error).size(11.).color(red()));
    }
    ui.label(RichText::new("Value").size(12.));
    let value = secret_edit(ui, id.with("secret-value"), &mut form.value, "", 290.);
    if form.focus && form.moved.is_some() {
        value.request_focus();
    }
    form.focus = false;
    if let Some(error) = form.errors.1 {
        ui.label(RichText::new(error).size(11.).color(red()));
    }
    ui.add_space(4.);
    ui.label(RichText::new("Save to").size(12.).color(muted()));
    for target in targets(ui.ctx()) {
        ui.push_id(("save-to", target.label.as_str()), |ui| {
            target_row(ui, form, &target);
        });
    }
    if let Some((_, _, Some(error))) = &form.creating {
        ui.label(RichText::new(error).size(11.).color(red()));
    }
    if let Some(error) = &form.errors.2 {
        ui.label(RichText::new(error).size(11.).color(red()));
    }
    let typing = name.has_focus() || name.lost_focus() || value.has_focus() || value.lost_focus();
    if enter && typing && form.creating.is_none() {
        if form.target.is_some() {
            submit(ui.ctx(), id, form);
        } else {
            close = true;
        }
    }
    close
}

/// One row of the "Save to" list (Bruno's VariableScopeList).
fn target_row(ui: &mut Ui, form: &mut Form, target: &AddTarget) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(16., 18.), Sense::hover());
        crate::varpanel::ui::paint_scope_icon(
            ui,
            target.scope.kind(),
            r.center(),
            13.,
            if target.enabled { ink() } else { muted() },
        );
        if target.enabled {
            let selected = form.target == Some(target.scope);
            if ui
                .add_enabled(
                    !form.saving,
                    Button::selectable(selected, RichText::new(&target.label).size(12.)),
                )
                .clicked()
            {
                form.target = Some(target.scope);
            }
            return;
        }
        let creating = form
            .creating
            .as_ref()
            .is_some_and(|(s, _, _)| *s == target.scope);
        if creating {
            let Some((_, name, error)) = &mut form.creating else {
                return;
            };
            let input = ui.add(
                TextEdit::singleline(name)
                    .hint_text("Enter environment name")
                    .desired_width(160.),
            );
            let submit = ui.button("Create").clicked()
                || (input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            if submit {
                if name.trim().is_empty() {
                    *error = Some("Environment name is required".into());
                } else {
                    push(
                        ui.ctx(),
                        SecretAction::CreateEnvironment {
                            scope: target.scope,
                            name: name.trim().to_owned(),
                        },
                    );
                    form.target = Some(target.scope);
                    form.creating = None;
                }
            }
        } else {
            ui.label(
                RichText::new(format!("No {} selected", target.label))
                    .size(12.)
                    .color(muted()),
            );
            if ui.link("Create One").clicked() {
                form.creating = Some((target.scope, String::new(), None));
            }
        }
    });
}
