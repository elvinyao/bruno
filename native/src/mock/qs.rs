//! B17: Express's query parser, `qs.parse(text, { allowPrototypes: true })`
//! (qs 6.15 defaults: 1000 parameters, depth 5, arrays up to 20 items,
//! `combine` for repeated keys, holes compacted). Arrays and objects
//! keep JavaScript's shapes: an index under 20 places an item, a list
//! that grows past 20 turns into an object keyed by index, and object
//! keys come out in JavaScript's order (array indices first).
use serde_json::{Map, Value};

const ARRAY_LIMIT: usize = 20;
const DEPTH: usize = 5;
const PARAMETER_LIMIT: usize = 1000;

#[derive(Clone, Debug)]
enum V {
    Str(String),
    /// An array; `None` is a hole.
    Arr(Vec<Option<V>>),
    Obj(Obj),
}

/// A plain object: keys in insertion order; `overflow` marks one made
/// from an array over the limit, with its highest index.
#[derive(Clone, Debug, Default)]
struct Obj {
    entries: Vec<(String, V)>,
    overflow: Option<u64>,
}

/// An array index key as JavaScript orders them ("0", "12", not "01").
fn array_index(key: &str) -> Option<u64> {
    let ok = !key.is_empty()
        && key.bytes().all(|b| b.is_ascii_digit())
        && (key == "0" || !key.starts_with('0'));
    ok.then(|| key.parse::<u64>().ok())
        .flatten()
        .filter(|n| *n < u64::from(u32::MAX))
}

/// `String(parseInt(key)) === key && >= 0`, within exact integers.
fn canonical_int(key: &str) -> Option<u64> {
    let ok = !key.is_empty()
        && key.bytes().all(|b| b.is_ascii_digit())
        && (key == "0" || !key.starts_with('0'));
    ok.then(|| key.parse::<u64>().ok())
        .flatten()
        .filter(|n| *n <= 1 << 53)
}

impl Obj {
    fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        self.entries
            .iter_mut()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }
    fn has(&self, key: &str) -> bool {
        self.entries.iter().any(|(k, _)| k == key)
    }
    fn set(&mut self, key: String, value: V) {
        match self.get_mut(&key) {
            Some(slot) => *slot = value,
            None => self.entries.push((key, value)),
        }
    }
    /// `Object.keys` order: array indices ascending, then the rest as
    /// inserted.
    fn ordered(self) -> Vec<(String, V)> {
        let (mut indexed, rest): (Vec<_>, Vec<_>) = self
            .entries
            .into_iter()
            .partition(|(k, _)| array_index(k).is_some());
        indexed.sort_by_key(|(k, _)| array_index(k));
        indexed.extend(rest);
        indexed
    }
    fn keys(&self) -> Vec<String> {
        self.clone().ordered().into_iter().map(|(k, _)| k).collect()
    }
}

fn is_object(v: &V) -> bool {
    matches!(v, V::Arr(_) | V::Obj(_))
}

fn overflow_of(v: &V) -> Option<u64> {
    match v {
        V::Obj(o) => o.overflow,
        _ => None,
    }
}

/// `arrayToObject`: the items by index, holes left out.
fn array_to_object(items: Vec<Option<V>>) -> Obj {
    Obj {
        entries: items
            .into_iter()
            .enumerate()
            .filter_map(|(i, v)| v.map(|v| (i.to_string(), v)))
            .collect(),
        overflow: None,
    }
}

fn overflowed(items: Vec<Option<V>>, max: u64) -> V {
    let mut obj = array_to_object(items);
    obj.overflow = Some(max);
    V::Obj(obj)
}

/// `[].concat(a, b)`'s items.
fn concat(a: V, b: V) -> Vec<Option<V>> {
    let mut out = match a {
        V::Arr(items) => items,
        other => vec![Some(other)],
    };
    match b {
        V::Arr(items) => out.extend(items),
        other => out.push(Some(other)),
    }
    out
}

/// `utils.combine`.
fn combine(a: V, b: V) -> V {
    if let V::Obj(mut obj) = a {
        if let Some(max) = obj.overflow {
            obj.set((max + 1).to_string(), b);
            obj.overflow = Some(max + 1);
            return V::Obj(obj);
        }
        return combine_items(concat(V::Obj(obj), b));
    }
    combine_items(concat(a, b))
}

