//! Bruno's Query Builder panel (`RequestPane/QueryBuilder`): the schema's
//! root operations as a tree of checkboxes beside the query editor. Ticking
//! writes the query and its variables; editing the query ticks the tree.
use super::builder::{
    self, available_roots, children, enum_values, input_fields, is_input_object, is_leaf, is_list,
    is_required, ArgValue, SyncError, Tree,
};
use super::schema::{Arg, Field, Schema, TypeRef};
use crate::theme::*;
use bruno_files::Graphql;
use eframe::egui::*;
use std::collections::{BTreeMap, BTreeSet};

pub const MIN_WIDTH: f32 = 200.;
pub const MAX_WIDTH: f32 = 600.;
const INDENT: f32 = 20.;

/// What the empty or failed panel asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Request {
    Introspection,
    File,
}

pub struct Builder {
    pub open: bool,
    pub width: f32,
    search: String,
    /// Root types shown expanded; `None` until a schema sets them.
    roots_open: Option<BTreeSet<&'static str>>,
    pub tree: Tree,
    pub sync_error: Option<SyncError>,
    /// The schema generation the tree belongs to.
    schema_gen: u64,
    initial_done: bool,
    last_generated: String,
    last_vars: String,
    last_var_names: BTreeSet<String>,
    /// The query and variables last looked at.
    seen: Option<(String, String)>,
    /// Input-object rows opened with their chevron.
    inputs_open: BTreeSet<String>,
    /// The rows of list arguments, the last one empty.
    lists: BTreeMap<String, Vec<String>>,
    /// The tree failed to draw (Bruno's error boundary).
    crashed: bool,
    /// A unique id, so each tab keeps its own panel width.
    uid: u64,
    #[cfg(test)]
    pub panic_next: bool,
}

impl Default for Builder {
    fn default() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            open: false,
            width: 320.,
            search: String::new(),
            roots_open: None,
            tree: Tree::default(),
            sync_error: None,
            schema_gen: 0,
            initial_done: false,
            last_generated: String::new(),
            last_vars: String::new(),
            last_var_names: BTreeSet::new(),
            seen: None,
            inputs_open: BTreeSet::new(),
            lists: BTreeMap::new(),
            crashed: false,
            uid: NEXT.fetch_add(1, Ordering::Relaxed),
            #[cfg(test)]
            panic_next: false,
        }
    }
}

/// What a user action in the tree changed.
#[derive(Default)]
struct Changes {
    generate: bool,
    request: Option<Request>,
}

fn label(text: &str, color: Color32) -> Label {
    Label::new(RichText::new(text).size(12.).color(color)).selectable(false)
}

fn chevron(ui: &mut Ui, open: bool, enabled: bool, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(16., 18.), Sense::click());
    let icon = if open && enabled {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let color = if response.hovered() && enabled {
        ink()
    } else {
        muted()
    };
    icon.paint(ui, rect.center(), size, color);
    response
}

fn type_label(ty: Option<&TypeRef>) -> &str {
    ty.map_or("", |t| t.text.as_str())
}

impl Builder {
    /// Forget the tree when the schema changes (Bruno resets on schema).
    fn follow_schema(&mut self, schema: &Schema, generation: u64) {
        if self.schema_gen != generation {
            let keep = (self.open, self.width, self.uid);
            *self = Self {
                open: keep.0,
                width: keep.1,
                uid: keep.2,
                schema_gen: generation,
                ..Self::default()
            };
            self.roots_open = Some(available_roots(schema).into_iter().collect());
        }
    }

