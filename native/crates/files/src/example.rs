//! Response examples of an HTTP request (B16): the `example` blocks of a
//! .bru file, as bruno-lang's `example/bruToJson` and `jsonToExampleBru`
//! read and write them, and the `examples` list of an OpenCollection file.
//! Reading follows the JS grammars, quirks included; an example the JS
//! parser would reject is kept as an opaque, unchanged entry. Writing only
//! touches the example blocks that change.
use super::*;

/// One response example. Its request holds only what an example stores:
/// method, URL, query and path parameters, headers and the body of every
/// mode (a .yml example holds the active body only).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Example {
    pub name: String,
    pub description: String,
    pub request: Request,
    pub response: Option<ExampleResponse>,
    /// Why the stored example could not be read. Such an example is kept
    /// on disk exactly as it is and cannot be edited.
    pub error: Option<String>,
    /// The stored text of an example that could not be read (the block's
    /// inner text, or the YAML node), so that two such examples with the
    /// same error are still told apart.
    pub source: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ExampleResponse {
    /// The status code as stored (`code` in a .bru file).
    pub status: Option<String>,
    pub status_text: Option<String>,
    pub headers: Vec<Field>,
    pub body: Option<ExampleBody>,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ExampleBody {
    /// json, xml, html, text or binary (base64 content).
    pub kind: String,
    pub content: Option<String>,
}

impl Example {
    /// The name to show for the example: an example that cannot be read
    /// and has no name of its own shows "Unreadable example".
    pub fn shown_name(&self) -> &str {
        if self.error.is_some() && self.name.is_empty() {
            "Unreadable example"
        } else {
            &self.name
        }
    }

    /// The status code as a number, if it is one.
    pub fn status_code(&self) -> Option<u16> {
        self.response
            .as_ref()?
            .status
            .as_deref()?
            .trim()
            .parse()
            .ok()
    }
}

/// The examples of request file text, in file order. The format is taken
/// from `path`'s extension.
pub fn parse_examples(path: &Path, text: &str) -> Result<Vec<Example>> {
    let text = strip_bom(text);
    match format(path)? {
        Format::Bru => Ok(bru::example_blocks(text)?
            .into_iter()
            .map(|(_, inner)| read_block(&text[inner]))
            .collect()),
        Format::Yaml => yaml::examples(text),
    }
}

/// The examples of a request file on disk.
pub fn read_examples(path: &Path) -> Result<Vec<Example>> {
    parse_examples(path, &read(path)?)
}

/// The names of a request file's examples, for the sidebar. Reads nothing
/// more of a file that cannot hold any.
pub fn example_names(path: &Path) -> Vec<String> {
    let Ok(text) = read(path) else {
        return vec![];
    };
    // Most requests hold none: skip the parse unless a block or key starts
    // a line.
    let holds = match format(path) {
        Ok(Format::Bru) => text
            .lines()
            .any(|l| l.starts_with("example") && l.trim_end().ends_with('{')),
        Ok(Format::Yaml) => text.lines().any(|l| l.starts_with("examples:")),
        Err(_) => false,
    };
    if !holds {
        return vec![];
    }
    parse_examples(path, &text)
        .unwrap_or_default()
        .iter()
        .map(|e| e.shown_name().to_owned())
        .collect()
}

/// The text of request file `text` (at `path`, for its format) with its
/// examples replaced by `examples`. Unchanged examples keep their bytes;
/// everything outside the example blocks is preserved.
pub fn edit_examples(path: &Path, text: &str, examples: &[Example]) -> Result<String> {
    let bom = text.starts_with('\u{feff}');
    let input = strip_bom(text);
    let old = parse_examples(path, input)?;
    if old == examples {
        return Ok(text.to_owned());
    }
    let mut output = match format(path)? {
        Format::Bru => edit_bru(input, &old, examples)?,
        Format::Yaml => yaml::edit_examples(input, examples)?,
    };
    // Everything else must read back as before.
    if parse(path, input).ok() != parse(path, &output).ok() {
        return Err(Unsupported("editing examples would change the request"));
    }
    // Examples kept from the file read back as they are; written ones as
    // the JS reader would see them.
    let yml = matches!(format(path)?, Format::Yaml);
    let expected: Vec<Example> = examples
        .iter()
        .map(|e| {
            if old.contains(e) {
                e.clone()
            } else if yml {
                yaml::normalized_example(e)
            } else {
                normalized(e)
            }
        })
        .collect();
    let reloaded = parse_examples(path, &output)?;
    if reloaded.len() != expected.len()
        || reloaded
            .iter()
            .zip(&expected)
            .any(|(got, want)| got != want)
    {
        return Err(Unsupported("this example cannot be stored as entered"));
    }
    if bom {
        output.insert(0, '\u{feff}');
    }
    Ok(output)
}

/// A request file's text and its examples, as read or as just written.
#[derive(Clone, Debug, Default)]
pub struct StoredExamples {
    pub text: String,
    pub examples: Vec<Example>,
}

/// The text and examples of a request file on disk.
pub fn load_examples(path: &Path) -> Result<StoredExamples> {
    let text = read(path)?;
    let examples = parse_examples(path, &text)?;
    Ok(StoredExamples { text, examples })
}

/// Change a request file's examples on disk: `change` gets them as
/// stored and may refuse (with [`Error::Stale`] when they are not the ones
/// it expected). The write replaces the file only if it is still what was
/// read. Returns what the file holds afterwards.
pub fn change_examples(
    path: &Path,
    change: impl FnOnce(&mut Vec<Example>) -> Result<()>,
) -> Result<StoredExamples> {
    let text = read(path)?;
    let mut examples = parse_examples(path, &text)?;
    change(&mut examples)?;
    let output = edit_examples(path, &text, &examples)?;
    if output != text {
        write_checked(path, Some(&text), &output)?;
    }
    let examples = parse_examples(path, &output)?;
    Ok(StoredExamples {
        text: output,
        examples,
    })
}

/// Add `example` to a request file on disk, as Bruno's Create Example and
/// Save Response as Example do. Returns the new example's index.
pub fn add_example(path: &Path, example: Example) -> Result<usize> {
    let stored = change_examples(path, |examples| {
        examples.push(example);
        Ok(())
    })?;
    Ok(stored.examples.len() - 1)
}

/// Replace a request file's examples on disk.
pub fn save_examples(path: &Path, examples: &[Example]) -> Result<()> {
    change_examples(path, |stored| {
        *stored = examples.to_vec();
        Ok(())
    })
    .map(drop)
}

/// Bruno's `getInitialExampleName`: "example", else "example (n)".
pub fn initial_example_name(existing: &[Example]) -> String {
    let taken = |name: &str| existing.iter().any(|e| e.name == name);
    if !taken("example") {
        return "example".into();
    }
    (1..)
        .map(|n| format!("example ({n})"))
        .find(|name| !taken(name))
        .expect("a free name")
}

/// What JS reads back for an example after writing it: trimmed names and
/// values, enabled response headers, the status block's defaults.
pub fn normalized(example: &Example) -> Example {
    if example.error.is_some() {
        return example.clone();
    }
    let trim_fields = |rows: &[Field]| -> Vec<Field> {
        rows.iter()
            .map(|f| Field {
                name: f.name.trim().to_owned(),
                value: f.value.trim().to_owned(),
                enabled: f.enabled,
                ..Field::default()
            })
            .collect()
    };
    // indentString splits at any line break and joins with LF.
    let lf = |t: &str| t.replace("\r\n", "\n").replace('\r', "\n");
    let r = &example.request;
    let mut request = Request {
        url: r.url.trim().into(),
        method: r.method.trim().into(),
        params: trim_fields(&r.params),
        path_params: trim_fields(&r.path_params),
        headers: trim_fields(&r.headers),
        body_type: r.body_type.trim().into(),
        ..Request::default()
    };
    // Raw bodies keep their text; an empty one is not stored.
    for mode in RAW_BODY_MODES {
        let text = lf(r.raw_body(mode).unwrap_or_default());
        if text.is_empty() {
            continue;
        }
        if request.body_type == mode {
            request.body = text;
        } else {
            request.inactive_bodies.insert(mode.into(), text);
        }
    }
    request.graphql.query = lf(&r.graphql.query);
    request.graphql.variables = lf(&r.graphql.variables);
    let mut form = trim_fields(&r.form);
    form.sort_by_key(|f| !f.enabled);
    request.form = form;
    request.multipart = r
        .multipart
        .iter()
        .map(|part| MultipartField {
            name: part.name.trim().into(),
            value: match &part.value {
                MultipartValue::Text(t) => MultipartValue::Text(lf(t).trim().into()),
                MultipartValue::Files(f) => MultipartValue::Files(if f.is_empty() {
                    vec![String::new()]
                } else {
                    f.clone()
                }),
            },
            content_type: part.content_type.clone(),
            enabled: part.enabled,
        })
        .collect();
    request.binary = r
        .binary
        .iter()
        .map(|file| BinaryFile {
            file_path: file.file_path.trim().into(),
            content_type: file.content_type.trim().into(),
            selected: file.selected,
        })
        .collect();
    let response = example.response.as_ref().and_then(|res| {
        let status_block = res.status.as_deref().is_some_and(|s| !s.is_empty())
            || res.status_text.as_deref().is_some_and(|s| !s.is_empty());
        let fallback = |value: &Option<String>, default: &str| {
            let text = value.as_deref().unwrap_or_default().trim();
            Some(if text.is_empty() { default } else { text }.to_owned())
        };
        let headers: Vec<Field> = trim_fields(&res.headers)
            .into_iter()
            .map(|f| Field { enabled: true, ..f })
            .collect();
        let body = res
            .body
            .as_ref()
            .filter(|b| !b.kind.trim().is_empty() || b.content.is_some())
            .map(|b| ExampleBody {
                kind: b.kind.trim().into(),
                content: b.content.as_ref().map(|c| lf(c)),
            });
        let out = ExampleResponse {
            status: status_block.then(|| fallback(&res.status, "200")).flatten(),
            status_text: status_block
                .then(|| fallback(&res.status_text, "OK"))
                .flatten(),
            headers,
            body,
        };
        (out != ExampleResponse::default()).then_some(out)
    });
    Example {
        name: example.name.trim().into(),
        description: lf(&example.description).trim().into(),
        request,
        response,
        error: None,
        source: None,
    }
}

// ---------------------------------------------------------------------
// Reading a .bru example block.

fn read_block(inner: &str) -> Example {
    match parse_block(inner) {
        Ok(example) => example,
        Err(message) => Example {
            error: Some(message),
            source: Some(inner.to_owned()),
            ..Example::default()
        },
    }
}

/// bruno-lang's `outdentString`: drop up to `spaces` leading spaces of
/// every line (exactly that many, or none).
fn outdent_exact(text: &str, spaces: usize) -> String {
    let pad = " ".repeat(spaces);
    text.split('\n')
        .map(|line| line.strip_prefix(pad.as_str()).unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `parseExampleContent`: remove the smallest indent of the non-blank
/// lines and trim the result. JS keeps whitespace-only lines as they are,
/// so a blank line inside a body gains two spaces on every save; here
/// they lose the same indent, up to their length (D28).
fn unindent(content: &str) -> String {
    let lines: Vec<&str> = content.split('\n').collect();
    let lead = |l: &str| l.len() - l.trim_start_matches([' ', '\t']).len();
    let indent = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| lead(l))
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .map(|l| &l[indent.min(lead(l))..])
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

type Parsed<T> = std::result::Result<T, String>;

struct Cursor<'a> {
    s: &'a str,
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(s: &'a str) -> Self {
        Self { s, pos: 0 }
    }
    fn rest(&self) -> &'a str {
        &self.s[self.pos..]
    }
    fn done(&self) -> bool {
        self.pos >= self.s.len()
    }
    fn eat(&mut self, lit: &str) -> bool {
        if self.rest().starts_with(lit) {
            self.pos += lit.len();
            true
        } else {
            false
        }
    }
    fn expect(&mut self, lit: &str) -> Parsed<()> {
        if self.eat(lit) {
            Ok(())
        } else {
            Err(format!("expected \"{lit}\" at {}", self.pos))
        }
    }
    /// `st*`: spaces and tabs.
    fn st(&mut self) {
        let skip = self.rest().len() - self.rest().trim_start_matches([' ', '\t']).len();
        self.pos += skip;
    }
    /// Ohm's implicit spaces between syntactic rules.
    fn space(&mut self) {
        let skip = self.rest().len() - self.rest().trim_start_matches(|c: char| c <= ' ').len();
        self.pos += skip;
    }
    fn newlines(&mut self) {
        while self.eat("\n") {}
    }
    /// `valuechar*`: the rest of the line.
    fn line(&mut self) -> &'a str {
        let end = self.rest().find('\n').unwrap_or(self.rest().len());
        let text = &self.rest()[..end];
        self.pos += end;
        text
    }
    fn at_tagend(&self) -> bool {
        self.rest().starts_with("\n}")
    }
    /// `(~tagend any)*`: up to the next newline followed by `}`.
    fn until_tagend(&mut self) -> Parsed<&'a str> {
        let end = self
            .rest()
            .find("\n}")
            .ok_or_else(|| "unterminated block".to_string())?;
        let text = &self.rest()[..end];
        self.pos += end;
        Ok(text)
    }
    fn tagend(&mut self) -> Parsed<()> {
        self.expect("\n}")
    }
    /// `key st* ":" st*` for a keyword key.
    fn keyword(&mut self, key: &str) -> bool {
        let start = self.pos;
        if self.eat(key) {
            self.st();
            if self.eat(":") {
                self.st();
                return true;
            }
        }
        self.pos = start;
        false
    }

    /// `multilinetextblock`: the text between `'''` delimiters and an
    /// optional `@contentType(…)` after the closing one. Returns the inner
    /// text and the annotation's source.
    fn multiline(&mut self) -> Option<(&'a str, &'a str)> {
        let rest = self.rest().strip_prefix("'''")?;
        let close = rest.find("'''")?;
        let inner = &rest[..close];
        self.pos += 3 + close + 3;
        self.st();
        let annotation = self.content_type();
        Some((inner, annotation))
    }
    fn content_type(&mut self) -> &'a str {
        let rest = self.rest();
        if let Some(after) = rest.strip_prefix("@contentType(") {
            if let Some(close) = after.find(')') {
                let len = "@contentType(".len() + close + 1;
                self.pos += len;
                return &rest[..len];
            }
        }
        ""
    }

    /// `dictionary = st* "{" pairlist? tagend`, as (key, value) pairs.
    fn dictionary(&mut self) -> Parsed<Vec<(String, String)>> {
        self.st();
        self.expect("{")?;
        let after_brace = self.pos;
        let mut pairs = vec![];
        // pairlist = optionalnl* pair (~tagend nl pair)*
        while !self.at_tagend() && self.eat("\n") {}
        match self.pair() {
            Some(first) => {
                pairs.push(first);
                loop {
                    if self.at_tagend() || !self.rest().starts_with('\n') {
                        break;
                    }
                    let save = self.pos;
                    self.pos += 1;
                    match self.pair() {
                        Some(pair) => pairs.push(pair),
                        None => {
                            self.pos = save;
                            break;
                        }
                    }
                }
            }
            None => self.pos = after_brace,
        }
        self.tagend()?;
        Ok(pairs)
    }

    /// `pair = st* (quoted_key | key) st* ":" st* value st*`.
    fn pair(&mut self) -> Option<(String, String)> {
        let start = self.pos;
        self.st();
        let key = match self.quoted_key() {
            Some(key) => key,
            None => {
                let rest = self.rest();
                let end = rest.find([' ', '\t', '\n', ':']).unwrap_or(rest.len());
                self.pos += end;
                rest[..end].trim().to_owned()
            }
        };
        self.st();
        if !self.eat(":") {
            self.pos = start;
            return None;
        }
        self.st();
        let value = match self.multiline() {
            // The base grammar drops four characters of every line.
            Some((inner, annotation)) => {
                let text = inner
                    .split('\n')
                    .map(|l| skip_chars(l, 4))
                    .collect::<Vec<_>>()
                    .join("\n");
                if annotation.is_empty() {
                    text
                } else {
                    format!("{text} {annotation}")
                }
            }
            None => self.line().to_owned(),
        };
        self.st();
        Some((key, value.trim().to_owned()))
    }

    fn quoted_key(&mut self) -> Option<String> {
        let start = self.pos;
        let mut key = String::new();
        if self.eat("~") {
            key.push('~');
        }
        if !self.eat("\"") {
            self.pos = start;
            return None;
        }
        loop {
            if self.eat("\\\"") {
                key.push('"');
            } else if self.eat("\"") {
                return Some(key);
            } else {
                match self.rest().chars().next() {
                    Some(c) if c != '\n' => {
                        key.push(c);
                        self.pos += c.len_utf8();
                    }
                    _ => {
                        self.pos = start;
                        return None;
                    }
                }
            }
        }
    }

    /// `"{" nl* textblock tagend`, outdented by two spaces. After the
    /// line breaks the text runs to the next line that starts with `}`.
    fn text_block(&mut self) -> Parsed<String> {
        self.expect("{")?;
        self.newlines();
        let text = self.until_tagend()?;
        self.tagend()?;
        Ok(outdent_exact(text, 2))
    }
}

