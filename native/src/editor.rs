use crate::codeedit::{Mode, VarText};
use crate::theme::*;
use bruno_files::{Field, Request};
use eframe::egui::*;

mod oauth1;

mod assert;
#[cfg(test)]
#[path = "editor/b13_tests.rs"]
mod b13_tests;
#[cfg(test)]
#[path = "editor/b15_qa_tests.rs"]
mod b15_qa_tests;
#[cfg(test)]
#[path = "editor/b15_tests.rs"]
mod b15_tests;
#[cfg(test)]
#[path = "editor/b15d_tests.rs"]
mod b15d_tests;
#[cfg(test)]
#[path = "editor/b21p2_qa_tests.rs"]
mod b21p2_qa_tests;
#[cfg(test)]
#[path = "editor/b8_tests.rs"]
mod b8_tests;
mod body;
pub(crate) mod bulk;
mod headers;
pub use headers::HeaderSource;
mod logic;
mod method;
mod settings;

pub(crate) use logic::{auth_mode_label, AUTH_MODES, COLLECTION_AUTH_MODES};
pub use logic::{auth_source, inherited_auth, Sort};
use logic::{Cell, SortMode};
pub(crate) use settings::tag_list;

#[derive(
    Default, Copy, Clone, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize,
)]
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
    Docs,
    Settings,
}

/// What the request editor needs to know about the collection around it.
pub struct Context {
    /// Tags used anywhere in the collection, offered as suggestions.
    pub all_tags: std::sync::Arc<[String]>,
    /// Tags inherited from parent folders, with the folder that sets each.
    pub inherited_tags: std::sync::Arc<[(String, String)]>,
    /// The request is a .bru file, whose tags allow no spaces.
    pub bru: bool,
    /// An inheriting request resolves to some authentication.
    pub inherited_auth: bool,
    /// The source's name ("Collection" or the folder's) and the
    /// authentication an inheriting request takes from it.
    pub inherited: Option<(
        String,
        std::sync::Arc<crate::folderconfig::RequestInherited>,
    )>,
    /// Collection, environment, folder and process variables, for whole
    /// `{{reference}}` values in the Vars tab.
    pub variables: std::sync::Arc<crate::vartype::Resolvable>,
    /// The collection's and folders' headers, outermost first, for
    /// "Show Additional Headers".
    pub inherited_headers: std::sync::Arc<[HeaderSource]>,
    /// The HTTP version the request goes out with, for the default headers.
    pub http_version: crate::default_headers::Version,
}

impl Default for Context {
    fn default() -> Self {
        Self {
            all_tags: Default::default(),
            inherited_tags: Default::default(),
            bru: true,
            inherited_auth: false,
            inherited: None,
            variables: Default::default(),
            inherited_headers: std::sync::Arc::new([]),
            http_version: crate::default_headers::Version::Http1,
        }
    }
}

/// Per-tab editor state that Bruno keeps with the request tab.
#[derive(Default)]
pub struct Pane {
    pub docs_editing: bool,
    /// Bruno's in-place Bulk Edit text of the query parameters and of the
    /// headers, while in bulk mode.
    pub bulk_params: Option<bulk::Bulk>,
    pub bulk_headers: Option<bulk::Bulk>,
    /// Name column sort of the Pre Request and Post Response tables.
    pub vars_sort: [Sort; 2],
    /// The inherited auth's source to open, from "Auth inherited from …"
    /// (`None` inside: the collection).
    pub open_auth: Option<Option<std::path::PathBuf>>,
    /// "Show Additional Headers" is on, and which of its groups are folded.
    pub show_additional: bool,
    pub inherited_closed: bool,
    pub request_closed: bool,
    /// The headers' source to open, from "Open headers in …" (`None`
    /// inside: the collection).
    pub open_headers: Option<Option<std::path::PathBuf>>,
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

/// Columns and behaviour of an editable key/value table.
struct Columns<'a> {
    descriptions: bool,
    /// Heading and placeholder of the value column.
    value: &'a str,
    value_tip: Option<&'a str>,
    /// Rows come from elsewhere: names are read-only and rows cannot be
    /// toggled, removed or added (path parameters).
    fixed: bool,
    /// Show Bruno's data type selector in the value cell.
    typed: bool,
    sort: Option<&'a mut Sort>,
    /// Variables a whole `{{reference}}` value resolves against, most
    /// specific first, for the data type warning.
    resolvable: Vec<&'a crate::vartype::Resolvable>,
    /// Bruno's per-cell row check (`getRowError`).
    row_error: Option<fn(&Field, Cell) -> Option<&'static str>>,
    /// Assertions: an `Expr` name column and an operator menu before the
    /// value, over the stored `"op value"` text.
    assert: bool,
    /// Row names that get Bruno's plain variable warning before the name.
    warned: Vec<String>,
    /// Where warned rows live (`request`, `folder` or `collection`), for
    /// the popover's "Move to environment" (B20).
    warn_scope: &'static str,
    /// Words the Name and Value cells offer while typed: Bruno's standard
    /// header names and MIME types (B20).
    words: (
        Option<&'static [&'static str]>,
        Option<&'static [&'static str]>,
    ),
}

impl Columns<'_> {
    fn plain(descriptions: bool) -> Self {
        Columns {
            descriptions,
            value: "Value",
            value_tip: None,
            fixed: false,
            typed: false,
            sort: None,
            resolvable: vec![],
            row_error: None,
            assert: false,
            warned: vec![],
            warn_scope: "request",
            words: (None, None),
        }
    }
}

fn table(ui: &mut Ui, rows: &mut Vec<Field>, descriptions: bool) -> TableEdit {
    table_with(ui, rows, Columns::plain(descriptions))
}

/// Up or down arrow of a sorted column header.
fn paint_arrow(ui: &Ui, center: Pos2, up: bool, color: Color32) {
    let stroke = Stroke::new(1.3_f32, color);
    let dir = if up { -1. } else { 1. };
    let tip = center + vec2(0., 4. * dir);
    ui.painter()
        .line_segment([center - vec2(0., 4. * dir), tip], stroke);
    ui.painter()
        .line_segment([tip, tip + vec2(-3., -3. * dir)], stroke);
    ui.painter()
        .line_segment([tip, tip + vec2(3., -3. * dir)], stroke);
}

