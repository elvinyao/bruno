//! Whether Bruno itself loads a request file, or lists it with
//! `item.error` (B23 invalid files). A .bru file is matched against
//! bruno-lang's own grammar (`v2/src/bruToJson.js`, an Ohm PEG): a file
//! the grammar accepts loads, whatever its blocks hold. A .yml file goes
//! through `parseItem`'s checks: it must parse as YAML and name a known
//! item type. The files are read as Node's `readFileSync(path, 'utf8')`
//! reads them: bytes that are not UTF-8 become U+FFFD, and a .bru file
//! keeps its byte-order mark (which the grammar does not accept).

/// Why Bruno would not load `text` as a request of a collection in
/// `yml` format (`true`) or .bru format (`false`); `None` when it loads.
pub fn rejects(text: &str, yml: bool) -> Option<String> {
    if yml {
        yml_rejects(text)
    } else {
        Bru::new(text).file().err()
    }
}

/// parseItem: `YAML.parse`, then the item's type (`info.type`, or a
/// script file's root `type`) must be one it reads.
fn yml_rejects(text: &str) -> Option<String> {
    use serde_yaml_ng::Value;
    // The `yaml` package drops a byte-order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let value: Value = match serde_yaml_ng::from_str(text) {
        Ok(value) => value,
        Err(error) => return Some(error.to_string()),
    };
    let field = |value: &Value, key: &str| value.as_mapping().and_then(|m| m.get(key)).cloned();
    let truthy = |v: &Value| match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0. && !f.is_nan()),
        _ => true,
    };
    let object = |v: &Value| v.is_mapping() || v.is_sequence();
    // getItemType: `'info' in item` throws on anything but an object.
    if !object(&value) {
        return Some("Invalid item: missing type".into());
    }
    let info = field(&value, "info").filter(truthy);
    let kind = match &info {
        // `'type' in info` throws on a string or a number.
        Some(info) if !object(info) => {
            return Some("Cannot use 'in' operator to search for 'type'".into())
        }
        Some(info) if field(info, "type").is_some() => field(info, "type"),
        _ => field(&value, "type"),
    };
    let Some(kind) = kind.filter(truthy) else {
        return Some("Invalid item: missing type".into());
    };
    let name = match &kind {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => "[object Object]".into(),
    };
    // ensureAuthV3Rc1BackwardsCompatibility writes `<type>.auth` when only
    // `runtime.auth` has one (by `info.type`): it throws when that block is
    // not an object.
    let declared = info
        .as_ref()
        .and_then(|i| field(i, "type"))
        .and_then(|t| t.as_str().map(str::to_owned));
    if let Some(block @ ("http" | "graphql" | "grpc" | "websocket")) = declared.as_deref() {
        let runtime_auth = field(&value, "runtime")
            .and_then(|r| field(&r, "auth"))
            .is_some_and(|a| truthy(&a));
        let own = field(&value, block);
        let own_auth = own
            .as_ref()
            .and_then(|b| field(b, "auth"))
            .is_some_and(|a| truthy(&a));
        if runtime_auth && !own_auth && !own.as_ref().is_some_and(object) {
            return Some("Cannot set properties of undefined (setting 'auth')".into());
        }
    }
    match name.as_str() {
        "http" | "graphql" | "grpc" | "websocket" | "script" | "app" => None,
        "folder" => Some("Folder items should be handled separately using parseFolder".into()),
        other => Some(format!("Unsupported item type: {other}")),
    }
}

/// A recognizer of bruno-lang's `Bru` grammar. Each rule is a function
/// from a position to the position after its match, with PEG semantics
/// (ordered choice, greedy repetition, no backtracking into either).
struct Bru {
    s: Vec<char>,
    /// The furthest position a terminal failed at, for the message.
    far: std::cell::Cell<usize>,
}

type P = Option<usize>;

