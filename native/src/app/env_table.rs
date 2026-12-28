//! The variables table of the environment details pane, after Bruno's
//! EnvironmentVariablesTable: sortable, searchable and resizable, with
//! inherited rows above the environment's own and a trailing blank row.
use super::env_editor::{Editor, Outcome, Request, Tab};
use crate::{
    envmodel::{self, Sort},
    theme::*,
};
use bruno_files::Field;
use eframe::egui::*;
use std::collections::HashSet;

const ROW: f32 = 34.;
const LEFT: f32 = 40.;
/// Where a row's enable checkbox sits, after the drag handle.
const CHECK: f32 = 27.;
const RIGHT: f32 = 34.;
const MIN: f32 = 90.;
/// Room for the value's data type menu.
const TYPE: f32 = 66.;

struct Columns {
    value: f32,
    description: f32,
}

/// Returns true when Save was pressed.
pub(super) fn show(editor: &mut Editor, ui: &mut Ui, outcome: &mut Outcome) -> bool {
    let Some(doc) = &editor.doc else {
        return false;
    };
    let ext = doc
        .path()
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bru")
        .to_owned();
    let secrets = editor.tab == Tab::Secrets;
    if editor.pinned.0 != editor.search {
        editor.pinned = (editor.search.clone(), HashSet::new());
    }
    let searching = !editor.search.trim().is_empty();

    let width = ui.available_width().max(420.);
    let inner = width - LEFT - RIGHT;
    let [a, b] = *editor.widths.entry(editor.tab).or_insert([0.3, 0.4]);
    let mut columns = Columns {
        value: LEFT + inner * a,
        description: LEFT + inner * (a + b),
    };
    let mut save = false;
    ui.push_id((editor.viewing().map(str::to_owned), editor.revision), |ui| {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let top = ui.cursor().top();
            let header = header(ui, editor, width, &columns);
            let mut area = header;
            // Borrow the rows from the document; nothing is copied per frame.
            let (has_inherited, shown_inherited) = {
                let doc = editor.doc.as_ref().expect("checked above");
                let rows: Vec<_> = doc
                    .inherited_variables()
                    .map(|rows| rows.filter(|row| row.secret == secrets).collect())
                    .unwrap_or_default();
                let shown: Vec<_> = rows
                    .iter()
                    .filter(|row| {
                        let f = &row.field;
                        envmodel::matches(&editor.search, &f.name, &f.value, &f.description)
                    })
                    .collect();
                if !rows.is_empty() {
                    let label = if secrets {
                        "Inherited Secrets"
                    } else {
                        "Inherited Variables"
                    };
                    let collapsed = &mut editor.collapsed[0];
                    area = area.union(section_row(ui, collapsed, label, shown.len(), width));
                    if !*collapsed {
                        for row in &shown {
                            let rect = inherited_row(
                                ui,
                                (&row.source, &row.field, row.secret),
                                width,
                                &columns,
                                &ext,
                                outcome,
                            );
                            area = area.union(rect);
                        }
                    }
                }
                (!rows.is_empty(), shown.len())
            };
            let own = if secrets {
                secret_rows(ui, editor, width, &columns, has_inherited, &mut area)
            } else {
                variable_rows(ui, editor, width, &columns, has_inherited, &mut area)
            };
            let painter = ui.painter();
            for x in [columns.value, columns.description, width - RIGHT] {
                painter.vline(area.left() + x, area.y_range(), Stroke::new(1_f32, lift()));
            }
            painter.rect_stroke(area, 6, Stroke::new(1_f32, lift()), StrokeKind::Inside);
            resize(ui, editor, area, top, width, &mut columns);
            if searching && own == 0 && shown_inherited == 0 {
                ui.add_space(14.);
                ui.vertical_centered(|ui| {
                    ui.weak(format!("No results found for “{}”", editor.search.trim()));
                });
            }
        });
        ui.add_space(10.);
        if secrets {
            if !editor.doc.as_ref().is_some_and(|d| d.secret_names().is_empty()) {
                ui.weak("Secret values aren't stored by Bruno Native yet, so secrets are read-only here.");
            }
            return;
        }
        let dirty = editor.dirty();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            save = primary(ui, "Save").clicked();
            if ui.add_enabled(dirty, Button::new("Reset")).clicked() {
                editor.reset();
            }
        });
    });
    save
}

