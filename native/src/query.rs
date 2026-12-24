use bruno_files::{Field, Request};

// Bruno mirrors the active query in both the URL and params:query.
// Keep disabled entries in the table and preserve raw placeholders.
fn split_url(url: &str) -> (&str, Option<&str>, &str) {
    let (head, hash) = url.split_at(url.find('#').unwrap_or(url.len()));
    match head.split_once('?') {
        Some((base, query)) => (base, Some(query), hash),
        None => (head, None, hash),
    }
}

// URL and bulk edits carry no descriptions. Match duplicate names in order,
// preferring an exact value when a user removes one of two duplicate keys.
/// `URLSearchParams.set`: the first `key` takes `value` where it is, later
/// ones go; with none, the pair is appended.
pub fn search_params_set(url: &mut url::Url, key: &str, value: &str) {
    let mut found = false;
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .filter_map(|(k, v)| {
            if k != key {
                return Some((k.into_owned(), v.into_owned()));
            }
            (!std::mem::replace(&mut found, true)).then(|| (k.into_owned(), value.to_owned()))
        })
        .collect();
    let mut query = url.query_pairs_mut();
    query.clear().extend_pairs(pairs);
    if !found {
        query.append_pair(key, value);
    }
}

pub fn preserve_descriptions(previous: &[Field], edits: &mut [Field]) {
    let mut by_name = std::collections::HashMap::<&str, Vec<&Field>>::new();
    for field in previous.iter().filter(|field| field.enabled) {
        by_name.entry(&field.name).or_default().push(field);
    }
    for field in edits {
        if let Some(rows) = by_name
            .get_mut(field.name.as_str())
            .filter(|rows| !rows.is_empty())
        {
            let index = rows
                .iter()
                .position(|old| old.value == field.value)
                .unwrap_or(0);
            field
                .description
                .clone_from(&rows.remove(index).description);
        }
    }
}

pub fn from_url(req: &mut Request) {
    let (_, query, _) = split_url(&req.url);
    let mut rows = Vec::new();
    for part in query
        .unwrap_or_default()
        .split('&')
        .filter(|s| !s.is_empty())
    {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        rows.push(Field {
            data_type: String::new(),
            description: String::new(),
            name: name.into(),
            value: value.into(),
            enabled: true,
        });
    }
    preserve_descriptions(&req.params, &mut rows);
    rows.extend(req.params.drain(..).filter(|row| !row.enabled));
    req.params = rows;
}

pub fn from_table(req: &mut Request) {
    let (base, _, fragment) = split_url(&req.url);
    let mut url = base.to_owned();
    let mut separator = '?';
    for row in req
        .params
        .iter()
        .filter(|f| f.enabled && !f.name.is_empty())
    {
        url.push(separator);
        separator = '&';
        for (i, part) in [&row.name, &row.value].into_iter().enumerate() {
            if i > 0 {
                url.push('=');
            }
            for ch in part.chars() {
                match ch {
                    '#' => url.push_str("%23"),
                    '&' => url.push_str("%26"),
                    '=' if i == 0 => url.push_str("%3D"),
                    _ => url.push(ch),
                }
            }
        }
    }
    url.push_str(fragment);
    req.url = url;
}

/// The path before the query, as Bruno's `splitOnFirst(url, '?')` finds it:
/// a `?` inside `{{…}}` does not count.
fn before_query(url: &str) -> &str {
    let bytes = url.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"{{") {
            // Bruno masks `\{\{.*?\}\}`: up to the first `}}` on the line.
            if let Some(end) = url[i + 2..]
                .find("}}")
                .filter(|e| !url[i + 2..i + 2 + e].contains('\n'))
            {
                i += 2 + end + 2;
                continue;
            }
        }
        if bytes[i] == b'?' {
            return &url[..i];
        }
        i += 1;
    }
    url
}

/// One OData-style segment, `^[A-Za-z0-9_.-]+\([^)]*\)$`.
fn odata(segment: &str) -> bool {
    let Some(open) = segment.find('(') else {
        return false;
    };
    open > 0
        && segment[..open]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        && segment.ends_with(')')
        && !segment[open + 1..segment.len() - 1].contains(')')
}