/// JavaScript's `slice(n)` on a short line counts characters.
fn skip_chars(line: &str, n: usize) -> &str {
    line.char_indices().nth(n).map_or("", |(i, _)| &line[i..])
}

/// `mapPairListToKeyValPairs`: a leading `~` disables the row.
fn field(key: String, value: String) -> Field {
    let (name, enabled) = match key.strip_prefix('~') {
        Some(name) => (name.to_owned(), false),
        None => (key, true),
    };
    Field {
        name,
        value,
        enabled,
        ..Field::default()
    }
}

/// `/^(.*?)\s*@contentType\((.*?)\)\s*$/s`: the value and its MIME type.
fn split_content_type(value: &str) -> Option<(&str, &str)> {
    let at = value.find("@contentType(")?;
    let tail = value[at + "@contentType(".len()..].trim_end();
    let mime = tail.strip_suffix(')')?;
    Some((value[..at].trim_end(), mime))
}

fn parse_block(inner: &str) -> Parsed<Example> {
    let content = inner.replace("\r\n", "\n");
    let content = content.trim_start_matches('\n');
    let content = content.strip_suffix('\n').unwrap_or(content);
    let text = unindent(content);
    let mut c = Cursor::new(&text);
    let mut example = Example::default();
    let mut request = None;
    loop {
        c.space();
        if c.done() {
            break;
        }
        if c.keyword("name") {
            example.name = c.line().trim().to_owned();
        } else if c.keyword("description") {
            let value = match c.multiline() {
                Some((inner, annotation)) => {
                    let text = outdent_exact(inner, 2);
                    if annotation.is_empty() {
                        text
                    } else {
                        format!("{text} {annotation}")
                    }
                }
                None => c.line().trim().to_owned(),
            };
            example.description = value.trim().to_owned();
            c.st();
        } else if c.keyword("request") {
            c.expect("{")?;
            c.newlines();
            let body = c.until_tagend()?;
            if body.is_empty() {
                return Err("empty request block".into());
            }
            c.newlines();
            c.expect("}")?;
            request = Some(parse_request(&outdent_exact(body, 2))?);
        } else if c.keyword("response") {
            c.expect("{")?;
            c.newlines();
            let body = c.until_tagend()?;
            if body.is_empty() {
                return Err("empty response block".into());
            }
            c.newlines();
            c.expect("}")?;
            example.response = Some(parse_response(&outdent_exact(body, 2))?);
        } else {
            return Err(format!("unexpected text in example at {}", c.pos));
        }
    }
    // No request block: nothing of a request is set.
    example.request = request.unwrap_or(Request {
        method: String::new(),
        body_type: String::new(),
        ..Request::default()
    });
    Ok(example)
}