/// The data type menu of a variable, with Bruno's validation warning.
pub(crate) fn type_selector(
    ui: &mut Ui,
    rect: Rect,
    field: &mut Field,
    index: usize,
    resolvable: &[&crate::vartype::Resolvable],
) -> bool {
    let mut changed = false;
    let kind = if field.data_type.is_empty() {
        "string".to_owned()
    } else {
        field.data_type.clone()
    };
    let kind = kind.as_str();
    let warning = crate::vartype::validate_with(&field.value, kind, resolvable);
    let label_rect = Rect::from_min_max(pos2(rect.right() - 62., rect.top()), rect.right_bottom());
    let response = ui.interact(label_rect, ui.id().with(("type", index)), Sense::click());
    let color = if response.hovered() { ink() } else { muted() };
    ui.painter().text(
        label_rect.right_center() - vec2(14., 0.),
        Align2::RIGHT_CENTER,
        kind,
        FontId::proportional(12.),
        color,
    );
    Icon::ChevronDown.paint(ui, label_rect.right_center() - vec2(6., 0.), 11., color);
    response.widget_info(|| {
        WidgetInfo::labeled(WidgetType::ComboBox, true, format!("Data type: {kind}"))
    });
    Popup::menu(&response).width(110.).show(|ui| {
        for name in bruno_files::DATA_TYPES {
            if ui.selectable_label(kind == name, name).clicked() {
                let stored = bruno_files::stored_data_type(name);
                if field.data_type != stored {
                    field.data_type = stored.into();
                    changed = true;
                }
            }
        }
    });
    if let Some(warning) = warning {
        let at = pos2(label_rect.left() - 4., rect.center().y);
        let hover = ui.interact(
            Rect::from_center_size(at, vec2(16., 16.)),
            ui.id().with(("type-warning", index)),
            Sense::hover(),
        );
        Icon::AlertTriangle.paint(ui, at, 13., accent());
        hover.on_hover_text(warning);
    }
    changed
}

/// Bruno's EditableTable column resize: dragging the divider after column
/// `handle` by `dx` moves width between that column and the next, each
/// kept at least 80 px wide (MIN_COLUMN_WIDTH). `widths` are the name and
/// description columns' shares of `inner`; the value column takes the rest.
fn resize_columns(
    widths: [f32; 2],
    handle: usize,
    dx: f32,
    inner: f32,
    descriptions: bool,
) -> [f32; 2] {
    const MIN: f32 = 80.;
    let inner = inner.max(1.);
    let key = inner * widths[0];
    let description = if descriptions { inner * widths[1] } else { 0. };
    let value = inner - key - description;
    let mut out = widths;
    if handle == 0 {
        let dx = dx.clamp(-(key - MIN).max(0.), (value - MIN).max(0.));
        out[0] = (key + dx) / inner;
    } else {
        let dx = dx.clamp(-(value - MIN).max(0.), (description - MIN).max(0.));
        out[1] = (description - dx) / inner;
    }
    out
}

