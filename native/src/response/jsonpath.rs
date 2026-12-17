//! The response filter's JSONPath, the subset of `jsonpath-plus` that
//! Bruno's filter box is used with: `$`, `.name`, `['name']`, `[n]`
//! (a negative index names no array item, as in jsonpath-plus), `[*]`/`.*`, `..` descent, unions `[a,b]`, slices
//! `[start:end:step]` and filters `[?(@.price < 10 && @.tag)]`.
//! Matches come back in document order, as `JSONPath({ path, json })`.
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Name(String),
    Index(i64),
    Wild,
    Union(Vec<Step>),
    Slice(Option<i64>, Option<i64>, i64),
    Filter(Expr),
    Descend(Box<Step>),
}

#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Or(Box<Expr>, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Compare(Box<Expr>, Op, Box<Expr>),
    Current(Vec<Step>),
    Root(Vec<Step>),
    Literal(Value),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

struct Parser<'a> {
    src: &'a [u8],
    text: &'a str,
    at: usize,
}

type Parsed<T> = Result<T, String>;

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.src.get(self.at).copied()
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.text[self.at..].starts_with(s) {
            self.at += s.len();
            true
        } else {
            false
        }
    }
    fn space(&mut self) {
        while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
            self.at += 1;
        }
    }
    fn fail<T>(&self, what: &str) -> Parsed<T> {
        Err(format!("{what} at position {}", self.at))
    }

    fn path(&mut self, inside: bool) -> Parsed<Vec<Step>> {
        let mut steps = Vec::new();
        loop {
            if inside {
                self.space();
            }
            match self.peek() {
                None => return Ok(steps),
                Some(b'.') if self.eat("..") => {
                    let step = match self.peek() {
                        Some(b'[') => self.bracket()?,
                        Some(b'*') => {
                            self.at += 1;
                            Step::Wild
                        }
                        _ => Step::Name(self.name()?),
                    };
                    steps.push(Step::Descend(Box::new(step)));
                }
                Some(b'.') => {
                    self.at += 1;
                    if self.eat("*") {
                        steps.push(Step::Wild);
                    } else {
                        let name = self.name()?;
                        steps.push(Step::Name(name));
                    }
                }
                Some(b'[') => steps.push(self.bracket()?),
                _ if inside => return Ok(steps),
                _ => return self.fail("Unexpected character"),
            }
        }
    }

    fn name(&mut self) -> Parsed<String> {
        let start = self.at;
        while let Some(c) = self.peek() {
            if matches!(
                c,
                b'.' | b'[' | b' ' | b')' | b'=' | b'!' | b'<' | b'>' | b'&' | b'|'
            ) {
                break;
            }
            self.at += 1;
        }
        if self.at == start {
            return self.fail("Expected a property name");
        }
        let name = &self.text[start..self.at];
        if name.starts_with(['~', '^', '@', '$']) {
            return self.fail("Unsupported JSONPath operator");
        }
        Ok(name.to_owned())
    }

    fn quoted(&mut self) -> Parsed<String> {
        let quote = self.peek().unwrap();
        self.at += 1;
        let mut out = String::new();
        let mut chars = self.text[self.at..].char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '\\' => {
                    if let Some((_, next)) = chars.next() {
                        out.push(next);
                    }
                }
                c if c as u32 == quote as u32 => {
                    self.at += i + 1;
                    return Ok(out);
                }
                c => out.push(c),
            }
        }
        self.fail("Unterminated string")
    }

    fn integer(&mut self) -> Parsed<Option<i64>> {
        self.space();
        let start = self.at;
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        let digits = &self.text[start..self.at];
        self.space();
        if digits.is_empty() {
            return Ok(None);
        }
        digits
            .parse()
            .map(Some)
            .map_err(|_| format!("Invalid index {digits}"))
    }

    fn bracket(&mut self) -> Parsed<Step> {
        self.at += 1;
        self.space();
        let step = if self.eat("?(") {
            let expr = self.or()?;
            self.space();
            if !self.eat(")") {
                return self.fail("Expected ')'");
            }
            Step::Filter(expr)
        } else if self.peek() == Some(b'(') {
            return self.fail("Script expressions are not supported");
        } else if self.eat("*") {
            Step::Wild
        } else {
            let mut items = Vec::new();
            loop {
                self.space();
                let item = match self.peek() {
                    Some(b'\'' | b'"') => Step::Name(self.quoted()?),
                    _ => {
                        let start = self.integer()?;
                        if self.eat(":") {
                            let end = self.integer()?;
                            let step = if self.eat(":") { self.integer()? } else { None };
                            Step::Slice(start, end, step.unwrap_or(1))
                        } else if let Some(n) = start {
                            Step::Index(n)
                        } else {
                            // `[name]`: jsonpath-plus reads a bare word as a property.
                            let begin = self.at;
                            while self.peek().is_some_and(|c| !matches!(c, b']' | b',')) {
                                self.at += 1;
                            }
                            let name = self.text[begin..self.at].trim();
                            if name.is_empty() {
                                return self.fail("Empty brackets");
                            }
                            Step::Name(name.to_owned())
                        }
                    }
                };
                items.push(item);
                self.space();
                if !self.eat(",") {
                    break;
                }
            }
            if items.len() == 1 {
                items.pop().unwrap()
            } else {
                Step::Union(items)
            }
        };
        self.space();
        if !self.eat("]") {
            return self.fail("Expected ']'");
        }
        Ok(step)
    }

    fn or(&mut self) -> Parsed<Expr> {
        let mut left = self.and()?;
        loop {
            self.space();
            if !self.eat("||") {
                return Ok(left);
            }
            left = Expr::Or(Box::new(left), Box::new(self.and()?));
        }
    }

    fn and(&mut self) -> Parsed<Expr> {
        let mut left = self.compare()?;
        loop {
            self.space();
            if !self.eat("&&") {
                return Ok(left);
            }
            left = Expr::And(Box::new(left), Box::new(self.compare()?));
        }
    }

    fn compare(&mut self) -> Parsed<Expr> {
        let left = self.operand()?;
        self.space();
        let op = [
            ("===", Op::Eq),
            ("!==", Op::Ne),
            ("==", Op::Eq),
            ("!=", Op::Ne),
            ("<=", Op::Le),
            (">=", Op::Ge),
            ("<", Op::Lt),
            (">", Op::Gt),
        ]
        .into_iter()
        .find(|(s, _)| self.eat(s));
        match op {
            Some((_, op)) => Ok(Expr::Compare(Box::new(left), op, Box::new(self.operand()?))),
            None => Ok(left),
        }
    }

    fn operand(&mut self) -> Parsed<Expr> {
        self.space();
        match self.peek() {
            Some(b'!') => {
                self.at += 1;
                Ok(Expr::Not(Box::new(self.operand()?)))
            }
            Some(b'(') => {
                self.at += 1;
                let inner = self.or()?;
                self.space();
                if !self.eat(")") {
                    return self.fail("Expected ')'");
                }
                Ok(inner)
            }
            Some(b'@') => {
                self.at += 1;
                Ok(Expr::Current(self.path(true)?))
            }
            Some(b'$') => {
                self.at += 1;
                Ok(Expr::Root(self.path(true)?))
            }
            Some(b'\'' | b'"') => Ok(Expr::Literal(Value::String(self.quoted()?))),
            _ => {
                let start = self.at;
                while self
                    .peek()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'+'))
                {
                    self.at += 1;
                }
                let word = &self.text[start..self.at];
                match word {
                    "true" => Ok(Expr::Literal(Value::Bool(true))),
                    "false" => Ok(Expr::Literal(Value::Bool(false))),
                    "null" => Ok(Expr::Literal(Value::Null)),
                    _ => match word.parse::<f64>() {
                        Ok(n) if !word.is_empty() => Ok(Expr::Literal(
                            serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number),
                        )),
                        _ => self.fail("Unsupported filter expression"),
                    },
                }
            }
        }
    }
}

