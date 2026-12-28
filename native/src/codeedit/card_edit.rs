//! The hover card's actions (B20): the name opens where the variable is
//! defined, the value is edited in place, and an undefined variable can be
//! added to a scope picked from Bruno's "Add to" list, where a missing
//! environment can be created inline.
use super::{Known, Scope};
use crate::theme::*;
use crate::varpanel::{AddScope, AddTarget};
use eframe::egui::*;
use std::sync::Arc;

/// What the card asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum CardAction {
    /// Open where `name` is defined in `scope`.
    Jump { name: String, scope: Scope },
    /// Save a defined variable's new value where it is defined.
    Set {
        name: String,
        scope: Scope,
        value: String,
    },
    /// Add an undefined variable to a scope.
    Define {
        name: String,
        scope: AddScope,
        value: String,
    },
    /// Create and select an environment for a scope that has none.
    CreateEnvironment { scope: AddScope, name: String },
    /// "Set as variable": add or overwrite `name` with the selected text,
    /// typed as it reads (Bruno's `inferDataTypeFromText`).
    SetFromSelection {
        /// The editor whose selection it was: the outcome goes back to it.
        id: Id,
        name: String,
        scope: AddScope,
        value: String,
    },
    /// After "Set as variable" to the request replaced the selection:
    /// save the request (Bruno's `saveRequest` after the replace).
    SaveRequest,
}

/// Where the card may add an undefined variable this pass, and the scope
/// it guesses first (the request, the folder being edited, or the
/// collection).
#[derive(Clone, Debug, Default)]
pub struct CardContext {
    pub targets: Vec<AddTarget>,
    pub initial: Option<AddScope>,
    /// "Set as variable" is offered (Bruno's `supportsSetAsVariable`: not
    /// for GraphQL, gRPC or WebSocket requests).
    pub set_as_variable: bool,
}

#[derive(Clone)]
struct Current(u64, Arc<CardContext>);

fn context_id() -> Id {
    Id::new("codeedit-card-context")
}

fn action_id() -> Id {
    Id::new("codeedit-card-action")
}

/// What the cards drawn in this pass may add to.
pub fn set_card_context(ctx: &Context, context: Arc<CardContext>) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(context_id(), Current(pass, context)));
}

pub(super) fn card_context(ctx: &Context) -> Option<Arc<CardContext>> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Current>(context_id()))
        .filter(|c| c.0 == pass)
        .map(|c| c.1)
}

pub(super) fn push(ctx: &Context, action: CardAction) {
    ctx.data_mut(|d| d.insert_temp(action_id(), Some(action)));
}

/// The card's request of this frame, if any.
pub fn take_card_action(ctx: &Context) -> Option<CardAction> {
    ctx.data_mut(|d| d.remove_temp::<Option<CardAction>>(action_id()))
        .flatten()
}

/// The scopes whose variables the card edits and opens (Bruno's
/// `canGoToDefinition`): not runtime, `process.env`, dynamic or undefined.
pub fn editable(scope: Scope) -> bool {
    matches!(
        scope,
        Scope::Request | Scope::Folder | Scope::Collection | Scope::Environment | Scope::Global
    )
}

/// Bruno's `getScopeLabel` for an "Add to" scope.
fn add_label(scope: AddScope) -> &'static str {
    match scope {
        AddScope::Request => "Request",
        AddScope::Folder => "Folder",
        AddScope::Collection => "Collection",
        AddScope::Environment => "Environment",
        AddScope::Global => "Global",
    }
}

/// The card's edit of one variable, kept while it shows.
#[derive(Clone, Debug, Default)]
pub(super) struct CardEdit {
    pub name: String,
    /// The value being typed, while the editor is open.
    pub text: Option<String>,
    original: String,
    focus: bool,
    /// The "Add to" scope picked; else the guessed one.
    scope: Option<AddScope>,
    list_open: bool,
    /// The scope whose environment is being named, the name and an error.
    creating: Option<(AddScope, String, Option<String>)>,
}

impl CardEdit {
    /// Whether the card must stay up for it.
    pub fn busy(&self) -> bool {
        self.text.is_some() || self.creating.is_some() || self.list_open
    }
}

fn edit_id(id: Id) -> Id {
    id.with("card-edit")
}

pub(super) fn load(ui: &Ui, id: Id, name: &str) -> CardEdit {
    ui.data(|d| d.get_temp::<CardEdit>(edit_id(id)))
        .filter(|e| e.name == name)
        .unwrap_or_else(|| CardEdit {
            name: name.to_owned(),
            ..Default::default()
        })
}

pub(super) fn store(ui: &Ui, id: Id, edit: CardEdit) {
    ui.data_mut(|d| d.insert_temp(edit_id(id), edit));
}

