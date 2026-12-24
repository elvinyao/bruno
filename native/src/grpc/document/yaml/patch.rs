//! Limit auth and script edits to the corresponding YAML tokens. The caller
//! checks the resulting full YAML tree against the intended semantic changes.
use super::{Mapping, Value};
use anyhow::{ensure, Context, Result};
use std::ops::Range;
use tree_sitter::{Node, Parser};

fn children(node: Node<'_>) -> Vec<Node<'_>> {
    node.named_children(&mut node.walk())
        .filter(|n| n.kind() != "comment")
        .collect()
}

fn unwrap(mut node: Node<'_>) -> Result<Node<'_>> {
    while matches!(
        node.kind(),
        "stream" | "document" | "flow_node" | "block_node" | "block_sequence_item"
    ) {
        let parts = children(node);
        ensure!(
            parts.len() == 1,
            "Cannot safely edit tagged or anchored YAML"
        );
        node = parts[0];
    }
    Ok(node)
}

struct Patch<'a> {
    source: &'a str,
    removed: &'a [usize],
    edits: Vec<(Range<usize>, String)>,
}

impl Patch<'_> {
    fn span(&self, node: Node<'_>) -> Range<usize> {
        let start = node.start_byte();
        start..start + self.source[node.byte_range()].trim_end_matches('\n').len()
    }

    fn after_line(&self, pos: usize) -> usize {
        self.source[pos..]
            .find('\n')
            .map_or(self.source.len(), |i| pos + i + 1)
    }

    fn delete(&mut self, node: Node<'_>) {
        // Comments on removed block entries remain as standalone comments.
        let span = self.span(node);
        let start = self.source[..span.start].rfind('\n').map_or(0, |i| i + 1);
        let end = self.after_line(span.end);
        let mut comments = self.comments(node);
        if let Some(i) = self.source[span.end..end].find('#') {
            comments.push_str(&" ".repeat(node.start_position().column));
            comments.push_str(&self.source[span.end + i..end]);
        }
        self.edits.push((start..end, comments));
    }

    fn comments(&self, node: Node<'_>) -> String {
        let mut output = String::new();
        for child in node.named_children(&mut node.walk()) {
            if child.kind() == "comment" {
                output.push_str(&" ".repeat(node.start_position().column));
                output.push_str(&self.source[child.byte_range()]);
                output.push('\n');
            } else {
                output.push_str(&self.comments(child));
            }
        }
        output
    }

    fn insert(&mut self, node: Node<'_>, extra: Value) -> Result<()> {
        // Prepend new mapping keys. Append scripts to keep existing order.
        let sequence = extra.is_sequence();
        if node.kind().starts_with("flow_") {
            let json = serde_json::to_string(&extra)?;
            let inner = &json[1..json.len() - 1];
            let empty = children(node).is_empty();
            let pos = if sequence {
                node.end_byte() - 1
            } else {
                node.start_byte() + 1
            };
            let text = if empty {
                inner.to_owned()
            } else if sequence {
                format!(", {inner}")
            } else {
                format!("{inner}, ")
            };
            self.edits.push((pos..pos, text));
        } else {
            let indent = " ".repeat(node.start_position().column);
            let sep = format!("\n{indent}");
            let block = serde_yaml_ng::to_string(&extra)?;
            // Only the final line break: a `|+` scalar's trailing blank
            // lines are part of its value.
            let body = block
                .strip_suffix('\n')
                .unwrap_or(&block)
                .replace('\n', &sep);
            let pos = if sequence {
                self.after_line(self.span(node).end)
            } else {
                node.start_byte()
            };
            let text = if sequence {
                let nl = if self.source[..pos].ends_with('\n') {
                    ""
                } else {
                    "\n"
                };
                format!("{nl}{indent}{body}\n")
            } else {
                format!("{body}{sep}")
            };
            self.edits.push((pos..pos, text));
        }
        Ok(())
    }

    /// Replace a block mapping with `value` in block style at its indent,
    /// keeping its comments after it.
    fn block(&mut self, node: Node<'_>, value: &Value) -> Result<()> {
        let indent = " ".repeat(node.start_position().column);
        let block = serde_yaml_ng::to_string(value)?;
        let mut text = block
            .strip_suffix('\n')
            .unwrap_or(&block)
            .replace('\n', &format!("\n{indent}"));
        let comments = self.comments(node);
        if !comments.is_empty() {
            text.push('\n');
            text.push_str(comments.trim_end_matches('\n'));
        }
        let span = self.span(node);
        self.edits.push((span, text));
        Ok(())
    }

    fn mapping(&mut self, node: Node<'_>, old: &Mapping, new: &Mapping) -> Result<()> {
        let pairs = children(node);
        ensure!(pairs.len() == old.len(), "Unexpected YAML mapping");
        let extra: Mapping = new
            .iter()
            .filter(|(key, _)| !old.contains_key(*key))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        let survivor = old.keys().position(|key| new.contains_key(key));
        if node.kind() == "block_mapping" && survivor.is_none() && !new.is_empty() {
            // Every key changes (Token Placement `header` -> `query`): write
            // the mapping anew in block style, as Bruno's `stringifyYml`.
            return self.block(node, &Value::Mapping(new.clone()));
        }
        if !extra.is_empty() {
            // Anchor additions to a surviving key if the first auth field
            // is being removed in the same edit.
            let anchor = if node.kind() == "block_mapping" {
                pairs[survivor.context("Missing YAML mapping anchor")?]
            } else {
                node
            };
            self.insert(anchor, Value::Mapping(extra))?;
        }
        for (pair, (key, before)) in pairs.into_iter().zip(old) {
            if let Some(after) = new.get(key) {
                if before == after {
                    continue;
                }
                if let Some(value) = pair.child_by_field_name("value") {
                    self.change(value, before, after)?;
                } else {
                    let pos = pair.end_byte();
                    self.edits
                        .push((pos..pos, format!(" {}", scalar(pair, after)?)));
                }
            } else {
                self.delete(pair);
            }
        }
        Ok(())
    }

    fn sequence(&mut self, node: Node<'_>, old: &[Value], new: &[Value]) -> Result<()> {
        let items = children(node);
        ensure!(items.len() == old.len(), "Unexpected YAML script sequence");
        let mut next = 0;
        let mut index = 0;
        while index < items.len() {
            let item = items[index];
            if self.removed.contains(&index) {
                if node.kind() == "flow_sequence" {
                    // Consume one adjacent comma, keeping other entries verbatim.
                    let start = index;
                    while self.removed.contains(&index) {
                        index += 1;
                    }
                    let span = if index < items.len() {
                        item.start_byte()..items[index].start_byte()
                    } else {
                        items[start - 1].end_byte()..node.end_byte() - 1
                    };
                    ensure!(
                        !self.source[span.clone()].contains('\n') || !has_comment(node),
                        "Cannot remove a flow script across comments"
                    );
                    self.edits.push((span, String::new()));
                    continue;
                } else {
                    self.delete(item);
                }
            } else {
                self.change(item, &old[index], &new[next])?;
                next += 1;
            }
            index += 1;
        }
        if next < new.len() {
            self.insert(node, Value::Sequence(new[next..].to_vec()))?;
        }
        Ok(())
    }

    fn change(&mut self, node: Node<'_>, old: &Value, new: &Value) -> Result<()> {
        if old == new {
            return Ok(());
        }
        let node = unwrap(node)?;
        let span = self.span(node);
        let raw = &self.source[span.clone()];
        match (old, new) {
            (Value::Mapping(a), Value::Mapping(b))
                if node.kind() == "block_mapping"
                    || (node.kind() == "flow_mapping" && a.keys().all(|k| b.contains_key(k))) =>
            {
                self.mapping(node, a, b)
            }
            (Value::Sequence(a), Value::Sequence(b))
                if matches!(node.kind(), "block_sequence" | "flow_sequence")
                    && self.removed.len() < a.len() =>
            {
                self.sequence(node, a, b)
            }
            _ => {
                let mut text = if old.is_sequence() || old.is_mapping() {
                    serde_json::to_string(new)?
                } else {
                    scalar(node, new)?
                };
                if node.kind() == "block_scalar" {
                    let first = raw.lines().next().unwrap_or("");
                    let suffix = first.trim_start_matches(|ch: char| !ch.is_whitespace());
                    if let Some(code) = new
                        .as_str()
                        .filter(|s| !s.is_empty() && !s.ends_with('\n') && !s.contains('\r'))
                    {
                        let line = self.source[..span.start].rsplit('\n').next().unwrap_or("");
                        let pad = " ".repeat(line.len() - line.trim_start().len() + 2);
                        let sep = format!("\n{pad}");
                        text = format!("|2-{suffix}{sep}{}", code.replace('\n', &sep));
                    } else {
                        text.push_str(suffix);
                    }
                } else if old.is_sequence() || old.is_mapping() {
                    if matches!(node.kind(), "block_sequence" | "block_mapping") {
                        if node.kind() == "block_sequence" {
                            text.insert_str(0, "  ");
                        }
                        let comments = self.comments(node);
                        if !comments.is_empty() {
                            text.push('\n');
                            text.push_str(comments.trim_end_matches('\n'));
                        }
                    } else {
                        ensure!(
                            !has_comment(node),
                            "Cannot replace an inline YAML collection with comments"
                        );
                    }
                }
                self.edits.push((span, text));
                Ok(())
            }
        }
    }
}