/// The top-level blocks, as the grammar lists them (`http` before
/// `headers`, `auth:oauth2` before its additional parameters).
const DICTIONARY_BLOCKS: &[&str] = &[
    "meta",
    "get",
    "post",
    "put",
    "delete",
    "patch",
    "options",
    "head",
    "connect",
    "trace",
    "http",
    "grpc",
    "ws",
    "query",
    "params:path",
    "params:query",
    "headers",
    "metadata",
    "auth:awsv4",
    "auth:basic",
    "auth:bearer",
    "auth:digest",
    "auth:ntlm",
    "auth:oauth1",
    "auth:oauth2",
    "auth:wsse",
    "auth:apikey",
    "auth:akamai-edgegrid",
    "auth:oauth2:additional_params:auth_req:headers",
    "auth:oauth2:additional_params:auth_req:queryparams",
    "auth:oauth2:additional_params:access_token_req:headers",
    "auth:oauth2:additional_params:access_token_req:queryparams",
    "auth:oauth2:additional_params:access_token_req:body",
    "auth:oauth2:additional_params:refresh_token_req:headers",
    "auth:oauth2:additional_params:refresh_token_req:queryparams",
    "auth:oauth2:additional_params:refresh_token_req:body",
];

/// Text blocks: `name st* "{" nl* textblock tagend`.
const TEXT_BLOCKS: &[&str] = &[
    "body:json",
    "body:text",
    "body:xml",
    "body:sparql",
    "body:graphql",
    "body:graphql:vars",
    "body",
    "script:pre-request",
    "script:post-response",
    "script:grpc:before-call-start",
    "script:grpc:before-message-send",
    "script:grpc:after-message-receive",
    "script:grpc:after-call-end",
    "tests",
    "docs",
];

/// Dictionary blocks after the bodies and the rest, in grammar order.
const LATE_DICTIONARY_BLOCKS: &[&str] = &[
    "body:grpc",
    "body:ws",
    "body:form-urlencoded",
    "body:multipart-form",
    "body:file",
    "vars:pre-request",
    "vars:post-response",
    "app",
    "settings",
];

impl Bru {
    fn new(text: &str) -> Self {
        Self {
            s: text.chars().collect(),
            far: std::cell::Cell::new(0),
        }
    }

    fn fail(&self, at: usize) -> P {
        if at > self.far.get() {
            self.far.set(at);
        }
        None
    }

    fn lit(&self, at: usize, text: &str) -> P {
        let mut i = at;
        for c in text.chars() {
            if self.s.get(i) != Some(&c) {
                return self.fail(i);
            }
            i += 1;
        }
        Some(i)
    }

    fn any(&self, at: usize) -> P {
        if at < self.s.len() {
            Some(at + 1)
        } else {
            self.fail(at)
        }
    }

    fn star(&self, mut at: usize, f: impl Fn(usize) -> P) -> usize {
        while let Some(next) = f(at) {
            if next == at {
                break;
            }
            at = next;
        }
        at
    }

    fn plus(&self, at: usize, f: impl Fn(usize) -> P) -> P {
        let first = f(at)?;
        Some(self.star(first, f))
    }

    fn opt(at: usize, p: P) -> usize {
        p.unwrap_or(at)
    }

    fn not(&self, at: usize, p: P) -> P {
        match p {
            Some(_) => self.fail(at),
            None => Some(at),
        }
    }