fn table_with(ui: &mut Ui, rows: &mut Vec<Field>, mut columns: Columns<'_>) -> TableEdit {
    let descriptions = columns.descriptions;
    let mut edit_result = TableEdit::default();
    let mut remove = None;
    let width = ui
        .available_width()
        .max(if descriptions { 324. } else { 265. });
    // Bruno's useMouseRowDrag: rows can be dragged by their grip while the
    // table is in its own order.
    let reorderable = !columns.fixed
        && columns
            .sort
            .as_deref()
            .is_none_or(|sort| sort.mode == SortMode::Default);
    let left = if columns.fixed {
        0.
    } else if reorderable {
        40.
    } else {
        30.
    };
    let drag_id = ui.id().with("row-drag");
    let mut dragging: Option<usize> = ui.data(|d| d.get_temp(drag_id)).filter(|_| reorderable);
    let mut row_rects: Vec<(usize, Rect)> = Vec::new();
    let right = if columns.fixed { 0. } else { 34. };
    // Column widths are fractions of the row, dragged at the header's
    // dividers and remembered per table.
    let widths_id = ui.id().with("column-widths");
    let default_widths = [if descriptions { 0.23 } else { 0.4 }, 0.32];
    let mut widths: [f32; 2] = ui
        .data_mut(|d| d.get_temp(widths_id))
        .unwrap_or(default_widths);
    let inner = width - left - right;
    let key_width = inner * widths[0];
    let mut blank = Field::default();
    let count = rows.len();
    let order = match columns.sort.as_deref_mut() {
        Some(sort) => sort.display(rows),
        None => (0..count).collect(),
    };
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
            rail(),
        );
        let key_x = header.left() + left;
        let value_x = key_x + key_width;
        let end = header.right() - right;
        let description_x = if descriptions {
            end - inner * widths[1]
        } else {
            end
        };
        for (handle, x) in [(0, value_x), (1, description_x)] {
            if handle == 1 && !descriptions {
                continue;
            }
            let grip = Rect::from_x_y_ranges(x - 4. ..=x + 4., header.y_range());
            let drag = ui
                .interact(grip, ui.id().with(("resize", handle)), Sense::drag())
                .on_hover_cursor(CursorIcon::ResizeColumn);
            if drag.hovered() || drag.dragged() {
                painter.vline(x, header.y_range(), Stroke::new(2_f32, edge()));
            }
            if drag.dragged() {
                widths = resize_columns(widths, handle, drag.drag_delta().x, inner, descriptions);
                ui.data_mut(|d| d.insert_temp(widths_id, widths));
            }
        }
        let headings = [
            (key_x, if columns.assert { "Expr" } else { "Name" }),
            (value_x, columns.value),
            (description_x, "Description"),
        ];
        for (column, &(x, label)) in headings[..if descriptions { 3 } else { 2 }]
            .iter()
            .enumerate()
        {
            let text = painter.text(
                pos2(x + 6., header.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(13.),
                muted(),
            );
            if column == 0 {
                if let Some(sort) = columns.sort.as_deref_mut() {
                    let area = Rect::from_x_y_ranges(x..=value_x, header.y_range());
                    let click = ui.interact(area, ui.id().with("sort"), Sense::click());
                    if sort.mode != SortMode::Default {
                        paint_arrow(
                            ui,
                            pos2(text.right() + 10., header.center().y),
                            sort.mode == SortMode::Asc,
                            if click.hovered() { ink() } else { muted() },
                        );
                    }
                    let label = sort.mode.label();
                    click.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
                    if click.on_hover_text(label).clicked() {
                        sort.cycle(rows);
                    }
                }
            }
            if column == 1 {
                if let Some(tip) = columns.value_tip {
                    let center = pos2(text.right() + 10., header.center().y);
                    let hover = ui.interact(
                        Rect::from_center_size(center, vec2(16., 16.)),
                        ui.id().with("value-tip"),
                        Sense::hover(),
                    );
                    let color = if hover.hovered() { ink() } else { muted() };
                    painter.circle_stroke(center, 6., Stroke::new(1.2_f32, color));
                    painter.text(
                        center + vec2(0., 0.5),
                        Align2::CENTER_CENTER,
                        "i",
                        bold(9.),
                        color,
                    );
                    hover.on_hover_text(tip);
                }
            }
        }
        let mut area = header;
        let shown: Vec<usize> = if columns.fixed {
            order.clone()
        } else {
            order
                .iter()
                .copied()
                .chain(std::iter::once(count))
                .collect()
        };
        let mut cells: Vec<&mut Field> =
            rows.iter_mut().chain(std::iter::once(&mut blank)).collect();
        for &i in &shown {
            let field = &mut *cells[i];
            let (rect, _) = ui.allocate_exact_size(vec2(width, 34.), Sense::hover());
            area = area.union(rect);
            painter.hline(rect.x_range(), rect.top(), Stroke::new(1_f32, lift()));
            if i < count && reorderable {
                row_rects.push((i, rect));
                let grip =
                    Rect::from_center_size(rect.left_center() + vec2(9., 0.), vec2(14., 26.));
                let handle = ui
                    .interact(grip, ui.id().with(("grip", i)), Sense::drag())
                    .on_hover_cursor(CursorIcon::Grab);
                if handle.drag_started() {
                    dragging = Some(i);
                }
                let row_hovered = ui.rect_contains_pointer(rect);
                if row_hovered || dragging == Some(i) {
                    let color = if handle.hovered() || dragging == Some(i) {
                        ink()
                    } else {
                        muted()
                    };
                    paint_grip(&painter, grip.center(), color);
                }
            }
            if i < count && !columns.fixed {
                let offset = if reorderable { 25. } else { 15. };
                let checkbox =
                    Rect::from_center_size(rect.left_center() + vec2(offset, 0.), vec2(18., 20.));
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
                    if response.hovered() { red() } else { muted() },
                );
                if response.on_hover_text("Remove row").clicked() {
                    remove = Some(i);
                }
            }
            let typed = columns.typed && i < count;
            // Bruno's SensitiveWarningPopover before a Vars row's name.
            let warned = i < count && columns.warned.contains(&field.name);
            if warned {
                // Bruno's SensitiveWarningPopover: "Move to environment".
                let at = Rect::from_center_size(pos2(key_x + 10., rect.center().y), vec2(18., 22.));
                let warning = crate::sensitive::Warning {
                    scope: columns.warn_scope,
                    variable: Some(field.name.clone()),
                    message: crate::sensitive::plain_variable_warning(&field.name),
                };
                let id = ui.id().with(("plain-var", i));
                let known = crate::codeedit::known(ui.ctx());
                ui.scope_builder(UiBuilder::new().max_rect(at), |ui| {
                    crate::secret_popover::show(ui, id, &warning, None, "", known.as_deref(), None);
                });
            }
            let errors = match columns.row_error {
                Some(check) if i < count => (check(field, Cell::Name), check(field, Cell::Value)),
                _ => (None, None),
            };
            for (x, end, hint, value) in [
                (key_x, value_x, "Name", &mut field.name),
                (value_x, description_x, columns.value, &mut field.value),
                (description_x, end, "Description", &mut field.description),
            ] {
                if x >= end {
                    continue;
                }
                let reserve = if typed && x == value_x { 66. } else { 0. };
                let lead = if columns.assert && x == value_x {
                    assert::OPERATOR_WIDTH
                } else {
                    0.
                };
                let lead = if warned && x == key_x { 18. } else { lead };
                let cell =
                    Rect::from_x_y_ranges(x + 5. + lead..=end - 5. - reserve, rect.y_range());
                if columns.assert && x == value_x {
                    let menu = Rect::from_x_y_ranges(x + 4. ..=x + lead, rect.y_range());
                    if i == count {
                        // The blank row takes its expression first, so an
                        // operator or value alone adds no row without one.
                        assert::blank_operator(ui, menu);
                        continue;
                    }
                    edit_result.data |= assert::operator_menu(ui, menu, value, i);
                    let (operator, current) = assert::parse(value);
                    if assert::is_unary(operator) {
                        continue;
                    }
                    let mut text = current.to_owned();
                    let hint_text = RichText::new("Value").color(placeholder());
                    let response = ui.put(
                        cell,
                        VarText::new(&mut text)
                            .id(ui.id().with(("Value", i)))
                            .hint(hint_text),
                    );
                    if response.changed() {
                        *value = assert::with_value(value, &text);
                        edit_result.data = true;
                    }
                    continue;
                }
                if columns.fixed && hint == "Name" {
                    ui.put(
                        cell,
                        Label::new(RichText::new(value.as_str()).color(ink())).truncate(),
                    );
                    continue;
                }
                let id = ui.id().with((hint, i));
                let hint = if columns.assert && hint == "Name" {
                    "Expr"
                } else {
                    hint
                };
                let hint_text = RichText::new(hint).color(placeholder());
                let response = if hint == "Name" {
                    match columns.words.0 {
                        Some(words) => ui.put(
                            cell,
                            VarText::new(value).id(id).hint(hint_text).words(words),
                        ),
                        None => {
                            let edit = TextEdit::singleline(value)
                                .id(id)
                                .frame(false)
                                .margin(0.)
                                .vertical_align(Align::Center)
                                .hint_text(hint_text);
                            ui.put(cell, edit)
                        }
                    }
                } else if let (Some(words), "Value") = (columns.words.1, hint) {
                    ui.put(
                        cell,
                        VarText::new(value).id(id).hint(hint_text).words(words),
                    )
                } else {
                    ui.put(cell, VarText::new(value).id(id).hint(hint_text))
                };
                let checked = match hint {
                    "Name" => Some(Cell::Name),
                    "Description" => None,
                    _ => Some(Cell::Value),
                };
                let error = match checked {
                    Some(Cell::Name) => errors.0,
                    Some(Cell::Value) => errors.1,
                    None => None,
                };
                {
                    if let Some(message) = error {
                        let at = pos2(cell.right() - 7., cell.center().y);
                        let hover = ui.interact(
                            Rect::from_center_size(at, vec2(16., 16.)),
                            ui.id().with(("row-error", hint, i)),
                            Sense::hover(),
                        );
                        Icon::AlertTriangle.paint(ui, at, 13., red());
                        hover.on_hover_text(message);
                    }
                }
                if hint == "Description" {
                    edit_result.description |= response.changed();
                } else {
                    edit_result.data |= response.changed();
                }
                if hint == "Description" && !value.is_empty() {
                    response.on_hover_text(value.as_str());
                }
            }
            if typed {
                let cell = Rect::from_x_y_ranges(value_x..=description_x - 4., rect.y_range());
                edit_result.data |= type_selector(ui, cell, field, i, &columns.resolvable);
            }
        }
        if descriptions {
            painter.vline(description_x, area.y_range(), Stroke::new(1_f32, lift()));
        }
        let lines: &[f32] = if columns.fixed {
            &[value_x]
        } else {
            &[value_x, end]
        };
        for &x in lines {
            painter.vline(x, area.y_range(), Stroke::new(1_f32, lift()));
        }
        painter.rect_stroke(area, 6, Stroke::new(1_f32, lift()), StrokeKind::Inside);
        if let Some(from) = dragging {
            let pointer = ui.input(|i| i.pointer.interact_pos());
            let target = pointer.and_then(|p| drop_target(&row_rects, p.y));
            if let Some((to, rect)) = target.and_then(|to| {
                row_rects
                    .iter()
                    .find(|(i, _)| *i == to)
                    .map(|(_, r)| (to, *r))
            }) {
                let y = if to > from { rect.bottom() } else { rect.top() };
                painter.hline(rect.x_range(), y, Stroke::new(2_f32, accent()));
                if ui.input(|i| i.pointer.any_released()) {
                    if move_row(rows, from, to) {
                        edit_result.data = true;
                    }
                    dragging = None;
                }
            }
            if !ui.input(|i| i.pointer.any_down()) {
                dragging = None;
            }
        }
    });
    ui.data_mut(|d| match dragging {
        Some(i) => d.insert_temp(drag_id, i),
        None => d.remove::<usize>(drag_id),
    });
    if let Some(i) = remove {
        rows.remove(i);
        if let Some(sort) = columns.sort {
            sort.removed(i);
        }
        edit_result.data = true;
    }
    if !blank.name.is_empty() || !blank.value.is_empty() || !blank.description.is_empty() {
        rows.push(blank);
    }
    edit_result
}