/// A scalar as Bruno's `stringifyYml` writes it (see `ws::yaml_scalar`).
fn scalar(node: Node<'_>, value: &Value) -> Result<String> {
    let Some(text) = value.as_str() else {
        return Ok(serde_json::to_string(value)?);
    };
    let mut flow = false;
    let mut parent = node.parent();
    while let Some(p) = parent {
        flow |= p.kind().starts_with("flow_");
        parent = p.parent();
    }
    Ok(crate::ws::yaml_scalar(text, flow))
}

fn has_comment(node: Node<'_>) -> bool {
    node.kind() == "comment" || node.named_children(&mut node.walk()).any(has_comment)
}

pub(super) fn render(source: &str, old: &Value, new: &Value, removed: &[usize]) -> Result<String> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_yaml::LANGUAGE.into())?;
    let tree = parser.parse(source, None).context("Invalid YAML")?;
    ensure!(!tree.root_node().has_error(), "Unsupported YAML layout");
    let mut patch = Patch {
        source,
        removed,
        edits: vec![],
    };
    patch.change(tree.root_node(), old, new)?;
    patch
        .edits
        .sort_by_key(|(range, _)| (range.start, range.end));
    let mut output = source.to_owned();
    let mut limit = output.len();
    for (range, replacement) in patch.edits.into_iter().rev() {
        ensure!(range.end <= limit, "Overlapping YAML changes");
        limit = range.start;
        output.replace_range(range, &replacement);
    }
    Ok(output)
}
