//! Bruno's prompt variables (`{{?Prompt text}}`): the texts a request asks
//! for before it is sent (`extractPromptVariablesForRequest`) and the
//! "Input Required" form that collects them (PromptVariablesModal).
use std::collections::BTreeMap;

use bruno_files::{Field, Request};
use eframe::egui::{self, Id, Key, Modal, RichText, TextEdit};

/// Whether a send asks for prompt variables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Prompts {
    /// Left as written: the runner and other sends that never ask.
    #[default]
    Off,
    /// Stop before anything runs when the request has prompts.
    Ask,
    /// The values typed in the form, by prompt text.
    Answered(BTreeMap<String, String>),
}

/// The send stopped for these prompts, in Bruno's order.
#[derive(Debug)]
pub struct NeedPrompts(pub Vec<String>);

impl std::fmt::Display for NeedPrompts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Input required: {}", self.0.join(", "))
    }
}

impl std::error::Error for NeedPrompts {}

/// Bruno's `extractPromptVariablesFromString`: each `{{?Name}}` whose name
/// has no braces and neither starts nor ends with white space, in order.
pub fn extract(text: &str, out: &mut Vec<String>) {
    let mut from = 0;
    while let Some(at) = text[from..].find("{{?") {
        let start = from + at + 3;
        let rest = &text[start..];
        let end = rest.find(['{', '}']);
        if let Some(end) = end.filter(|&end| rest[end..].starts_with("}}")) {
            let name = &rest[..end];
            let valid = name
                .chars()
                .next()
                .zip(name.chars().last())
                .is_some_and(|(a, b)| !a.is_whitespace() && !b.is_whitespace());
            if valid {
                if !out.iter().any(|p| p == name) {
                    out.push(name.to_owned());
                }
                from = start + end + 2;
                continue;
            }
        }
        from = from + at + 1;
    }
}

fn fields<'a>(fields: impl IntoIterator<Item = &'a Field>, out: &mut Vec<String>) {
    for field in fields {
        extract(&field.name, out);
        extract(&field.value, out);
        extract(&field.description, out);
    }
}

/// The prompts of a request about to be sent, as Bruno collects them:
/// every variable value in scope, the current body, the enabled headers
/// (in priority order: collection, folders, request) merged by name, the
/// query and path parameters, the effective auth and the URL; each once.
pub fn for_request<'a>(
    req: &Request,
    variables: impl IntoIterator<Item = &'a BTreeMap<String, String>>,
    headers: impl IntoIterator<Item = &'a Field>,
    auth: &[Field],
) -> Vec<String> {
    let mut out = Vec::new();
    for values in variables {
        for value in values.values() {
            extract(value, &mut out);
        }
    }
    match req.body_type.as_str() {
        "none" => {}
        "graphql" => {
            extract(&req.graphql.query, &mut out);
            extract(&req.graphql.variables, &mut out);
        }
        "formUrlEncoded" => fields(&req.form, &mut out),
        "multipartForm" => {
            for part in &req.multipart {
                extract(&part.name, &mut out);
                if let bruno_files::MultipartValue::Text(text) = &part.value {
                    extract(text, &mut out);
                }
                extract(&part.content_type, &mut out);
            }
        }
        "file" => {}
        _ => extract(&req.body, &mut out),
    }
    // Bruno's mergeHeaders keys the enabled headers by name: a later scope's
    // header replaces an earlier one of the same name in its place.
    let mut merged: Vec<&Field> = Vec::new();
    for header in headers {
        match merged.iter_mut().find(|h| h.name == header.name) {
            Some(slot) => *slot = header,
            None => merged.push(header),
        }
    }
    fields(merged, &mut out);
    // Bruno's request.params holds the query and the path parameters.
    fields(&req.params, &mut out);
    fields(&req.path_params, &mut out);
    fields(auth, &mut out);
    extract(&req.url, &mut out);
    out
}

