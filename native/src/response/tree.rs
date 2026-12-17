//! Row lists for the JSON and XML preview trees. Only open branches are
//! walked, so a large document costs rows for what is on show, and the
//! viewer draws just the rows in view.
use serde_json::Value;
use std::collections::HashMap;

/// One drawn row. `pointer` is the node's JSON pointer in the tree's value.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub depth: usize,
    pub pointer: String,
    pub name: Option<String>,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// An object or array: open or folded, with its number of entries.
    Branch { open: bool, array: bool, len: usize },
    /// The closing bracket of an open JSON branch.
    Close { array: bool },
    /// A scalar, or an XML attribute or text value.
    Leaf,
}

/// Which branches differ from their default state, by pointer.
pub type Toggles = HashMap<String, bool>;

pub fn child_pointer(parent: &str, key: &str) -> String {
    format!("{parent}/{}", key.replace('~', "~0").replace('/', "~1"))
}

fn is_open(toggles: &Toggles, pointer: &str, default: bool) -> bool {
    toggles.get(pointer).copied().unwrap_or(default)
}

/// Bruno's JSON preview (`react-json-view` with `collapsed={1}`): the root
/// starts open and every nested branch folded.
pub fn json_rows(root: &Value, toggles: &Toggles) -> Vec<Row> {
    fn walk(
        value: &Value,
        depth: usize,
        pointer: String,
        name: Option<String>,
        toggles: &Toggles,
        out: &mut Vec<Row>,
    ) {
        let entries: Vec<(String, &Value)> = match value {
            Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), v)).collect(),
            Value::Array(items) => items
                .iter()
                .enumerate()
                .map(|(i, v)| (i.to_string(), v))
                .collect(),
            _ => {
                out.push(Row {
                    depth,
                    pointer,
                    name,
                    kind: Kind::Leaf,
                });
                return;
            }
        };
        let array = value.is_array();
        let open = is_open(toggles, &pointer, depth == 0);
        out.push(Row {
            depth,
            pointer: pointer.clone(),
            name,
            kind: Kind::Branch {
                open,
                array,
                len: entries.len(),
            },
        });
        if open {
            for (key, child) in entries {
                walk(
                    child,
                    depth + 1,
                    child_pointer(&pointer, &key),
                    Some(key),
                    toggles,
                    out,
                );
            }
            out.push(Row {
                depth,
                pointer,
                name: None,
                kind: Kind::Close { array },
            });
        }
    }
    let mut out = Vec::new();
    walk(root, 0, String::new(), None, toggles, &mut out);
    out
}

/// Bruno's XML preview over the `xmlToObject` model: the root element
/// open, its child elements folded, groups of repeated elements open with
/// each item folded, attributes and text as `name: value` rows.
pub fn xml_rows(root_name: &str, root: &Value, toggles: &Toggles) -> Vec<Row> {
    fn node(
        value: &Value,
        name: String,
        depth: usize,
        pointer: String,
        default: bool,
        toggles: &Toggles,
        out: &mut Vec<Row>,
    ) {
        match value {
            Value::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    node(
                        item,
                        name.clone(),
                        depth,
                        child_pointer(&pointer, &i.to_string()),
                        false,
                        toggles,
                        out,
                    );
                }
            }
            Value::Object(map) if !map.is_empty() => {
                let open = is_open(toggles, &pointer, default);
                out.push(Row {
                    depth,
                    pointer: pointer.clone(),
                    name: Some(name),
                    kind: Kind::Branch {
                        open,
                        array: false,
                        len: map.len(),
                    },
                });
                if !open {
                    return;
                }
                for (key, child) in map {
                    let at = child_pointer(&pointer, key);
                    if key.starts_with('_') {
                        out.push(Row {
                            depth: depth + 1,
                            pointer: at,
                            name: Some(key.clone()),
                            kind: Kind::Leaf,
                        });
                    } else if let Value::Array(items) = child {
                        let open = is_open(toggles, &at, true);
                        out.push(Row {
                            depth: depth + 1,
                            pointer: at.clone(),
                            name: Some(key.clone()),
                            kind: Kind::Branch {
                                open,
                                array: true,
                                len: items.len(),
                            },
                        });
                        if open {
                            for (i, item) in items.iter().enumerate() {
                                node(
                                    item,
                                    i.to_string(),
                                    depth + 2,
                                    child_pointer(&at, &i.to_string()),
                                    false,
                                    toggles,
                                    out,
                                );
                            }
                        }
                    } else {
                        node(child, key.clone(), depth + 1, at, false, toggles, out);
                    }
                }
            }
            _ => out.push(Row {
                depth,
                pointer,
                name: Some(name),
                kind: Kind::Leaf,
            }),
        }
    }
    let mut out = Vec::new();
    node(
        root,
        root_name.to_owned(),
        0,
        String::new(),
        true,
        toggles,
        &mut out,
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn shape(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|r| {
                let name = r.name.clone().unwrap_or_default();
                let kind = match r.kind {
                    Kind::Branch { open, len, .. } => {
                        format!("{}{len}", if open { "-" } else { "+" })
                    }
                    Kind::Close { .. } => "end".into(),
                    Kind::Leaf => "=".into(),
                };
                format!("{}{name}{kind}", "  ".repeat(r.depth))
            })
            .collect()
    }

    #[test]
    fn json_root_open_children_folded_until_toggled() {
        let value = json!({"a": 1, "b/c": {"x": [1, 2]}, "list": [true]});
        assert_eq!(
            shape(&json_rows(&value, &Toggles::new())),
            ["-3", "  a=", "  b/c+1", "  list+1", "end"]
        );
        let mut toggles = Toggles::new();
        toggles.insert("/b~1c".into(), true);
        toggles.insert("/b~1c/x".into(), true);
        assert_eq!(
            shape(&json_rows(&value, &toggles)),
            [
                "-3", "  a=", "  b/c-1", "    x-2", "      0=", "      1=", "    end", "  end",
                "  list+1", "end"
            ]
        );
        assert_eq!(value.pointer("/b~1c/x/1"), Some(&json!(2)));
        toggles.insert(String::new(), false);
        assert_eq!(shape(&json_rows(&value, &toggles)), ["+3"]);
        assert_eq!(shape(&json_rows(&json!(5), &Toggles::new())), ["="]);
    }

    #[test]
    fn xml_root_open_arrays_open_items_folded() {
        let value = json!({"_id": "7", "book": [{"_lang": "en", "_text": "Dune"}, "Emma"], "meta": {"k": "v"}, "note": "n"});
        assert_eq!(
            shape(&xml_rows("catalog", &value, &Toggles::new())),
            [
                "catalog-4",
                "  _id=",
                "  book-2",
                "    0+2",
                "    1=",
                "  meta+1",
                "  note="
            ]
        );
        let mut toggles = Toggles::new();
        toggles.insert("/book/0".into(), true);
        toggles.insert("/book".into(), false);
        assert_eq!(
            shape(&xml_rows("catalog", &value, &toggles)),
            ["catalog-4", "  _id=", "  book+2", "  meta+1", "  note="]
        );
        assert_eq!(
            shape(&xml_rows("r", &json!("text"), &Toggles::new())),
            ["r="]
        );
    }
}