    /// Editor → tree: follow edits to the query and variables. Returns
    /// whether it rewrote the variables (an emptied query drops the ones
    /// the tree made).
    pub fn sync(&mut self, schema: &Schema, generation: u64, body: &mut Graphql) -> bool {
        self.follow_schema(schema, generation);
        let now = (body.query.clone(), body.variables.clone());
        if self.seen.as_ref() == Some(&now) {
            return false;
        }
        self.seen = Some(now);
        let query = body.query.as_str();
        if !self.initial_done {
            if query.trim().is_empty() {
                return false;
            }
            self.initial_done = true;
            if let Err(error) = builder::validate(query) {
                self.sync_error = error;
                return false;
            }
            self.sync_error = None;
            if let Some(tree) = builder::read(query, schema, &body.variables) {
                if !tree.selections.is_empty() {
                    self.tree = tree;
                    self.last_generated = builder::normalize(query);
                }
            }
            return false;
        }
        if query.trim().is_empty() {
            self.sync_error = None;
            self.tree.selections.clear();
            self.tree.values.clear();
            self.tree.enabled.clear();
            self.last_generated.clear();
            if !self.last_var_names.is_empty() {
                return self.write_variables(body, serde_json::Map::new());
            }
            return false;
        }
        let normalized = builder::normalize(query);
        let query_same = normalized == self.last_generated;
        let vars_same = body.variables == self.last_vars;
        if self.sync_error.is_some() {
            match builder::validate(query) {
                Err(error) => self.sync_error = error,
                Ok(()) => {
                    self.sync_error = None;
                    if let Some(tree) = builder::read(query, schema, &body.variables) {
                        self.take_tree(tree);
                        self.last_generated = normalized;
                    }
                }
            }
            return false;
        }
        if query_same && vars_same {
            return false;
        }
        if !query_same {
            if let Err(error) = builder::validate(query) {
                self.sync_error = error;
                return false;
            }
            self.sync_error = None;
        }
        let vars = body.variables.trim();
        if !vars.is_empty() && serde_json::from_str::<serde_json::Value>(vars).is_err() {
            return false;
        }
        let Some(tree) = builder::read(query, schema, &body.variables) else {
            return false;
        };
        if query_same {
            self.tree.values = tree.values;
        } else {
            self.take_tree(tree);
        }
        false
    }

    fn take_tree(&mut self, tree: Tree) {
        self.tree.selections = tree.selections;
        self.tree.expanded.extend(tree.expanded);
        self.tree.values = tree.values;
        self.tree.enabled = tree.enabled;
    }

    fn write_variables(
        &mut self,
        body: &mut Graphql,
        values: serde_json::Map<String, serde_json::Value>,
    ) -> bool {
        let names = values.keys().cloned().collect();
        let Some(vars) = builder::merge_variables(&body.variables, values, &self.last_var_names)
        else {
            return false;
        };
        self.last_var_names = names;
        self.last_vars.clone_from(&vars);
        let changed = vars != body.variables;
        body.variables = vars;
        changed
    }

    /// Tree → editor: write the query (and variables) the tree describes.
    pub fn generate(&mut self, schema: &Schema, body: &mut Graphql) -> bool {
        let mut changed = false;
        if self.tree.selections.is_empty() {
            self.sync_error = None;
            if !self.last_generated.is_empty() {
                self.last_generated.clear();
                changed |= !body.query.is_empty();
                body.query.clear();
                if !self.last_var_names.is_empty() {
                    changed |= self.write_variables(body, serde_json::Map::new());
                }
            }
        } else {
            let out = builder::output(
                schema,
                &self.tree,
                &body.query,
                &body.variables,
                &self.last_var_names,
            );
            self.sync_error = out.multiple.then_some(SyncError::MultipleOperations);
            self.last_generated = builder::normalize(&out.query);
            changed |= out.query != body.query;
            body.query = out.query;
            if let Some(vars) = out.variables {
                self.last_var_names = out.names;
                self.last_vars.clone_from(&vars);
                changed |= vars != body.variables;
                body.variables = vars;
            }
        }
        self.seen = Some((body.query.clone(), body.variables.clone()));
        changed
    }