/// The values a send interpolates prompts with: `?Name` for `{{?Name}}`,
/// empty where nothing was typed.
pub fn variables(prompts: &Prompts) -> BTreeMap<String, String> {
    match prompts {
        Prompts::Answered(values) => values
            .iter()
            .map(|(name, value)| (format!("?{name}"), value.clone()))
            .collect(),
        _ => BTreeMap::new(),
    }
}

/// Bruno's PromptVariablesModal, waiting for the values of one send.
pub struct Form {
    pub prompts: Vec<String>,
    pub values: Vec<String>,
    focused: bool,
}

pub enum Answer {
    Continue(BTreeMap<String, String>),
    Cancel,
}

impl Form {
    pub fn new(prompts: Vec<String>) -> Self {
        let values = vec![String::new(); prompts.len()];
        Self {
            prompts,
            values,
            focused: false,
        }
    }

    /// "Input Required": a field per prompt (the first focused), Cancel
    /// and Continue.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<Answer> {
        let mut answer = None;
        let modal = Modal::new(Id::new("prompt-variables")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.label(RichText::new("Input Required").size(16.).strong());
            ui.add_space(10.);
            for (index, prompt) in self.prompts.iter().enumerate() {
                ui.label(RichText::new(prompt).strong());
                let response = ui.add(
                    TextEdit::singleline(&mut self.values[index])
                        .id(Id::new(("prompt-variable", index)))
                        .hint_text("Enter value")
                        .desired_width(f32::INFINITY),
                );
                if index == 0 && !self.focused {
                    response.request_focus();
                    self.focused = true;
                }
                ui.add_space(12.);
            }
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Continue").color(crate::theme::on_accent()),
                            )
                            .fill(crate::theme::accent()),
                        )
                        .clicked()
                    {
                        answer = Some(Answer::Continue(self.values()));
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(Answer::Cancel);
                    }
                });
            });
        });
        if answer.is_none() {
            if modal.should_close() {
                answer = Some(Answer::Cancel);
            } else if ctx.input(|i| i.key_pressed(Key::Enter)) {
                answer = Some(Answer::Continue(self.values()));
            }
        }
        answer
    }

    fn values(&self) -> BTreeMap<String, String> {
        self.prompts
            .iter()
            .cloned()
            .zip(self.values.iter().cloned())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        extract(text, &mut out);
        out
    }

    #[test]
    fn extracts_like_bruno_pattern() {
        assert_eq!(
            found("{{?Name}} {{?Prompt Var}} {{?x}}"),
            ["Name", "Prompt Var", "x"]
        );
        assert!(found("{{? Name}} {{?Name }} {{?{Name}}} {{?}} {{name}}").is_empty());
        assert_eq!(found("{{?a}}{{?a}}{{?b}}}"), ["a", "b"]);
        assert_eq!(found("{{?a{{?b}}"), ["b"]);
        assert_eq!(
            found("http://h/{{?User Id}}/posts?q={{?Search term}}"),
            ["User Id", "Search term"]
        );
    }

    #[test]
    fn request_order_is_variables_body_headers_params_auth_url() {
        let field = |name: &str, value: &str| Field {
            name: name.into(),
            value: value.into(),
            enabled: true,
            data_type: String::new(),
            description: String::new(),
        };
        let req = Request {
            url: "http://h/{{?url}}".into(),
            body_type: "json".into(),
            body: "{\"a\": \"{{?body}}\"}".into(),
            // A body mode not in use is not asked for.
            form: vec![field("f", "{{?form}}")],
            params: vec![Field {
                enabled: false,
                ..field("p", "{{?param}}")
            }],
            ..Default::default()
        };
        let vars = BTreeMap::from([("v".to_owned(), "{{?var}} {{?url}}".to_owned())]);
        let headers = [field("X", "{{?header}}")];
        let auth = [field("token", "{{?token}}")];
        assert_eq!(
            for_request(&req, [&vars], &headers, &auth),
            ["var", "url", "body", "header", "param", "token"]
        );
        let answered = Prompts::Answered(BTreeMap::from([("url".into(), "1".into())]));
        assert_eq!(
            variables(&answered),
            BTreeMap::from([("?url".into(), "1".into())])
        );
        assert!(variables(&Prompts::Ask).is_empty());
    }
}
