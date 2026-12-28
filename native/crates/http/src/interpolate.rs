use std::borrow::Cow;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
enum Target {
    Text,
    Json,
    Query,
}

/// One interpolation call: the variables, their values with dynamic
/// placeholders filled (once per variable, as Bruno's `prepareMockObj`
/// does for each call) and the lookup budget.
struct Pass<'a> {
    vars: &'a BTreeMap<String, String>,
    prepared: BTreeMap<&'a str, String>,
    budget: usize,
}

impl<'a> Pass<'a> {
    fn new(vars: &'a BTreeMap<String, String>) -> Self {
        Self {
            vars,
            prepared: BTreeMap::new(),
            budget: 4096,
        }
    }

    fn run(&mut self, text: &str, target: Target) -> String {
        let filled = fill_dynamic(text, |name| {
            crate::dynamic::generate(name).map(|value| escape(&value, target))
        });
        expand(&filled, self, &mut Vec::new(), target)
    }

    /// `name`'s value with its dynamic placeholders filled, the same value
    /// for every reference within this call.
    fn value(&mut self, name: &'a str, raw: &str) -> String {
        self.prepared
            .entry(name)
            .or_insert_with(|| fill_dynamic(raw, crate::dynamic::generate).into_owned())
            .clone()
    }
}

/// Resolve Bruno's double-brace placeholders by exact key (including dotted keys).
/// Missing keys and cycles remain literal. At most 16 nested levels and 4096
/// recursive lookups per input are expanded to bound repeated references.
/// Dynamic placeholders (`{{$guid}}`) are filled first, a fresh value for
/// each; a variable holding one gives the same value wherever it is used.
pub fn interpolate(text: &str, vars: &BTreeMap<String, String>) -> String {
    Pass::new(vars).run(text, Target::Text)
}

pub fn interpolate_json(text: &str, vars: &BTreeMap<String, String>) -> String {
    Pass::new(vars).run(text, Target::Json)
}

pub(crate) fn interpolate_url(text: &str, vars: &BTreeMap<String, String>) -> String {
    let mut pass = Pass::new(vars);
    let split = find_outside_prompts(text, &['?']);
    let Some((base, query)) = split.map(|i| (&text[..i], &text[i + 1..])) else {
        return pass.run(text, Target::Text);
    };
    let mut out = pass.run(base, Target::Text);
    out.push('?');
    out.push_str(&pass.run(query, Target::Query));
    out
}

/// The first of `chars` in `text` that is not inside a prompt variable
/// (`{{?Prompt text}}`, Bruno's PROMPT_VARIABLE_TEMPLATE_PATTERN): Bruno
/// interpolates the whole URL before it splits off the query, so a `?` in a
/// prompt's text ("{{?Which id?}}") never starts the query.
pub fn find_outside_prompts(text: &str, chars: &[char]) -> Option<usize> {
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        if let Some(inner) = rest.strip_prefix("{{?") {
            let end = inner.find(['{', '}']);
            if let Some(end) = end.filter(|&end| end > 0 && inner[end..].starts_with("}}")) {
                let name = &inner[..end];
                let trimmed =
                    !name.starts_with(char::is_whitespace) && !name.ends_with(char::is_whitespace);
                if trimmed {
                    at += 3 + end + 2;
                    continue;
                }
            }
        }
        let ch = rest.chars().next()?;
        if chars.contains(&ch) {
            return Some(at);
        }
        at += ch.len_utf8();
    }
    None
}