fn parse(path: &str) -> Parsed<Vec<Step>> {
    let path = path.trim();
    if path.is_empty() {
        return Err("Empty path".into());
    }
    let mut parser = Parser {
        src: path.as_bytes(),
        text: path,
        at: 0,
    };
    if !parser.eat("$") && !path.starts_with(['.', '[']) {
        // jsonpath-plus accepts a relative path such as `store.book`.
        let name = parser.name()?;
        let mut steps = vec![Step::Name(name)];
        steps.extend(parser.path(false)?);
        return Ok(steps);
    }
    parser.path(false)
}

/// An array index: jsonpath-plus reads `[n]` as the property "n", so a
/// negative index names nothing (`[-1:]` is its form for the last item).
fn index(len: usize, i: i64) -> Option<usize> {
    usize::try_from(i).ok().filter(|i| *i < len)
}

fn children(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(items) => items.iter().collect(),
        Value::Object(map) => js_entries(map).into_iter().map(|(_, v)| v).collect(),
        _ => Vec::new(),
    }
}

/// An object's entries in JavaScript's own-property order, the order
/// `JSON.parse` leaves them in: array-index keys ascending, then the rest
/// in insertion order.
fn js_entries(map: &serde_json::Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut indexed: Vec<(u32, &String, &Value)> = Vec::new();
    let mut named: Vec<(&String, &Value)> = Vec::with_capacity(map.len());
    for (key, item) in map {
        match array_index(key) {
            Some(i) => indexed.push((i, key, item)),
            None => named.push((key, item)),
        }
    }
    if indexed.is_empty() {
        return named;
    }
    indexed.sort_by_key(|(i, _, _)| *i);
    indexed
        .into_iter()
        .map(|(_, k, v)| (k, v))
        .chain(named)
        .collect()
}

