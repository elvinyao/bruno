//! Bruno's SensitiveFieldWarning: a warning icon beside a secret field
//! whose value is plain text, or a variable that is not stored as a secret
//! (`utils/sensitive-fields.js` `classifySensitiveValue`).
//!
//! Rust keeps no secret values in collection environments (D10): secret
//! environment variables are known by name only, so a field that names
//! one gets no warning, as in Bruno.

use crate::codeedit::{Known, Scope};
use eframe::egui::*;

pub const USED_AS_PLAIN_TEXT: &str = "Store sensitive info as a secret variable or in a .env file";
pub const MARK_AS_SECRET: &str = "Mark the environment variable as secret for better security";
pub const USED_IN_SENSITIVE_FIELD: &str =
    "This variable is used in sensitive fields. Add it as a secret for security";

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

/// `plainVariableUsageWarning`.
pub fn plain_variable_warning(name: &str) -> String {
    format!(
        "\"{name}\" is used in a sensitive field and is stored in plain text. Move it to an environment as a secret."
    )
}

/// The auth fields Bruno treats as sensitive (`SENSITIVE_REQUEST_PATHS`),
/// by mode, as Bruno Native names them.
pub fn sensitive_auth_fields(mode: &str) -> &'static [&'static str] {
    match mode {
        "oauth2" => &["client_secret", "password"],
        "basic" | "digest" | "wsse" | "ntlm" => &["password"],
        "awsv4" => &["secretAccessKey", "sessionToken"],
        "bearer" => &["token"],
        "apikey" => &["value"],
        "oauth1" => &["consumerSecret", "accessTokenSecret", "privateKey"],
        "akamai-edgegrid" => &["accessToken", "clientToken", "clientSecret"],
        _ => &[],
    }
}

/// Names of the request's own Vars that its sensitive auth fields send
/// (`findUsedVarsRowUids(collection, 'request')` for this request): a
/// request variable wins over folder, environment and collection ones.
pub fn used_request_vars(
    auth_type: &str,
    auth: &[bruno_files::Field],
    vars: &[bruno_files::Field],
) -> Vec<String> {
    let mut used = Vec::new();
    for field in auth.iter().filter(|f| f.enabled) {
        if !sensitive_auth_fields(auth_type).contains(&field.name.as_str()) {
            continue;
        }
        for name in references(&field.value).0 {
            let defined = vars.iter().any(|v| v.enabled && v.name == name);
            if defined && !used.iter().any(|u| u == name) {
                used.push(name.to_owned());
            }
        }
    }
    used
}

/// A value kept in a `.env` file (`{{process.env.NAME}}`): Bruno Native's
/// secret (D10, D37).
pub fn is_dotenv_reference(value: &str) -> bool {
    crate::network::is_dotenv_reference(value)
}

/// The warning icon after a sensitive field, with Bruno's popover: its
/// message and action, and the "Save as a secret variable" form. Draws
/// nothing when the value is safe; true when the field's value changed.
pub fn icon(ui: &mut Ui, value: &mut String) -> bool {
    let known = crate::codeedit::known(ui.ctx());
    let Some(found) = classify(value, known.as_deref()) else {
        return false;
    };
    let id = ui.id().with("sensitive-warning");
    crate::secret_popover::show(ui, id, &found, Some(value), "", known.as_deref(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, value: &str) -> bruno_files::Field {
        bruno_files::Field {
            name: name.into(),
            value: value.into(),
            ..Default::default()
        }
    }

    #[test]
    fn request_vars_used_by_sensitive_auth_fields() {
        let vars = [field("token", "abc"), field("user", "me"), field("pw", "x")];
        let auth = [field("token", "Bearer {{token}}")];
        assert_eq!(used_request_vars("bearer", &auth, &vars), vec!["token"]);
        // Only sensitive fields count, and only defined, enabled vars.
        let auth = [
            field("username", "{{user}}"),
            field("password", "{{pw}}{{ missing }}"),
        ];
        assert_eq!(used_request_vars("basic", &auth, &vars), vec!["pw"]);
        let mut off = field("password", "{{pw}}");
        off.enabled = false;
        assert!(used_request_vars("basic", &[off], &vars).is_empty());
        assert!(used_request_vars("none", &auth, &vars).is_empty());
        let auth = [
            field("client_secret", "{{pw}}"),
            field("password", "{{pw}}"),
        ];
        assert_eq!(used_request_vars("oauth2", &auth, &vars), vec!["pw"]);
        assert_eq!(
            plain_variable_warning("pw"),
            "\"pw\" is used in a sensitive field and is stored in plain text. Move it to an environment as a secret."
        );
    }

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