fn header(ui: &mut Ui, editor: &mut Editor, width: f32, columns: &Columns) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 30.), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(
        rect,
        CornerRadius {
            nw: 5,
            ne: 5,
            ..Default::default()
        },
        rail(),
    );
    let headings = [
        (LEFT, "Name"),
        (columns.value, "Value"),
        (columns.description, "Description"),
    ];
    for (column, (x, label)) in headings.into_iter().enumerate() {
        let text = painter.text(
            pos2(rect.left() + x + 6., rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.),
            muted(),
        );
        if column == 0 {
            let area = Rect::from_x_y_ranges(
                rect.left() + LEFT..=rect.left() + columns.value - 4.,
                rect.y_range(),
            );
            let click = ui.interact(area, ui.id().with("sort"), Sense::click());
            let sort = editor.sort();
            let color = if click.hovered() { ink() } else { muted() };
            let at = pos2(text.right() + 10., rect.center().y);
            match sort {
                Sort::Asc => paint_glyph(ui, Glyph::ArrowUp, at, 12., color),
                Sort::Desc => paint_glyph(ui, Glyph::ArrowDown, at, 12., color),
                Sort::Default if click.hovered() => {
                    paint_glyph(ui, Glyph::ArrowUp, at, 12., edge());
                }
                Sort::Default => {}
            }
            let label = sort.label();
            click.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
            if click.on_hover_text(label).clicked() {
                editor.cycle_sort();
            }
        }
    }
    rect
}

/// A collapsible "Variables (n)" heading, shown when inherited rows exist.
fn section_row(ui: &mut Ui, collapsed: &mut bool, label: &str, count: usize, width: f32) -> Rect {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 28.), Sense::click());
    let painter = ui.painter();
    painter.hline(rect.x_range(), rect.top(), Stroke::new(1_f32, lift()));
    if response.hovered() {
        painter.rect_filled(rect.shrink(1.), 0, rail());
    }
    let icon = if *collapsed {
        Icon::ChevronRight
    } else {
        Icon::ChevronDown
    };
    icon.paint(ui, rect.left_center() + vec2(CHECK, 0.), 12., muted());
    painter.text(
        rect.left_center() + vec2(LEFT + 6., 0.),
        Align2::LEFT_CENTER,
        format!("{label} ({count})"),
        bold(12.),
        muted(),
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::CollapsingHeader, true, label));
    if response.clicked() {
        *collapsed = !*collapsed;
    }
    rect
}

/// An inherited row: its source environment, the field and whether it is
/// a secret.
fn inherited_row(
    ui: &mut Ui,
    (source, field, secret): (&str, &Field, bool),
    width: f32,
    columns: &Columns,
    ext: &str,
    outcome: &mut Outcome,
) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.top(), Stroke::new(1_f32, lift()));
    let checkbox = Rect::from_center_size(rect.left_center() + vec2(CHECK, 0.), vec2(18., 20.));
    ui.add_enabled_ui(false, |ui| {
        ui.put(checkbox, Checkbox::without_text(&mut true));
    });
    let value = if secret {
        "••••••"
    } else {
        field.value.as_str()
    };
    let kind = if field.data_type.is_empty() || secret {
        ""
    } else {
        field.data_type.as_str()
    };
    for (x, end, text) in [
        (LEFT, columns.value, field.name.as_str()),
        (
            columns.value,
            columns.description - if kind.is_empty() { 0. } else { TYPE },
            value,
        ),
        (
            columns.description,
            width - RIGHT,
            field.description.as_str(),
        ),
    ] {
        let cell = Rect::from_x_y_ranges(
            rect.left() + x + 6. ..=rect.left() + end - 5.,
            rect.y_range(),
        );
        let label = ui.put(
            cell,
            Label::new(RichText::new(text).color(muted())).truncate(),
        );
        if !text.is_empty() && !secret {
            label.on_hover_text(text);
        }
    }
    if !kind.is_empty() {
        ui.painter().text(
            pos2(rect.left() + columns.description - 8., rect.center().y),
            Align2::RIGHT_CENTER,
            kind,
            FontId::proportional(12.),
            muted(),
        );
    }
    let open = Rect::from_center_size(rect.right_center() - vec2(17., 0.), vec2(25., 26.));
    let response = ui.interact(open, ui.id().with(("source", &field.name)), Sense::click());
    paint_glyph(
        ui,
        Glyph::External,
        open.center(),
        14.,
        if response.hovered() { ink() } else { muted() },
    );
    if response
        .on_hover_text(format!("Inherited from {source}"))
        .clicked()
    {
        outcome.request = Some(Request::Open(format!("{source}.{ext}")));
    }
    rect
}