    // nl = "\r"? "\n"
    fn nl(&self, at: usize) -> P {
        let at = Self::opt(at, self.lit(at, "\r"));
        self.lit(at, "\n")
    }
    // st = " " | "\t"
    fn st(&self, at: usize) -> P {
        self.lit(at, " ").or_else(|| self.lit(at, "\t"))
    }
    fn sts(&self, at: usize) -> usize {
        self.star(at, |i| self.st(i))
    }
    fn stnl(&self, at: usize) -> P {
        self.st(at).or_else(|| self.nl(at))
    }
    // tagend = nl "}"
    fn tagend(&self, at: usize) -> P {
        let at = self.nl(at)?;
        self.lit(at, "}")
    }
    // optionalnl = ~tagend nl
    fn optionalnl(&self, at: usize) -> P {
        self.not(at, self.tagend(at))?;
        self.nl(at)
    }
    // space: Ohm's built-in, U+0000 to U+0020.
    fn space(&self, at: usize) -> P {
        match self.s.get(at) {
            Some(c) if *c <= ' ' => Some(at + 1),
            _ => self.fail(at),
        }
    }
    // keychar = ~(tagend | st | nl | ":") any
    fn keychar(&self, at: usize) -> P {
        self.not(
            at,
            self.tagend(at)
                .or_else(|| self.st(at))
                .or_else(|| self.nl(at))
                .or_else(|| self.lit(at, ":")),
        )?;
        self.any(at)
    }
    // valuechar = ~(nl | tagend) any
    fn valuechar(&self, at: usize) -> P {
        self.not(at, self.nl(at).or_else(|| self.tagend(at)))?;
        self.any(at)
    }
    // multilinetextblock = "'''" (~"'''" any)* "'''" st* contenttypeannotation?
    fn multilinetextblock(&self, at: usize) -> P {
        let at = self.annotationmultilinetextblock(at)?;
        let at = self.sts(at);
        Some(Self::opt(at, self.contenttypeannotation(at)))
    }
    // contenttypeannotation = "@contentType(" (~")" any)* ")"
    fn contenttypeannotation(&self, at: usize) -> P {
        let at = self.lit(at, "@contentType(")?;
        let at = self.star(at, |i| {
            self.not(i, self.lit(i, ")"))?;
            self.any(i)
        });
        self.lit(at, ")")
    }
    // annotationchar = ~("(" | ")" | " " | "\t" | "\r" | "\n" | ":") any
    fn annotationchar(&self, at: usize) -> P {
        match self.s.get(at) {
            Some('(' | ')' | ' ' | '\t' | '\r' | '\n' | ':') | None => self.fail(at),
            Some(_) => Some(at + 1),
        }
    }
    fn until_char(&self, at: usize, stop: char) -> usize {
        self.star(at, |i| match self.s.get(i) {
            Some(c) if *c != stop => Some(i + 1),
            _ => self.fail(i),
        })
    }
    // annotationsinglequotedarg = "'" (~"'" any)* "'"
    fn singlequoted(&self, at: usize) -> P {
        let at = self.lit(at, "'")?;
        let at = self.until_char(at, '\'');
        self.lit(at, "'")
    }
    // annotationdoublequotedarg = "\"" ("\\" any | ~"\"" any)* "\""
    fn doublequoted(&self, at: usize) -> P {
        let at = self.lit(at, "\"")?;
        let at = self.star(at, |i| {
            self.lit(i, "\\").and_then(|j| self.any(j)).or_else(|| {
                self.not(i, self.lit(i, "\""))?;
                self.any(i)
            })
        });
        self.lit(at, "\"")
    }
    // annotationmultilinetextblock = "'''" (~"'''" any)* "'''"
    fn annotationmultilinetextblock(&self, at: usize) -> P {
        let at = self.lit(at, "'''")?;
        let at = self.star(at, |i| {
            self.not(i, self.lit(i, "'''"))?;
            self.any(i)
        });
        self.lit(at, "'''")
    }
    // annotationargs = "(" annotationargscontents ")"
    fn annotationargs(&self, at: usize) -> P {
        let open = self.lit(at, "(")?;
        let contents = self
            .annotationmultilinetextblock(open)
            .or_else(|| self.singlequoted(open))
            .or_else(|| self.doublequoted(open))
            .unwrap_or_else(|| self.until_char(open, ')'));
        self.lit(contents, ")")
    }
    // annotation = "@" annotationname annotationargs?
    fn annotation(&self, at: usize) -> P {
        let at = self.lit(at, "@")?;
        let at = self.plus(at, |i| self.annotationchar(i))?;
        Some(Self::opt(at, self.annotationargs(at)))
    }
    // annotationentry = st* annotation ~":" st* nl
    fn annotationentry(&self, at: usize) -> P {
        let at = self.sts(at);
        let at = self.annotation(at)?;
        self.not(at, self.lit(at, ":"))?;
        let at = self.sts(at);
        self.nl(at)
    }
    fn pairannotations(&self, at: usize) -> usize {
        self.star(at, |i| self.annotationentry(i))
    }
    // quoted_key = "~"? "\"" (esc_quote_char | quoted_key_char)* "\""
    fn quoted_key(&self, at: usize) -> P {
        let at = Self::opt(at, self.lit(at, "~"));
        let at = self.lit(at, "\"")?;
        let at = self.star(at, |i| {
            self.lit(i, "\\\"").or_else(|| {
                self.not(
                    i,
                    self.lit(i, "\"")
                        .or_else(|| self.lit(i, "\\\""))
                        .or_else(|| self.nl(i)),
                )?;
                self.any(i)
            })
        });
        self.lit(at, "\"")
    }
    // listitem = st+ (alnum | "_" | "-")+ st*
    fn listitem(&self, at: usize) -> P {
        let at = self.plus(at, |i| self.st(i))?;
        let at = self.plus(at, |i| match self.s.get(i) {
            Some(c) if c.is_alphanumeric() || *c == '_' || *c == '-' => Some(i + 1),
            _ => self.fail(i),
        })?;
        Some(self.sts(at))
    }
    // list = st* "[" nl+ listitems? st* nl+ st* "]"
    fn list(&self, at: usize) -> P {
        let at = self.sts(at);
        let at = self.lit(at, "[")?;
        let at = self.plus(at, |i| self.nl(i))?;
        // listitems = listitem (nl+ listitem)*
        let items = self.listitem(at).map(|first| {
            self.star(first, |i| {
                let j = self.plus(i, |k| self.nl(k))?;
                self.listitem(j)
            })
        });
        let at = Self::opt(at, items);
        let at = self.sts(at);
        let at = self.plus(at, |i| self.nl(i))?;
        let at = self.sts(at);
        self.lit(at, "]")
    }
    // value = list | multilinetextblock | singlelinevalue
    fn value(&self, at: usize) -> usize {
        self.list(at)
            .or_else(|| self.multilinetextblock(at))
            .unwrap_or_else(|| self.star(at, |i| self.valuechar(i)))
    }
    // pair = st* pairannotations st* (quoted_key | key) st* ":" st* value st*
    fn pair(&self, at: usize) -> P {
        let at = self.sts(at);
        let at = self.pairannotations(at);
        let at = self.sts(at);
        let at = self
            .quoted_key(at)
            .unwrap_or_else(|| self.star(at, |i| self.keychar(i)));
        self.pair_rest(at)
    }
    fn pair_rest(&self, at: usize) -> P {
        let at = self.sts(at);
        let at = self.lit(at, ":")?;
        let at = self.sts(at);
        let at = self.value(at);
        Some(self.sts(at))
    }
    // assertpair = st* pairannotations st* assertkey st* ":" st* value st*
    fn assertpair(&self, at: usize) -> P {
        let at = self.sts(at);
        let at = self.pairannotations(at);
        let at = self.sts(at);
        // assertkey = ~tagend (~(tagend | nl | ":") any)*
        self.not(at, self.tagend(at))?;
        let at = self.star(at, |i| {
            self.not(
                i,
                self.tagend(i)
                    .or_else(|| self.nl(i))
                    .or_else(|| self.lit(i, ":")),
            )?;
            self.any(i)
        });
        self.pair_rest(at)
    }
    // pairlist = optionalnl* pair (~tagend stnl* pair)* (~tagend space)*
    fn pairlist(&self, at: usize, pair: impl Fn(usize) -> P) -> P {
        let at = self.star(at, |i| self.optionalnl(i));
        let at = pair(at)?;
        let at = self.star(at, |i| {
            self.not(i, self.tagend(i))?;
            let j = self.star(i, |k| self.stnl(k));
            pair(j)
        });
        Some(self.star(at, |i| {
            self.not(i, self.tagend(i))?;
            self.space(i)
        }))
    }
    // dictionary = st* "{" st* pairlist? tagend
    fn dictionary(&self, at: usize) -> P {
        let at = self.sts(at);
        let at = self.lit(at, "{")?;
        let at = self.sts(at);
        let at = Self::opt(at, self.pairlist(at, |i| self.pair(i)));
        self.tagend(at)
    }
    // assertdictionary = st* "{" assertpairlist? tagend
    fn assertdictionary(&self, at: usize) -> P {
        let at = self.sts(at);
        let at = self.lit(at, "{")?;
        let at = Self::opt(at, self.pairlist(at, |i| self.assertpair(i)));
        self.tagend(at)
    }
    // name st* "{" nl* body tagend, with textblock or examplecontent
    fn text_block(&self, at: usize, example: bool) -> P {
        let at = self.sts(at);
        let at = self.lit(at, "{")?;
        let at = self.star(at, |i| self.nl(i));
        let at = if example {
            // examplecontent = (~tagend any)*
            self.star(at, |i| {
                self.not(i, self.tagend(i))?;
                self.any(i)
            })
        } else {
            // textblock = textline (~tagend nl textline)*
            let line = |i| {
                self.star(i, |j| {
                    self.not(j, self.nl(j))?;
                    self.any(j)
                })
            };
            let first = line(at);
            self.star(first, |i| {
                self.not(i, self.tagend(i))?;
                let j = self.nl(i)?;
                Some(line(j))
            })
        };
        self.tagend(at)
    }
    fn block(&self, at: usize) -> P {
        let dict = |names: &[&str]| {
            names.iter().find_map(|name| {
                let after = self.lit(at, name)?;
                self.dictionary(after)
            })
        };
        let text = |names: &[&str]| {
            names.iter().find_map(|name| {
                let after = self.lit(at, name)?;
                self.text_block(after, false)
            })
        };
        // BruFile's order: meta, http, grpc, ws, query, params, headers,
        // metadata, auths, bodies, vars and assert, script, tests, app,
        // settings, docs, example. Blocks whose names are prefixes of
        // others fail as a whole and the next is tried, so the order only
        // matters where a shorter name's block would match.
        dict(DICTIONARY_BLOCKS)
            .or_else(|| text(&TEXT_BLOCKS[..7]))
            .or_else(|| dict(&LATE_DICTIONARY_BLOCKS[..5]))
            .or_else(|| dict(&LATE_DICTIONARY_BLOCKS[5..7]))
            .or_else(|| {
                let after = self.lit(at, "assert")?;
                self.assertdictionary(after)
            })
            .or_else(|| text(&TEXT_BLOCKS[7..]))
            .or_else(|| dict(&LATE_DICTIONARY_BLOCKS[7..]))
            .or_else(|| {
                let after = self.lit(at, "example")?;
                self.text_block(after, true)
            })
    }
    // BruFile = (block)*, a syntactic rule: spaces skipped before each
    // block and at the end.
    fn file(&self) -> Result<(), String> {
        let skip = |at| self.star(at, |i| self.space(i));
        let mut at = skip(0);
        while let Some(next) = self.block(at) {
            at = skip(next);
        }
        if at == self.s.len() {
            return Ok(());
        }
        self.fail(at);
        let far = self.far.get().min(self.s.len());
        let before = &self.s[..far];
        let line = before.iter().filter(|c| **c == '\n').count() + 1;
        let col = far - before.iter().rposition(|c| *c == '\n').map_or(0, |p| p + 1) + 1;
        Err(format!(
            "Line {line}, col {col}: the file does not match the .bru grammar"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grammar_takes_bruno_s_own_shapes() {
        for text in [
            "",
            "meta {\n  name: A\n}\n",
            "meta {\n}\n",
            "get {\n  url: https://x\n}\n\nbody:json {\n  {\n    \"a\": 1\n  }\n}\n",
            "meta {\n  tags: [\n    a\n    b-c\n  ]\n}\n",
            "assert {\n  res.status: eq 200\n}\n",
            "example {\n  name: E\n  request: {\n    url: x\n  }\n}\n",
            "headers {\n  @description('x')\n  a: b\n}\n",
            "docs {\n  # Title\n}\n",
        ] {
            assert_eq!(rejects(text, false), None, "{text:?}");
        }
        for text in [
            "\u{feff}meta {\n  name: A\n}\n",
            "meta { name: A }\n",
            "foo {\n  a: b\n}\n",
            "meta {\n  name: A\n",
            "docs {\n  x\n}\n}\n",
        ] {
            assert!(rejects(text, false).is_some(), "{text:?}");
        }
    }

    #[test]
    fn yml_items_need_a_known_type() {
        assert_eq!(rejects("info:\n  type: http\n", true), None);
        assert_eq!(rejects("type: script\nscript: x\n", true), None);
        assert!(rejects("info:\n  type: folder\n", true).is_some());
        assert!(rejects("info:\n  type: other\n", true).is_some());
        assert!(rejects("info:\n  name: A\n", true).is_some());
        assert!(rejects("", true).is_some());
        assert!(rejects(
            "info:\n  type: http\nruntime:\n  auth:\n    type: basic\n",
            true
        )
        .is_some());
        assert_eq!(
            rejects(
                "info:\n  type: http\nhttp:\n  url: x\nruntime:\n  auth:\n    type: basic\n",
                true
            ),
            None
        );
    }
}