/// The row a drag dropped at height `y`: the row under it, else the
/// first or last row when above or below the table.
pub(crate) fn drop_target(rows: &[(usize, Rect)], y: f32) -> Option<usize> {
    let (first, last) = (rows.first()?, rows.last()?);
    if y < first.1.top() {
        return Some(first.0);
    }
    if y > last.1.bottom() {
        return Some(last.0);
    }
    rows.iter()
        .find(|(_, r)| r.y_range().contains(y))
        .map(|(i, _)| *i)
}

/// Move row `from` to `to` (Bruno's `updatedOrder.splice`); whether the
/// order changed.
pub(crate) fn move_row(rows: &mut Vec<Field>, from: usize, to: usize) -> bool {
    if from == to || from >= rows.len() || to >= rows.len() {
        return false;
    }
    let row = rows.remove(from);
    rows.insert(to, row);
    true
}

/// Bruno's `IconGripVertical`: two columns of three dots.
fn paint_grip(painter: &Painter, center: Pos2, color: Color32) {
    for dx in [-2.5, 2.5] {
        for dy in [-5., 0., 5.] {
            painter.circle_filled(center + vec2(dx, dy), 1.3, color);
        }
    }
}

/// Folder and collection Vars, with Bruno's warning on the plain rows a
/// sensitive field sends (`warned`, in `scope`).
pub(crate) fn variables_warned(
    ui: &mut Ui,
    pre: &mut Vec<Field>,
    post: &mut Vec<Field>,
    warned: &[String],
    scope: &'static str,
) -> bool {
    let id = ui.id().with("vars-sort");
    let mut sorts = ui.data(|d| d.get_temp::<[Sort; 2]>(id)).unwrap_or_default();
    let changed = sorted_variables(
        ui,
        pre,
        post,
        &mut sorts,
        None,
        "You can write any valid JS Template Literal here",
        (warned, scope),
    );
    ui.data_mut(|d| d.insert_temp(id, sorts));
    changed
}

/// Bruno's Pre Request and Post Response variable tables.
#[allow(clippy::too_many_arguments)]
fn sorted_variables(
    ui: &mut Ui,
    pre: &mut Vec<Field>,
    post: &mut Vec<Field>,
    sorts: &mut [Sort; 2],
    scopes: Option<&crate::vartype::Resolvable>,
    expr_tip: &str,
    (warned, warn_scope): (&[String], &'static str),
) -> bool {
    let mut changed = false;
    // The variables of this table resolve references before outer scopes.
    let mut local = crate::vartype::Resolvable::new();
    crate::vartype::add_fields(&mut local, pre);
    let [pre_sort, post_sort] = sorts;
    for (title, fields, sort, post) in [
        ("Pre Request", pre, pre_sort, false),
        ("Post Response", post, post_sort, true),
    ] {
        ui.push_id(title, |ui| {
            ui.weak(title);
            ui.add_space(5.);
            let columns = Columns {
                descriptions: true,
                value: if post { "Expr" } else { "Value" },
                value_tip: post.then_some(expr_tip),
                fixed: false,
                typed: !post,
                sort: Some(sort),
                resolvable: [Some(&local), scopes].into_iter().flatten().collect(),
                row_error: Some(logic::variable_error),
                assert: false,
                warned: if post { vec![] } else { warned.to_vec() },
                warn_scope,
                words: (None, None),
            };
            changed |= table_with(ui, fields, columns).changed();
        });
        ui.add_space(12.);
    }
    changed
}

fn header_columns() -> Columns<'static> {
    Columns {
        row_error: Some(logic::header_error),
        words: (
            Some(crate::codeedit::words::HEADER_NAMES),
            Some(crate::codeedit::words::MIME_TYPES),
        ),
        ..Columns::plain(true)
    }
}

/// Headers with Bruno's in-place Bulk Edit: the table, or a text editor of
/// `name:value` lines, switched by the link under it. `bulk` holds the text
/// while in bulk mode.
pub(crate) fn headers_inline(
    ui: &mut Ui,
    rows: &mut Vec<Field>,
    bulk: &mut Option<bulk::Bulk>,
) -> bool {
    inline_bulk(ui, rows, bulk, header_columns()).changed()
}

/// A key/value table with Bruno's in-place Bulk Edit: the table, or a text
/// editor of `name:value` lines (`//` before a disabled row), switched by
/// the link under it. `bulk` holds the text while in bulk mode.
fn inline_bulk(
    ui: &mut Ui,
    rows: &mut Vec<Field>,
    bulk: &mut Option<bulk::Bulk>,
    columns: Columns<'_>,
) -> TableEdit {
    let mut edits = TableEdit::default();
    let toggle;
    if let Some(state) = bulk {
        state.follow(rows);
        ui.push_id("bulk-text", |ui| {
            let frame = Frame::new()
                .stroke(Stroke::new(1_f32, edge()))
                .corner_radius(6)
                .inner_margin(6.);
            frame.show(ui, |ui| {
                ui.set_min_height(190.);
                if code(ui, &mut state.text, "name:value", Mode::Plain) {
                    if let Some(parsed) = state.edited(rows) {
                        *rows = parsed;
                        edits.data = true;
                    }
                }
            });
        });
        toggle = "Key/Value Edit";
    } else {
        edits = table_with(ui, rows, columns);
        toggle = "Bulk Edit";
    }
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 26.),
        Layout::right_to_left(Align::Center),
        |ui| {
            if ui
                .link(RichText::new(toggle).size(12.).color(blue()))
                .clicked()
            {
                *bulk = match bulk {
                    Some(_) => None,
                    None => Some(bulk::Bulk::enter(rows)),
                };
            }
        },
    );
    edits
}

/// Bruno's code editor (see [`crate::codeedit::code`]).
pub(crate) fn code(ui: &mut Ui, text: &mut String, hint: &str, mode: Mode) -> bool {
    crate::codeedit::code(ui, text, hint, mode)
}

/// A Docs editor (B23): the Markdown toolbar over the code editor.
pub(crate) fn markdown(ui: &mut Ui, text: &mut String, hint: &str) -> bool {
    // The code editor's text field is `ui.id().with("code")`.
    let id = ui.id().with("code");
    let toolbar = crate::mdtoolbar::toolbar(ui, id, text);
    code(ui, text, hint, Mode::Plain) | toolbar
}