/// Replace each `{{$word}}` (Bruno's `/\{\{\$(\w+)\}\}/g`, found anywhere,
/// also right after a stray `{`) that `fill` gives a value for.
fn fill_dynamic(text: &str, mut fill: impl FnMut(&str) -> Option<String>) -> Cow<'_, str> {
    if !text.contains("{{$") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("{{$") {
        let after = &rest[open + 3..];
        let len = after
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        let value = (len > 0 && after[len..].starts_with("}}"))
            .then(|| fill(&after[..len]))
            .flatten();
        match value {
            Some(value) => {
                out.push_str(&rest[..open]);
                out.push_str(&value);
                rest = &after[len + 2..];
            }
            None => {
                out.push_str(&rest[..open + 1]);
                rest = &rest[open + 1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// A generated value as it goes into text of `target`: escaped for JSON as
/// Bruno's `escapeJSONStrings` does, or with the query's separators encoded.
fn escape(value: &str, target: Target) -> String {
    match target {
        Target::Text => value.to_owned(),
        Target::Json => {
            let mut out = String::with_capacity(value.len());
            for ch in value.chars() {
                match ch {
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    '"' => out.push_str("\\\""),
                    _ => out.push(ch),
                }
            }
            out
        }
        Target::Query => {
            let mut out = String::with_capacity(value.len());
            push_query(&mut out, value);
            out
        }
    }
}

/// Only escape variable contents. Existing escapes and separators in the
/// literal query must pass through as entered.
fn push_query(out: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '+' => out.push_str("%2B"),
            '&' => out.push_str("%26"),
            '#' => out.push_str("%23"),
            '=' => out.push_str("%3D"),
            _ => out.push(ch),
        }
    }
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
    pass: &mut Pass<'a>,
    path: &mut Vec<&'a str>,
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

        let vars = pass.vars;
        match vars.get_key_value(key.trim()) {
            Some((name, raw)) if !path.contains(&name.as_str()) => {
                let value = pass.value(name, raw);
                let replacement = if value.contains("{{") && path.len() < 16 && pass.budget > 0 {
                    pass.budget -= 1;
                    path.push(name);
                    let nested = expand(&value, pass, path, Target::Text);
                    path.pop();
                    nested
                } else {
                    value
                };
                if quoted {
                    // Insert the escaped contents inside the template's existing quotes.
                    let escaped =
                        serde_json::to_string(&replacement).expect("strings serialize as JSON");
                    out.push_str(&escaped[1..escaped.len() - 1]);
                } else if matches!(target, Target::Query) {
                    push_query(&mut out, &replacement);
                } else {
                    out.push_str(&replacement);
                }
            }
            _ => {
                out.push_str("{{");
                out.push_str(key);
                out.push_str("}}");
            }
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
    let text = fill_dynamic(text, |name| {
        crate::dynamic::is_dynamic(name).then(String::new)
    });
    find_unresolved(&text, vars, &mut Vec::new(), &mut 4096, names);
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
        if crate::dynamic::placeholder_name(key).is_some_and(crate::dynamic::is_dynamic) {
            continue;
        }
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

#[cfg(test)]
mod dynamic_tests {
    use super::*;

    #[test]
    fn dynamic_variables_fill_each_occurrence() {
        let vars: BTreeMap<String, String> = [
            ("$guid".into(), "shadowed".into()),
            ("id".into(), "{{$randomInt}}".into()),
        ]
        .into();
        let out = interpolate("{{$guid}} {{$guid}}", &vars);
        let (a, b) = out.split_once(' ').unwrap();
        assert_eq!((a.len(), b.len()), (36, 36));
        assert_ne!(a, b, "each placeholder gets its own value");
        // Inside a variable's value too.
        let n: u32 = interpolate("{{id}}", &vars).parse().unwrap();
        assert!(n <= 1000);
        // Unknown names and spaced names stay literal, as in Bruno.
        assert_eq!(interpolate("{{$nope}}", &vars), "{{$nope}}");
        assert_eq!(
            interpolate("{{ $randomInt }}", &BTreeMap::new()),
            "{{ $randomInt }}"
        );
    }

    #[test]
    fn dynamic_values_are_escaped_like_variables() {
        let json = interpolate_json("{\"a\":\"{{$randomLoremLines}}\"}", &BTreeMap::new());
        assert!(
            serde_json::from_str::<serde_json::Value>(&json).is_ok(),
            "{json}"
        );
        let url = interpolate_url("https://h/?d={{$isoTimestamp}}", &BTreeMap::new());
        assert!(url.starts_with("https://h/?d=2"));
    }

    #[test]
    fn prompt_variables_in_the_path_are_not_the_query() {
        let vars: BTreeMap<String, String> = [
            ("?Item Id".into(), "a&b".into()),
            ("?q".into(), "x&y".into()),
        ]
        .into();
        assert_eq!(
            interpolate_url("http://h/items/{{?Item Id}}?q={{?q}}", &vars),
            "http://h/items/a&b?q=x%26y"
        );
        assert_eq!(
            interpolate_url("http://h/{{?Item Id}}", &vars),
            "http://h/a&b"
        );
        let vars: BTreeMap<String, String> = [("?Which id?".into(), "7".into())].into();
        assert_eq!(
            interpolate_url("http://h/u/{{?Which id?}}?x=1", &vars),
            "http://h/u/7?x=1"
        );
        // An unclosed or blank-edged template is no prompt: its `?` starts
        // the query.
        assert_eq!(find_outside_prompts("h/{{?a?b", &['?']), Some(4));
        assert_eq!(find_outside_prompts("h/{{? a}}?b", &['?']), Some(4));
        assert_eq!(find_outside_prompts("h/{{?a?}}#f?", &['?', '#']), Some(9));
    }
}