/// The order of the own rows: the sort's snapshot, with rows added since
/// appended, then the search. Rows are (name, value, description).
fn display_order(
    sort: Sort,
    sort_order: &mut Option<(Sort, Vec<usize>)>,
    search: &str,
    pinned: &HashSet<usize>,
    rows: &[(&str, &str, &str)],
) -> Vec<usize> {
    let count = rows.len();
    let order = if sort == Sort::Default {
        *sort_order = None;
        (0..count).collect()
    } else {
        if sort_order.as_ref().is_none_or(|(s, _)| *s != sort) {
            let names: Vec<&str> = rows.iter().map(|r| r.0).collect();
            *sort_order = Some((sort, sort.order(&names)));
        }
        let snapshot = &sort_order.as_ref().expect("set above").1;
        let mut order: Vec<usize> = snapshot.iter().copied().filter(|&i| i < count).collect();
        let sorted: HashSet<usize> = snapshot.iter().copied().collect();
        order.extend((0..count).filter(|i| !sorted.contains(i)));
        order
    };
    order
        .into_iter()
        .filter(|&i| {
            let (name, value, description) = rows[i];
            envmodel::matches(search, name, value, description) || pinned.contains(&i)
        })
        .collect()
}

fn variable_rows(
    ui: &mut Ui,
    editor: &mut Editor,
    width: f32,
    columns: &Columns,
    sections: bool,
    area: &mut Rect,
) -> usize {
    let sort = editor.sort();
    let Some(doc) = &editor.doc else {
        return 0;
    };
    let rows: Vec<(&str, &str, &str)> = doc
        .variables()
        .map(|f| (f.name.as_str(), f.value.as_str(), f.description.as_str()))
        .collect();
    let count = rows.len();
    let order = display_order(
        sort,
        &mut editor.sort_order,
        &editor.search,
        &editor.pinned.1,
        &rows,
    );
    let searching = !editor.search.trim().is_empty();
    if sections {
        let collapsed = &mut editor.collapsed[1];
        *area = area.union(section_row(ui, collapsed, "Variables", order.len(), width));
        if editor.collapsed[1] {
            return order.len();
        }
    }
    let shown = order.len();
    let sensitive = editor.sensitive.clone();
    let viewing = editor.viewing().map(str::to_owned);
    let mut blank = std::mem::take(&mut editor.blank);
    let mut remove = None;
    let mut edited = Vec::new();
    // Bruno's useMouseRowDrag: rows move by their handle while the table
    // is in its own order and not searched.
    let reorderable = sort == Sort::Default && !searching;
    let drag_id = ui.id().with("env-row-drag");
    let mut dragging: Option<usize> = ui.data(|d| d.get_temp(drag_id)).filter(|_| reorderable);
    let mut row_rects: Vec<(usize, Rect)> = Vec::new();
    {
        let doc = editor.doc.as_mut().expect("checked above");
        let mut rows: Vec<Option<&mut Field>> = doc.variables_mut().map(|(_, f)| Some(f)).collect();
        let mut indices = order.clone();
        if !searching {
            indices.push(count);
        }
        for i in indices {
            let field: &mut Field = if i < count {
                rows[i].take().expect("each row once")
            } else {
                &mut blank
            };
            let warned = (i < count && field.enabled && sensitive.0.contains(&field.name))
                .then_some((sensitive.1, viewing.as_deref()));
            let (rect, changed, removed) =
                variable_row(ui, field, i, i < count, width, columns, warned);
            *area = area.union(rect);
            if reorderable && i < count {
                row_rects.push((i, rect));
                let grip =
                    Rect::from_center_size(rect.left_center() + vec2(9., 0.), vec2(14., 24.));
                let handle = ui
                    .interact(grip, ui.id().with(("env-grip", i)), Sense::drag())
                    .on_hover_cursor(CursorIcon::Grab);
                let shown = handle.hovered() || dragging == Some(i);
                if shown || ui.rect_contains_pointer(rect) {
                    for dx in [-2.5, 2.5] {
                        for dy in [-5., 0., 5.] {
                            ui.painter().circle_filled(
                                grip.center() + vec2(dx, dy),
                                1.3,
                                if shown { ink() } else { muted() },
                            );
                        }
                    }
                }
                handle.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Drag to reorder")
                });
                if handle.drag_started() {
                    dragging = Some(i);
                }
            }
            if changed {
                edited.push(i);
            }
            if removed {
                remove = Some(i);
            }
        }
    }
    if let Some(from) = dragging {
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if let Some(y) = pointer.map(|p| p.y) {
            if let Some((_, r)) = crate::editor::drop_target(&row_rects, y)
                .and_then(|to| row_rects.iter().find(|(i, _)| *i == to))
            {
                ui.painter().hline(
                    r.x_range(),
                    if y < r.center().y {
                        r.top()
                    } else {
                        r.bottom()
                    },
                    Stroke::new(2_f32, accent()),
                );
            }
        }
        if ui.input(|i| i.pointer.any_released()) {
            let to = pointer.and_then(|p| crate::editor::drop_target(&row_rects, p.y));
            if let (Some(to), Some(doc)) = (to, editor.doc.as_mut()) {
                if doc.move_variable(from, to) {
                    editor.revision += 1;
                    editor.sort_order = None;
                }
            }
            dragging = None;
        }
    }
    ui.data_mut(|d| match dragging {
        Some(i) => d.insert_temp(drag_id, i),
        None => d.remove::<usize>(drag_id),
    });
    if searching {
        editor
            .pinned
            .1
            .extend(edited.iter().filter(|&&i| i < count));
    }
    if !blank.name.is_empty() || !blank.value.is_empty() || !blank.description.is_empty() {
        if let Some(doc) = &mut editor.doc {
            doc.push(blank);
        }
    } else {
        editor.blank = blank;
    }
    if let Some(i) = remove {
        if let Some(doc) = &mut editor.doc {
            doc.remove(i);
        }
        editor.revision += 1;
        editor.pinned.1.clear();
        editor.sort_order = None;
    }
    shown
}