fn parse_request(text: &str) -> Parsed<Request> {
    let mut c = Cursor::new(text);
    let mut r = Request {
        method: String::new(),
        ..Request::default()
    };
    // The `mode:` line names the mode. JS lets every later body block
    // override it (D28); here a body block sets it only without one.
    let mut mode_line: Option<String> = None;
    let mut mode: Option<String> = None;
    let mut bodies: Vec<(&str, String)> = vec![];
    loop {
        c.space();
        if c.done() {
            break;
        }
        if c.keyword("url") {
            r.url = c.line().trim().into();
        } else if c.keyword("method") {
            r.method = c.line().trim().into();
        } else if c.keyword("mode") {
            let value = c.line().trim();
            mode_line = Some(if value.is_empty() { "none" } else { value }.into());
        } else if c.keyword("params:path") {
            for (k, v) in c.dictionary()? {
                r.path_params.push(field(k, v));
            }
        } else if c.keyword("params:query") {
            for (k, v) in c.dictionary()? {
                r.params.push(field(k, v));
            }
        } else if c.keyword("headers") {
            for (k, v) in c.dictionary()? {
                r.headers.push(field(k, v));
            }
        } else if let Some(kind) = ["json", "text", "xml", "sparql"]
            .into_iter()
            .find(|kind| c.keyword(&format!("body:{kind}")))
        {
            let text = c.text_block()?;
            mode = Some(kind.into());
            bodies.push((kind, text));
        } else if c.keyword("body:graphql:vars") {
            // Tried before `body:graphql`, which would take its prefix.
            r.graphql.variables = c.text_block()?;
            mode = Some("graphql".into());
        } else if c.keyword("body:graphql") {
            r.graphql.query = c.text_block()?;
            mode = Some("graphql".into());
        } else if c.keyword("body:form-urlencoded") {
            for (k, v) in c.dictionary()? {
                r.form.push(field(k, v));
            }
            mode = Some("formUrlEncoded".into());
        } else if c.keyword("body:multipart-form") {
            for (k, v) in c.dictionary()? {
                let row = field(k, v);
                let (text, mime) = split_content_type(&row.value).unwrap_or((&row.value, ""));
                let value = match text
                    .strip_prefix("@file(")
                    .and_then(|s| s.strip_suffix(')'))
                {
                    Some(list) => {
                        MultipartValue::Files(list.split('|').map(String::from).collect())
                    }
                    None => MultipartValue::Text(text.into()),
                };
                r.multipart.push(MultipartField {
                    name: row.name,
                    value,
                    content_type: mime.into(),
                    enabled: row.enabled,
                });
            }
            mode = Some("multipartForm".into());
        } else if c.keyword("body:file") {
            for (k, v) in c.dictionary()? {
                let row = field(k, v);
                let (text, mime) = split_content_type(&row.value)
                    .map(|(t, m)| (t.trim(), m.trim()))
                    .unwrap_or((&row.value, ""));
                if let Some(path) = text
                    .strip_prefix("@file(")
                    .and_then(|s| s.strip_suffix(')'))
                {
                    r.binary.push(BinaryFile {
                        file_path: path.into(),
                        content_type: mime.into(),
                        selected: row.enabled,
                    });
                }
            }
            mode = Some("file".into());
        } else {
            return Err(format!("unexpected text in example request at {}", c.pos));
        }
    }
    // No mode line and no body: no `mode:` is written back either.
    r.body_type = mode_line.or(mode).unwrap_or_default();
    for (kind, text) in bodies {
        if r.body_type == kind {
            r.body = text;
        } else {
            r.inactive_bodies.insert(kind.into(), text);
        }
    }
    Ok(r)
}

