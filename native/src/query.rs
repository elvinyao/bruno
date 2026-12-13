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
            name: name.into(),
            value: value.into(),
            enabled: true,
        });
    }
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
}