/// A menu row with Bruno's check mark beside the selected item.
pub(crate) fn checked_item(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let response = ui.add(
        Button::new(label)
            .frame(false)
            .min_size(vec2(ui.available_width().max(150.), 24.)),
    );
    if selected {
        Icon::Check.paint(
            ui,
            response.rect.right_center() - vec2(10., 0.),
            14.,
            accent(),
        );
    }
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, label));
    response
}

/// Bruno's authentication mode dropdown: readable names with a check mark
/// beside the current mode.
fn auth_mode_menu(ui: &mut Ui, mode: &mut String, collection: bool) -> bool {
    let mut changed = false;
    let label = auth_mode_label(mode).to_owned();
    let picker = dropdown(ui, &label, 0., false);
    let ids: Vec<&str> = if collection {
        COLLECTION_AUTH_MODES.to_vec()
    } else {
        AUTH_MODES.iter().map(|m| m.0).collect()
    };
    Popup::menu(&picker).width(190.).show(|ui| {
        for id in ids {
            let name = auth_mode_label(id);
            let item = checked_item(ui, name, mode == id);
            if logic::auth_mode_beta(id) {
                beta_badge(ui, &item, name);
            }
            if item.clicked() && mode != id {
                *mode = id.into();
                changed = true;
            }
        }
    });
    changed
}

/// Bruno's "Beta" status badge after a menu item's text.
fn beta_badge(ui: &Ui, item: &Response, text: &str) {
    let font = TextStyle::Button.resolve(ui.style());
    let width = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, ink())
        .size()
        .x;
    let galley = ui
        .painter()
        .layout_no_wrap("Beta".into(), FontId::proportional(10.), blue());
    let left = item.rect.left() + ui.spacing().button_padding.x + width + 6.;
    let rect = Rect::from_min_size(
        pos2(left, item.rect.center().y - galley.size().y / 2. - 1.),
        galley.size() + vec2(10., 2.),
    );
    ui.painter()
        .rect_filled(rect, 4., blue().gamma_multiply(0.1));
    ui.painter().galley(rect.min + vec2(5., 1.), galley, blue());
}

/// Where an authentication form is edited.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuthOwner {
    Request,
    /// The collection: no Inherit mode.
    Collection,
    /// A folder: Inherit shows only the mode, since the caller names the
    /// source it inherits from.
    Folder,
}

pub(crate) fn auth_panel(
    ui: &mut Ui,
    req: &mut Request,
    oauth: &mut crate::oauth2::Controls<'_>,
    collection: bool,
) -> bool {
    let owner = if collection {
        AuthOwner::Collection
    } else {
        AuthOwner::Request
    };
    auth_form(ui, req, oauth, owner)
}

/// Bruno's Auth tab of an inheriting request: the mode menu, "Auth
/// inherited from {source}:" with the source's mode as a link to its Auth
/// settings, and the source's fields, read-only.
fn inherited_auth_view(
    ui: &mut Ui,
    req: &mut Request,
    oauth: &mut crate::oauth2::Controls<'_>,
    context: &Context,
    open: &mut Option<Option<std::path::PathBuf>>,
) -> bool {
    let Some((name, source)) = &context.inherited else {
        return auth_panel(ui, req, oauth, false);
    };
    let mut changed = false;
    let before = req.auth_type.clone();
    changed |= auth_mode_menu(ui, &mut req.auth_type, false);
    if before != req.auth_type {
        // Another mode: its form, without drawing the mode menu twice.
        return auth_body(ui, req, oauth, AuthOwner::Request, &before) || changed;
    }
    ui.add_space(6.);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        ui.label(
            RichText::new("Auth inherited from")
                .color(muted())
                .size(12.5),
        )
        .on_hover_text(format!("Auth inherited from {name}"));
        ui.label(RichText::new(format!("{name}:")).size(12.5).strong());
        let label = auth_mode_label(&source.mode).to_owned();
        let response = ui
            .add(Label::new(RichText::new(&label).color(accent()).size(12.5)).sense(Sense::click()))
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("Open {label} auth in {name}"));
        if response.clicked() {
            *open = Some(source.folder.clone());
        }
    });
    ui.add_space(10.);
    // The inherited OAuth 2.0 keeps its own review and token panel.
    if source.mode == "oauth2" {
        return oauth.show(ui, req) || changed;
    }
    let mut shown = Request {
        auth_type: source.mode.clone(),
        auth: source.auth.clone(),
        ..Default::default()
    };
    ui.add_enabled_ui(false, |ui| {
        ui.push_id("inherited-auth-fields", |ui| {
            // The form's own mode menu is left out: the fields only.
            auth_fields_only(ui, &mut shown, oauth);
        });
    });
    changed
}

pub(crate) fn auth_form(
    ui: &mut Ui,
    req: &mut Request,
    oauth: &mut crate::oauth2::Controls<'_>,
    owner: AuthOwner,
) -> bool {
    let before = req.auth_type.clone();
    let changed = auth_mode_menu(ui, &mut req.auth_type, owner == AuthOwner::Collection);
    auth_body(ui, req, oauth, owner, &before) || changed
}

/// The fields of `req`'s mode, as the folder settings show them (missing
/// fields filled in), for the read-only inherited view.
fn auth_fields_only(ui: &mut Ui, req: &mut Request, oauth: &mut crate::oauth2::Controls<'_>) {
    let mode = req.auth_type.clone();
    auth_body(ui, req, oauth, AuthOwner::Folder, &mode);
}

