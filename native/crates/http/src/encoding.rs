use crate::interpolate;
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use std::collections::BTreeMap;

// The same unescaped set as JavaScript encodeURIComponent.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

pub fn encode_component(value: &str) -> String {
    utf8_percent_encode(value, COMPONENT).to_string()
}

fn path_segment(segment: &str) -> String {
    // A URL parser may already have escaped this segment. Decode only after
    // splitting so an escaped slash never changes the number of segments.
    match percent_decode_str(segment).decode_utf8() {
        Ok(value) => encode_component(&value),
        Err(_) => encode_component(segment),
    }
}

pub(crate) fn authority_start(raw: &str) -> Option<usize> {
    let (scheme, _) = raw.split_once("://")?;
    let valid = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(&b));
    valid.then_some(scheme.len() + 3)
}

pub(crate) fn encode_url(template: &str, vars: &BTreeMap<String, String>) -> String {
    let template = template.trim();
    let (base, query) = crate::interpolate::find_outside_prompts(template, &['?'])
        .map_or((template, None), |at| {
            (&template[..at], Some(&template[at + 1..]))
        });
    let resolved = interpolate(base, vars);
    let (base, embedded) = resolved
        .split_once('?')
        .map_or((resolved.as_str(), None), |(base, q)| (base, Some(q)));
    let authority = authority_start(base).unwrap_or(0);
    let end = base[authority..]
        .find(['/', '#'])
        .map_or(base.len(), |n| n + authority);
    let mut result = base[..end].to_owned();
    result.push_str(
        &base[end..]
            .split('/')
            .map(path_segment)
            .collect::<Vec<_>>()
            .join("/"),
    );
    if query.is_some() || embedded.is_some() {
        result.push('?');
        let mut first = true;
        // Query values are raw data, including any existing %XX. Split the
        // template first to keep delimiters inside variable values as data.
        for pair in embedded.into_iter().chain(query).flat_map(|s| s.split('&')) {
            let (name, value) = pair
                .split_once('=')
                .map_or((pair, None), |(k, v)| (k, Some(v)));
            let name = interpolate(name, vars);
            if name.is_empty() {
                continue;
            }
            if !first {
                result.push('&');
            }
            first = false;
            result.push_str(&encode_component(&name));
            if let Some(value) = value {
                result.push('=');
                result.push_str(&encode_component(&interpolate(value, vars)));
            }
        }
    }
    result
}