    /// The panel: the empty or failed state, the out-of-sync banner, or
    /// the search box and tree. Returns whether the query changed and
    /// what the user asked to load.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        schema: Option<(&Schema, u64)>,
        loading: bool,
        error: Option<&str>,
        body: &mut Graphql,
    ) -> (bool, Option<Request>) {
        let Some((schema, generation)) = schema else {
            return (false, empty_state(ui, loading, error));
        };
        let mut edited = self.sync(schema, generation, body);
        if let Some(SyncError::MultipleOperations) = self.sync_error {
            Frame::new()
                .fill(tint(palette().warning, 0.12))
                .corner_radius(4)
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        Icon::AlertTriangle.paint(
                            ui,
                            ui.cursor().min + vec2(7., 9.),
                            13.,
                            palette().warning,
                        );
                        ui.add_space(16.);
                        ui.label(RichText::new("Multiple operations detected").strong().size(12.));
                        ui.label(
                            RichText::new(
                                "The Query Builder supports a single operation at a time. Combine into one operation to sync.",
                            )
                            .size(12.)
                            .color(muted()),
                        );
                    });
                });
            return (edited, None);
        }
        if self.crashed {
            ui.vertical_centered(|ui| {
                ui.add_space(24.);
                ui.label(RichText::new("Something went wrong").strong());
                if ui.button("Try Again").clicked() {
                    self.crashed = false;
                }
            });
            return (edited, None);
        }
        ui.add(
            TextEdit::singleline(&mut self.search)
                .hint_text("Search operations...")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(4.);
        let mut changes = Changes::default();
        let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .id_salt(("query-builder-tree", self.uid))
                .show(ui, |ui| self.tree_rows(ui, schema, &mut changes));
        }));
        if drawn.is_err() {
            self.crashed = true;
        }
        if changes.generate {
            edited |= self.generate(schema, body);
        }
        (edited, changes.request)
    }

    fn tree_rows(&mut self, ui: &mut Ui, schema: &Schema, changes: &mut Changes) {
        #[cfg(test)]
        if std::mem::take(&mut self.panic_next) {
            panic!("query builder test panic");
        }
        ui.spacing_mut().item_spacing.y = 2.;
        let search = self.search.trim().to_lowercase();
        let active = self.tree.active_root();
        for root in available_roots(schema) {
            let Some(ty) = builder::root_type(schema, root) else {
                continue;
            };
            let disabled = active.is_some_and(|a| a != root);
            let open =
                !search.is_empty() || self.roots_open.as_ref().is_some_and(|r| r.contains(root));
            let row = ui
                .add_enabled_ui(!disabled, |ui| {
                    ui.horizontal(|ui| {
                        let c = chevron(ui, open, !disabled, 14.);
                        let name = ui.add(label(root, ink()).sense(Sense::click()));
                        ui.add(label(&ty.fields.len().to_string(), muted()));
                        c.clicked() || name.clicked()
                    })
                    .inner
                })
                .inner;
            if row && !disabled {
                let roots = self.roots_open.get_or_insert_with(BTreeSet::new);
                if !roots.remove(root) {
                    roots.insert(root);
                }
            }
            if !open || disabled {
                continue;
            }
            let fields: Vec<&Field> = ty
                .fields
                .iter()
                .filter(|f| search.is_empty() || f.name.to_lowercase().contains(&search))
                .collect();
            if fields.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(INDENT);
                    ui.add(label(
                        if search.is_empty() {
                            "No fields available."
                        } else {
                            "No matching fields."
                        },
                        muted(),
                    ));
                });
                continue;
            }
            self.fields(ui, schema, &fields, &[], root, 1, changes);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fields(
        &mut self,
        ui: &mut Ui,
        schema: &Schema,
        fields: &[&Field],
        unions: &[&str],
        parent: &str,
        depth: usize,
        changes: &mut Changes,
    ) {
        for member in unions {
            let path = format!("{parent}.__on_{member}");
            let open = self.tree.expanded.contains(&path);
            let mut checked = self.tree.selections.contains(&path);
            let clicked = ui
                .horizontal(|ui| {
                    ui.add_space(depth as f32 * INDENT);
                    let c = chevron(ui, open, true, 14.);
                    if ui.checkbox(&mut checked, "").changed() {
                        self.tree.toggle_field(schema, &path, None);
                        changes.generate = true;
                    }
                    let name =
                        ui.add(label(&format!("... on {member}"), accent()).sense(Sense::click()));
                    c.clicked() || name.clicked()
                })
                .inner;
            if clicked {
                self.tree.toggle_expand(&path);
            }
            if open {
                let (inner, inner_unions) = children(schema, schema.get(member));
                self.fields(ui, schema, &inner, &inner_unions, &path, depth + 1, changes);
            }
        }
        for field in fields {
            let path = format!("{parent}.{}", field.name);
            let leaf = is_leaf(schema, field.ty.as_ref());
            let has_args = !field.args.is_empty();
            let can_expand = !leaf || has_args;
            let open = can_expand && self.tree.expanded.contains(&path);
            let mut checked = self.tree.selections.contains(&path);
            let clicked = ui
                .horizontal(|ui| {
                    ui.add_space(depth as f32 * INDENT);
                    let c = if can_expand {
                        chevron(ui, open, true, 14.).clicked()
                    } else {
                        ui.add_space(16. + ui.spacing().item_spacing.x);
                        false
                    };
                    if ui.checkbox(&mut checked, "").changed() {
                        self.tree.toggle_field(schema, &path, Some(field));
                        changes.generate = true;
                    }
                    let mut name = ui.add(label(&field.name, ink()).sense(Sense::click()));
                    if !field.description.is_empty() {
                        name = name.on_hover_text(&field.description);
                    }
                    ui.add(label(":", muted()));
                    ui.add(label(type_label(field.ty.as_ref()), accent()));
                    c || name.clicked()
                })
                .inner;
            if clicked && can_expand {
                self.tree.toggle_expand(&path);
            }
            if !open {
                continue;
            }
            let named = field.ty.as_ref().and_then(|t| schema.get(&t.named));
            let (inner, inner_unions) = if leaf {
                (Vec::new(), Vec::new())
            } else {
                children(schema, named)
            };
            let has_children = !inner.is_empty() || !inner_unions.is_empty();
            let indent = (depth + 1) as f32 * INDENT;
            if has_args {
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    ui.add(label("ARGUMENTS", muted()).wrap_mode(TextWrapMode::Extend));
                });
                for arg in &field.args {
                    self.arg_row(ui, schema, &path, arg, indent + 8., changes);
                }
                if has_children {
                    ui.horizontal(|ui| {
                        ui.add_space(indent);
                        ui.add(label("FIELDS", muted()));
                    });
                }
            }
            if has_children {
                self.fields(ui, schema, &inner, &inner_unions, &path, depth + 1, changes);
            }
        }
    }

    fn arg_row(
        &mut self,
        ui: &mut Ui,
        schema: &Schema,
        field_path: &str,
        arg: &Arg,
        indent: f32,
        changes: &mut Changes,
    ) {
        let key = format!("{field_path}.{}", arg.name);
        let ty = arg.ty.as_ref();
        let input = is_input_object(schema, ty);
        let list = ty.is_some_and(is_list);
        let mut enabled = self.tree.enabled.contains(&key);
        let open = self.inputs_open.contains(&key);
        let mut toggled = false;
        let mut expand = false;
        ui.horizontal(|ui| {
            ui.add_space(indent);
            if input && !list {
                expand = chevron(ui, open, true, 12.)
                    .on_hover_text(if open { "Collapse" } else { "Expand" })
                    .clicked();
            } else {
                ui.add_space(16. + ui.spacing().item_spacing.x);
            }
            toggled = ui.checkbox(&mut enabled, "").changed();
            ui.add(label(&arg.name, ink()))
                .on_hover_text(&arg.description);
            if ty.is_some_and(is_required) {
                ui.add(label("!", red()));
            }
            if !enabled || input {
                ui.add(label(type_label(ty), accent()));
            }
            if input && list {
                info_tip(
                    ui,
                    "List arguments for complex types are not currently supported.",
                );
            }
            if enabled && !input && !list {
                changes.generate |= self.value_input(ui, schema, &key, ty);
            }
        });
        if toggled {
            self.tree.toggle_arg(field_path, &arg.name);
            changes.generate = true;
            if input && !list && self.tree.enabled.contains(&key) {
                self.inputs_open.insert(key.clone());
            }
        }
        if expand && !self.inputs_open.remove(&key) {
            self.inputs_open.insert(key.clone());
        }
        if enabled && list && !input {
            changes.generate |= self.list_rows(ui, schema, &key, ty, indent);
        }
        if input && !list && self.inputs_open.contains(&key) {
            self.input_rows(ui, schema, &key, field_path, ty, indent + INDENT, changes);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn input_rows(
        &mut self,
        ui: &mut Ui,
        schema: &Schema,
        parent_key: &str,
        field_path: &str,
        ty: Option<&TypeRef>,
        indent: f32,
        changes: &mut Changes,
    ) {
        for field in input_fields(schema, ty) {
            let key = format!("{parent_key}.{}", field.name);
            let fty = field.ty.as_ref();
            let input = is_input_object(schema, fty);
            let list = fty.is_some_and(is_list);
            let expandable = input && !list;
            let mut enabled = self.tree.enabled.contains(&key);
            let open = self.inputs_open.contains(&key);
            let mut toggled = false;
            let mut expand = false;
            ui.horizontal(|ui| {
                ui.add_space(indent);
                if expandable {
                    expand = chevron(ui, open, true, 12.)
                        .on_hover_text(if open { "Collapse" } else { "Expand" })
                        .clicked();
                } else {
                    ui.add_space(16. + ui.spacing().item_spacing.x);
                }
                toggled = ui.checkbox(&mut enabled, "").changed();
                ui.add(label(&field.name, ink()));
                if fty.is_some_and(is_required) {
                    ui.add(label("!", red()));
                }
                if !enabled || input {
                    ui.add(label(type_label(fty), accent()));
                }
                if input && list {
                    info_tip(
                        ui,
                        "List arguments for complex types are not currently supported.",
                    );
                }
                if !input && enabled {
                    changes.generate |= self.value_input(ui, schema, &key, fty);
                }
            });
            if toggled {
                self.tree.toggle_input_field(&key, field_path);
                changes.generate = true;
                if expandable && self.tree.enabled.contains(&key) {
                    self.inputs_open.insert(key.clone());
                }
            }
            if expand && !self.inputs_open.remove(&key) {
                self.inputs_open.insert(key.clone());
            }
            if expandable && self.inputs_open.contains(&key) {
                self.input_rows(ui, schema, &key, field_path, fty, indent + INDENT, changes);
            }
        }
    }

    /// Bruno's `ArgValueInput`: a picker for enums and booleans, a text
    /// box otherwise.
    fn value_input(
        &mut self,
        ui: &mut Ui,
        schema: &Schema,
        key: &str,
        ty: Option<&TypeRef>,
    ) -> bool {
        let mut value = match self.tree.values.get(key) {
            Some(ArgValue::One(v)) => v.clone(),
            Some(ArgValue::List(items)) => items.first().cloned().unwrap_or_default(),
            None => String::new(),
        };
        let changed = pick_or_type(ui, schema, ty, &mut value, key);
        if changed {
            self.tree.set_value(key, ArgValue::One(value));
        }
        changed
    }

    /// Bruno's `ListArgValueInput`: one row per item and an empty row
    /// that grows the list, each filled row with a remove button.
    fn list_rows(
        &mut self,
        ui: &mut Ui,
        schema: &Schema,
        key: &str,
        ty: Option<&TypeRef>,
        indent: f32,
    ) -> bool {
        let filled: Vec<String> = match self.tree.values.get(key) {
            Some(ArgValue::List(items)) => items.clone(),
            Some(ArgValue::One(v)) => vec![v.clone()],
            None => Vec::new(),
        };
        let rows = self.lists.entry(key.to_owned()).or_default();
        let current: Vec<String> = rows.iter().filter(|r| !r.is_empty()).cloned().collect();
        if current != filled || rows.is_empty() {
            *rows = filled;
            rows.push(String::new());
        }
        let mut changed = false;
        let mut remove = None;
        let count = rows.len();
        for (i, row) in rows.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add_space(indent + 16. + ui.spacing().item_spacing.x * 2. + 18.);
                changed |= pick_or_type(ui, schema, ty, row, &format!("{key}#{i}"));
                if (i + 1 < count || !row.is_empty())
                    && Icon::Trash.button(ui, "Remove item").clicked()
                {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            rows.remove(i);
            changed = true;
        }
        if rows.last().is_none_or(|r| !r.is_empty()) {
            rows.push(String::new());
        }
        if changed {
            let items = rows.iter().filter(|r| !r.is_empty()).cloned().collect();
            self.tree.set_value(key, ArgValue::List(items));
        }
        changed
    }
}

fn pick_or_type(
    ui: &mut Ui,
    schema: &Schema,
    ty: Option<&TypeRef>,
    value: &mut String,
    id: &str,
) -> bool {
    let options: Option<Vec<&str>> = if ty.is_some_and(|t| t.named == "Boolean") {
        Some(vec!["true", "false"])
    } else {
        enum_values(schema, ty)
    };
    match options {
        Some(options) => {
            let mut changed = false;
            ComboBox::from_id_salt(("qb-pick", id))
                .width(120.)
                .selected_text(if value.is_empty() {
                    "Select option"
                } else {
                    value.as_str()
                })
                .show_ui(ui, |ui| {
                    changed |= ui
                        .selectable_value(value, String::new(), "Select option")
                        .changed();
                    for option in options {
                        changed |= ui
                            .selectable_value(value, option.to_owned(), option)
                            .changed();
                    }
                });
            changed
        }
        None => ui
            .add(
                TextEdit::singleline(value)
                    .id(Id::new(("qb-value", id)))
                    .hint_text("Enter value")
                    .desired_width(ui.available_width().clamp(60., 160.)),
            )
            .changed(),
    }
}

/// Bruno's schema empty state: `No Schema Loaded` with the two ways to
/// load one, or `Failed to Load Schema` with the error and `Try Again`.
fn empty_state(ui: &mut Ui, loading: bool, error: Option<&str>) -> Option<Request> {
    let mut request = None;
    ui.vertical_centered(|ui| {
        ui.add_space(24.);
        let (title, first) = match error {
            Some(_) => {
                Icon::AlertTriangle.paint(
                    ui,
                    ui.cursor().min + vec2(ui.available_width() / 2., 16.),
                    32.,
                    palette().warning,
                );
                ui.add_space(36.);
                ("Failed to Load Schema", "Try Again")
            }
            None => ("No Schema Loaded", "Load from Introspection"),
        };
        ui.label(RichText::new(title).strong());
        ui.add_space(4.);
        ui.label(
            RichText::new(error.unwrap_or(
                "Load a GraphQL schema to explore operations and build queries visually.",
            ))
            .size(12.)
            .color(muted()),
        );
        ui.add_space(10.);
        let width = ui.available_width().min(220.);
        let label = if loading { "Loading…" } else { first };
        if ui
            .add_enabled(!loading, Button::new(label).min_size(vec2(width, 28.)))
            .clicked()
        {
            request = Some(Request::Introspection);
        }
        if ui
            .add_enabled(
                !loading,
                Button::new("Upload Schema File").min_size(vec2(width, 28.)),
            )
            .clicked()
        {
            request = Some(Request::File);
        }
    });
    request
}

impl Builder {
    /// The side panel id: one per tab.
    pub fn panel_id(&self) -> Id {
        Id::new(("graphql-query-builder", self.uid))
    }
}