fn auth_body(
    ui: &mut Ui,
    req: &mut Request,
    oauth: &mut crate::oauth2::Controls<'_>,
    owner: AuthOwner,
    before: &str,
) -> bool {
    let mut changed = false;
    if owner == AuthOwner::Folder && req.auth_type == "inherit" {
        if before != req.auth_type {
            req.auth.clear();
        }
        return changed;
    }
    if before != req.auth_type || owner != AuthOwner::Request {
        let names: &[&str] = match req.auth_type.as_str() {
            "basic" => &["username", "password"],
            "bearer" => &["token"],
            "apikey" => &["key", "value", "placement"],
            mode if logic::signed_auth_form(mode).is_some() => bruno_files::auth_fields(mode),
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
                data_type: String::new(),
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
    if let Some(form) = logic::signed_auth_form(&req.auth_type) {
        return signed_auth_panel(ui, req, form) || changed;
    }
    ui.add_space(6.);
    Grid::new("auth").spacing([14., 10.]).show(ui, |ui| {
        for field in &mut req.auth {
            ui.label(logic::auth_field_label(&field.name));
            if field.name == "placement" {
                let label = |id: &str| {
                    if id == "query" {
                        "Query Params"
                    } else {
                        "Header"
                    }
                };
                let current = label(&field.value);
                let picker = dropdown(ui, current, 140., true);
                Popup::menu(&picker).show(|ui| {
                    for mode in ["header", "query"] {
                        if checked_item(ui, label(mode), field.value == mode).clicked()
                            && field.value != mode
                        {
                            field.value = mode.into();
                            changed = true;
                        }
                    }
                });
            } else {
                let secret = matches!(field.name.as_str(), "password" | "token" | "value");
                let response = if secret {
                    secret_edit(
                        ui,
                        &field.name,
                        &mut field.value,
                        "Value or {{variable}}",
                        350.,
                    )
                } else {
                    crate::codeedit::var_field(
                        ui,
                        VarText::new(&mut field.value)
                            .id(ui.id().with(("auth", field.name.as_str())))
                            .hint("Value or {{variable}}"),
                        350.,
                    )
                };
                changed |= response.changed();
            }
            ui.end_row();
        }
    });
    changed
}

/// The Digest, NTLM, WSSE, AWS Sig v4 and Akamai EdgeGrid forms: Bruno's
/// labels in its order, masked secrets with the eye toggle, and the
/// EdgeGrid "Advanced Settings" with their InfoTips. A field the file
/// lacks is added when it is first filled in.
fn signed_auth_panel(ui: &mut Ui, req: &mut Request, form: &[logic::AuthField]) -> bool {
    let mut changed = false;
    let mode = req.auth_type.clone();
    // Bruno shows the request URL where no EdgeGrid Base URL is set.
    let url_hint = if req.url.trim().is_empty() {
        "Value or {{variable}}".to_owned()
    } else {
        req.url.clone()
    };
    ui.add_space(6.);
    let mut rows = |ui: &mut Ui, advanced: bool| {
        Grid::new(("auth", advanced))
            .spacing([14., 10.])
            .show(ui, |ui| {
                for spec in form.iter().filter(|f| f.advanced == advanced) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        ui.label(spec.label);
                        if let Some(tip) = spec.tip {
                            info_tip(ui, tip);
                        }
                    });
                    let at = req.auth.iter().position(|f| f.name == spec.name);
                    let mut scratch = String::new();
                    let value = match at {
                        Some(i) => &mut req.auth[i].value,
                        None => &mut scratch,
                    };
                    let hint = if spec.name == "baseURL" {
                        url_hint.as_str()
                    } else {
                        "Value or {{variable}}"
                    };
                    let edited = if spec.secret {
                        secret_edit(ui, (mode.as_str(), spec.name), value, hint, 350.).changed()
                    } else {
                        crate::codeedit::var_field(
                            ui,
                            VarText::new(value)
                                .id(ui.id().with(("auth", mode.as_str(), spec.name)))
                                .hint(hint),
                            350.,
                        )
                        .changed()
                    };
                    if edited {
                        changed = true;
                        if at.is_none() {
                            req.auth.push(Field {
                                name: spec.name.into(),
                                value: scratch,
                                enabled: true,
                                ..Field::default()
                            });
                        }
                    }
                    ui.end_row();
                }
            });
    };
    rows(ui, false);
    if form.iter().any(|f| f.advanced) {
        ui.add_space(14.);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            let (rect, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
            Icon::Settings.paint(ui, rect.center(), 15., muted());
            ui.label(RichText::new("Advanced Settings").strong());
        });
        ui.add_space(8.);
        rows(ui, true);
    }
    changed
}

/// The Docs sub-tab: a Markdown editor, or its preview where a double
/// click starts editing.
fn docs(ui: &mut Ui, req: &mut Request, pane: &mut Pane) -> bool {
    docs_editor(ui, &mut req.docs, &mut pane.docs_editing)
}

/// Bruno's Docs tab: a Markdown editor while `editing`, else its preview,
/// where a double click starts editing. Returns whether the text changed.
pub(crate) fn docs_editor(ui: &mut Ui, docs: &mut String, editing: &mut bool) -> bool {
    if *editing {
        return markdown(ui, docs, "");
    }
    let area = ui.available_rect_before_wrap();
    crate::markdown::view(ui, docs);
    ui.allocate_space(vec2(ui.available_width(), ui.available_height().max(40.)));
    let double = ui.input(|i| {
        i.pointer.button_double_clicked(PointerButton::Primary)
            && i.pointer.interact_pos().is_some_and(|p| area.contains(p))
    });
    if double && ui.ui_contains_pointer() {
        *editing = true;
    }
    false
}

/// The Docs tab's `Edit` / `Preview` switch.
pub(crate) fn docs_toggle(ui: &mut Ui, editing: &mut bool) {
    let label = if *editing { "Preview" } else { "Edit" };
    if ui
        .add(Button::new(RichText::new(label).size(12.).color(muted())).frame(false))
        .clicked()
    {
        *editing = !*editing;
    }
}

const PATH_TIP: &str = "Path variables are automatically added whenever the :name template is used in the URL.\nFor example: https://example.com/v1/users/:id";