fn parse_response(text: &str) -> Parsed<ExampleResponse> {
    let mut c = Cursor::new(text);
    let mut res = ExampleResponse::default();
    loop {
        c.space();
        if c.done() {
            break;
        }
        if c.keyword("headers") {
            res.headers = c
                .dictionary()?
                .into_iter()
                .map(|(k, v)| field(k, v))
                .collect();
            c.newlines();
        } else if c.keyword("status") {
            let pairs = c.dictionary()?;
            let find = |name: &str, default: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.as_str())
                    .filter(|v| !v.is_empty())
                    .unwrap_or(default)
                    .to_owned()
            };
            res.status = Some(find("code", "200"));
            res.status_text = Some(find("text", "OK"));
            c.newlines();
        } else if c.keyword("body") {
            c.expect("{")?;
            c.newlines();
            let mut body = ExampleBody::default();
            loop {
                let save = c.pos;
                c.st();
                if c.keyword("type") {
                    body.kind = c.line().trim().into();
                    c.newlines();
                    continue;
                }
                c.pos = save;
                c.st();
                if c.keyword("content") {
                    let start = c.pos;
                    if c.multiline().is_some() {
                        let source = &c.s[start..c.pos];
                        body.content = Some(block_content(source));
                        continue;
                    }
                }
                c.pos = save;
                break;
            }
            c.tagend()?;
            res.body = Some(body);
        } else {
            return Err(format!("unexpected text in example response at {}", c.pos));
        }
    }
    Ok(res)
}

