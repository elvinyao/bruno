//! The request body's mode menu and Prettify, as Bruno's RequestBodyMode.

use bruno_files::Request;

/// Bruno's body mode groups and labels (`DEFAULT_MODES`).
pub const BODY_MODE_GROUPS: [(&str, &[(&str, &str)]); 3] = [
    (
        "Form",
        &[
            ("multipartForm", "Multipart Form"),
            ("formUrlEncoded", "Form URL Encoded"),
        ],
    ),
    (
        "Raw",
        &[
            ("json", "JSON"),
            ("xml", "XML"),
            ("text", "TEXT"),
            ("sparql", "SPARQL"),
        ],
    ),
    ("Other", &[("file", "File / Binary"), ("none", "No Body")]),
];

/// Bruno's `humanizeRequestBodyMode`; GraphQL is Rust's own body mode.
pub fn body_mode_label(mode: &str) -> &'static str {
    match mode {
        "graphql" => "GraphQL",
        _ => BODY_MODE_GROUPS
            .iter()
            .flat_map(|(_, modes)| modes.iter())
            .find(|(id, _)| *id == mode)
            .map_or("No Body", |(_, label)| label),
    }
}

/// Whether the body has a Prettify button (JSON and XML).
pub fn can_prettify(mode: &str) -> bool {
    matches!(mode, "json" | "xml")
}

/// Bruno's `onPrettify`: format a JSON or XML body. `Ok(true)` when the
/// text changed, `Ok(false)` when there was nothing to do (an empty body or
/// another mode), and the toast's message when the text does not parse.
pub fn prettify_body(req: &mut Request) -> Result<bool, &'static str> {
    if req.body.is_empty() {
        return Ok(false);
    }
    let (pretty, error) = match req.body_type.as_str() {
        "json" => (
            crate::prettify::json(&req.body),
            "Unable to prettify. Invalid JSON format.",
        ),
        "xml" => (
            crate::prettify::xml(&req.body),
            "Unable to prettify. Invalid XML format.",
        ),
        _ => return Ok(false),
    };
    let pretty = pretty.ok_or(error)?;
    if pretty == req.body {
        return Ok(false);
    }
    req.body = pretty;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(mode: &str, body: &str) -> Request {
        Request {
            body_type: mode.into(),
            body: body.into(),
            ..Default::default()
        }
    }

    #[test]
    fn labels_follow_humanize_request_body_mode() {
        for (mode, label) in [
            ("json", "JSON"),
            ("text", "TEXT"),
            ("xml", "XML"),
            ("sparql", "SPARQL"),
            ("file", "File / Binary"),
            ("formUrlEncoded", "Form URL Encoded"),
            ("multipartForm", "Multipart Form"),
            ("none", "No Body"),
            ("odd", "No Body"),
        ] {
            assert_eq!(body_mode_label(mode), label);
        }
        let ids: Vec<_> = BODY_MODE_GROUPS
            .iter()
            .flat_map(|(_, m)| m.iter().map(|(id, _)| *id))
            .collect();
        assert_eq!(ids.len(), 8);
        assert!(can_prettify("json") && can_prettify("xml") && !can_prettify("text"));
    }

    #[test]
    fn prettify_formats_json_and_xml_and_reports_bad_input() {
        let mut r = req("json", r#"{"a":{{id}},"b":[1]}"#);
        assert_eq!(prettify_body(&mut r), Ok(true));
        assert_eq!(r.body, "{\n  \"a\": {{id}},\n  \"b\": [\n    1\n  ]\n}");
        // Already pretty: nothing changes.
        assert_eq!(prettify_body(&mut r), Ok(false));
        let mut r = req("json", "{nope");
        assert_eq!(
            prettify_body(&mut r),
            Err("Unable to prettify. Invalid JSON format.")
        );
        assert_eq!(r.body, "{nope");
        let mut r = req("xml", "<a><b>1</b></a>");
        assert_eq!(prettify_body(&mut r), Ok(true));
        assert!(r.body.contains("\n"));
        let mut r = req("xml", "<a><b></a>");
        assert_eq!(
            prettify_body(&mut r),
            Err("Unable to prettify. Invalid XML format.")
        );
        // Empty bodies and other modes are left alone, as in Bruno.
        assert_eq!(prettify_body(&mut req("json", "")), Ok(false));
        assert_eq!(prettify_body(&mut req("text", "{\"a\":1}")), Ok(false));
    }
}