fn combine_items(items: Vec<Option<V>>) -> V {
    if items.len() > ARRAY_LIMIT {
        let max = items.len() as u64 - 1;
        return overflowed(items, max);
    }
    V::Arr(items)
}

/// `!source`: nothing, or an empty string.
fn falsy(v: &Option<V>) -> bool {
    match v {
        None => true,
        Some(V::Str(s)) => s.is_empty(),
        Some(_) => false,
    }
}

fn take(slot: &mut V) -> V {
    std::mem::replace(slot, V::Str(String::new()))
}

/// `utils.merge` (strictMerge on, prototypes allowed).
fn merge(target: V, source: Option<V>) -> V {
    if falsy(&source) {
        return target;
    }
    let Some(source) = source else {
        return target;
    };
    if let V::Str(_) = source {
        return match target {
            V::Arr(mut items) => {
                let next = items.len();
                if next >= ARRAY_LIMIT {
                    items.push(Some(source));
                    overflowed(items, next as u64)
                } else {
                    items.push(Some(source));
                    V::Arr(items)
                }
            }
            V::Obj(mut obj) => match obj.overflow {
                Some(max) => {
                    obj.set((max + 1).to_string(), source);
                    obj.overflow = Some(max + 1);
                    V::Obj(obj)
                }
                None => V::Arr(vec![Some(V::Obj(obj)), Some(source)]),
            },
            other => V::Arr(vec![Some(other), Some(source)]),
        };
    }
    if !is_object(&target) {
        if let V::Obj(src) = &source {
            if let Some(max) = src.overflow {
                let mut result = Obj {
                    entries: vec![("0".into(), target)],
                    overflow: Some(max + 1),
                };
                for (k, v) in src.clone().ordered() {
                    let shifted = k.parse::<u64>().map_or(k.clone(), |n| (n + 1).to_string());
                    result.set(shifted, v);
                }
                return V::Obj(result);
            }
        }
        let combined = concat(target, source);
        if combined.len() > ARRAY_LIMIT {
            let max = combined.len() as u64 - 1;
            return overflowed(combined, max);
        }
        return V::Arr(combined);
    }
    match (target, source) {
        (V::Arr(mut items), V::Arr(src)) => {
            for (i, item) in src.into_iter().enumerate() {
                let Some(item) = item else { continue };
                match items.get_mut(i) {
                    Some(slot @ Some(_)) => {
                        let current = slot.take().unwrap_or(V::Str(String::new()));
                        if is_object(&current) && is_object(&item) {
                            *slot = Some(merge(current, Some(item)));
                        } else {
                            *slot = Some(current);
                            items.push(Some(item));
                        }
                    }
                    Some(slot) => *slot = Some(item),
                    None => {
                        items.resize_with(i, || None);
                        items.push(Some(item));
                    }
                }
            }
            if items.len() > ARRAY_LIMIT {
                let max = items.len() as u64 - 1;
                return overflowed(items, max);
            }
            V::Arr(items)
        }
        (target, source) => {
            let mut acc = match target {
                V::Arr(items) => array_to_object(items),
                V::Obj(obj) => obj,
                V::Str(_) => Obj::default(),
            };
            let source_overflow = overflow_of(&source);
            let entries = match source {
                V::Obj(obj) => obj.ordered(),
                V::Arr(items) => array_to_object(items).ordered(),
                V::Str(_) => Vec::new(),
            };
            for (key, value) in entries {
                if acc.has(&key) {
                    let current = acc.get_mut(&key).map(take);
                    let merged = merge(current.unwrap_or(V::Str(String::new())), Some(value));
                    acc.set(key.clone(), merged);
                } else {
                    acc.set(key.clone(), value);
                }
                if let (Some(max), None) = (source_overflow, acc.overflow) {
                    acc.overflow = Some(max);
                }
                if let (Some(max), Some(n)) = (acc.overflow, canonical_int(&key)) {
                    if n > max {
                        acc.overflow = Some(n);
                    }
                }
            }
            V::Obj(acc)
        }
    }
}

