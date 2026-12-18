use std::collections::BTreeMap;

#[derive(Clone, Copy)]
enum Target {
    Text,
    Json,
    Query,
}

/// Resolve Bruno's double-brace placeholders by exact key (including dotted keys).
/// Missing keys and cycles remain literal. At most 16 nested levels and 4096
/// recursive lookups per input are expanded to bound repeated references.
pub fn interpolate(text: &str, vars: &BTreeMap<String, String>) -> String {
    expand(text, vars, &mut Vec::new(), &mut 4096, Target::Text)
}

pub fn interpolate_json(text: &str, vars: &BTreeMap<String, String>) -> String {
    expand(text, vars, &mut Vec::new(), &mut 4096, Target::Json)
}

pub(crate) fn interpolate_url(text: &str, vars: &BTreeMap<String, String>) -> String {
    let Some((base, query)) = text.split_once('?') else {
        return interpolate(text, vars);
    };
    let mut out = interpolate(base, vars);
    out.push('?');
    out.push_str(&expand(
        query,
        vars,
        &mut Vec::new(),
        &mut 4096,
        Target::Query,
    ));
    out
}

/// The next placeholder in `text` as Bruno's `/\{\{([^}]+)\}\}/` finds it:
/// the text before it, its name and the text after it. `{{}}` and
/// `{{a}b}}` are not placeholders.
fn next_placeholder(text: &str) -> Option<(&str, &str, &str)> {
    let mut from = 0;
    loop {
        let open = from + text[from..].find("{{")?;
        let after = &text[open + 2..];
        let end = after.find('}')?;
        if end > 0 && after[end..].starts_with("}}") {
            return Some((&text[..open], &after[..end], &after[end + 2..]));
        }
        from = open + 1;
    }
}

fn expand<'a>(
    mut text: &str,
    vars: &'a BTreeMap<String, String>,
    path: &mut Vec<&'a str>,
    budget: &mut usize,
    target: Target,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut quoted = false;

    while let Some((prefix, key, rest)) = next_placeholder(text) {
        out.push_str(prefix);
        if matches!(target, Target::Json) {
            let mut chars = prefix.chars();
            while let Some(c) = chars.next() {
                match c {
                    '\\' if quoted => {
                        chars.next();
                    }
                    '"' => quoted = !quoted,
                    _ => {}
                }
            }
        }

        let entry = vars.get_key_value(key.trim());
        if let Some((name, value)) = entry.filter(|(name, _)| !path.contains(&name.as_str())) {
            let nested;
            let replacement = if value.contains("{{") && path.len() < 16 && *budget > 0 {
                *budget -= 1;
                path.push(name);
                nested = expand(value, vars, path, budget, Target::Text);
                path.pop();
                &nested
            } else {
                value
            };
            if quoted {
                // Insert the escaped contents inside the template's existing quotes.
                let escaped =
                    serde_json::to_string(replacement).expect("strings serialize as JSON");
                out.push_str(&escaped[1..escaped.len() - 1]);
            } else if matches!(target, Target::Query) {
                // Only escape variable contents. Existing escapes and separators
                // in the literal query must pass through as entered.
                for ch in replacement.chars() {
                    match ch {
                        '%' => out.push_str("%25"),
                        '+' => out.push_str("%2B"),
                        '&' => out.push_str("%26"),
                        '#' => out.push_str("%23"),
                        '=' => out.push_str("%3D"),
                        _ => out.push(ch),
                    }
                }
            } else {
                out.push_str(replacement);
            }
        } else {
            out.push_str("{{");
            out.push_str(key);
            out.push_str("}}");
        }
        text = rest;
    }
    out.push_str(text);
    out
}

/// Add to `names` each placeholder in `text` that no variable resolves, as
/// Bruno's interpolation reports it, following nested values the way
/// [`interpolate`] expands them. Names already listed are not repeated.
pub fn unresolved(text: &str, vars: &BTreeMap<String, String>, names: &mut Vec<String>) {
    find_unresolved(text, vars, &mut Vec::new(), &mut 4096, names);
}

fn find_unresolved<'a>(
    mut text: &str,
    vars: &'a BTreeMap<String, String>,
    path: &mut Vec<&'a str>,
    budget: &mut usize,
    names: &mut Vec<String>,
) {
    while let Some((_, key, rest)) = next_placeholder(text) {
        text = rest;
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        match vars.get_key_value(key) {
            Some((name, value)) => {
                if !path.contains(&name.as_str())
                    && value.contains("{{")
                    && path.len() < 16
                    && *budget > 0
                {
                    *budget -= 1;
                    path.push(name);
                    find_unresolved(value, vars, path, budget, names);
                    path.pop();
                }
            }
            None => {
                if !names.iter().any(|known| known == key) {
                    names.push(key.to_owned());
                }
            }
        }
    }
}

#[cfg(test)]
mod unresolved_tests {
    use super::*;

    #[test]
    fn lists_missing_names_once_including_nested_ones() {
        let vars: BTreeMap<String, String> = [
            ("host".into(), "{{scheme}}://example.org".into()),
            ("loop".into(), "{{loop}}".into()),
            ("token".into(), "t".into()),
        ]
        .into();
        let mut names = Vec::new();
        unresolved("{{host}}/{{ id }}?a={{token}}&b={{id}}", &vars, &mut names);
        unresolved("{{loop}} {{other}}", &vars, &mut names);
        assert_eq!(names, ["scheme", "id", "other"]);
    }
}
