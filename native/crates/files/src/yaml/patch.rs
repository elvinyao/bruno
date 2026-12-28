//! Tree-sitter supplies byte offsets only. All key matching is by the decoded
//! mapping order, with a second full semantic parse after applying the edits.
use super::*;
use tree_sitter::{Node, Parser};

const UNSUPPORTED: Error = Unsupported("unsupported YAML syntax for this edit");

fn children(node: Node<'_>) -> Vec<Node<'_>> {
    node.named_children(&mut node.walk())
        .filter(|n| n.kind() != "comment")
        .collect()
}

fn unwrap_node(mut node: Node<'_>) -> Result<Node<'_>> {
    while matches!(
        node.kind(),
        "stream" | "document" | "block_node" | "flow_node" | "block_sequence_item"
    ) {
        let nodes = children(node);
        let [child] = nodes.as_slice() else {
            return Err(UNSUPPORTED);
        };
        node = *child;
    }
    Ok(node)
}

fn flow(v: &Value) -> Result<String> {
    serde_json::to_string(v).map_err(|_| UNSUPPORTED)
}

struct Patch<'a> {
    text: &'a str,
    nl: &'static str,
    edits: Vec<Edit>,
    // Only the variables sequence is changed when editing an environment.
    // Its explicit removals disambiguate rename + remove + append in one save.
    removed_variables: Option<&'a [bool]>,
}

impl Patch<'_> {
    // The grammar can include the final line break or trailing comments in
    // block containers. Leave the separating newline outside replacements.
    fn span(&self, node: Node<'_>) -> Range<usize> {
        let start = node.start_byte();
        let width = self.text[node.byte_range()]
            .trim_end_matches(['\r', '\n'])
            .len();
        start..start + width
    }

    fn lines(&self, node: Node<'_>) -> Range<usize> {
        let span = self.span(node);
        let start = self.text[..span.start].rfind('\n').map_or(0, |n| n + 1);
        let end = self.text[span.end..]
            .find('\n')
            .map_or(self.text.len(), |n| span.end + n + 1);
        start..end
    }

    /// The byte of the `:` before a scalar written on its block key's line,
    /// as in `key: value` (not inside a flow collection).
    fn block_value_start(&self, node: Node<'_>) -> Option<usize> {
        let span = self.span(node);
        let start = self.lines(node).start;
        let before = &self.text[start..span.start];
        let trimmed = before.trim_end();
        (trimmed.ends_with(':') && !before.contains(['{', '[', '#']))
            .then(|| start + trimmed.len() - 1)
    }

    fn delete(&mut self, node: Node<'_>) -> Result<()> {
        let span = self.lines(node);
        if self.text[span.clone()].contains('#')
            || !self.text[span.start..node.start_byte()].trim().is_empty()
        {
            return Err(Unsupported("deleting YAML with comments or shared lines"));
        }
        self.edits.push((span, String::new()));
        Ok(())
    }

    fn append(&mut self, node: Node<'_>, added: Value) -> Result<()> {
        let end = self.lines(node).end;
        let indent = " ".repeat(node.start_position().column);
        let block = serde_yaml_ng::to_string(&added).map_err(|_| UNSUPPORTED)?;
        let mut out = String::new();
        if !self.text[..end].ends_with('\n') {
            out.push_str(self.nl);
        }
        for line in block.lines() {
            out.push_str(&indent);
            out.push_str(line);
            out.push_str(self.nl);
        }
        self.edits.push((end..end, out));
        Ok(())
    }

    fn mapping(&mut self, node: Node<'_>, a: &Mapping, b: &Mapping) -> Result<()> {
        let pairs = children(node);
        if pairs.len() != a.len() {
            return Err(UNSUPPORTED);
        }
        for (pair, (key, old)) in pairs.into_iter().zip(a) {
            let Some(new) = b.get(key) else {
                if node.kind() != "block_mapping" {
                    return Err(UNSUPPORTED);
                }
                self.delete(pair)?;
                continue;
            };
            if old == new {
                continue;
            }
            if let Some(value) = pair.child_by_field_name("value") {
                self.change(value, old, new)?;
            } else if old.is_null() && self.text[pair.byte_range()].ends_with(':') {
                let pos = pair.end_byte();
                self.edits.push((pos..pos, format!(" {}", flow(new)?)));
            } else {
                return Err(UNSUPPORTED);
            }
        }
        let extra: Mapping = b
            .iter()
            .filter(|(k, _)| !a.contains_key(*k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if !extra.is_empty() {
            if node.kind() == "flow_mapping" {
                let pos = node.end_byte() - 1;
                let values = flow(&Value::Mapping(extra))?;
                let prefix = if a.is_empty() { "" } else { ", " };
                self.edits.push((
                    pos..pos,
                    format!("{prefix}{}", &values[1..values.len() - 1]),
                ));
            } else {
                self.append(node, Value::Mapping(extra))?;
            }
        }
        Ok(())
    }

    fn sequence(&mut self, node: Node<'_>, a: &[Value], b: &[Value]) -> Result<()> {
        let items = children(node);
        if items.len() != a.len() {
            return Err(UNSUPPORTED);
        }
        // Binary variants and named form fields have different required
        // keys. Replacing the whole list avoids deleting a shared "- key:" line.
        let removed = self.removed_variables.take();
        if removed.is_some_and(|slots| slots.len() != items.len()) {
            return Err(UNSUPPORTED);
        }
        let switching_file_mode = removed.is_none()
            && (a.first().is_some_and(|row| row.get("filePath").is_some())
                != b.first().is_some_and(|row| row.get("filePath").is_some()));
        if b.is_empty()
            || a.is_empty()
            || switching_file_mode
            || removed.is_some_and(|slots| slots.iter().all(|r| *r))
        {
            let span = self.span(node);
            if self.text[span.clone()].contains('#') {
                return Err(UNSUPPORTED);
            }
            // A dash can sit flush with the mapping key. A flow value on
            // that same line of indentation needs a deeper indent.
            let mut replacement = flow(&Value::Sequence(b.to_vec()))?;
            if node.kind() == "block_sequence" {
                replacement.insert_str(0, "  ");
            }
            self.edits.push((span, replacement));
            return Ok(());
        }
        let mut j = 0;
        let mut removed_start = None;
        let mut previous_end = node.start_byte() + 1;
        let inline = node.kind() == "flow_sequence";
        for (i, item) in items.into_iter().enumerate() {
            let delete = if let Some(slots) = removed {
                slots[i]
            } else {
                a.len() - i > b.len() - j
                    && b.get(j).is_none_or(|v| {
                        a[i]["name"] != v["name"]
                            || a[i]["type"] != v["type"]
                            || (a[i] != *v && a.get(i + 1) == Some(v))
                    })
            };
            if delete {
                if inline {
                    removed_start.get_or_insert(item.start_byte());
                } else {
                    self.delete(item)?;
                }
            } else {
                if let Some(start) = removed_start.take() {
                    self.delete_inline(start..item.start_byte())?;
                }
                self.change(item, &a[i], &b[j])?;
                previous_end = item.end_byte();
                j += 1;
            }
        }
        if removed_start.is_some() {
            self.delete_inline(previous_end..node.end_byte() - 1)?;
        }
        if j < b.len() {
            if inline {
                let end = node.end_byte() - 1;
                let extra = b[j..].iter().map(flow).collect::<Result<Vec<_>>>()?;
                self.edits
                    .push((end..end, format!(", {}", extra.join(", "))));
            } else {
                self.append(node, Value::Sequence(b[j..].to_vec()))?;
            }
        }
        Ok(())
    }

    fn delete_inline(&mut self, span: Range<usize>) -> Result<()> {
        if self.text[span.clone()].contains('#') {
            return Err(Unsupported("deleting inline YAML with comments"));
        }
        self.edits.push((span, String::new()));
        Ok(())
    }

    fn change(&mut self, node: Node<'_>, a: &Value, b: &Value) -> Result<()> {
        if a == b {
            return Ok(());
        }
        let node = unwrap_node(node)?;
        match (a, b) {
            // Deleting the last field of a block would turn the map into null.
            // For inline deletions, replace that flow map with an equivalent
            // flow value, subject to the comment and semantic checks below.
            (Value::Mapping(a), Value::Mapping(b))
                if !b.is_empty()
                    && (node.kind() == "block_mapping"
                        || (node.kind() == "flow_mapping"
                            && a.keys().all(|k| b.contains_key(k)))) =>
            {
                self.mapping(node, a, b)
            }
            (Value::Sequence(a), Value::Sequence(b))
                if matches!(node.kind(), "block_sequence" | "flow_sequence") =>
            {
                self.sequence(node, a, b)
            }
            (a, Value::Mapping(map))
                if !map.is_empty()
                    && !a.is_mapping()
                    && !a.is_sequence()
                    && node.kind() != "block_scalar"
                    && self.block_value_start(node).is_some() =>
            {
                // A plain value that becomes a `{type, data}` value: write it
                // as a nested block, as Bruno's YAML writer does.
                let colon = self.block_value_start(node).ok_or(UNSUPPORTED)?;
                let span = self.span(node);
                let line = &self.text[self.lines(node).start..colon];
                let pad = " ".repeat(key_column(line) + 2);
                let block = serde_yaml_ng::to_string(b).map_err(|_| UNSUPPORTED)?;
                let mut out = String::new();
                for row in block.lines() {
                    out.push_str(self.nl);
                    out.push_str(&pad);
                    out.push_str(row);
                }
                self.edits.push((colon + 1..span.end, out));
                Ok(())
            }
            (Value::Mapping(_), b)
                if !b.is_mapping() && !b.is_sequence() && node.kind() == "block_mapping" =>
            {
                // A `{type, data}` block that becomes a plain value goes back
                // onto the key's line.
                let span = self.span(node);
                let before = self.text[..span.start].trim_end();
                let src = &self.text[span.clone()];
                if !before.ends_with(':') || src.contains('#') {
                    return Err(Unsupported("replacing YAML with comments"));
                }
                self.edits
                    .push((before.len()..span.end, format!(" {}", flow(b)?)));
                Ok(())
            }
            _ => {
                let span = self.span(node);
                let src = &self.text[span.clone()];
                let mut out = flow(b)?;
                if node.kind() == "block_scalar" {
                    let first = src.lines().next().unwrap_or("");
                    let suffix = first.trim_start_matches(|c: char| !c.is_whitespace());
                    if let Some(value) = b
                        .as_str()
                        .filter(|s| !s.is_empty() && !s.ends_with('\n') && !s.contains('\r'))
                    {
                        let start = self.lines(node).start;
                        let col = self.text[start..span.start]
                            .bytes()
                            .take_while(|&c| c == b' ')
                            .count();
                        let pad = " ".repeat(col + 2);
                        let sep = format!("{}{pad}", self.nl);
                        out = format!("|2-{suffix}{sep}{}", value.replace('\n', &sep));
                    } else {
                        out.push_str(suffix);
                    }
                } else if (a.is_mapping() || a.is_sequence()) && src.contains('#') {
                    return Err(Unsupported("replacing YAML with comments"));
                }
                self.edits.push((span, out));
                Ok(())
            }
        }
    }
}

/// The column where the key of a `key:` line starts, past any `- ` dashes.
fn key_column(line: &str) -> usize {
    let mut rest = line.trim_start_matches(' ');
    while let Some(after) = rest.strip_prefix("- ") {
        rest = after.trim_start_matches(' ');
    }
    line.len() - rest.len()
}

/// Put the items of the root mapping's `key` block sequence in the order
/// `perm` gives (`perm[k]` is the item that comes k-th), each item moving
/// whole: its keys, the comments on its lines and the comment and blank
/// lines above it (B20's drag reorder). Checked by parsing the result.
pub(super) fn reorder_sequence(text: &str, key: &str, perm: &[usize]) -> Result<String> {
    if !text.is_empty() && !text.ends_with('\n') {
        let nl = newline(text);
        let out = reorder_sequence(&format!("{text}{nl}"), key, perm)?;
        return Ok(out.strip_suffix(nl).map(str::to_owned).unwrap_or(out));
    }
    let original = load(text)?;
    let mapping = original.as_mapping().ok_or(UNSUPPORTED)?;
    let index = mapping
        .keys()
        .position(|k| k.as_str() == Some(key))
        .ok_or(UNSUPPORTED)?;
    let items_value = list(&original[key])?;
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_yaml::LANGUAGE.into())
        .map_err(|_| UNSUPPORTED)?;
    let tree = parser.parse(text, None).ok_or(UNSUPPORTED)?;
    if tree.root_node().has_error() {
        return Err(UNSUPPORTED);
    }
    let root = unwrap_node(tree.root_node())?;
    let pairs = children(root);
    if root.kind() != "block_mapping" || pairs.len() != mapping.len() {
        return Err(UNSUPPORTED);
    }
    let pair = pairs[index];
    let name = pair.child_by_field_name("key").ok_or(UNSUPPORTED)?;
    let sequence = unwrap_node(pair.child_by_field_name("value").ok_or(UNSUPPORTED)?)?;
    let items = children(sequence);
    if sequence.kind() != "block_sequence"
        || items.len() != items_value.len()
        || perm.len() != items.len()
    {
        return Err(UNSUPPORTED);
    }
    let patch = Patch {
        text,
        nl: newline(text),
        edits: vec![],
        removed_variables: None,
    };
    // The first item takes the lines after the key's own line.
    let first = text[name.end_byte()..]
        .find('\n')
        .map(|n| name.end_byte() + n + 1)
        .ok_or(UNSUPPORTED)?;
    let mut bounds = vec![first];
    for item in &items {
        let lines = patch.lines(*item);
        // The grammar may end an item with the comment lines after it:
        // those belong to the next item, as a comment above a row does.
        let mut end = lines.end;
        let head = text[lines.start..]
            .find('\n')
            .map_or(end, |n| lines.start + n + 1);
        while end > head {
            let start = text[..end - 1].rfind('\n').map_or(0, |n| n + 1);
            let line = text[start..end].trim();
            if !(line.is_empty() || line.starts_with('#')) {
                break;
            }
            end = start;
        }
        bounds.push(end);
    }
    if bounds.windows(2).any(|w| w[0] > w[1]) {
        return Err(UNSUPPORTED);
    }
    let chunks: Vec<&str> = bounds.windows(2).map(|w| &text[w[0]..w[1]]).collect();
    if chunks.iter().any(|chunk| !chunk.ends_with('\n')) {
        return Err(UNSUPPORTED);
    }
    let mut out = text[..first].to_owned();
    let mut expected = Vec::with_capacity(perm.len());
    for &i in perm {
        out.push_str(chunks.get(i).ok_or(UNSUPPORTED)?);
        expected.push(items_value[i].clone());
    }
    out.push_str(&text[bounds[bounds.len() - 1]..]);
    let mut desired = original.clone();
    desired[key] = Value::Sequence(expected);
    if load(&out)? != desired {
        return Err(Unsupported("YAML reorder would change other data"));
    }
    Ok(out)
}

pub(super) fn render(
    text: &str,
    original: &Value,
    desired: &Value,
    rename: Option<(usize, &str)>,
    removed_variables: Option<&[bool]>,
) -> Result<String> {
    render_tree(text, original, desired, rename, removed_variables).or_else(|error| {
        without_examples(text, original, desired, rename, removed_variables).ok_or(error)
    })
}

/// When a file is past what tree-sitter-yaml can parse because of its
/// response examples (a long body: the parser stops at about 32.7k
/// lines), and the edit leaves them alone: patch the file with the
/// examples entry set aside, then put its lines back unchanged.
fn without_examples(
    text: &str,
    original: &Value,
    desired: &Value,
    rename: Option<(usize, &str)>,
    removed_variables: Option<&[bool]>,
) -> Option<String> {
    let examples = original.get("examples")?;
    if desired.get("examples") != Some(examples) {
        return None;
    }
    let region = super::examples::region(text)?;
    let nl = newline(text);
    let head = format!(
        "{}examples: []{nl}{}",
        &text[..region.start],
        &text[region.end..]
    );
    let empty = |value: &Value| {
        let mut value = value.clone();
        value["examples"] = Value::Sequence(vec![]);
        value
    };
    let (original, desired) = (empty(original), empty(desired));
    if load(&head).ok()? != original {
        return None;
    }
    let out = render_tree(&head, &original, &desired, rename, removed_variables).ok()?;
    let placeholder = super::examples::region(&out)?;
    Some(format!(
        "{}{}{}",
        &out[..placeholder.start],
        &text[region],
        &out[placeholder.end..]
    ))
}

fn render_tree(
    text: &str,
    original: &Value,
    desired: &Value,
    rename: Option<(usize, &str)>,
    removed_variables: Option<&[bool]>,
) -> Result<String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_yaml::LANGUAGE.into())
        .map_err(|_| UNSUPPORTED)?;
    let tree = parser.parse(text, None).ok_or(UNSUPPORTED)?;
    if tree.root_node().has_error() {
        return Err(UNSUPPORTED);
    }
    let mut patch = Patch {
        text,
        nl: newline(text),
        edits: vec![],
        removed_variables,
    };
    if let Some((index, key)) = rename {
        let root = unwrap_node(tree.root_node())?;
        let name = children(root)
            .get(index)
            .and_then(|pair| pair.child_by_field_name("key"))
            .ok_or(UNSUPPORTED)?;
        patch.edits.push((name.byte_range(), key.into()));
    }
    patch.change(tree.root_node(), original, desired)?;
    apply(text, patch.edits)
}