/// `splitKeyIntoSegments` (no dots, depth 5).
fn segments(key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let first = key.find('[');
    let parent = first.map_or(key, |i| &key[..i]);
    if !parent.is_empty() {
        out.push(parent.to_owned());
    }
    let bytes = key.as_bytes();
    let mut open = first;
    let mut collected = 0;
    while let Some(start) = open {
        if collected >= DEPTH {
            break;
        }
        let mut level = 1;
        let mut close = None;
        for (i, &b) in bytes.iter().enumerate().skip(start + 1) {
            if b == b'[' {
                level += 1;
            } else if b == b']' {
                level -= 1;
                if level == 0 {
                    close = Some(i);
                    break;
                }
            }
        }
        let Some(close) = close else {
            out.push(format!("[{}]", &key[start..]));
            return out;
        };
        out.push(key[start..=close].to_owned());
        collected += 1;
        open = key[close + 1..].find('[').map(|i| i + close + 1);
    }
    if let Some(start) = open {
        out.push(format!("[{}]", &key[start..]));
    }
    out
}

/// `parseObject` with parsed values.
fn parse_object(chain: &[String], value: V) -> V {
    let mut leaf = value;
    for root in chain.iter().rev() {
        leaf = if root == "[]" {
            if overflow_of(&leaf).is_some() {
                leaf
            } else {
                combine_items(concat(V::Arr(Vec::new()), leaf))
            }
        } else {
            let clean = if root.starts_with('[') && root.ends_with(']') && root.len() >= 2 {
                &root[1..root.len() - 1]
            } else {
                root.as_str()
            };
            let index = (clean != root.as_str())
                .then(|| canonical_int(clean))
                .flatten();
            match index {
                Some(i) if (i as usize) < ARRAY_LIMIT => {
                    let mut items: Vec<Option<V>> = (0..i).map(|_| None).collect();
                    items.push(Some(leaf));
                    V::Arr(items)
                }
                Some(i) => V::Obj(Obj {
                    entries: vec![(clean.to_owned(), leaf)],
                    overflow: Some(i),
                }),
                None if clean == "__proto__" => V::Obj(Obj::default()),
                None => V::Obj(Obj {
                    entries: vec![(clean.to_owned(), leaf)],
                    overflow: None,
                }),
            }
        };
    }
    leaf
}

/// `utils.decode`: `+` is a space; undecodable text is kept.
pub fn decode(text: &str) -> String {
    let spaced = text.replace('+', " ");
    super::routes::decode_uri_component(&spaced).unwrap_or(spaced)
}

fn replace_brackets(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let code = &bytes[i + 1..i + 3];
            if code.eq_ignore_ascii_case(b"5B") {
                out.push('[');
                i += 3;
                continue;
            }
            if code.eq_ignore_ascii_case(b"5D") {
                out.push(']');
                i += 3;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8().max(1);
    }
    out
}

/// `parseValues`: the decoded keys with their values, repeated keys
/// combined.
fn parse_values(text: &str) -> Obj {
    let clean = replace_brackets(text);
    let mut obj = Obj::default();
    for part in clean.split('&').take(PARAMETER_LIMIT) {
        let pos = match part.find("]=") {
            Some(i) => Some(i + 1),
            None => part.find('='),
        };
        let (key, value) = match pos {
            None => (decode(part), V::Str(String::new())),
            Some(pos) => (decode(&part[..pos]), V::Str(decode(&part[pos + 1..]))),
        };
        if obj.has(&key) {
            let current = obj.get_mut(&key).map(take).unwrap_or(V::Str(String::new()));
            obj.set(key, combine(current, value));
        } else {
            obj.set(key, value);
        }
    }
    obj
}

fn compact(v: V) -> Value {
    match v {
        V::Str(s) => Value::String(s),
        V::Arr(items) => Value::Array(items.into_iter().flatten().map(compact).collect()),
        V::Obj(obj) => {
            let mut map = Map::new();
            for (k, v) in obj.ordered() {
                map.insert(k, compact(v));
            }
            Value::Object(map)
        }
    }
}

/// `qs.parse(query, { allowPrototypes: true })`.
pub fn parse(query: &str) -> Map<String, Value> {
    if query.is_empty() {
        return Map::new();
    }
    let values = parse_values(query);
    let mut out = V::Obj(Obj::default());
    for key in values.keys() {
        if key.is_empty() {
            continue;
        }
        let value = values
            .entries
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
            .unwrap_or(V::Str(String::new()));
        let built = parse_object(&segments(&key), value);
        out = merge(out, Some(built));
    }
    match compact(out) {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}