/// `responsebodycontentvalue`: the delimiters, two trailing spaces and one
/// line break at each end go, then four spaces of indent.
fn block_content(source: &str) -> String {
    let text = source.strip_prefix("'''").unwrap_or(source);
    let text = text.strip_suffix("'''").unwrap_or(text);
    let text = text.strip_suffix("  ").unwrap_or(text);
    let text = text.strip_prefix('\n').unwrap_or(text);
    let text = text.strip_suffix('\n').unwrap_or(text);
    outdent_exact(text, 4)
}

// ---------------------------------------------------------------------
// Writing, as `jsonToExampleBru`.

/// `indentStringCustom`: every line, split at any line break, indented.
fn indent(text: &str, spaces: usize) -> String {
    if text.is_empty() {
        return String::new();
    }
    let pad = " ".repeat(spaces);
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(|line| format!("{pad}{line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `quoteKey`.
fn quote_key(key: &str) -> String {
    if key.contains([':', '"', '{', '}', ' ']) {
        format!("\"{}\"", key.replace('"', "\\\""))
    } else {
        key.to_owned()
    }
}

/// `getValueString`.
fn value_string(value: &str) -> String {
    if value.contains(['\n', '\r']) {
        format!("'''\n{}\n'''", indent(value, 2))
    } else {
        value.to_owned()
    }
}

fn rows(rows: &[Field], disabled_mark: bool) -> String {
    rows.iter()
        .map(|f| {
            let mark = if disabled_mark && !f.enabled { "~" } else { "" };
            format!("{mark}{}: {}", quote_key(&f.name), f.value)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn strip_last_line(text: &mut String) {
    if text.ends_with("\r\n") {
        text.truncate(text.len() - 2);
    } else if text.ends_with('\n') {
        text.pop();
    }
}

/// The text inside one `example { … }` block, before indenting.
pub fn example_text(example: &Example) -> String {
    let mut bru = String::new();
    if !example.name.is_empty() {
        bru += &format!("name: {}\n", example.name);
    }
    if !example.description.is_empty() {
        bru += &format!("description: {}\n", value_string(&example.description));
    }
    let r = &example.request;
    bru += "\nrequest: {\n";
    bru += &format!("  url: {}\n", r.url);
    bru += &format!("  method: {}\n", r.method);
    if !r.body_type.is_empty() {
        bru += &format!("  mode: {}\n", r.body_type);
    }
    for (name, list) in [("params:query", &r.params), ("params:path", &r.path_params)] {
        if !list.is_empty() {
            bru += &format!("  {name}: {{\n{}\n  }}\n\n", indent(&rows(list, true), 4));
        }
    }
    if !r.headers.is_empty() {
        bru += &format!(
            "  headers: {{\n{}\n  }}\n\n",
            indent(&rows(&r.headers, true), 4)
        );
    }
    for mode in ["json", "text", "xml", "sparql"] {
        if let Some(text) = r.raw_body(mode).filter(|t| !t.is_empty()) {
            bru += &format!("  body:{mode}: {{\n{}\n  }}\n\n", indent(text, 4));
        }
    }
    if !r.graphql.query.is_empty() {
        bru += &format!(
            "  body:graphql: {{\n{}\n  }}\n\n",
            indent(&r.graphql.query, 4)
        );
    }
    if !r.graphql.variables.is_empty() {
        bru += &format!(
            "  body:graphql:vars: {{\n{}\n  }}\n\n",
            indent(&r.graphql.variables, 4)
        );
    }
    if !r.form.is_empty() {
        bru += "  body:form-urlencoded: {\n";
        let pick = |enabled: bool| -> Vec<Field> {
            r.form
                .iter()
                .filter(|f| f.enabled == enabled)
                .cloned()
                .collect()
        };
        let on = rows(&pick(true), false);
        let off = rows(&pick(false), true);
        if !on.is_empty() {
            bru += &format!("{}\n", indent(&on, 4));
        }
        if !off.is_empty() {
            bru += &format!("{}\n", indent(&off, 4));
        }
        bru += "  }\n\n";
    }
    if !r.multipart.is_empty() {
        let lines = r
            .multipart
            .iter()
            .map(|part| {
                let mark = if part.enabled { "" } else { "~" };
                let mime = if part.content_type.is_empty() {
                    String::new()
                } else {
                    format!(" @contentType({})", part.content_type)
                };
                let value = match &part.value {
                    MultipartValue::Text(text) => value_string(text),
                    MultipartValue::Files(paths) => format!("@file({})", paths.join("|")),
                };
                format!("{mark}{}: {value}{mime}", quote_key(&part.name))
            })
            .collect::<Vec<_>>()
            .join("\n");
        bru += &format!("  body:multipart-form: {{\n{}\n  }}\n\n", indent(&lines, 4));
    }
    if !r.binary.is_empty() {
        let lines = r
            .binary
            .iter()
            .map(|file| {
                let mark = if file.selected { "" } else { "~" };
                let mime = if file.content_type.is_empty() {
                    String::new()
                } else {
                    format!(" @contentType({})", file.content_type)
                };
                format!("{mark}file: @file({}){mime}", file.file_path)
            })
            .collect::<Vec<_>>()
            .join("\n");
        bru += &format!("  body:file: {{\n{}\n  }}\n\n", indent(&lines, 4));
    }
    if bru.ends_with("\n\n") {
        strip_last_line(&mut bru);
    }
    bru += "}\n\n";
    if let Some(res) = &example.response {
        bru += "response: {\n";
        if !res.headers.is_empty() {
            bru += &format!(
                "  headers: {{\n{}\n  }}\n\n",
                indent(&rows(&res.headers, false), 4)
            );
        }
        let truthy = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.is_empty());
        if truthy(&res.status) || truthy(&res.status_text) {
            bru += "  status: {\n";
            if let Some(code) = &res.status {
                bru += &format!("    code: {code}\n");
            }
            if let Some(text) = &res.status_text {
                bru += &format!("    text: {text}\n");
            }
            bru += "  }\n\n";
        }
        if let Some(body) = &res.body {
            bru += "  body: {\n";
            if !body.kind.is_empty() {
                bru += &format!("    type: {}\n", body.kind);
            }
            if let Some(content) = &body.content {
                bru += &format!("    content: '''\n{}\n    '''\n", indent(content, 6));
            }
            bru += "  }\n\n";
        }
        strip_last_line(&mut bru);
        bru += "}";
    }
    while bru.ends_with('\n') {
        strip_last_line(&mut bru);
    }
    bru
}

/// A whole `example { … }` block with its final line break, as
/// `jsonToBru` writes it, in the file's line breaks.
pub fn example_block(example: &Example, nl: &str) -> String {
    let text = format!("example {{\n{}\n}}\n", indent(&example_text(example), 2));
    if nl == "\n" {
        text
    } else {
        text.replace('\n', nl)
    }
}

fn edit_bru(input: &str, old: &[Example], new: &[Example]) -> Result<String> {
    let blocks = bru::example_blocks(input)?;
    let nl = newline(input);
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old_mid = prefix..old.len() - suffix;
    let new_mid = prefix..new.len() - suffix;
    let mut edits: Vec<Edit> = vec![];
    let write = |e: &Example| -> Result<String> {
        if e.error.is_some() {
            return Err(Unsupported(
                "an example that cannot be read cannot be changed",
            ));
        }
        Ok(example_block(&normalized(e), nl))
    };
    let paired = old_mid.len().min(new_mid.len());
    for k in 0..paired {
        let (span, _) = &blocks[old_mid.start + k];
        edits.push((span.clone(), write(&new[new_mid.start + k])?));
    }
    // Removed blocks take the blank line before them along.
    for (span, _) in &blocks[old_mid.start + paired..old_mid.end] {
        let mut start = span.start;
        if input[..start].ends_with(&format!("{nl}{nl}")) {
            start -= nl.len();
        }
        edits.push((start..span.end, String::new()));
    }
    let added = &new[new_mid.start + paired..new_mid.end];
    if !added.is_empty() {
        let mut text = String::new();
        for e in added {
            text.push_str(nl);
            text.push_str(&write(e)?);
        }
        // After the last kept or rewritten block before the suffix, else
        // before the suffix's first block, else at the end of the file.
        let anchor = (old_mid.start + paired)
            .checked_sub(1)
            .map(|i| blocks[i].0.end);
        let at = match anchor {
            Some(end) => end,
            None if suffix > 0 => {
                let start = blocks[old.len() - suffix].0.start;
                // Before the suffix: the new blocks, then a blank line.
                let mut before = text.trim_start_matches(nl).to_owned();
                before.push_str(nl);
                edits.push((start..start, before));
                return apply(input, edits);
            }
            None => input.len(),
        };
        if at == input.len() && !input.is_empty() && !input.ends_with('\n') {
            text.insert_str(0, nl);
        }
        if at == input.len() && input.trim().is_empty() {
            text = text.trim_start_matches(nl).to_owned();
        }
        edits.push((at..at, text));
    }
    apply(input, edits)
}