#[allow(clippy::too_many_arguments)]
pub fn editor(
    ui: &mut Ui,
    req: &mut Request,
    selected: &mut Section,
    pane: &mut Pane,
    context: &Context,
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
        (Docs, "Docs"),
        (Settings, "Settings"),
    ];
    let mut edited = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.;
        let docs_action = match *selected {
            Docs => 74.,
            Body => 190.,
            _ => 0.,
        };
        let width = ui.available_width() - docs_action;
        let shown = if width >= 640. {
            10
        } else if width >= 560. {
            8
        } else if width >= 380. {
            6
        } else {
            4
        };
        for &(s, title) in &sections[..shown] {
            let active = *selected == s || (s == Pre && *selected == Post);
            let mark = logic::mark(req, s, context.inherited_auth);
            if tab_marked(ui, title, active, mark).clicked() {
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
                ui.label(RichText::new(*title).color(accent()).size(12.));
            }
        }
        if *selected == Body {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                if body::can_prettify(&req.body_type)
                    && ui
                        .add(Button::new(RichText::new("Prettify").size(12.)).frame(false))
                        .clicked()
                {
                    edited |= prettify(ui, req);
                }
                // A GraphQL request has no body mode menu (Bruno's
                // GraphQLRequestPane); GraphQL is not one of its modes.
                if req.body_type != "graphql" {
                    edited |= body_mode_menu(ui, req);
                }
            });
        }
        if *selected == Docs {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                docs_toggle(ui, &mut pane.docs_editing);
            });
        }
    });
    ui.add_space(12.);
    if matches!(selected, Pre | Post) {
        ui.horizontal(|ui| {
            ui.selectable_value(selected, Pre, "Pre Request");
            ui.selectable_value(selected, Post, "Post Response");
        });
    }
    if *selected == Body && req.body_type == "graphql" {
        ui.horizontal_wrapped(|ui| {
            edited |= graphql.toolbar(ui, req, running);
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
                        ui.label(RichText::new("Query").color(muted()).size(12.));
                        ui.add_space(5.);
                        let query = ui
                            .push_id("query", |ui| {
                                inline_bulk(
                                    ui,
                                    &mut req.params,
                                    &mut pane.bulk_params,
                                    Columns::plain(true),
                                )
                            })
                            .inner;
                        if query.data {
                            crate::query::from_table(req);
                        }
                        ui.add_space(8.);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.;
                            ui.label(RichText::new("Path").size(12.).color(muted()));
                            info_tip(ui, PATH_TIP);
                        });
                        ui.add_space(5.);
                        let path_changed = !req.path_params.is_empty()
                            && ui
                                .push_id("path", |ui| {
                                    let mut columns = Columns::plain(true);
                                    columns.fixed = true;
                                    table_with(ui, &mut req.path_params, columns).changed()
                                })
                                .inner;
                        query.changed() || path_changed
                    }
                    // Bruno's RequestHeaders shows the additional headers for
                    // HTTP requests only.
                    Headers if req.body_type != "graphql" => {
                        headers::http_headers(ui, req, pane, context)
                    }
                    Headers => headers_inline(ui, &mut req.headers, &mut pane.bulk_headers),
                    Auth => {
                        if req.auth_type == "inherit" {
                            inherited_auth_view(ui, req, oauth, context, &mut pane.open_auth)
                        } else {
                            auth_panel(ui, req, oauth, false)
                        }
                    }
                    Vars => {
                        let warned = crate::sensitive::used_request_vars(
                            &req.auth_type,
                            &req.auth,
                            &req.vars,
                        );
                        sorted_variables(
                            ui,
                            &mut req.vars,
                            &mut req.post_vars,
                            &mut pane.vars_sort,
                            Some(&context.variables),
                            "You can write any valid JS expression here",
                            (&warned, "request"),
                        )
                    }
                    Settings => settings::panel(ui, req, context),
                    Docs => docs(ui, req, pane),
                    Assertions => {
                        let columns = Columns {
                            assert: true,
                            ..Columns::plain(true)
                        };
                        table_with(ui, &mut req.assertions, columns).changed()
                    }
                    Body if req.body_type == "none" => {
                        ui.weak("Select a format to add a request body.");
                        false
                    }
                    Body if req.body_type == "formUrlEncoded" => {
                        table(ui, &mut req.form, false).changed()
                    }
                    Body if matches!(req.body_type.as_str(), "multipartForm" | "file") => {
                        uploads.editor(ui, req, oauth.root)
                    }
                    Body => {
                        let mode = match req.body_type.as_str() {
                            "json" => Mode::Json,
                            "xml" => Mode::Xml,
                            _ => Mode::Plain,
                        };
                        // Bruno's prettify key works while the body editor
                        // has the focus.
                        let pretty = body::can_prettify(&req.body_type)
                            && ui.memory(|m| m.has_focus(ui.id().with("code")))
                            && ui.input_mut(|i| crate::prefs::keymap::consume(i, "prettify"))
                            && prettify(ui, req);
                        code(ui, &mut req.body, "Request body", mode) || pretty
                    }
                    Pre => crate::codeedit::script(
                        ui,
                        &mut req.pre_script,
                        "// Runs before sending the request",
                        crate::codeedit::Script::PreRequest,
                    ),
                    Post => crate::codeedit::script(
                        ui,
                        &mut req.post_script,
                        "// Runs after receiving the response",
                        crate::codeedit::Script::PostResponse,
                    ),
                    Tests => crate::codeedit::script(
                        ui,
                        &mut req.tests,
                        "// test(\"Status\", () => expect(res.getStatus()).to.equal(200))",
                        crate::codeedit::Script::Tests,
                    ),
                };
            });
    });
    edited
}

/// Bruno's body mode selector: grouped modes under their labels.
fn body_mode_menu(ui: &mut Ui, req: &mut Request) -> bool {
    let mut edited = false;
    ComboBox::from_id_salt("format")
        .selected_text(body::body_mode_label(&req.body_type))
        .show_ui(ui, |ui| {
            for (group, modes) in body::BODY_MODE_GROUPS {
                ui.label(RichText::new(group).size(11.).color(muted()));
                for &(kind, label) in modes {
                    if ui.selectable_label(req.body_type == kind, label).clicked() {
                        // Each raw mode shows its own stored body.
                        edited |= req.switch_body_mode(kind);
                    }
                }
            }
        });
    edited
}

/// Prettify the body, or toast why not. Returns whether it changed.
fn prettify(ui: &Ui, req: &mut Request) -> bool {
    match body::prettify_body(req) {
        Ok(changed) => changed,
        Err(message) => {
            crate::toast::post(ui.ctx(), crate::toast::Kind::Error, message);
            false
        }
    }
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

/// Bruno's tooltip on the request bar's save button.
pub fn save_tip() -> &'static str {
    if cfg!(target_os = "macos") {
        "Save (Cmd + S)"
    } else {
        "Save (Ctrl + S)"
    }
}

/// The save button: the floppy icon in the draft colour while the request
/// has unsaved changes.
fn save_button(ui: &mut Ui, changed: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
    if response.hovered() && changed {
        ui.painter().rect_filled(rect, 4, edge());
    }
    let color = if changed { accent() } else { muted() };
    Icon::DeviceFloppy.paint(ui, rect.center(), 18., color);
    let response = if changed {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), save_tip()));
    response.on_hover_text(save_tip())
}

/// HTTP methods in Bruno's method dropdown order.
pub const METHODS: [&str; 9] = [
    "GET", "POST", "PUT", "DELETE", "PATCH", "OPTIONS", "HEAD", "TRACE", "CONNECT",
];

/// What the request bar asks for this frame.
#[derive(Default)]
pub struct BarResult {
    pub edited: bool,
    pub send: bool,
    pub save: bool,
    /// The Generate Code button.
    pub generate: bool,
}

/// Bruno's code icon (`IconCode`): `</>` drawn in the icon colour.
pub fn code_button(ui: &mut Ui, tip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 4, edge());
    }
    let color = if response.hovered() { ink() } else { muted() };
    let stroke = Stroke::new(1.5_f32, color);
    let c = rect.center();
    let painter = ui.painter();
    painter.line_segment([c + vec2(-3.5, -4.), c + vec2(-7.5, 0.)], stroke);
    painter.line_segment([c + vec2(-7.5, 0.), c + vec2(-3.5, 4.)], stroke);
    painter.line_segment([c + vec2(3.5, -4.), c + vec2(7.5, 0.)], stroke);
    painter.line_segment([c + vec2(7.5, 0.), c + vec2(3.5, 4.)], stroke);
    painter.line_segment([c + vec2(1.5, -6.), c + vec2(-1.5, 6.)], stroke);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), tip));
    response.on_hover_text(tip)
}

/// Bruno's URL box paste handlers: a pasted cURL command fills the
/// request instead of going into the URL. Returns whether it did.
fn paste_curl(ui: &Ui, url_id: Id, req: &mut Request) -> bool {
    if !ui.memory(|m| m.has_focus(url_id)) {
        return false;
    }
    let pasted = ui.input_mut(|i| {
        let at = i
            .events
            .iter()
            .position(|e| matches!(e, Event::Paste(text) if crate::curl::is_curl(text)))?;
        match i.events.remove(at) {
            Event::Paste(text) => Some(text),
            _ => None,
        }
    });
    let Some(text) = pasted else {
        return false;
    };
    let graphql = req.body_type == "graphql";
    match crate::curl::apply_paste(req, &text) {
        Some(()) => {
            if graphql {
                crate::toast::post(
                    ui.ctx(),
                    crate::toast::Kind::Success,
                    "GraphQL query imported successfully",
                );
            }
            true
        }
        None => {
            crate::toast::post(ui.ctx(), crate::toast::Kind::Error, "Invalid cURL command");
            false
        }
    }
}

