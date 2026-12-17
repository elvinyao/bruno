//! Change only top-level environment metadata. In particular, "extends" can
//! also occur in a nested mapping, a variable, or a multiline value.
use super::*;
use serde_yaml_ng::Value;

pub(super) fn bru_parent(text: &str, parent: Option<&str>) -> String {
    bru_header(text, "extends", parent, false)
}

/// Bruno writes `color:` after every block.
pub(super) fn bru_color(text: &str, color: Option<&str>) -> String {
    bru_header(text, "color", color, true)
}

fn bru_header(text: &str, key: &str, value: Option<&str>, at_end: bool) -> String {
    let prefix = format!("{key}:");
    let mut offset = 0;
    let mut close = None;
    for raw in text.split_inclusive('\n') {
        let line = raw.trim();
        if let Some(end) = close {
            if raw.trim_end() == end {
                close = None;
            }
        } else if line.starts_with(&prefix) {
            let mut output = text.to_owned();
            if let Some(name) = value {
                let start = offset + raw.find(':').unwrap() + 1;
                output.replace_range(start..offset + raw.trim_end().len(), &format!(" {name}"));
            } else {
                output.replace_range(offset..offset + raw.len(), "");
            }
            return output;
        } else if !line.starts_with(['#', '/'])
            && !line.starts_with("color:")
            && !line.starts_with("extends:")
        {
            if line.ends_with('{') {
                close = Some("}");
            } else if line.ends_with('[') {
                close = Some("]");
            }
        }
        offset += raw.len();
    }
    let nl = newline(text);
    match value {
        Some(name) if at_end => {
            let mut output = text.to_owned();
            if !output.is_empty() && !output.ends_with('\n') {
                output.push_str(nl);
            }
            output.push_str(&format!("{key}: {name}{nl}"));
            output
        }
        Some(name) => format!("{key}: {name}{nl}{text}"),
        None => text.to_owned(),
    }
}

const UNSAFE_EDIT: Error = Unsupported("cannot safely edit YAML environment metadata");

/// Preserve comments, indentation, document markers and unknown fields.
/// Use decoded key order to locate the pair even when its key is quoted.
/// A new key goes after the last of `after` that the mapping has, or first.
pub(super) fn yaml_scalar(
    text: &str,
    key: &str,
    value: Option<&str>,
    after: &[&str],
) -> Result<String> {
    let mut desired: Value = serde_yaml_ng::from_str(text).map_err(|_| UNSAFE_EDIT)?;
    let mapping = desired.as_mapping_mut().ok_or(UNSAFE_EDIT)?;
    if mapping
        .get(key)
        .is_some_and(|v| v.is_mapping() || v.is_sequence())
    {
        return Err(UNSAFE_EDIT);
    }
    let index = mapping.keys().position(|k| k.as_str() == Some(key));
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_yaml::LANGUAGE.into())
        .map_err(|_| UNSAFE_EDIT)?;
    let tree = parser.parse(text, None).ok_or(UNSAFE_EDIT)?;
    let mut node = tree.root_node();
    if node.has_error() {
        return Err(UNSAFE_EDIT);
    }
    while matches!(
        node.kind(),
        "stream" | "document" | "block_node" | "flow_node"
    ) {
        let mut cursor = node.walk();
        let mut children = node
            .named_children(&mut cursor)
            .filter(|n| n.kind() != "comment");
        let child = children.next().ok_or(UNSAFE_EDIT)?;
        if children.next().is_some() {
            return Err(UNSAFE_EDIT);
        }
        node = child;
    }
    let flow = node.kind() == "flow_mapping";
    if !flow && node.kind() != "block_mapping" {
        return Err(UNSAFE_EDIT);
    }
    let pairs: Vec<_> = node
        .named_children(&mut node.walk())
        .filter(|n| n.kind() != "comment")
        .collect();
    if pairs.len() != mapping.len() {
        return Err(UNSAFE_EDIT);
    }
    let mut out = text.to_owned();
    if let Some(name) = value {
        let quoted = serde_json::to_string(name).map_err(|_| UNSAFE_EDIT)?;
        if let Some(i) = index {
            let pair = pairs[i];
            if let Some(old) = pair.child_by_field_name("value") {
                if !matches!(old.kind(), "flow_node") || text[old.byte_range()].contains('\n') {
                    return Err(UNSAFE_EDIT);
                }
                out.replace_range(old.byte_range(), &quoted);
            } else {
                out.insert_str(pair.end_byte(), &format!(" {quoted}"));
            }
        } else if let Some(at) = anchor(text, &pairs, mapping, after).filter(|_| !flow) {
            let indent = " ".repeat(node.start_position().column);
            out.insert_str(at, &format!("{indent}{key}: {quoted}{}", newline(text)));
        } else if flow {
            let separator = if mapping.is_empty() { "" } else { ", " };
            out.insert_str(
                node.start_byte() + 1,
                &format!("{key}: {quoted}{separator}"),
            );
        } else {
            let indent = " ".repeat(node.start_position().column);
            out.insert_str(
                node.start_byte(),
                &format!("{key}: {quoted}{}{indent}", newline(text)),
            );
        }
        mapping.insert(key.into(), name.into());
    } else if let Some(i) = index {
        let mut span = pairs[i].byte_range();
        if text[span.clone()].contains('\n') {
            return Err(UNSAFE_EDIT);
        }
        if flow {
            let tail = &text[span.end..node.end_byte()];
            if tail.trim_start().starts_with(',') {
                span.end += tail.find(',').ok_or(UNSAFE_EDIT)? + 1;
            } else if i > 0 {
                let before = &text[..span.start];
                if !before.trim_end().ends_with(',') {
                    return Err(UNSAFE_EDIT);
                }
                span.start = before.rfind(',').ok_or(UNSAFE_EDIT)?;
            }
        } else if pairs.len() > 1 {
            let start = text[..span.start].rfind('\n').map_or(0, |idx| idx + 1);
            let end = text[span.end..]
                .find('\n')
                .map_or(text.len(), |n| span.end + n + 1);
            if text[start..span.start].trim().is_empty() && text[span.end..end].trim().is_empty() {
                span = start..end;
            }
        }
        out.replace_range(span, if !flow && pairs.len() == 1 { "{}" } else { "" });
        mapping.remove(Value::String(key.into()));
    }
    if serde_yaml_ng::from_str::<Value>(&out).ok() != Some(desired) {
        return Err(UNSAFE_EDIT);
    }
    Ok(out)
}

/// Where a new block pair goes after an existing single-line pair: the start
/// of the line that follows it. None when no anchor pair suits.
fn anchor(
    text: &str,
    pairs: &[tree_sitter::Node],
    mapping: &serde_yaml_ng::Mapping,
    after: &[&str],
) -> Option<usize> {
    let index = mapping
        .keys()
        .enumerate()
        .filter(|(_, k)| k.as_str().is_some_and(|k| after.contains(&k)))
        .map(|(i, _)| i)
        .last()?;
    let pair = pairs.get(index)?;
    let range = pair.byte_range();
    if text[range.clone()].contains('\n') {
        return None;
    }
    text[range.end..].find('\n').map(|n| range.end + n + 1)
}
