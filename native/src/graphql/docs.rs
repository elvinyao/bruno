//! Bruno's Documentation Explorer (`@usebruno/graphql-docs`): a
//! navigation stack of schema, type and field pages with search.
use super::schema::{Arg, Field, Kind, Schema, Type, TypeRef};
use crate::theme::{accent, muted, palette, red, Icon};
use eframe::egui::{self, RichText, ScrollArea, TextEdit, Ui};

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Nav {
    Root,
    Type(String),
    /// A field: its type's name and the field's name.
    Field(String, String),
}

#[derive(Clone, Debug)]
struct Item {
    nav: Nav,
    search: String,
}

/// One search result.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Hit {
    /// A field of the type being searched within.
    Within(String, String, Vec<String>),
    Type(String),
    /// A field of another type, with the arguments that matched when its
    /// own name did not.
    Field(String, String, Vec<String>),
}

pub struct Explorer {
    stack: Vec<Item>,
    show_deprecated: bool,
    /// Results for the search they were computed for.
    cache: Option<(Nav, String, Vec<Hit>)>,
}

impl Default for Explorer {
    fn default() -> Self {
        Self {
            stack: vec![Item {
                nav: Nav::Root,
                search: String::new(),
            }],
            show_deprecated: false,
            cache: None,
        }
    }
}

/// What the explorer has to show.
pub enum Status<'a> {
    Loading,
    Error,
    Missing,
    Ready(&'a Schema),
}

fn is_match(text: &str, search: &str) -> bool {
    text.to_lowercase().contains(&search.to_lowercase())
}

/// Results a search lists at most.
pub const MAX_HITS: usize = 100;

/// Bruno's `SearchResults`: up to [`MAX_HITS`] matches, fields of the type
/// being searched within first. Bruno checks the cap before each type, so
/// one type's fields can run past it; here the cap holds for every hit.
pub fn search(schema: &Schema, within: Option<&str>, value: &str) -> Vec<Hit> {
    let mut within_hits = Vec::new();
    let mut types = Vec::new();
    let mut fields = Vec::new();
    let mut order: Vec<&Type> = Vec::with_capacity(schema.types.len());
    if let Some(ty) = within.and_then(|name| schema.get(name)) {
        order.push(ty);
    }
    order.extend(
        schema
            .types
            .iter()
            .filter(|t| Some(t.name.as_str()) != within),
    );
    let full = |a: &Vec<Hit>, b: &Vec<Hit>, c: &Vec<Hit>| a.len() + b.len() + c.len() >= MAX_HITS;
    for ty in order {
        if full(&within_hits, &types, &fields) {
            break;
        }
        let is_within = Some(ty.name.as_str()) == within;
        if !is_within && is_match(&ty.name, value) {
            types.push(Hit::Type(ty.name.clone()));
        }
        if !ty.kind.has_fields() {
            continue;
        }
        for field in &ty.fields {
            if full(&within_hits, &types, &fields) {
                break;
            }
            let mut args = Vec::new();
            if !is_match(&field.name, value) {
                args = field
                    .args
                    .iter()
                    .filter(|a| is_match(&a.name, value))
                    .map(|a| a.name.clone())
                    .collect();
                if args.is_empty() {
                    continue;
                }
            }
            if is_within {
                within_hits.push(Hit::Within(ty.name.clone(), field.name.clone(), args));
            } else {
                fields.push(Hit::Field(ty.name.clone(), field.name.clone(), args));
            }
        }
    }
    within_hits.extend(types);
    within_hits.extend(fields);
    within_hits
}

impl Explorer {
    fn top(&self) -> &Item {
        self.stack.last().expect("the root page stays")
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Bruno's `showDoc`: open a type or field page.
    pub fn open(&mut self, nav: Nav) {
        if self.top().nav != nav {
            self.stack.push(Item {
                nav,
                search: String::new(),
            });
            self.show_deprecated = false;
        }
    }

    pub fn back(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
            self.show_deprecated = false;
        }
    }

    pub fn nav(&self) -> &Nav {
        &self.top().nav
    }