fn select<'v>(value: &'v Value, step: &Step, root: &Value, out: &mut Vec<&'v Value>) {
    match step {
        Step::Name(name) => match value {
            Value::Object(map) => out.extend(map.get(name)),
            Value::Array(items) => {
                if let Ok(i) = name.parse::<usize>() {
                    out.extend(items.get(i));
                }
            }
            _ => {}
        },
        Step::Index(i) => match value {
            Value::Array(items) => out.extend(index(items.len(), *i).map(|i| &items[i])),
            Value::Object(map) => out.extend(map.get(&i.to_string())),
            _ => {}
        },
        Step::Wild => out.extend(children(value)),
        Step::Union(items) => {
            for item in items {
                select(value, item, root, out);
            }
        }
        Step::Slice(start, end, step) => {
            // jsonpath-plus walks slices forwards only; a zero step means 1
            // and a zero end means the length (`parseInt(end) || len`).
            if let Value::Array(items) = value {
                let len = items.len() as i64;
                let clamp = |i: i64| {
                    if i < 0 {
                        len.saturating_add(i).max(0)
                    } else {
                        i.min(len)
                    }
                };
                let step = if *step == 0 { 1 } else { *step };
                if step < 0 {
                    return;
                }
                let mut i = clamp(start.unwrap_or(0));
                let end = clamp(end.filter(|e| *e != 0).unwrap_or(len));
                while i < end {
                    out.push(&items[i as usize]);
                    let Some(next) = i.checked_add(step) else {
                        break;
                    };
                    i = next;
                }
            }
        }
        Step::Filter(expr) => {
            for child in children(value) {
                if truthy(&eval(expr, child, root)) {
                    out.push(child);
                }
            }
        }
        Step::Descend(inner) => {
            select(value, inner, root, out);
            for child in children(value) {
                select(child, step, root, out);
            }
        }
    }
}