/// One own variable; returns its rect, whether it changed and whether
/// removal was asked.
fn variable_row(
    ui: &mut Ui,
    field: &mut Field,
    i: usize,
    real: bool,
    width: f32,
    columns: &Columns,
    warned: Option<(&'static str, Option<&str>)>,
) -> (Rect, bool, bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.top(), Stroke::new(1_f32, lift()));
    let mut changed = false;
    let mut removed = false;
    if real {
        let checkbox = Rect::from_center_size(rect.left_center() + vec2(CHECK, 0.), vec2(18., 20.));
        changed |= ui
            .put(checkbox, Checkbox::without_text(&mut field.enabled))
            .on_hover_text("Enable variable")
            .changed();
        let del = Rect::from_center_size(rect.right_center() - vec2(17., 0.), vec2(25., 26.));
        let response = ui.interact(del, ui.id().with(("delete", i)), Sense::click());
        Icon::Trash.paint(
            ui,
            del.center(),
            15.,
            if response.hovered() { red() } else { muted() },
        );
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Remove variable"));
        removed = response.on_hover_text("Remove variable").clicked();
    }
    let error = real
        .then(|| envmodel::variable_name_error(&field.name))
        .flatten();
    let typed = real;
    let x = |v: f32| rect.left() + v;
    for (start, end, hint) in [
        (LEFT, columns.value, "Name"),
        (columns.value, columns.description, "Value"),
        (columns.description, width - RIGHT, "Description"),
    ] {
        let reserve = match hint {
            "Name" if error.is_some() || warned.is_some() => 22.,
            "Value" if typed => TYPE,
            _ => 0.,
        };
        let cell = Rect::from_x_y_ranges(x(start) + 6. ..=x(end) - 5. - reserve, rect.y_range());
        let text = match hint {
            "Name" => &mut field.name,
            "Value" => &mut field.value,
            _ => &mut field.description,
        };
        let edit = TextEdit::singleline(text)
            .id(ui.id().with((hint, i)))
            .frame(false)
            .margin(0.)
            .vertical_align(Align::Center)
            .hint_text(RichText::new(hint).color(placeholder()));
        let response = ui.put(cell, edit);
        changed |= response.changed();
        if hint == "Description" && !text.is_empty() {
            response.on_hover_text(text.as_str());
        }
    }
    if let (Some((scope, file)), None) = (warned, &error) {
        // Bruno's SensitiveWarningPopover on a plain row a sensitive field
        // sends, with "Mark as secret".
        let at = Rect::from_center_size(
            pos2(x(columns.value) - 14., rect.center().y),
            vec2(18., 22.),
        );
        let warning = crate::sensitive::Warning {
            scope,
            variable: Some(field.name.clone()),
            message: crate::sensitive::USED_IN_SENSITIVE_FIELD.into(),
        };
        let id = ui.id().with(("sensitive", i));
        ui.scope_builder(UiBuilder::new().max_rect(at), |ui| {
            crate::secret_popover::show(ui, id, &warning, None, "", None, file);
        });
    }
    if let Some(error) = error {
        let at = pos2(x(columns.value) - 14., rect.center().y);
        let hover = ui.interact(
            Rect::from_center_size(at, vec2(18., 18.)),
            ui.id().with(("name-error", i)),
            Sense::hover(),
        );
        Icon::AlertTriangle.paint(ui, at, 13., red());
        hover.on_hover_text(error);
    }
    if typed {
        let cell = Rect::from_x_y_ranges(
            x(columns.value)..=x(columns.description) - 4.,
            rect.y_range(),
        );
        changed |= crate::editor::type_selector(ui, cell, field, i, &[]);
    }
    (rect, changed, removed)
}