    fn name(nav: &Nav) -> &str {
        match nav {
            Nav::Root => "Schema",
            Nav::Type(name) | Nav::Field(_, name) => name,
        }
    }

    #[cfg(test)]
    pub fn set_search(&mut self, text: &str) {
        self.stack.last_mut().unwrap().search = text.to_owned();
    }

    /// Draw the explorer; true when its close button is pressed.
    pub fn show(&mut self, ui: &mut Ui, status: Status<'_>) -> bool {
        let mut close = false;
        let mut go: Option<Nav> = None;
        ui.horizontal(|ui| {
            if self.stack.len() > 1 {
                let prev = Self::name(&self.stack[self.stack.len() - 2].nav).to_owned();
                if ui
                    .link(format!("‹ {prev}"))
                    .on_hover_text(format!("Go back to {prev}"))
                    .clicked()
                {
                    self.back();
                }
            }
            let title = match self.nav() {
                Nav::Root => "Documentation Explorer",
                nav => Self::name(nav),
            };
            ui.label(RichText::new(title).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Icon::X.button(ui, "Close Documentation Explorer").clicked() {
                    close = true;
                }
            });
        });
        let schema = match status {
            Status::Loading => {
                ui.spinner();
                return close;
            }
            Status::Error => {
                ui.colored_label(red(), "Error fetching schema");
                return close;
            }
            Status::Missing => {
                ui.colored_label(muted(), "No Schema Available");
                return close;
            }
            Status::Ready(schema) => schema,
        };
        let nav = self.nav().clone();
        let searchable = match &nav {
            Nav::Root => true,
            Nav::Type(name) => schema.get(name).is_some_and(|t| t.kind.has_fields()),
            Nav::Field(..) => false,
        };
        if searchable {
            let placeholder = format!("Search {}...", Self::name(&nav));
            let item = self.stack.last_mut().unwrap();
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut item.search)
                        .hint_text(placeholder)
                        .desired_width(ui.available_width() - 28.),
                );
                if !item.search.is_empty() && Icon::X.button(ui, "Clear").clicked() {
                    item.search.clear();
                }
            });
        }
        ui.add_space(6.);
        let search = self.top().search.trim().to_owned();
        ScrollArea::vertical()
            .id_salt(("graphql-docs", self.stack.len()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if !search.is_empty() {
                    go = self.results(ui, schema, &nav, &search);
                    return;
                }
                go = match &nav {
                    Nav::Root => schema_doc(ui, schema),
                    Nav::Type(name) => match schema.get(name) {
                        Some(ty) => type_doc(ui, schema, ty, &mut self.show_deprecated),
                        None => {
                            ui.colored_label(muted(), "No Description");
                            None
                        }
                    },
                    Nav::Field(ty, field) => {
                        match schema
                            .get(ty)
                            .and_then(|t| t.fields.iter().find(|f| f.name == *field))
                        {
                            Some(field) => field_doc(ui, field, &mut self.show_deprecated),
                            None => {
                                ui.colored_label(muted(), "No Description");
                                None
                            }
                        }
                    }
                };
            });
        if let Some(nav) = go {
            self.open(nav);
        }
        close
    }

    fn results(&mut self, ui: &mut Ui, schema: &Schema, nav: &Nav, search: &str) -> Option<Nav> {
        let within = match nav {
            Nav::Type(name) => Some(name.as_str()),
            _ => None,
        };
        let fresh = !matches!(&self.cache, Some((n, s, _)) if n == nav && s == search);
        if fresh {
            self.cache = Some((
                nav.clone(),
                search.to_owned(),
                self::search(schema, within, search),
            ));
        }
        let hits = &self.cache.as_ref().unwrap().2;
        if hits.is_empty() {
            ui.colored_label(muted(), "No results found.");
            return None;
        }
        let mut go = None;
        let others = hits.iter().any(|h| !matches!(h, Hit::Within(..)));
        let mut titled = false;
        for hit in hits {
            if within.is_some() && others && !titled && !matches!(hit, Hit::Within(..)) {
                category(ui, "other results");
                titled = true;
            }
            ui.horizontal_wrapped(|ui| match hit {
                Hit::Type(name) => {
                    if type_name_link(ui, name) {
                        go = Some(Nav::Type(name.clone()));
                    }
                }
                Hit::Within(ty, field, args) | Hit::Field(ty, field, args) => {
                    if matches!(hit, Hit::Field(..)) {
                        if type_name_link(ui, ty) {
                            go = Some(Nav::Type(ty.clone()));
                        }
                        ui.label(".");
                    }
                    if field_link(ui, field) {
                        go = Some(Nav::Field(ty.clone(), field.clone()));
                    }
                    if !args.is_empty() {
                        ui.label(format!("({})", args.join(", ")));
                    }
                }
            });
        }
        go
    }
}

