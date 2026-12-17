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
}