fn walk<'v>(value: &'v Value, steps: &[Step], root: &Value) -> Vec<&'v Value> {
    let mut current = vec![value];
    for step in steps {
        let mut next = Vec::new();
        for value in current {
            select(value, step, root, &mut next);
        }
        current = next;
    }
    current
}

/// A filter's value: `None` is JavaScript's `undefined`.
fn eval(expr: &Expr, current: &Value, root: &Value) -> Option<Value> {
    let path_value = |base: &Value, steps: &[Step]| -> Option<Value> {
        // `.length` reads a JS array's or string's length.
        if let Some((Step::Name(last), owner)) = steps.split_last() {
            if last == "length" {
                match walk(base, owner, root).first() {
                    Some(Value::Array(items)) => return Some(Value::from(items.len())),
                    Some(Value::String(s)) => return Some(Value::from(s.encode_utf16().count())),
                    _ => {}
                }
            }
        }
        walk(base, steps, root).first().map(|v| (*v).clone())
    };
    match expr {
        Expr::Literal(v) => Some(v.clone()),
        Expr::Current(steps) => path_value(current, steps),
        Expr::Root(steps) => path_value(root, steps),
        Expr::Not(inner) => Some(Value::Bool(!truthy(&eval(inner, current, root)))),
        Expr::And(a, b) => {
            let left = eval(a, current, root);
            if truthy(&left) {
                eval(b, current, root)
            } else {
                left
            }
        }
        Expr::Or(a, b) => {
            let left = eval(a, current, root);
            if truthy(&left) {
                left
            } else {
                eval(b, current, root)
            }
        }
        Expr::Compare(a, op, b) => {
            let (a, b) = (eval(a, current, root), eval(b, current, root));
            Some(Value::Bool(compare(a.as_ref(), *op, b.as_ref())))
        }
    }
}

fn truthy(value: &Option<Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0. && !n.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

fn compare(a: Option<&Value>, op: Op, b: Option<&Value>) -> bool {
    use std::cmp::Ordering;
    let order = match (a, b) {
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.as_f64().partial_cmp(&y.as_f64()),
        (Some(Value::String(x)), Some(Value::String(y))) => Some(x.cmp(y)),
        (Some(Value::Bool(x)), Some(Value::Bool(y))) => Some(x.cmp(y)),
        _ => None,
    };
    match op {
        Op::Eq => match order {
            Some(o) => o == Ordering::Equal,
            None => a == b,
        },
        Op::Ne => match order {
            Some(o) => o != Ordering::Equal,
            None => a != b,
        },
        Op::Lt => order == Some(Ordering::Less),
        Op::Le => matches!(order, Some(Ordering::Less | Ordering::Equal)),
        Op::Gt => order == Some(Ordering::Greater),
        Op::Ge => matches!(order, Some(Ordering::Greater | Ordering::Equal)),
    }
}

#[cfg(test)]
/// Every match of `path` in `value`, or the reason the path is unusable.
pub fn query(value: &Value, path: &str) -> Result<Vec<Value>, String> {
    let steps = parse(path)?;
    Ok(walk(value, &steps, value).into_iter().cloned().collect())
}

#[cfg(test)]
/// The filtered response text, as `formatResponse` with a filter: the
/// matches as an indented JSON array, or the whole document indented when
/// the path cannot be applied. `None` when the body is not JSON.
pub fn filtered(raw: &[u8], filter: &str) -> Option<String> {
    let value: Value = serde_json::from_slice(raw).ok()?;
    Some(filtered_value(&value, filter))
}

/// `filtered` over a document already parsed.
pub fn filtered_value(value: &Value, filter: &str) -> String {
    let mut out = String::new();
    match parse(filter) {
        Ok(steps) => {
            let matches = walk(value, &steps, value);
            stringify_items(&mut out, matches.into_iter(), 0);
        }
        Err(_) => stringify(&mut out, value, 0),
    }
    out
}

/// `JSON.stringify(value, null, 2)` of the value JSON.parse would build:
/// numbers as JavaScript prints them and integer-like keys first.
pub fn stringify(out: &mut String, value: &Value, depth: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&js_number(n)),
        Value::String(s) => out.push_str(&serde_json::to_string(s).unwrap_or_default()),
        Value::Array(items) => stringify_items(out, items.iter(), depth),
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (i, (key, item)) in js_entries(map).into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, depth + 1);
                out.push_str(&serde_json::to_string(key).unwrap_or_default());
                out.push_str(": ");
                stringify(out, item, depth + 1);
            }
            newline(out, depth);
            out.push('}');
        }
    }
}