fn category(ui: &mut Ui, title: &str) {
    ui.add_space(8.);
    ui.label(RichText::new(title).small().strong().color(muted()));
    ui.separator();
}

fn description(ui: &mut Ui, text: &str) {
    crate::markdown::view(ui, text);
}

fn type_name_link(ui: &mut Ui, name: &str) -> bool {
    ui.link(RichText::new(name).monospace().color(palette().keyword))
        .clicked()
}

fn field_link(ui: &mut Ui, name: &str) -> bool {
    ui.link(RichText::new(name).monospace().color(palette().property))
        .clicked()
}

/// A type reference; the named type is the link.
fn type_link(ui: &mut Ui, ty: &Option<TypeRef>) -> Option<Nav> {
    let ty = ty.as_ref()?;
    ui.link(RichText::new(&ty.text).monospace().color(palette().keyword))
        .on_hover_text(&ty.named)
        .clicked()
        .then(|| Nav::Type(ty.named.clone()))
}

fn arg_row(ui: &mut Ui, arg: &Arg, default: bool) -> Option<Nav> {
    let mut go = None;
    ui.label(
        RichText::new(&arg.name)
            .monospace()
            .color(palette().definition),
    );
    ui.label(":");
    go = go.or(type_link(ui, &arg.ty));
    if default {
        if let Some(value) = &arg.default {
            ui.monospace(format!("= {value}"));
        }
    }
    go
}

/// Bruno's `SchemaDoc`.
fn schema_doc(ui: &mut Ui, schema: &Schema) -> Option<Nav> {
    let text = if schema.description.is_empty() {
        "A GraphQL schema provides a root type for each kind of operation."
    } else {
        &schema.description
    };
    description(ui, text);
    category(ui, "root types");
    let mut go = None;
    for (keyword, root) in [
        ("query", &schema.query),
        ("mutation", &schema.mutation),
        ("subscription", &schema.subscription),
    ] {
        let Some(name) = root else {
            continue;
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(keyword).color(accent()));
            ui.label(":");
            if type_name_link(ui, name) {
                go = Some(Nav::Type(name.clone()));
            }
        });
    }
    go
}

/// Draw a row of a long list only when it is on screen: its height from
/// the last frame stands in for it while it is scrolled away, so a type
/// with thousands of fields lays out only what is visible.
fn lazy_row<R>(
    ui: &mut Ui,
    key: impl std::hash::Hash,
    add: impl FnOnce(&mut Ui) -> Option<R>,
) -> Option<R> {
    let id = ui.id().with(("docs-row", key));
    let width = ui.available_width();
    if let Some(height) = ui.data(|d| d.get_temp::<f32>(id)) {
        let rect = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(width, height));
        if !ui.is_rect_visible(rect) {
            ui.allocate_space(egui::vec2(width, height));
            return None;
        }
    }
    let row = ui.scope(add);
    let height = row.response.rect.height();
    ui.data_mut(|d| d.insert_temp(id, height));
    row.inner
}

fn field_row(ui: &mut Ui, owner: &Type, field: &Field) -> Option<Nav> {
    lazy_row(ui, (&owner.name, &field.name), |ui| {
        field_row_now(ui, owner, field)
    })
}