pub(super) fn clear(ctx: &Context, id: Id) {
    ctx.data_mut(|d| d.remove_temp::<CardEdit>(edit_id(id)));
}

/// The variable name as a link that opens its definition.
pub(super) fn name_link(ui: &mut Ui, name: &str, scope: Scope) {
    let response = ui
        .add(
            Label::new(
                RichText::new(name)
                    .monospace()
                    .strong()
                    .color(accent())
                    .underline(),
            )
            .sense(Sense::click()),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    if response.clicked() {
        push(
            ui.ctx(),
            CardAction::Jump {
                name: name.to_owned(),
                scope,
            },
        );
    }
}

/// The value editor: Enter saves, Shift+Enter starts a new line, Escape
/// cancels and a click elsewhere saves. Returns the text to save, if any.
fn value_editor(ui: &mut Ui, id: Id, edit: &mut CardEdit, hint: &str) -> Option<String> {
    crate::secret_popover::hold_keys(ui.ctx());
    let editor_id = id.with("card-value-editor");
    let text = edit.text.get_or_insert_with(String::new);
    let had_focus = ui.memory(|m| m.has_focus(editor_id));
    let enter = had_focus && ui.input_mut(|i| super::take_exact(i, Modifiers::NONE, Key::Enter));
    let escape_pressed = ui.input(|i| i.key_pressed(Key::Escape));
    let response = ui.add(
        TextEdit::multiline(text)
            .id(editor_id)
            .hint_text(hint)
            .font(FontId::monospace(12.))
            .desired_rows(1)
            .desired_width(300.),
    );
    if std::mem::take(&mut edit.focus) {
        response.request_focus();
        if let Some(mut state) = TextEdit::load_state(ui.ctx(), editor_id) {
            let end = edit.text.as_deref().map_or(0, |t| t.chars().count());
            state
                .cursor
                .set_char_range(Some(text::CCursorRange::one(text::CCursor::new(end))));
            state.store(ui.ctx(), editor_id);
        }
        return None;
    }
    // egui drops the focus on Esc before the editor runs, so a focus lost
    // with Esc down is a cancel, not a commit.
    if escape_pressed && (had_focus || response.lost_focus()) {
        edit.text = None;
        return None;
    }
    if enter || response.lost_focus() {
        let text = edit.text.take().unwrap_or_default();
        if text != edit.original {
            return Some(text);
        }
    }
    None
}

/// A defined variable's value: shown, and edited in place on a click
/// (Bruno's `var-value-editor`). `shown` is the interpolated value.
pub(super) fn defined_value(
    ui: &mut Ui,
    id: Id,
    name: &str,
    scope: Scope,
    raw: &str,
    shown: &str,
) -> bool {
    let mut edit = load(ui, id, name);
    if edit.text.is_some() {
        if let Some(value) = value_editor(ui, id, &mut edit, "") {
            push(
                ui.ctx(),
                CardAction::Set {
                    name: name.to_owned(),
                    scope,
                    value,
                },
            );
        }
        store(ui, id, edit);
        return true;
    }
    let shown: String = shown.chars().take(2000).collect();
    let response = ui
        .add(
            Label::new(RichText::new(shown).monospace().size(12.).color(ink()))
                .wrap()
                .sense(Sense::click()),
        )
        .on_hover_cursor(CursorIcon::Text);
    if response.clicked() {
        edit.text = Some(raw.to_owned());
        edit.original = raw.to_owned();
        edit.focus = true;
    }
    store(ui, id, edit);
    false
}

/// The guessed scope's badge label for an undefined variable, when the
/// card can add it somewhere.
pub(super) fn new_badge(ctx: &Context, id: Id, name: &str) -> Option<&'static str> {
    let context = card_context(ctx)?;
    let edit = ctx
        .data(|d| d.get_temp::<CardEdit>(edit_id(id)))
        .filter(|e| e.name == name);
    chosen(&context, edit.as_ref().and_then(|e| e.scope)).map(|t| add_label(t.scope))
}

fn chosen(context: &CardContext, picked: Option<AddScope>) -> Option<AddTarget> {
    let enabled = |scope: AddScope| {
        context
            .targets
            .iter()
            .find(|t| t.scope == scope && t.enabled)
            .cloned()
    };
    picked
        .and_then(enabled)
        .or_else(|| context.initial.and_then(enabled))
        .or_else(|| {
            let enabled: Vec<&AddTarget> = context.targets.iter().filter(|t| t.enabled).collect();
            (enabled.len() == 1).then(|| enabled[0].clone())
        })
}