/// Declared secrets, by name only.
fn secret_rows(
    ui: &mut Ui,
    editor: &mut Editor,
    width: f32,
    columns: &Columns,
    sections: bool,
    area: &mut Rect,
) -> usize {
    let sort = editor.sort();
    let Some(doc) = &editor.doc else {
        return 0;
    };
    let active: HashSet<&str> = doc
        .active_secret_names()
        .iter()
        .map(String::as_str)
        .collect();
    let names = doc.secret_names();
    let rows: Vec<(&str, &str, &str)> = names.iter().map(|n| (n.as_str(), "", "")).collect();
    let order = display_order(
        sort,
        &mut editor.sort_order,
        &editor.search,
        &editor.pinned.1,
        &rows,
    );
    if sections {
        let collapsed = &mut editor.collapsed[1];
        *area = area.union(section_row(ui, collapsed, "Secrets", order.len(), width));
        if *collapsed {
            return order.len();
        }
    }
    for &i in &order {
        let (rect, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
        *area = area.union(rect);
        ui.painter()
            .hline(rect.x_range(), rect.top(), Stroke::new(1_f32, lift()));
        let checkbox = Rect::from_center_size(rect.left_center() + vec2(CHECK, 0.), vec2(18., 20.));
        let mut on = active.contains(names[i].as_str());
        ui.add_enabled_ui(false, |ui| {
            ui.put(checkbox, Checkbox::without_text(&mut on));
        });
        for (start, end, text, color) in [
            (LEFT, columns.value, names[i].as_str(), ink()),
            (columns.value, columns.description, "••••••", muted()),
        ] {
            let cell = Rect::from_x_y_ranges(
                rect.left() + start + 6. ..=rect.left() + end - 5.,
                rect.y_range(),
            );
            ui.put(
                cell,
                Label::new(RichText::new(text).color(color)).truncate(),
            );
        }
    }
    order.len()
}

/// Drag handles on the Value and Description column borders.
fn resize(
    ui: &mut Ui,
    editor: &mut Editor,
    area: Rect,
    top: f32,
    width: f32,
    columns: &mut Columns,
) {
    let inner = width - LEFT - RIGHT;
    let fractions = editor.widths.entry(editor.tab).or_insert([0.3, 0.4]);
    for (index, x) in [columns.value, columns.description].into_iter().enumerate() {
        let handle = Rect::from_x_y_ranges(
            area.left() + x - 3. ..=area.left() + x + 3.,
            top..=area.bottom(),
        );
        let response = ui.interact(handle, ui.id().with(("resize", index)), Sense::drag());
        let response = response.on_hover_cursor(CursorIcon::ResizeColumn);
        if response.hovered() || response.dragged() {
            ui.painter()
                .vline(area.left() + x, area.y_range(), Stroke::new(2_f32, edge()));
        }
        if response.dragged() {
            let delta = response.drag_delta().x / inner;
            let min = MIN / inner;
            let [a, b] = *fractions;
            *fractions = if index == 0 {
                let a2 = (a + delta).clamp(min, a + b - (MIN + TYPE) / inner);
                [a2, a + b - a2]
            } else {
                let b2 = (b + delta).clamp((MIN + TYPE) / inner, 1. - a - min);
                [a, b2]
            };
        }
    }
    columns.value = LEFT + inner * fractions[0];
    columns.description = LEFT + inner * (fractions[0] + fractions[1]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorted_rows_keep_their_place_and_new_rows_go_last() {
        let mut editor = Editor::default();
        editor.cycle_sort();
        let order = |editor: &mut Editor, names: &[&str]| {
            let rows: Vec<_> = names.iter().map(|n| (*n, "", "")).collect();
            display_order(
                editor.sort(),
                &mut editor.sort_order,
                &editor.search,
                &editor.pinned.1,
                &rows,
            )
        };
        assert_eq!(order(&mut editor, &["b", "a"]), [1, 0]);
        // Renaming a row doesn't move it until the sort is chosen again.
        assert_eq!(order(&mut editor, &["b", "z", "c"]), [1, 0, 2]);
        editor.search = "c".into();
        assert_eq!(order(&mut editor, &["b", "z", "c"]), [2]);
        editor.pinned.1.insert(0);
        assert_eq!(order(&mut editor, &["b", "z", "c"]), [0, 2]);
    }
}