/// A field's signature as one label: `name(arg: Type = 1): Type`, with
/// the name and each named type clickable. One widget a row keeps a long
/// field list cheap to lay out.
fn signature(ui: &mut Ui, owner: &Type, field: &Field) -> Option<Nav> {
    use egui::text::{LayoutJob, TextFormat};
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let plain = ui.visuals().text_color();
    let mut job = LayoutJob::default();
    // Clickable spans: char range, where it leads, hover text.
    let mut links: Vec<(std::ops::Range<usize>, Nav, String)> = Vec::new();
    let mut chars = 0;
    let mut push =
        |job: &mut LayoutJob, text: &str, color: egui::Color32| -> std::ops::Range<usize> {
            job.append(text, 0., TextFormat::simple(font.clone(), color));
            let start = chars;
            chars += text.chars().count();
            start..chars
        };
    let name = push(&mut job, &field.name, palette().property);
    links.push((
        name,
        Nav::Field(owner.name.clone(), field.name.clone()),
        String::new(),
    ));
    let args: Vec<&Arg> = field
        .args
        .iter()
        .filter(|a| a.deprecation.is_none())
        .collect();
    if !args.is_empty() {
        push(&mut job, "(", plain);
        for (i, arg) in args.iter().enumerate() {
            if i > 0 {
                push(&mut job, ", ", plain);
            }
            push(&mut job, &arg.name, palette().definition);
            push(&mut job, ": ", plain);
            if let Some(ty) = &arg.ty {
                let span = push(&mut job, &ty.text, palette().keyword);
                links.push((span, Nav::Type(ty.named.clone()), ty.named.clone()));
            }
            if let Some(value) = &arg.default {
                push(&mut job, &format!(" = {value}"), plain);
            }
        }
        push(&mut job, ")", plain);
    }
    push(&mut job, ": ", plain);
    if let Some(ty) = &field.ty {
        let span = push(&mut job, &ty.text, palette().keyword);
        links.push((span, Nav::Type(ty.named.clone()), ty.named.clone()));
    }
    if let Some(value) = &field.default {
        push(&mut job, &format!(" = {value}"), plain);
    }
    job.wrap.max_width = ui.available_width();
    let (pos, galley, response) = egui::Label::new(job)
        .sense(egui::Sense::click())
        .layout_in_ui(ui);
    let hovered = response
        .hover_pos()
        .map(|p| galley.cursor_from_pos(p - pos).index)
        .and_then(|index| links.iter().find(|(span, ..)| span.contains(&index)));
    if let Some((span, _, tip)) = hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        // Underline the hovered link, as a link does.
        let start = galley.pos_from_cursor(egui::text::CCursor::new(span.start));
        let end = galley.pos_from_cursor(egui::text::CCursor::new(span.end));
        if (start.min.y - end.min.y).abs() < 1. {
            let y = start.max.y + pos.y;
            ui.painter().line_segment(
                [
                    egui::pos2(start.min.x + pos.x, y),
                    egui::pos2(end.min.x + pos.x, y),
                ],
                egui::Stroke::new(1.0_f32, palette().keyword),
            );
        }
        if !tip.is_empty() {
            response.clone().on_hover_text(tip.clone());
        }
    }
    ui.painter().galley(pos, galley.clone(), plain);
    if response.clicked() {
        return hovered.map(|(_, nav, _)| nav.clone());
    }
    None
}

fn field_row_now(ui: &mut Ui, owner: &Type, field: &Field) -> Option<Nav> {
    let go = signature(ui, owner, field);
    if !field.description.is_empty() {
        ui.indent("desc", |ui| description(ui, &field.description));
    }
    if let Some(reason) = &field.deprecation {
        ui.indent("deprecation", |ui| {
            ui.colored_label(red(), reason);
        });
    }
    go
}

fn type_list(ui: &mut Ui, title: &str, names: &[String]) -> Option<Nav> {
    if names.is_empty() {
        return None;
    }
    category(ui, title);
    let mut go = None;
    for name in names {
        if type_name_link(ui, name) {
            go = Some(Nav::Type(name.clone()));
        }
    }
    go
}

