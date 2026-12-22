//! Bruno's SensitiveFieldWarning: a warning icon beside a secret field
//! whose value is plain text, or a variable that is not stored as a secret
//! (`utils/sensitive-fields.js` `classifySensitiveValue`).
//!
//! Rust keeps no secret values in collection environments (D10): secret
//! environment variables are known by name only, so a field that names
//! one gets no warning, as in Bruno.

use crate::codeedit::{Known, Scope};
use crate::theme::*;
use eframe::egui::*;

pub const USED_AS_PLAIN_TEXT: &str = "Store sensitive info as a secret variable or in a .env file";
pub const MARK_AS_SECRET: &str = "Mark the environment variable as secret for better security";

/// Why a sensitive field warns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// `plaintext`, or the scope of the variable the field uses.
    pub scope: &'static str,
    pub variable: Option<String>,
    pub message: String,
}

/// Bruno's scope names (`VARIABLE_ADD_SCOPES`).
fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::Global => "global",
        Scope::Collection => "collection",
        Scope::Environment => "environment",
        Scope::Folder => "folder",
        _ => "request",
    }
}

/// Names inside `{{…}}` (`/\{\{([^}]+)\}\}/g`), trimmed, and whether any
/// text is left outside them.
fn references(value: &str) -> (Vec<&str>, bool) {
    let mut names = Vec::new();
    let mut outside = String::new();
    let mut rest = value;
    while let Some(open) = rest.find("{{") {
        let after = &rest[open + 2..];
        // `[^}]+` then `}}`: the inner text has no `}` and is not empty.
        match after.find('}') {
            Some(close) if close > 0 && after[close..].starts_with("}}") => {
                outside.push_str(&rest[..open]);
                let name = js_trim(&after[..close]);
                if !name.is_empty() {
                    names.push(name);
                }
                rest = &after[close + 2..];
            }
            _ => {
                // No reference here: keep the first brace as text, as the
                // regex retries one character on.
                outside.push_str(&rest[..open + 1]);
                rest = &rest[open + 1..];
            }
        }
    }
    outside.push_str(rest);
    (names, !js_trim(&outside).is_empty())
}

/// JavaScript's `String.prototype.trim`: Unicode spaces and line ends,
/// U+FEFF included, U+0085 not.
fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
}

/// Bruno's `classifySensitiveValue`.
pub fn classify(value: &str, known: Option<&Known>) -> Option<Warning> {
    if value.is_empty() {
        return None;
    }
    let (names, outside) = references(value);
    let plaintext = names.is_empty() || outside;
    for name in &names {
        let Some(scope) = known.and_then(|k| k.saved_scope(name)) else {
            continue;
        };
        let scope = scope_name(scope);
        if matches!(scope, "environment" | "global") {
            return Some(Warning {
                scope,
                variable: Some((*name).to_owned()),
                message: MARK_AS_SECRET.into(),
            });
        }
        if !plaintext {
            return Some(Warning {
                scope,
                variable: Some((*name).to_owned()),
                message: format!(
                    "\"{name}\" is a {scope} variable and is stored in plain text. Move it to an environment as a secret."
                ),
            });
        }
    }
    plaintext.then(|| Warning {
        scope: "plaintext",
        variable: None,
        message: USED_AS_PLAIN_TEXT.into(),
    })
}