pub fn request_bar(ui: &mut Ui, req: &mut Request, running: bool, dirty: bool) -> BarResult {
    let mut edited = false;
    let mut save = false;
    let mut send = false;
    let mut generate = false;
    ui.horizontal(|ui| {
        ui.set_height(34.);
        ui.spacing_mut().item_spacing.x = 8.;
        let area = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width() - 74., 34.));
        ui.painter()
            .rect_stroke(area, 6, Stroke::new(1_f32, edge()), StrokeKind::Inside);
        ui.add_space(10.);
        let custom_id = ui.id().with("custom-method");
        if let Some(custom) = ui.data(|d| d.get_temp::<method::Custom>(custom_id)) {
            edited |= method::custom_box(ui, custom_id, custom, req);
        } else {
            edited |= method::menu(ui, custom_id, req);
        }
        let width = ui.available_width() - 134.;
        edited |= paste_curl(ui, ui.id().with("url"), req);
        let url = ui.add_sized(
            [width, 31.],
            VarText::new(&mut req.url)
                .id(ui.id().with("url"))
                .hint("Enter URL or paste a cURL request")
                .url(),
        );
        edited |= url.changed();
        if url.changed() {
            crate::query::from_url(req);
            crate::query::path_from_url(req);
        }
        generate = code_button(ui, "Generate Code").clicked();
        save = save_button(ui, dirty || edited).clicked() && (dirty || edited);
        send = primary(ui, if running { "Cancel" } else { "Send" })
            .on_hover_text("Ctrl / Cmd + Enter")
            .clicked()
            || (url.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
    });
    BarResult {
        edited,
        send,
        save,
        generate,
    }
}

/// A small bold section heading of the example page.
fn example_title(ui: &mut Ui, text: &str) {
    ui.add_space(10.);
    ui.label(RichText::new(text).font(bold(11.)));
    ui.add_space(4.);
}

/// Bruno's ResponseExampleUrlBar: the method (not editable) and the URL,
/// editable in edit mode, which keeps the query table in step.
pub(crate) fn example_url_bar(ui: &mut Ui, req: &mut Request, editing: bool) -> bool {
    let mut edited = false;
    ui.horizontal(|ui| {
        ui.set_height(32.);
        let area = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 32.));
        ui.painter()
            .rect_stroke(area, 6, Stroke::new(1_f32, edge()), StrokeKind::Inside);
        ui.add_space(10.);
        let method = if req.method.is_empty() {
            "GET".to_owned()
        } else {
            req.method.to_ascii_uppercase()
        };
        ui.label(
            RichText::new(&method)
                .font(bold(12.))
                .color(method_color(&method)),
        );
        ui.add_space(6.);
        let width = ui.available_width() - 10.;
        let id = ui.id().with("example-url");
        let url = ui
            .add_enabled_ui(editing, |ui| {
                ui.add_sized(
                    [width, 29.],
                    VarText::new(&mut req.url).id(id).hint("Enter URL").url(),
                )
            })
            .inner;
        if url.changed() {
            crate::query::from_url(req);
            crate::query::path_from_url(req);
            edited = true;
        }
    });
    edited
}

/// Bruno's ResponseExampleRequestPane below its URL bar: query and path
/// parameters, headers and the body, read-only unless `editing`. Empty
/// sections are hidden outside edit mode.
pub(crate) fn example_request(
    ui: &mut Ui,
    req: &mut Request,
    editing: bool,
    pane: &mut Pane,
    uploads: &mut crate::uploads::Uploads,
    root: Option<&std::path::Path>,
) -> bool {
    let mut edited = false;
    if editing || !req.params.is_empty() || !req.path_params.is_empty() {
        example_title(ui, "Query parameters");
        ui.push_id("example-query", |ui| {
            if editing {
                let query = inline_bulk(
                    ui,
                    &mut req.params,
                    &mut pane.bulk_params,
                    Columns::plain(false),
                );
                if query.data {
                    crate::query::from_table(req);
                }
                edited |= query.changed();
            } else {
                ui.add_enabled_ui(false, |ui| table(ui, &mut req.params, false));
            }
        });
        if !req.path_params.is_empty() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                ui.label(RichText::new("Path parameters").font(bold(11.)));
                info_tip(ui, PATH_TIP);
            });
            ui.add_space(4.);
            ui.push_id("example-path", |ui| {
                ui.add_enabled_ui(editing, |ui| {
                    let mut columns = Columns::plain(false);
                    columns.fixed = true;
                    edited |= table_with(ui, &mut req.path_params, columns).changed();
                });
            });
        }
    }
    if editing || !req.headers.is_empty() {
        example_title(ui, "Headers");
        ui.push_id("example-headers", |ui| {
            if editing {
                edited |= headers_inline(ui, &mut req.headers, &mut pane.bulk_headers);
            } else {
                ui.add_enabled_ui(false, |ui| table(ui, &mut req.headers, false));
            }
        });
    }
    ui.add_space(10.);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Body").size(11.));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            ui.add_enabled_ui(editing, |ui| {
                let mut edited_mode = false;
                ComboBox::from_id_salt("example-format")
                    .selected_text(body::body_mode_label(example_mode(req)))
                    .show_ui(ui, |ui| {
                        for (group, modes) in body::BODY_MODE_GROUPS {
                            ui.label(RichText::new(group).size(11.).color(muted()));
                            for &(kind, label) in modes {
                                if ui
                                    .selectable_label(example_mode(req) == kind, label)
                                    .clicked()
                                {
                                    edited_mode |= req.switch_body_mode(kind);
                                }
                            }
                        }
                    });
                edited |= edited_mode;
            });
            if editing
                && matches!(example_mode(req), "json" | "xml")
                && ui
                    .add(Button::new(RichText::new("Prettify").size(12.)).frame(false))
                    .clicked()
            {
                edited |= prettify(ui, req);
            }
        });
    });
    ui.add_space(6.);
    ui.push_id("example-body", |ui| match example_mode(req) {
        "none" => {
            ui.weak("No Body");
        }
        "formUrlEncoded" => {
            ui.add_enabled_ui(editing, |ui| {
                edited |= table(ui, &mut req.form, false).changed();
            });
        }
        "multipartForm" | "file" => {
            ui.add_enabled_ui(editing, |ui| {
                edited |= uploads.editor(ui, req, root);
            });
        }
        mode => {
            let mode = match mode {
                "json" => Mode::Json,
                "xml" => Mode::Xml,
                _ => Mode::Plain,
            };
            ui.add_enabled_ui(editing, |ui| {
                ui.set_min_height(160.);
                edited |= code(ui, &mut req.body, "", mode);
            });
        }
    });
    edited
}

/// An example's body mode; a stored example without one has none.
pub(crate) fn example_mode(req: &Request) -> &str {
    if req.body_type.is_empty() {
        "none"
    } else {
        &req.body_type
    }
}