/// Bruno's `TypeDoc`.
fn type_doc(ui: &mut Ui, _schema: &Schema, ty: &Type, show_deprecated: &mut bool) -> Option<Nav> {
    let text = if ty.description.is_empty() {
        "No Description"
    } else {
        &ty.description
    };
    description(ui, text);
    let mut go = None;
    let (types_title, types) = match ty.kind {
        Kind::Union => ("possible types", &ty.possible),
        Kind::Interface => ("implementations", &ty.possible),
        Kind::Object => ("implements", &ty.interfaces),
        _ => ("", &ty.possible),
    };
    let has_types = !types_title.is_empty();
    if ty.kind == Kind::Object {
        go = go.or(type_list(ui, types_title, types));
    }
    if ty.kind.has_fields() {
        category(ui, "fields");
        for field in ty.fields.iter().filter(|f| f.deprecation.is_none()) {
            go = go.or(field_row(ui, ty, field));
        }
        let deprecated: Vec<&Field> = ty
            .fields
            .iter()
            .filter(|f| f.deprecation.is_some())
            .collect();
        if !deprecated.is_empty() {
            category(ui, "deprecated fields");
            if !*show_deprecated {
                if ui.button("Show deprecated fields...").clicked() {
                    *show_deprecated = true;
                }
            } else {
                for field in deprecated {
                    go = go.or(field_row(ui, ty, field));
                }
            }
        }
    }
    if ty.kind == Kind::Enum {
        category(ui, "values");
        let value_row = |ui: &mut Ui, value: &super::schema::EnumValue| {
            ui.label(RichText::new(&value.name).monospace().color(palette().atom));
            if !value.description.is_empty() {
                ui.indent("desc", |ui| description(ui, &value.description));
            }
            if let Some(reason) = &value.deprecation {
                ui.indent("deprecation", |ui| {
                    ui.colored_label(red(), reason);
                });
            }
        };
        for value in ty.values.iter().filter(|v| v.deprecation.is_none()) {
            value_row(ui, value);
        }
        let deprecated: Vec<_> = ty
            .values
            .iter()
            .filter(|v| v.deprecation.is_some())
            .collect();
        if !deprecated.is_empty() {
            category(ui, "deprecated values");
            if !*show_deprecated {
                if ui.button("Show deprecated values...").clicked() {
                    *show_deprecated = true;
                }
            } else {
                for value in deprecated {
                    value_row(ui, value);
                }
            }
        }
    }
    if has_types && ty.kind != Kind::Object {
        go = go.or(type_list(ui, types_title, types));
    }
    go
}

/// Bruno's `FieldDoc`.
fn field_doc(ui: &mut Ui, field: &Field, show_deprecated: &mut bool) -> Option<Nav> {
    let text = if field.description.is_empty() {
        "No Description"
    } else {
        &field.description
    };
    description(ui, text);
    if let Some(reason) = &field.deprecation {
        ui.colored_label(red(), reason);
    }
    let mut go = None;
    category(ui, "type");
    go = go.or(type_link(ui, &field.ty));
    let arg_item = |ui: &mut Ui, arg: &Arg| {
        let go = ui.horizontal_wrapped(|ui| arg_row(ui, arg, true)).inner;
        if !arg.description.is_empty() {
            ui.indent("desc", |ui| description(ui, &arg.description));
        }
        if let Some(reason) = &arg.deprecation {
            ui.colored_label(red(), reason);
        }
        go
    };
    let current: Vec<&Arg> = field
        .args
        .iter()
        .filter(|a| a.deprecation.is_none())
        .collect();
    if !current.is_empty() {
        category(ui, "arguments");
        for arg in current {
            go = go.or(arg_item(ui, arg));
        }
    }
    if !field.directives.is_empty() {
        category(ui, "directives");
        for directive in &field.directives {
            ui.monospace(directive);
        }
    }
    let deprecated: Vec<&Arg> = field
        .args
        .iter()
        .filter(|a| a.deprecation.is_some())
        .collect();
    if !deprecated.is_empty() {
        category(ui, "deprecated arguments");
        if !*show_deprecated {
            if ui.button("Show deprecated arguments...").clicked() {
                *show_deprecated = true;
            }
        } else {
            for arg in deprecated {
                go = go.or(arg_item(ui, arg));
            }
        }
    }
    go
}