fn stringify_items<'v>(
    out: &mut String,
    items: impl ExactSizeIterator<Item = &'v Value>,
    depth: usize,
) {
    if items.len() == 0 {
        out.push_str("[]");
        return;
    }
    out.push('[');
    for (i, item) in items.enumerate() {
        if i > 0 {
            out.push(',');
        }
        newline(out, depth + 1);
        stringify(out, item, depth + 1);
    }
    newline(out, depth);
    out.push(']');
}

fn newline(out: &mut String, depth: usize) {
    out.push('\n');
    out.extend(std::iter::repeat_n("  ", depth));
}

/// A key JavaScript orders as an array index: a canonical decimal below
/// 2^32 - 1.
fn array_index(key: &str) -> Option<u32> {
    if key.is_empty() || (key.len() > 1 && key.starts_with('0')) {
        return None;
    }
    if !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    key.parse::<u32>().ok().filter(|i| *i != u32::MAX)
}

/// `Number.prototype.toString()` of a parsed JSON number. Integers that
/// fit 64 bits keep their digits.
fn js_number(n: &serde_json::Number) -> String {
    if n.is_i64() || n.is_u64() {
        return n.to_string();
    }
    let Some(x) = n.as_f64() else {
        return n.to_string();
    };
    if x == 0. {
        return "0".into();
    }
    // Shortest round-trip digits and exponent, as JS's algorithm uses.
    let exp = format!("{:e}", x.abs());
    let (mantissa, e) = exp.split_once('e').unwrap_or((&exp, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let e: i64 = e.parse().unwrap_or(0);
    let k = digits.len() as i64;
    let n = e + 1;
    let mut out = String::new();
    if x < 0. {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(&digits);
        out.extend(std::iter::repeat_n('0', (n - k) as usize));
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-n) as usize));
        out.push_str(&digits);
    } else {
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if n - 1 < 0 { '-' } else { '+' });
        out.push_str(&(n - 1).abs().to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn store() -> Value {
        json!({"store": {
            "book": [
                {"category": "reference", "author": "Nigel Rees", "title": "Sayings", "price": 8.95},
                {"category": "fiction", "author": "Evelyn Waugh", "title": "Sword", "price": 12.99},
                {"category": "fiction", "author": "Herman Melville", "title": "Moby Dick", "isbn": "0-553", "price": 8.99},
                {"category": "fiction", "author": "J. R. R. Tolkien", "title": "Rings", "isbn": "0-395", "price": 22.99}
            ],
            "bicycle": {"color": "red", "price": 19.95}
        }})
    }

    fn q(path: &str) -> Value {
        Value::Array(query(&store(), path).unwrap())
    }

    #[test]
    fn selectors() {
        assert_eq!(q("$.store.book[0].author"), json!(["Nigel Rees"]));
        assert_eq!(q("store.bicycle.color"), json!(["red"]));
        assert_eq!(q("$['store']['bicycle']['color']"), json!(["red"]));
        assert_eq!(q("$.store.book[-1].title"), json!([]));
        assert_eq!(
            q("$.store.book[0,2].title"),
            json!(["Sayings", "Moby Dick"])
        );
        assert_eq!(q("$.store.book[1:3].title"), json!(["Sword", "Moby Dick"]));
        assert_eq!(q("$.store.book[:2].price"), json!([8.95, 12.99]));
        assert_eq!(q("$.store.book[-2:].price"), json!([8.99, 22.99]));
        assert_eq!(q("$.store.book[::2].price"), json!([8.95, 8.99]));
        assert_eq!(q("$.store.book[::-1].price"), json!([]));
        assert_eq!(q("$.store.bicycle.*"), json!(["red", 19.95]));
        assert_eq!(q("$.store.book[*].author").as_array().unwrap().len(), 4);
        assert_eq!(q("$.missing"), json!([]));
        assert_eq!(q("$"), json!([store()]));
    }

    #[test]
    fn descent_is_document_order() {
        assert_eq!(
            q("$..author"),
            json!([
                "Nigel Rees",
                "Evelyn Waugh",
                "Herman Melville",
                "J. R. R. Tolkien"
            ])
        );
        assert_eq!(
            q("$.store..price"),
            json!([8.95, 12.99, 8.99, 22.99, 19.95])
        );
        assert_eq!(q("$..book[2].title"), json!(["Moby Dick"]));
        assert_eq!(q("$..*").as_array().unwrap().len(), 27);
    }

    #[test]
    fn filters() {
        assert_eq!(
            q("$..book[?(@.price < 10)].title"),
            json!(["Sayings", "Moby Dick"])
        );
        assert_eq!(q("$..book[?(@.isbn)].title"), json!(["Moby Dick", "Rings"]));
        assert_eq!(q("$..book[?(!@.isbn)].title"), json!(["Sayings", "Sword"]));
        assert_eq!(
            q("$..book[?(@.category == 'fiction' && @.price > 20)].title"),
            json!(["Rings"])
        );
        assert_eq!(
            q("$..book[?(@.price > 20 || @.author === \"Nigel Rees\")].title"),
            json!(["Sayings", "Rings"])
        );
        assert_eq!(
            q("$..book[?(@.price > $.store.bicycle.price)].title"),
            json!(["Rings"])
        );
        assert_eq!(q("$.store[?(@.color)].price"), json!([19.95]));
        assert_eq!(
            q("$.store[?(@.book.length > 3)]").as_array().unwrap().len(),
            0
        );
        assert_eq!(q("$[?(@.book.length > 3)]").as_array().unwrap().len(), 1);
    }

    #[test]
    fn unusable_paths_show_the_whole_document() {
        assert!(query(&store(), "$.store[").is_err());
        assert!(query(&store(), "$..[(@.length-1)]").is_err());
        let raw = br#"{"a":[1,2]}"#;
        assert_eq!(filtered(raw, "$.a[1]").unwrap(), "[\n  2\n]");
        assert_eq!(
            filtered(raw, "$.a[").unwrap(),
            "{\n  \"a\": [\n    1,\n    2\n  ]\n}"
        );
        assert!(filtered(b"not json", "$.a").is_none());
    }

    #[test]
    fn numbers_print_like_javascript() {
        let n = |x: f64| js_number(&serde_json::Number::from_f64(x).unwrap());
        assert_eq!(n(10.0), "10");
        assert_eq!(n(2.5), "2.5");
        assert_eq!(n(-0.5), "-0.5");
        assert_eq!(n(1e21), "1e+21");
        assert_eq!(n(1.5e21), "1.5e+21");
        assert_eq!(n(1e20), "100000000000000000000");
        assert_eq!(n(1e-6), "0.000001");
        assert_eq!(n(1.5e-7), "1.5e-7");
        assert_eq!(n(123.456), "123.456");
        assert_eq!(array_index("01"), None);
        assert_eq!(array_index("4294967295"), None);
        assert_eq!(array_index("4294967294"), Some(4294967294));
    }
}