/// The warning icon after a sensitive field, with the message on hover.
/// Draws nothing when the value is safe.
pub fn icon(ui: &mut Ui, value: &str) {
    let known = crate::codeedit::known(ui.ctx());
    let Some(found) = classify(value, known.as_deref()) else {
        return;
    };
    let (rect, response) = ui.allocate_exact_size(vec2(18., 22.), Sense::hover());
    Icon::AlertTriangle.paint(ui, rect.center(), 14., warning());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &found.message));
    response.on_hover_text(found.message);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Known {
        let mut k = Known::default();
        k.add(Scope::Global, [("g", "1")]);
        k.add(Scope::Collection, [("c", "1")]);
        k.add(Scope::Environment, [("e", "1")]);
        k.add(Scope::Folder, [("f", "1")]);
        k.add(Scope::Request, [("r", "1")]);
        k.add(Scope::Runtime, [("rt", "1")]);
        k
    }

    #[test]
    fn plain_text_and_empty_values() {
        assert_eq!(classify("", Some(&known())), None);
        let w = classify("hunter2", Some(&known())).unwrap();
        assert_eq!(
            (w.scope, w.message.as_str()),
            ("plaintext", USED_AS_PLAIN_TEXT)
        );
        // Text beside a variable still warns, even an unknown one.
        assert_eq!(
            classify("x{{missing}}", Some(&known())).unwrap().scope,
            "plaintext"
        );
        assert_eq!(classify("  {{missing}} ", Some(&known())), None);
        // Without known variables a lone reference is fine.
        assert_eq!(classify("{{e}}", None), None);
        assert_eq!(classify("pw", None).unwrap().scope, "plaintext");
    }

    #[test]
    fn variable_scopes_follow_bruno() {
        let k = known();
        let w = classify("{{e}}", Some(&k)).unwrap();
        assert_eq!(
            (w.scope, w.message.as_str()),
            ("environment", MARK_AS_SECRET)
        );
        assert_eq!(w.variable.as_deref(), Some("e"));
        // Environment and global win even with text beside them.
        assert_eq!(classify("Bearer {{g}}", Some(&k)).unwrap().scope, "global");
        for (name, scope) in [("c", "collection"), ("f", "folder"), ("r", "request")] {
            let w = classify(&format!("{{{{ {name} }}}}"), Some(&k)).unwrap();
            assert_eq!(w.scope, scope);
            assert_eq!(
                w.message,
                format!("\"{name}\" is a {scope} variable and is stored in plain text. Move it to an environment as a secret.")
            );
        }
        // With text beside it a collection variable falls to plain text.
        assert_eq!(classify("a{{c}}", Some(&k)).unwrap().scope, "plaintext");
        // Runtime, process.env and dynamic names are skipped.
        assert_eq!(classify("{{rt}}", Some(&k)), None);
        assert_eq!(classify("{{process.env.X}}", Some(&k)), None);
        assert_eq!(classify("{{$guid}}", Some(&k)), None);
        // The first warning-worthy name decides.
        assert_eq!(classify("{{rt}}{{f}}", Some(&k)).unwrap().scope, "folder");
    }

    #[test]
    fn secret_fields_draw_the_icon_only_when_it_warns() {
        let ctx = Context::default();
        crate::theme::install(&ctx);
        crate::theme::set_sensitive_hint(icon);
        let mut k = known();
        k.add(Scope::Environment, [("token", "x")]);
        let known = std::sync::Arc::new(k);
        let width_of = |value: &str, masked: bool| {
            let mut text = value.to_owned();
            let mut width = 0.;
            let _ = ctx.run(RawInput::default(), |ctx| {
                crate::codeedit::set_known(ctx, known.clone());
                CentralPanel::default().show(ctx, |ui| {
                    width = ui
                        .horizontal(|ui| {
                            if masked {
                                crate::theme::masked_edit(ui, "g", &mut text, "", 200.);
                            } else {
                                crate::theme::secret_edit(ui, "f", &mut text, "", 200.);
                            }
                        })
                        .response
                        .rect
                        .width();
                });
            });
            width
        };
        let quiet = width_of("", false);
        assert!(width_of("plain", false) > quiet + 10.);
        assert!(width_of("{{r}}", false) > quiet + 10.);
        assert!(width_of("{{token}}", false) > quiet + 10.);
        assert_eq!(width_of("{{rt}}", false), quiet);
        // A masked field Bruno does not count never warns.
        assert_eq!(width_of("plain", true), quiet);
    }

    #[test]
    fn references_follow_the_regex() {
        assert_eq!(references("{{a}}"), (vec!["a"], false));
        assert_eq!(references("{{}}"), (vec![], true));
        assert_eq!(references("{{a}b}}"), (vec![], true));
        // As the regex: `[^}]+` takes the third brace into the name.
        assert_eq!(references("{{{a}}"), (vec!["{a"], false));
        assert_eq!(references("日本{{ 名 }}"), (vec!["名"], true));
        assert_eq!(references("{{a"), (vec![], true));
        assert_eq!(references("{{a}}{{b}}"), (vec!["a", "b"], false));
    }
}