/// Path parameter names in a URL, like Bruno's `parsePathParams` on the
/// part before the first `?` outside `{{…}}`: `:name` segments, and
/// `:name` inside OData-style segments such as `Users(id=:id)`. Each name
/// once, in order. As in Bruno, the segments come from the WHATWG URL's
/// pathname (with `http://` put in front), so non-ASCII and spaces are
/// percent-encoded; when the URL does not parse, from the text split on
/// `/`.
pub fn path_names(url: &str) -> Vec<String> {
    let path = before_query(url);
    let segments = path_segments(path);
    let mut names: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        if !name.is_empty() && !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
        }
    };
    for segment in segments.split('/') {
        if let Some(name) = segment.strip_prefix(':') {
            add(name);
            continue;
        }
        if !odata(segment) {
            continue;
        }
        // `[:]([a-zA-Z_]\w*)`, then quotes and brackets trimmed.
        let bytes = segment.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b':'
                && bytes
                    .get(i + 1)
                    .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
            {
                let start = i + 1;
                let mut end = start;
                while bytes
                    .get(end)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                {
                    end += 1;
                }
                add(&segment[start..end]);
                i = end;
            } else {
                i += 1;
            }
        }
    }
    names
}

/// The text `parsePathParams` splits: `new URL(url).pathname`, with
/// `http://` put in front unless the URL starts with `http://` or
/// `https://`, or that prefixed text itself when it is no URL.
fn path_segments(path: &str) -> std::borrow::Cow<'_, str> {
    let prefixed = if path.starts_with("http://") || path.starts_with("https://") {
        std::borrow::Cow::Borrowed(path)
    } else {
        std::borrow::Cow::Owned(format!("http://{path}"))
    };
    match url::Url::parse(&prefixed) {
        Ok(parsed) => std::borrow::Cow::Owned(parsed.path().to_owned()),
        Err(_) => prefixed,
    }
}

/// A path segment as a URL's pathname spells it (non-ASCII and spaces
/// percent-encoded), so a row named from [`path_names`] matches it.
pub fn pathname_segment(segment: &str) -> Option<String> {
    let parsed = url::Url::parse(&format!("http://h/{segment}")).ok()?;
    parsed.path().strip_prefix('/').map(str::to_owned)
}

/// The URL changed: keep the path rows still named in it and add the new
/// ones, as Bruno's `requestUrlChanged` does (new rows first, then the
/// kept ones; a disabled path row goes).
pub fn path_from_url(req: &mut Request) {
    let names = path_names(&req.url);
    let old: Vec<Field> = req
        .path_params
        .drain(..)
        .filter(|f| f.enabled && names.contains(&f.name))
        .collect();
    let mut rows: Vec<Field> = names
        .into_iter()
        .filter(|name| !old.iter().any(|f| &f.name == name))
        .map(|name| Field {
            name,
            enabled: true,
            ..Default::default()
        })
        .collect();
    rows.extend(old);
    req.path_params = rows;
}