/// An undefined variable's value editor and Bruno's "Add to" switcher.
/// True while it needs the card to stay up.
pub(super) fn undefined_value(ui: &mut Ui, id: Id, name: &str, known: &Known) -> bool {
    let Some(context) = card_context(ui.ctx()) else {
        if known.environment().is_none() {
            ui.add_space(4.);
            ui.label(
                RichText::new("No active environment")
                    .size(11.)
                    .italics()
                    .color(muted()),
            );
        }
        return false;
    };
    let mut edit = load(ui, id, name);
    ui.add_space(6.);
    if edit.text.is_none() {
        let (rect, click) = ui.allocate_exact_size(vec2(300., 20.), Sense::click());
        ui.painter()
            .rect_stroke(rect, 3, Stroke::new(1_f32, edge()), StrokeKind::Inside);
        ui.painter().text(
            rect.left_center() + vec2(6., 0.),
            Align2::LEFT_CENTER,
            "Value",
            FontId::monospace(12.),
            muted(),
        );
        if click.on_hover_cursor(CursorIcon::Text).clicked() {
            edit.text = Some(String::new());
            edit.original.clear();
            edit.focus = true;
        }
    }
    let target = chosen(&context, edit.scope);
    let mut keep = edit.busy();
    if edit.text.is_some() {
        if let Some(value) = value_editor(ui, id, &mut edit, "Value") {
            match &target {
                Some(target) if !value.trim().is_empty() => push(
                    ui.ctx(),
                    CardAction::Define {
                        name: name.to_owned(),
                        scope: target.scope,
                        value,
                    },
                ),
                _ => edit.text = Some(value),
            }
        }
    }
    ui.add_space(6.);
    // The "Add to" toggle and its list.
    ui.horizontal(|ui| {
        let label = match &target {
            Some(t) => format!("Add to  {}", t.label),
            None => "Add to".into(),
        };
        let toggle = ui.add(Button::new(RichText::new(label).size(11.)).frame(false));
        Icon::ChevronDown.paint(ui, toggle.rect.right_center() + vec2(8., 0.), 10., muted());
        if toggle.clicked() {
            edit.list_open = !edit.list_open;
        }
    });
    if edit.list_open {
        for scope in context.targets.clone() {
            ui.push_id(("add-to", scope.label.as_str()), |ui| {
                scope_row(ui, &scope, target.as_ref(), &mut edit);
            });
        }
        keep = true;
    }
    if let Some((_, _, Some(error))) = &edit.creating {
        ui.label(RichText::new(error).size(11.).color(red()));
    }
    keep |= edit.busy();
    store(ui, id, edit);
    keep
}

/// One row of Bruno's VariableScopeList.
fn scope_row(ui: &mut Ui, scope: &AddTarget, chosen: Option<&AddTarget>, edit: &mut CardEdit) {
    let creating = edit
        .creating
        .as_ref()
        .is_some_and(|(s, _, _)| *s == scope.scope);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(16., 18.), Sense::hover());
        crate::varpanel::ui::paint_scope_icon(
            ui,
            scope.scope.kind(),
            r.center(),
            13.,
            if scope.enabled { ink() } else { muted() },
        );
        if scope.enabled {
            let selected = chosen.is_some_and(|c| c.scope == scope.scope);
            if ui
                .add(Button::selectable(
                    selected,
                    RichText::new(&scope.label).size(12.),
                ))
                .clicked()
            {
                edit.scope = Some(scope.scope);
                edit.list_open = false;
                edit.creating = None;
                // The value is typed next: the editor opens, keeping the
                // card up while the list shrinks away from the pointer.
                if edit.text.is_none() {
                    edit.text = Some(String::new());
                    edit.original.clear();
                }
                edit.focus = true;
            }
        } else if creating {
            let Some((_, name, error)) = &mut edit.creating else {
                return;
            };
            let input = ui.add(
                TextEdit::singleline(name)
                    .hint_text("Enter environment name")
                    .desired_width(160.),
            );
            let submit = ui.button("Create").clicked()
                || (input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            if input.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                edit.creating = None;
                return;
            }
            if submit {
                if name.trim().is_empty() {
                    *error = Some("Environment name is required".into());
                } else {
                    push(
                        ui.ctx(),
                        CardAction::CreateEnvironment {
                            scope: scope.scope,
                            name: name.trim().to_owned(),
                        },
                    );
                    edit.scope = Some(scope.scope);
                    edit.creating = None;
                }
            }
        } else {
            ui.label(
                RichText::new(format!("No {} selected", scope.label))
                    .size(12.)
                    .color(muted()),
            );
            if ui.link("Create One").clicked() {
                edit.creating = Some((scope.scope, String::new(), None));
            }
        }
    });
}
