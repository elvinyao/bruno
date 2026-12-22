//! Bruno's assertion rows: an operator menu over the stored `"op value"`
//! text (Assertions `parseAssertionOperator` and AssertionOperator).

use crate::theme::*;
use eframe::egui::*;

/// Operators that take no value.
pub const UNARY: [&str; 12] = [
    "isEmpty",
    "isNotEmpty",
    "isNull",
    "isUndefined",
    "isDefined",
    "isTruthy",
    "isFalsy",
    "isJson",
    "isNumber",
    "isString",
    "isBoolean",
    "isArray",
];

/// Every operator, in the menu's order.
pub const OPERATORS: [&str; 28] = [
    "eq",
    "neq",
    "gt",
    "gte",
    "lt",
    "lte",
    "in",
    "notIn",
    "contains",
    "notContains",
    "length",
    "matches",
    "notMatches",
    "startsWith",
    "endsWith",
    "between",
    "isEmpty",
    "isNotEmpty",
    "isNull",
    "isUndefined",
    "isDefined",
    "isTruthy",
    "isFalsy",
    "isJson",
    "isNumber",
    "isString",
    "isBoolean",
    "isArray",
];

pub fn is_unary(operator: &str) -> bool {
    UNARY.contains(&operator)
}

/// The menu's label for an operator.
pub fn label(operator: &str) -> &str {
    match operator {
        "eq" => "equals",
        "neq" => "notEquals",
        other => other,
    }
}

/// The operator and value of a stored assertion value: the first word when
/// it is an operator (a unary one drops the rest), else `eq` and the whole
/// text.
pub fn parse(stored: &str) -> (&'static str, &str) {
    if stored.is_empty() {
        return ("eq", stored);
    }
    let (word, rest) = stored.split_once(' ').unwrap_or((stored, ""));
    match OPERATORS.iter().find(|op| **op == word) {
        Some(op) if is_unary(op) => (op, ""),
        Some(op) => (op, rest),
        None => ("eq", stored),
    }
}

/// The stored text after picking `operator`: a unary one alone, else the
/// operator and the current value.
pub fn with_operator(stored: &str, operator: &str) -> String {
    if is_unary(operator) {
        return operator.to_owned();
    }
    format!("{operator} {}", parse(stored).1)
}

/// The stored text after editing the value.
pub fn with_value(stored: &str, value: &str) -> String {
    format!("{} {value}", parse(stored).0)
}

/// Width of the assertion operator menu at the start of the value cell.
pub(super) const OPERATOR_WIDTH: f32 = 116.;

/// The operator column of the blank row: `equals`, greyed, until an
/// expression is typed.
pub(super) fn blank_operator(ui: &mut Ui, rect: Rect) {
    ui.painter().text(
        rect.left_center() + vec2(2., 0.),
        Align2::LEFT_CENTER,
        label("eq"),
        FontId::proportional(12.),
        placeholder(),
    );
    ui.painter().vline(
        rect.right(),
        rect.y_range().shrink(6.),
        Stroke::new(1_f32, lift()),
    );
}

/// Bruno's AssertionOperator select over a stored assertion value.
pub(super) fn operator_menu(ui: &mut Ui, rect: Rect, value: &mut String, index: usize) -> bool {
    let (operator, _) = parse(value);
    let mut changed = false;
    let response = ui.interact(rect, ui.id().with(("operator", index)), Sense::click());
    let color = if response.hovered() { ink() } else { muted() };
    ui.painter().text(
        rect.left_center() + vec2(2., 0.),
        Align2::LEFT_CENTER,
        label(operator),
        FontId::proportional(12.),
        color,
    );
    Icon::ChevronDown.paint(ui, rect.right_center() - vec2(10., 0.), 11., color);
    ui.painter().vline(
        rect.right(),
        rect.y_range().shrink(6.),
        Stroke::new(1_f32, lift()),
    );
    response.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::ComboBox,
            true,
            format!("Operator: {}", label(operator)),
        )
    });
    Popup::menu(&response).width(130.).show(|ui| {
        ScrollArea::vertical().max_height(320.).show(ui, |ui| {
            for op in OPERATORS {
                if ui.selectable_label(op == operator, label(op)).clicked() {
                    let next = with_operator(value, op);
                    if *value != next {
                        *value = next;
                        changed = true;
                    }
                }
            }
        });
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_follows_parse_assertion_operator() {
        assert_eq!(parse("eq 200"), ("eq", "200"));
        assert_eq!(parse("neq  a b"), ("neq", " a b"));
        assert_eq!(parse("isEmpty"), ("isEmpty", ""));
        assert_eq!(parse("isNull stray"), ("isNull", ""));
        assert_eq!(parse("200"), ("eq", "200"));
        assert_eq!(parse("equals 1"), ("eq", "equals 1"));
        assert_eq!(parse(""), ("eq", ""));
        assert_eq!(parse("eq"), ("eq", ""));
        assert_eq!(parse("between 1, 5"), ("between", "1, 5"));
        assert_eq!(parse("contains 日本"), ("contains", "日本"));
    }

    #[test]
    fn edits_compose_the_stored_text() {
        assert_eq!(with_operator("eq 200", "gte"), "gte 200");
        assert_eq!(with_operator("eq 200", "isJson"), "isJson");
        assert_eq!(with_operator("isJson", "eq"), "eq ");
        assert_eq!(with_operator("", "lt"), "lt ");
        assert_eq!(with_value("gt 1", "2"), "gt 2");
        assert_eq!(with_value("", "x"), "eq x");
        assert_eq!(with_value("200", "201"), "eq 201");
        // Round trip keeps the stored text.
        for stored in ["eq 200", "matches ^a b$", "lt "] {
            let (op, value) = parse(stored);
            assert_eq!(format!("{op} {value}"), stored);
        }
    }

    #[test]
    fn menu_lists_every_operator_once() {
        assert_eq!(OPERATORS.len(), 28);
        assert!(UNARY.iter().all(|u| OPERATORS.contains(u)));
        let mut seen = OPERATORS.to_vec();
        seen.dedup();
        assert_eq!(seen.len(), 28);
        assert_eq!(label("eq"), "equals");
        assert_eq!(label("neq"), "notEquals");
        assert_eq!(label("isArray"), "isArray");
    }
}