pub fn on_open(req: &mut Request) {
    let has_query = split_url(&req.url).1.is_some();
    if !has_query && req.params.iter().any(|f| f.enabled) {
        from_table(req);
    } else if has_query && req.params.is_empty() {
        from_url(req);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn descriptions_survive_url_edits() {
        let mut req = Request {
            url: "https://example.org?a=1&a=2&b=old".into(),
            ..Default::default()
        };
        from_url(&mut req);
        req.params[1].description = "second".into();
        req.params[2].description = "third".into();
        req.url = "https://example.org?a=2&b=new".into();
        from_url(&mut req);
        assert_eq!(req.params[0].description, "second");
        assert_eq!(req.params[1].description, "third");
    }

    #[test]
    fn duplicates_and_disabled_query_rows() {
        let mut req = Request {
            url: "{{base}}/ping?a=1&a={{q}}#frag".into(),
            ..Default::default()
        };
        from_url(&mut req);
        assert_eq!(req.params.len(), 2);
        from_table(&mut req);
        assert_eq!(req.url, "{{base}}/ping?a=1&a={{q}}#frag");
        req.params[0].enabled = false;
        req.params[1].value = "b&c".into();
        from_table(&mut req);
        assert_eq!(req.url, "{{base}}/ping?a=b%26c#frag");
        from_url(&mut req);
        assert!(!req.params[1].enabled);
    }

    #[test]
    fn b15_path_names_follow_parse_path_params() {
        assert_eq!(
            path_names("https://x.org/users/:id/posts/:post"),
            ["id", "post"]
        );
        assert_eq!(path_names("{{base}}/users/:id?q=:not#:frag"), ["id"]);
        // A `?` inside a placeholder does not end the text, but the
        // WHATWG URL then reads it as the query (QA B15).
        assert!(path_names("{{a?b}}/:id").is_empty());
        // Duplicates once; a bare `:` is no name.
        assert_eq!(path_names("/:id/:id/:"), ["id"]);
        // OData-style segments.
        assert_eq!(
            path_names("/svc/Users(id=:id,name=':name')/Fn(x=:x)"),
            ["id", "name", "x"]
        );
        // Not OData (nothing before the bracket): no names inside.
        assert!(path_names("/(id=:id)").is_empty());
        // A segment that only contains a colon is no parameter.
        assert!(path_names("http://localhost:3000/a").is_empty());
        // The pathname percent-encodes non-ASCII (QA B15).
        assert_eq!(path_names("/日本/:名前"), ["%E5%90%8D%E5%89%8D"]);
        // A URL that does not parse is split as text, as Bruno does.
        assert_eq!(path_names("{{host}}:{{port}}/a/:id"), ["id"]);
        assert!(path_names("").is_empty());
    }

    #[test]
    fn b15_path_names_match_node_parse_path_params() {
        // Each expectation printed by node from Bruno's splitOnFirst and
        // parsePathParams.
        let cases: &[(&str, &[&str])] = &[
            ("{{baseUrl}}/users/:userId", &["userId"]),
            ("https://h:8080/a/:x/b/:y?z=:q", &["x", "y"]),
            ("localhost:3000/:id", &["id"]),
            ("/odata/Products(Id=:pid,Name=':name')", &["pid", "name"]),
            ("/odata/Get(:key)", &["key"]),
            ("/odata/Get(id=:1x)", &[][..]),
            ("/odata/Get(id=:x)y", &[][..]),
            ("/:a:b", &["a:b"]),
            ("/日本/:名前", &["%E5%90%8D%E5%89%8D"]),
            ("/a/:my id", &["my%20id"]),
            ("{{a?b}}/:id", &[][..]),
            ("{{host}}:{{port}}/a/:id", &["id"]),
            ("/:id/:id/:", &["id"]),
            (
                "/svc/Users(id=:id,name=':name')/Fn(x=:x)",
                &["id", "name", "x"],
            ),
            ("/(id=:id)", &[][..]),
            ("http://localhost:3000/a", &[][..]),
            ("{{base}}/users/:id?q=:not#:frag", &["id"]),
            ("https://x.org/users/:id/posts/:post", &["id", "post"]),
            ("/a/../:id", &["id"]),
            ("/a/:id#:h", &["id"]),
            ("HTTP://x/:id", &["id"]),
            ("/a/:{{v}}", &["%7B%7Bv%7D%7D"]),
            ("/a\\:id", &["id"]),
            ("/a/:é%20x", &["%C3%A9%20x"]),
            ("https://[::1]/:id", &["id"]),
            ("/a/:id`x", &["id%60x"]),
            ("{{BASE}}/:Id", &["Id"]),
        ];
        for (url, names) in cases {
            assert_eq!(path_names(url), *names, "{url}");
        }
        // The URL Standard now also encodes `^` in a path; the url crate
        // follows it, Node 22 (`id^`) not yet.
        assert_eq!(path_names("/a/:id^"), ["id%5E"]);
    }

    #[test]
    fn b15_path_rows_follow_the_url_like_request_url_changed() {
        let mut req = Request {
            url: "/users/:id".into(),
            ..Default::default()
        };
        path_from_url(&mut req);
        assert_eq!(req.path_params.len(), 1);
        assert!(req.path_params[0].enabled);
        req.path_params[0].value = "7".into();
        req.path_params[0].description = "user".into();
        // A new name comes first, the kept row keeps its value.
        req.url = "/users/:id/:post".into();
        path_from_url(&mut req);
        let names: Vec<_> = req.path_params.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["post", "id"]);
        assert_eq!(req.path_params[1].value, "7");
        assert_eq!(req.path_params[1].description, "user");
        // A name gone from the URL drops its row.
        req.url = "/users/:post".into();
        path_from_url(&mut req);
        assert_eq!(req.path_params.len(), 1);
        assert_eq!(req.path_params[0].name, "post");
        // Typing a name letter by letter ends with the full name only.
        req.url = "/a/:i".into();
        path_from_url(&mut req);
        req.url = "/a/:id".into();
        path_from_url(&mut req);
        assert_eq!(req.path_params.len(), 1);
        assert_eq!(req.path_params[0].name, "id");
        // Query rows are untouched.
        req.url = "/a/:id?x=1".into();
        from_url(&mut req);
        path_from_url(&mut req);
        assert_eq!((req.params.len(), req.path_params.len()), (1, 1));
    }
}
