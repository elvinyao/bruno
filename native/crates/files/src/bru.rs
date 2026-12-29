//! Bruno v2 ends a block at a closing brace in column zero. Neither JSON nor
//! JavaScript needs brace counting. All source ranges refer to the input.
use super::*;
mod upload;

pub(super) const METHODS: &[&str] = &[
    "get", "post", "put", "delete", "patch", "options", "head", "trace", "connect",
];

struct Block<'a> {
    name: &'a str,
    start: usize,
    inner: Range<usize>,
}
struct Bru<'a> {
    text: &'a str,
    blocks: Vec<Block<'a>>,
    nl: &'static str,
    parent: Option<String>,
    color: Option<String>,
    secrets: Vec<String>,
    /// Where the first `vars:secret` block starts.
    secrets_at: Option<usize>,
    /// Place new blocks in jsonToCollectionBru's order (collection.bru and
    /// folder.bru) instead of at the end.
    collection_order: bool,
}

/// jsonToCollectionBru's block order. Unknown blocks have no rank.
fn collection_rank(name: &str) -> Option<usize> {
    Some(match name {
        "meta" => 0,
        "query" => 1,
        "headers" => 2,
        "auth" => 3,
        _ if name.starts_with("auth:") => 4,
        "vars:pre-request" => 5,
        "vars:post-response" => 6,
        "script:pre-request" => 7,
        "script:post-response" => 8,
        "tests" => 9,
        "docs" => 10,
        _ => return None,
    })
}
struct Row {
    field: Field,
    line: Range<usize>,
    key: Range<usize>,
    value: Range<usize>,
    annotations: usize,
    description: Description,
    /// The `@number`, `@boolean`, `@object` or `@string` line of a
    /// pre-request or environment variable. Bruno honours the last one.
    data_type: Description,
    /// Start of the first annotation line, or of the row when it has none.
    annotations_start: usize,
    /// Annotations other than descriptions and data types.
    unknown: usize,
}

const TYPE_ANNOTATIONS: [&str; 4] = ["@string", "@number", "@boolean", "@object"];

#[derive(Default)]
enum Description {
    #[default]
    Missing,
    Line(Range<usize>),
    Protected,
}

fn description_block(text: &str) -> String {
    if !text.contains('\n') {
        return text.to_owned();
    }
    let text = text.replace("\r\n", "\n");
    let text = text.strip_prefix('\n').unwrap_or(&text);
    let text = text
        .rsplit_once('\n')
        .filter(|(_, end)| end.trim().is_empty())
        .map_or(text, |(body, _)| body);
    let indent = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start_matches([' ', '\t']).len())
        .min()
        .unwrap_or(0);
    let lines: Vec<_> = text
        .split('\n')
        .map(|l| {
            if l.trim().is_empty() {
                ""
            } else {
                &l[indent..]
            }
        })
        .collect();
    lines.join("\n")
}

fn double_quoted_description(text: &str) -> Option<String> {
    let mut chars = text.strip_suffix('"')?.chars();
    let mut decoded = String::new();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return None,
            '\\' => match chars.next()? {
                'n' => decoded.push('\n'),
                'r' => decoded.push('\r'),
                't' => decoded.push('\t'),
                c @ ('\\' | '"') => decoded.push(c),
                c => {
                    decoded.push('\\');
                    decoded.push(c);
                }
            },
            c => decoded.push(c),
        }
    }
    Some(decoded)
}

fn parse_description(annotation: &str) -> Option<String> {
    if annotation == "@description" {
        return Some(String::new());
    }
    let arg = annotation
        .strip_prefix("@description(")?
        .strip_suffix(')')?;
    if let Some(text) = arg.strip_prefix("'''") {
        let text = text.strip_suffix("'''")?;
        return Some(description_block(text));
    }
    if let Some(text) = arg.strip_prefix('\'') {
        return text
            .strip_suffix('\'')
            .filter(|s| !s.contains('\''))
            .map(str::to_owned);
    }
    if let Some(text) = arg.strip_prefix('"') {
        return double_quoted_description(text);
    }
    (!arg.contains(')')).then(|| arg.to_owned())
}

fn description_line(text: &str) -> Result<String> {
    if text.chars().any(|c| c.is_control() && c != '\t') {
        return Err(Unsupported("Bruno descriptions must be single-line text"));
    }
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    Ok(format!("@description(\"{escaped}\")"))
}

/// A `vars` block of new environment rows, as bru-lang's `jsonToEnv`
/// writes an imported environment: the data type, then the description in
/// its quoting (single quotes, double quotes when the text has one, or a
/// `'''` block for several lines), then the row.
pub(crate) fn env_vars_block(fields: &[Field]) -> Result<String> {
    let mut out = String::from("vars {\n");
    for field in fields {
        if let Some(annotation) = type_annotation(&field.data_type)? {
            out.push_str(&format!("  {annotation}\n"));
        }
        let text = &field.description;
        if text.contains('\r')
            || text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\t' | '\n'))
        {
            return Err(Unsupported("Bruno descriptions must be text"));
        }
        if text.contains('\n') {
            // escapeMultilineDescription
            let escaped = text.replace("\\'", "\\\\'").replace("'''", "\\'\\'\\'");
            out.push_str("  @description('''\n");
            for line in escaped.split('\n') {
                out.push_str(&format!("    {line}\n"));
            }
            out.push_str("  ''')\n");
        } else if text.contains('\'') {
            let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
            out.push_str(&format!("  @description(\"{escaped}\")\n"));
        } else if !text.is_empty() {
            out.push_str(&format!("  @description('{text}')\n"));
        }
        out.push_str(&format!(
            "  {}: {}\n",
            encode_key(field)?,
            encode_value(&field.value, "\n")?
        ));
    }
    out.push_str("}\n");
    Ok(out)
}

/// The data type an annotation line names, as `@number` or `@number('x')`.
fn type_annotation_name(line: &str) -> Option<&str> {
    let name_end = line.find(['(', ')', ' ', '\t', ':']).unwrap_or(line.len());
    let (name, rest) = line.split_at(name_end);
    (TYPE_ANNOTATIONS.contains(&name) && (rest.is_empty() || rest.starts_with('(')))
        .then(|| &name[1..])
}

/// The annotation line for a variable data type, None for the implicit string.
fn type_annotation(data_type: &str) -> Result<Option<String>> {
    match data_type {
        "" | "string" => Ok(None),
        "number" | "boolean" | "object" => Ok(Some(format!("@{data_type}"))),
        _ => Err(Invalid("unknown variable data type")),
    }
}

/// bru-lang `listitem`: `(alnum | "_" | "-")+`, where Ohm's `alnum` is a
/// Unicode letter or an ASCII digit.
pub fn valid_list_item(item: &str) -> bool {
    !item.is_empty()
        && item
            .chars()
            .all(|c| crate::unicode::is_bru_alnum(c) || c == '_' || c == '-')
}

fn encode_list(items: &[String], nl: &str) -> Result<String> {
    let mut out = format!("[{nl}");
    for item in items {
        if !valid_list_item(item) {
            return Err(Invalid(
                "Tags in BRU format must only contain letters, numbers, \"-\", \"_\".",
            ));
        }
        out.push_str(&format!("    {item}{nl}"));
    }
    out.push_str("  ]");
    Ok(out)
}

fn comment(s: &str) -> bool {
    s.starts_with('#') || s.starts_with("//")
}

fn outdent(text: &str, pad: &str) -> String {
    text.split('\n')
        .map(|line| {
            let line = line.trim_end_matches('\r');
            line.strip_prefix(pad).unwrap_or(line)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn encode_value(value: &str, nl: &str) -> Result<String> {
    if value.contains('\r') || value.starts_with("'''") {
        return Err(Unsupported("Bruno scalar delimiter or carriage return"));
    }
    if !value.contains('\n') {
        return Ok(value.to_owned());
    }
    if value.contains("'''") {
        return Err(Unsupported("embedded triple quote delimiter"));
    }
    Ok(format!(
        "'''{nl}    {}{nl}  '''",
        value.replace('\n', &format!("{nl}    "))
    ))
}

fn encode_key(f: &Field) -> Result<String> {
    if f.name.contains(['\n', '\r']) || f.name.starts_with('~') {
        return Err(Unsupported("invalid Bruno field name"));
    }
    let name = if f.name.contains([':', '"', '{', '}', ' ', '\t']) || comment(&f.name) {
        format!("\"{}\"", f.name.replace('"', "\\\""))
    } else {
        f.name.clone()
    };
    Ok(if f.enabled { name } else { format!("~{name}") })
}

fn pair(line: &str) -> Result<(&str, &str, String, bool)> {
    let enabled = !line.starts_with('~');
    let raw = line.strip_prefix('~').unwrap_or(line);
    let (key, value) = if let Some(quoted) = raw.strip_prefix('"') {
        let mut end = 0;
        loop {
            let idx = end
                + quoted[end..]
                    .find('"')
                    .ok_or(Invalid("unterminated quoted key"))?;
            end = idx + 1;
            if !quoted[..idx].ends_with('\\') {
                break;
            }
        }
        let tail = quoted[end..].trim_start();
        (
            &quoted[..end - 1],
            tail.strip_prefix(':').ok_or(Invalid("expected colon"))?,
        )
    } else {
        raw.split_once(':').ok_or(Invalid("expected key: value"))?
    };
    let key_source = line[..line.len() - value.len() - 1].trim_end();
    let name = if raw.starts_with('"') {
        key.replace("\\\"", "\"")
    } else {
        key.trim_end().to_owned()
    };
    Ok((key_source, value.trim_start(), name, enabled))
}

/// bru-lang's `list`: `[` and then a newline. `[a]` or `[]` on one line is
/// a plain string, not a list.
fn is_list(raw: &str) -> bool {
    raw.strip_prefix('[')
        .is_some_and(|rest| rest.starts_with('\n') || rest.starts_with("\r\n"))
}

impl<'a> Bru<'a> {
    fn parse(text: &'a str) -> Result<Self> {
        let mut blocks = vec![];
        let mut parent = None;
        let mut color = None;
        let mut secrets = vec![];
        let mut secrets_at = None;
        let mut lines = text.split_inclusive('\n');
        let mut pos = 0;
        while let Some(line) = lines.next() {
            let start = pos;
            pos += line.len();
            let line = line.trim();
            if line.is_empty() || comment(line) {
                continue;
            }
            if let Some(value) = line.strip_prefix("color:") {
                color = Some(value.trim().to_owned()).filter(|c| !c.is_empty());
                continue;
            }
            if let Some(name) = line.strip_prefix("extends:") {
                if parent.replace(name.trim().to_owned()).is_some() {
                    return Err(Unsupported("multiple environment parents"));
                }
                continue;
            }
            if line.starts_with("extends [") {
                return Err(Unsupported("environment parent lists"));
            }
            let (name, close) = if let Some(name) = line.strip_suffix('{') {
                (name.trim_end(), "}")
            } else if let Some(name) = line.strip_suffix('[') {
                (name.trim_end(), "]")
            } else {
                return Err(Invalid("expected Bruno block"));
            };
            if name.is_empty() || name.contains(char::is_whitespace) {
                return Err(Invalid("invalid block header"));
            }
            let inner_start = pos;
            let end = loop {
                let l = lines.next().ok_or(Invalid("unterminated Bruno block"))?;
                let offset = pos;
                pos += l.len();
                if l.trim_end() == close {
                    break offset;
                }
            };
            if name == "vars:secret" {
                secrets_at.get_or_insert(start);
                let mut lines = text[inner_start..end].lines().map(str::trim);
                while let Some(line) = lines.next() {
                    if line.starts_with('@') {
                        if line.contains("('''") && !line.contains("''')") {
                            lines.by_ref().find(|l| l.contains("''')"));
                        }
                    } else if !comment(line) {
                        secrets.extend(
                            line.split(',')
                                .map(str::trim)
                                .filter(|key| !key.is_empty() && !key.starts_with('@'))
                                .map(str::to_owned),
                        );
                    }
                }
            }
            if close == "}" {
                blocks.push(Block {
                    name,
                    start: start + text[start..].len() - text[start..].trim_start().len(),
                    inner: inner_start..end,
                });
            }
        }
        Ok(Self {
            text,
            blocks,
            nl: newline(text),
            parent,
            color,
            secrets,
            secrets_at,
            collection_order: false,
        })
    }

    fn parse_collection(text: &'a str) -> Result<Self> {
        let mut file = Self::parse(text)?;
        file.collection_order = true;
        Ok(file)
    }

    fn block(&self, name: &str) -> Result<Option<&Block<'a>>> {
        let mut matches = self.blocks.iter().filter(|b| b.name == name);
        let first = matches.next();
        if matches.next().is_some() {
            return Err(Unsupported("duplicate Bruno block"));
        }
        Ok(first)
    }

    fn http(&self) -> Result<&Block<'a>> {
        let mut blocks = self
            .blocks
            .iter()
            .filter(|b| METHODS.contains(&b.name) || b.name == "http");
        let first = blocks
            .next()
            .ok_or(Unsupported("expected an HTTP request"))?;
        if blocks.next().is_some() {
            return Err(Unsupported("multiple HTTP blocks"));
        }
        Ok(first)
    }

    fn content(&self, name: &str) -> Result<String> {
        let Some(b) = self.block(name)? else {
            return Ok(String::new());
        };
        let text = &self.text[b.inner.clone()];
        Ok(outdent(text.strip_suffix('\n').unwrap_or(text), "  "))
    }

    /// `docs = "docs" st* "{" nl* textblock tagend`: empty lines right after
    /// the brace are skipped, unlike lines holding spaces.
    fn docs(&self) -> Result<String> {
        let Some(b) = self.block("docs")? else {
            return Ok(String::new());
        };
        let mut text = &self.text[b.inner.clone()];
        while let Some(rest) = text
            .strip_prefix('\n')
            .or_else(|| text.strip_prefix("\r\n"))
        {
            text = rest;
        }
        Ok(outdent(text.strip_suffix('\n').unwrap_or(text), "  "))
    }

    fn rows(&self, name: &str) -> Result<Vec<Row>> {
        let described = matches!(
            name,
            "headers"
                | "params:query"
                | "params:path"
                | "query"
                | "vars"
                | "vars:pre-request"
                | "vars:post-response"
        );
        let upload = matches!(name, "body:multipart-form" | "body:file");
        let typed = matches!(name, "vars:pre-request" | "vars");
        let mut data_type = Description::Missing;
        let mut data_type_text = String::new();
        let mut annotations_start = None;
        let mut unknown = 0;
        let mut description = Description::Missing;
        let mut description_text = String::new();
        let mut rows = vec![];
        let Some(block) = self.block(name)? else {
            return Ok(rows);
        };
        let mut pos = block.inner.start;
        let mut annotations = 0;
        let mut lines = self.text[block.inner.clone()].split_inclusive('\n');
        while let Some(l) = lines.next() {
            let start = pos;
            pos += l.len();
            let line = l.trim();
            if line.is_empty() || comment(line) {
                continue;
            }
            // Decorators are independent lines, whereas @local: value is a variable.
            if line.starts_with('@')
                && !line
                    .split_once(':')
                    .is_some_and(|(key, _)| !key.contains('('))
            {
                annotations += 1;
                annotations_start.get_or_insert(start);
                if line
                    .split_once('(')
                    .is_some_and(|(_, arg)| arg.starts_with("'''") && !arg[3..].contains("'''"))
                {
                    loop {
                        let l = lines.next().ok_or(Invalid("unterminated annotation"))?;
                        pos += l.len();
                        if l.contains("'''") {
                            break;
                        }
                    }
                }
                // bru-lang matches the annotation's name, whatever its argument.
                if let Some(name) = type_annotation_name(line).filter(|_| typed) {
                    data_type_text = stored_data_type(name).to_owned();
                    data_type = if matches!(data_type, Description::Missing) {
                        Description::Line(start..pos)
                    } else {
                        Description::Protected
                    };
                } else if !(described
                    && (line == "@description" || line.starts_with("@description(")))
                {
                    unknown += 1;
                }
                if described && (line == "@description" || line.starts_with("@description(")) {
                    let annotation = self.text[start..pos].trim();
                    // The fork displays the first description. Preserve ambiguous
                    // or multiline annotations verbatim on unrelated edits.
                    if !matches!(description, Description::Missing) {
                        description = Description::Protected;
                    } else if let Some(mut value) = parse_description(annotation) {
                        if value.contains('\n') {
                            value = value.replace("\\'\\'\\'", "'''").replace("\\\\'", "\\'");
                        }
                        description_text = value;
                        description = if annotation.contains('\n') {
                            Description::Protected
                        } else {
                            Description::Line(start..pos)
                        };
                    } else {
                        description = Description::Protected;
                    }
                }
                continue;
            }
            let key_start = start + l.len() - l.trim_start().len();
            let (key, raw, name, enabled) = pair(line)?;
            let val_start = if raw.is_empty() {
                start + l.trim_end_matches(['\r', '\n']).len()
            } else {
                key_start + line.len() - raw.len()
            };
            let (value, val_end) = if raw == "'''" || raw == "[" {
                let delimiter = if raw == "[" { "]" } else { "'''" };
                let until = pos;
                let end = loop {
                    let l = lines
                        .next()
                        .ok_or(Invalid("unterminated multiline value"))?;
                    let end = pos;
                    pos += l.len();
                    if l.trim_start().starts_with(delimiter) {
                        break end;
                    }
                };
                let inner = &self.text[until..end];
                (
                    {
                        let mut text = outdent(inner.strip_suffix('\n').unwrap_or(inner), "    ");
                        if upload {
                            text.push_str(&self.text[end..pos].trim()[delimiter.len()..]);
                        }
                        text
                    },
                    end + self.text[end..pos].trim_end().len(),
                )
            } else {
                (raw.to_owned(), val_start + raw.len())
            };
            rows.push(Row {
                field: Field {
                    description: std::mem::take(&mut description_text),
                    name,
                    value,
                    enabled,
                    data_type: std::mem::take(&mut data_type_text),
                },
                line: start..pos,
                key: key_start..key_start + key.len(),
                value: val_start..val_end,
                annotations,
                description: std::mem::take(&mut description),
                data_type: std::mem::take(&mut data_type),
                annotations_start: annotations_start.take().unwrap_or(start),
                unknown: std::mem::take(&mut unknown),
            });
            annotations = 0;
        }
        if annotations != 0 {
            return Err(Invalid("annotation without field"));
        }
        Ok(rows)
    }

    /// The settings block's `omitHeaders: [ … ]` list; a plain value is no
    /// list and reads as none, as in bru-lang.
    fn omit_headers(&self) -> Result<Vec<String>> {
        let rows = self.rows("settings")?;
        let Some(row) = rows.iter().find(|r| r.field.name == "omitHeaders") else {
            return Ok(Vec::new());
        };
        if !is_list(&self.text[row.value.clone()]) {
            return Ok(Vec::new());
        }
        Ok(crate::normalize_omit_headers(row.field.value.lines()))
    }

    fn tags(&self) -> Result<Vec<String>> {
        let Some(row) = self
            .rows("meta")?
            .into_iter()
            .find(|r| r.field.name == "tags")
        else {
            return Ok(vec![]);
        };
        // bru-lang `list` needs `[` and a newline; `tags: [a]` on one line is a
        // plain string, which Bruno shows as no tags.
        if !is_list(&self.text[row.value.clone()]) {
            return Ok(vec![]);
        }
        Ok(row
            .field
            .value
            .lines()
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_owned)
            .collect())
    }

    fn set_tags(&self, edits: &mut Vec<Edit>, tags: &[String]) -> Result<()> {
        let row = self
            .rows("meta")?
            .into_iter()
            .find(|r| r.field.name == "tags");
        match row {
            Some(row) if row.unknown != 0 => Err(Unsupported("annotated tags")),
            Some(row) if tags.is_empty() => {
                edits.push((row.annotations_start..row.line.end, String::new()));
                Ok(())
            }
            Some(row) => {
                edits.push((row.value, encode_list(tags, self.nl)?));
                Ok(())
            }
            None if tags.is_empty() => Ok(()),
            None => {
                let line = format!("  tags: {}{}", encode_list(tags, self.nl)?, self.nl);
                if let Some(b) = self.block("meta")? {
                    let pos = b.inner.end;
                    edits.push((pos..pos, line));
                } else {
                    self.append(edits, "meta", line);
                }
                Ok(())
            }
        }
    }

    /// Whether a fields block holds nothing but rows, so emptying it may
    /// drop the block. Comments and annotations keep it.
    fn removable(&self, name: &str) -> Result<bool> {
        let Some(b) = self.block(name)? else {
            return Ok(true);
        };
        if self.text[b.inner.clone()]
            .lines()
            .any(|l| comment(l.trim()))
        {
            return Ok(false);
        }
        Ok(self
            .rows(name)?
            .iter()
            .all(|r| r.annotations == 0 && r.unknown == 0))
    }

    /// Remove a whole block with the blank line that separates it.
    fn remove_block(&self, edits: &mut Vec<Edit>, name: &str) -> Result<()> {
        let Some(b) = self.block(name)? else {
            return Ok(());
        };
        let text = self.text;
        let blank = |line: &str| line.trim().is_empty();
        let mut end = b.inner.end
            + text[b.inner.end..]
                .split_inclusive('\n')
                .next()
                .map_or(0, str::len);
        let mut start = text[..b.start].rfind('\n').map_or(0, |n| n + 1);
        if blank(&text[end..]) {
            // Last block: drop the blank lines above it instead.
            end = text.len();
            while start > 0 {
                let previous = text[..start - 1].rfind('\n').map_or(0, |n| n + 1);
                if !blank(&text[previous..start]) {
                    break;
                }
                start = previous;
            }
        } else if let Some(line) = text[end..].split_inclusive('\n').next() {
            if blank(line) {
                end += line.len();
            }
        }
        edits.push((start..end, String::new()));
        Ok(())
    }

    fn fields(&self, name: &str) -> Result<Vec<Field>> {
        Ok(self.rows(name)?.into_iter().map(|r| r.field).collect())
    }

    fn scalar(&self, block: &str, key: &str, default: &str) -> Result<String> {
        let mut rows = self
            .rows(block)?
            .into_iter()
            .filter(|r| r.field.name == key);
        let first = rows.next();
        if rows.next().is_some() {
            return Err(Unsupported("duplicate scalar"));
        }
        Ok(first
            .map(|r| r.field.value)
            .unwrap_or_else(|| default.to_owned()))
    }

    fn query(&self) -> Result<&'static str> {
        if self.block("query")?.is_some() {
            if self.block("params:query")?.is_some() {
                return Err(Unsupported("mixed legacy and current query blocks"));
            }
            return Ok("query");
        }
        Ok("params:query")
    }

    fn body_block(&self, mode: &str) -> Result<String> {
        let name = format!("body:{mode}");
        if mode == "json" && self.block(&name)?.is_none() && self.block("body")?.is_some() {
            return Ok("body".into());
        }
        Ok(name)
    }

    fn auth(&self, mode: &str) -> Result<Vec<Field>> {
        let keys = auth_keys(mode);
        if keys.is_empty() {
            return Ok(vec![]);
        }
        let mut fields = self.fields(&format!("auth:{mode}"))?;
        if mode == "oauth1" {
            for field in &mut fields {
                field.name = oauth1::from_bru(&field.name).into();
            }
        }
        fields.retain(|f| keys.contains(&f.name.as_str()));
        for f in &mut fields {
            if f.name == "placement" && f.value == "queryparams" {
                f.value = "query".into();
            }
        }
        Ok(fields)
    }

    fn append(&self, edits: &mut Vec<Edit>, name: &str, content: String) {
        let nl = self.nl;
        if let Some(rank) = collection_rank(name).filter(|_| self.collection_order) {
            let next = self
                .blocks
                .iter()
                .find(|b| collection_rank(b.name).is_some_and(|r| r > rank));
            if let Some(b) = next {
                let pos = self.text[..b.start].rfind('\n').map_or(0, |n| n + 1);
                edits.push((pos..pos, format!("{name} {{{nl}{content}}}{nl}{nl}")));
                return;
            }
        }
        let pos = self.text.len();
        let prefix = if self.text.is_empty() && edits.is_empty() {
            String::new()
        } else if self.text.ends_with('\n') {
            nl.to_owned()
        } else {
            nl.repeat(2)
        };
        edits.push((pos..pos, format!("{prefix}{name} {{{nl}{content}}}{nl}")));
    }

    fn set(&self, edits: &mut Vec<Edit>, block: &str, key: &str, new: &str) -> Result<()> {
        let value = encode_value(new, self.nl)?;
        if let Some(row) = self.rows(block)?.into_iter().find(|r| r.field.name == key) {
            edits.push((row.value, value));
        } else {
            let line = format!("  {key}: {value}{}", self.nl);
            if let Some(b) = self.block(block)? {
                let pos = b.inner.end;
                edits.push((pos..pos, line));
            } else {
                self.append(edits, block, line);
            }
        }
        Ok(())
    }

    fn set_text(&self, edits: &mut Vec<Edit>, name: &str, value: &str) -> Result<()> {
        let content = value
            .split('\n')
            .map(|line| format!("  {line}{}", self.nl))
            .collect();
        if let Some(b) = self.block(name)? {
            edits.push((b.inner.clone(), content));
        } else {
            self.append(edits, name, content);
        }
        Ok(())
    }

    fn set_fields(&self, edits: &mut Vec<Edit>, name: &str, fields: &[Field]) -> Result<()> {
        let rows = self.rows(name)?;
        let old: Vec<_> = rows.iter().map(|r| r.field.clone()).collect();
        let (keep, extra) = align(&old, fields);
        self.edit_rows(edits, name, rows, keep, extra)
    }

    fn edit_rows(
        &self,
        edits: &mut Vec<Edit>,
        name: &str,
        rows: Vec<Row>,
        keep: Vec<Option<&Field>>,
        extra: &[Field],
    ) -> Result<()> {
        let encode = |value: &str| match name {
            "body:multipart-form" | "body:file" => upload::encode(value, self.nl),
            _ => encode_value(value, self.nl),
        };
        for (row, field) in rows.into_iter().zip(keep) {
            let Some(field) = field else {
                // Descriptions and data types belong to the deleted row.
                // Other annotations may carry data the editor cannot show.
                if row.unknown != 0 || matches!(row.description, Description::Protected) {
                    return Err(Unsupported("deleting an annotated field"));
                }
                edits.push((row.annotations_start..row.line.end, String::new()));
                continue;
            };
            if field.data_type != row.field.data_type {
                let annotation = type_annotation(&field.data_type)?;
                match (&row.data_type, annotation) {
                    (Description::Missing, None) => {}
                    (Description::Missing, Some(annotation)) => {
                        let pos = row.annotations_start;
                        let indent = &self.text[row.line.start..row.key.start];
                        edits.push((pos..pos, format!("{indent}{annotation}{}", self.nl)));
                    }
                    (Description::Line(span), None) => edits.push((span.clone(), String::new())),
                    (Description::Line(span), Some(annotation)) => {
                        let original = &self.text[span.clone()];
                        let start = span.end - original.trim_start().len();
                        edits.push((start..start + original.trim().len(), annotation));
                    }
                    (Description::Protected, _) => {
                        return Err(Unsupported("multiple data type annotations"))
                    }
                }
            }
            if field.description != row.field.description {
                let annotation = description_line(&field.description)?;
                match row.description {
                    Description::Missing => {
                        let pos = row.line.start;
                        let indent = &self.text[pos..row.key.start];
                        edits.push((pos..pos, format!("{indent}{annotation}{}", self.nl)));
                    }
                    Description::Line(span) if field.description.is_empty() => {
                        edits.push((span, String::new()));
                    }
                    Description::Line(span) => {
                        let original = &self.text[span.clone()];
                        let start = span.end - original.trim_start().len();
                        edits.push((start..start + original.trim().len(), annotation));
                    }
                    Description::Protected => {
                        return Err(Unsupported("ambiguous or multiline description annotation"))
                    }
                }
            }
            if field.name != row.field.name || field.enabled != row.field.enabled {
                if name != "vars" && row.unknown != 0 && field.name != row.field.name {
                    return Err(Unsupported("reordering annotated fields"));
                }
                edits.push((row.key, encode_key(field)?));
            }
            if field.value != row.field.value {
                edits.push((row.value, encode(&field.value)?));
            }
        }
        if !extra.is_empty() {
            let mut added = String::new();
            for field in extra {
                if let Some(annotation) = type_annotation(&field.data_type)? {
                    added.push_str(&format!("  {annotation}{}", self.nl));
                }
                if !field.description.is_empty() {
                    added.push_str(&format!(
                        "  {}{}",
                        description_line(&field.description)?,
                        self.nl
                    ));
                }
                added.push_str(&format!(
                    "  {}: {}{}",
                    encode_key(field)?,
                    encode(&field.value)?,
                    self.nl
                ));
            }
            if let Some(b) = self.block(name)? {
                let pos = b.inner.end;
                edits.push((pos..pos, added));
            } else {
                self.append(edits, name, added);
            }
        }
        Ok(())
    }
}

/// The `example` blocks of a request file: each one's lines (from its
/// header line to the line break after its closing brace) and its inner
/// text.
pub(super) fn example_blocks(text: &str) -> Result<Vec<(Range<usize>, Range<usize>)>> {
    let file = Bru::parse(text)?;
    Ok(file
        .blocks
        .iter()
        .filter(|b| b.name == "example")
        .map(|b| {
            let start = text[..b.start].rfind('\n').map_or(0, |n| n + 1);
            let end = text[b.inner.end..]
                .find('\n')
                .map_or(text.len(), |n| b.inner.end + n + 1);
            (start..end, b.inner.clone())
        })
        .collect())
}

pub(super) fn request(text: &str) -> Result<Request> {
    let file = Bru::parse(text)?;
    let kind = file.scalar("meta", "type", "http")?;
    check_protocol(&kind)?;
    if !matches!(kind.as_str(), "http" | "graphql") {
        return Err(Unsupported("expected HTTP or GraphQL meta.type"));
    }
    let http = file.http()?.name;
    let method = if http == "http" {
        file.scalar(http, "method", "")?
    } else {
        http.into()
    };
    if method.is_empty() {
        return Err(Invalid("missing HTTP method"));
    }
    let mut body_type = file.scalar(http, "body", "none")?;
    if kind == "graphql" && body_type == "none" {
        body_type = kind;
    }
    let graphql = if body_type == "graphql" {
        Graphql {
            query: file.content("body:graphql")?,
            variables: file.content("body:graphql:vars")?,
            operation_name: file.scalar(http, "operationName", "")?,
        }
    } else {
        Graphql::default()
    };
    let (multipart, binary) = upload::read(&file, &body_type)?;
    let body = if raw(&body_type) {
        file.content(&file.body_block(&body_type)?)?
    } else {
        String::new()
    };
    let mut inactive_bodies = std::collections::BTreeMap::new();
    for mode in RAW_BODY_MODES.into_iter().filter(|m| *m != body_type) {
        let block = file.body_block(mode)?;
        if file.block(&block)?.is_some() {
            inactive_bodies.insert(mode.to_owned(), file.content(&block)?);
        }
    }
    let auth_type = file.scalar(http, "auth", "none")?;
    let mut settings = Settings::read(file.block("settings")?.is_some(), |key| {
        file.scalar("settings", key, "")
    })?;
    settings.omit_headers = file.omit_headers()?;
    let mut oauth2_params = Vec::new();
    for (block, kind, send_in) in crate::OAUTH2_PARAM_BLOCKS {
        for field in file.fields(block)? {
            oauth2_params.push(crate::OAuth2Param {
                kind: kind.into(),
                send_in: send_in.into(),
                name: field.name,
                value: field.value,
                enabled: field.enabled,
            });
        }
    }
    Ok(Request {
        oauth2_params,
        settings,
        docs: file.docs()?,
        tags: file.tags()?,
        name: file.scalar("meta", "name", "")?,
        method: method.to_ascii_uppercase(),
        url: file.scalar(http, "url", "")?,
        headers: file.fields("headers")?,
        params: file.fields(file.query()?)?,
        path_params: file.fields("params:path")?,
        assertions: file.fields("assert")?,
        graphql,
        form: if body_type == "formUrlEncoded" {
            file.fields("body:form-urlencoded")?
        } else {
            vec![]
        },
        multipart,
        binary,
        body_type,
        body,
        inactive_bodies,
        auth: file.auth(&auth_type)?,
        auth_type,
        vars: file.fields("vars:pre-request")?,
        post_vars: file.fields("vars:post-response")?,
        pre_script: file.content("script:pre-request")?,
        post_script: file.content("script:post-response")?,
        tests: file.content("tests")?,
    })
}

pub(super) fn environment(text: &str, editing: bool) -> Result<scope::Environment> {
    let file = Bru::parse(text)?;
    if editing
        && file
            .blocks
            .iter()
            .any(|b| METHODS.contains(&b.name) || b.name == "meta")
    {
        return Err(Invalid("expected a Bruno environment"));
    }
    let fields = file.fields("vars")?;
    // bru-lang lists the rows of each block in block order.
    let vars_at = file.block("vars")?.map(|b| b.start);
    let secrets_first = matches!((file.secrets_at, vars_at), (Some(s), Some(v)) if s < v);
    let secrets: Vec<String> = file
        .secrets
        .into_iter()
        .filter_map(|key| {
            if let Some(name) = key.strip_prefix('~') {
                editing.then(|| name.to_owned())
            } else {
                Some(key)
            }
        })
        .collect();
    let slot = if secrets_first { 0 } else { fields.len() };
    Ok(scope::Environment {
        secret_slots: vec![slot; secrets.len()],
        fields,
        parent: file.parent,
        color: file.color,
        secrets,
    })
}

/// The `vars:secret` names of an environment as written, a disabled one
/// still with its `~`.
pub(super) fn environment_secret_rows(text: &str) -> Result<Vec<String>> {
    Ok(Bru::parse(text)?.secrets)
}

pub(super) fn edit_environment(
    text: &str,
    fields: &[Option<Field>],
    extra: &[Field],
) -> Result<String> {
    let file = Bru::parse(text)?;
    let rows = file.rows("vars")?;
    let keep = fields.iter().map(Option::as_ref).collect();
    let mut edits = Vec::new();
    file.edit_rows(&mut edits, "vars", rows, keep, extra)?;
    apply(text, edits)
}

/// Put the rows of `block` in the order `perm` gives (`perm[k]` is the row
/// that comes k-th). Each row moves whole: its annotation lines and the
/// comment and blank lines above it go with it (B20's drag reorder).
pub(super) fn reorder_rows(text: &str, block: &str, perm: &[usize]) -> Result<String> {
    let file = Bru::parse(text)?;
    let rows = file.rows(block)?;
    let inner = file
        .block(block)?
        .ok_or(Invalid("missing variables block"))?
        .inner
        .clone();
    if rows.len() != perm.len() {
        return Err(Unsupported("reordering variables"));
    }
    let mut bounds = vec![inner.start];
    bounds.extend(rows.iter().map(|row| row.line.end));
    let chunks: Vec<&str> = bounds.windows(2).map(|w| &text[w[0]..w[1]]).collect();
    if chunks.iter().any(|chunk| !chunk.ends_with('\n')) {
        return Err(Unsupported("reordering variables"));
    }
    let mut out = text[..inner.start].to_owned();
    for &i in perm {
        out.push_str(chunks.get(i).ok_or(Invalid("missing environment row"))?);
    }
    out.push_str(&text[*bounds.last().unwrap_or(&inner.start)..]);
    Ok(out)
}

pub(super) fn set_meta(text: &str, name: Option<&str>, seq: Option<usize>) -> Result<String> {
    let file = Bru::parse(text)?;
    let mut edits = Vec::new();
    let seq = seq.map(|n| n.to_string());
    let changes = [("name", name), ("seq", seq.as_deref())];
    if file.block("meta")?.is_some() {
        for (key, value) in changes {
            if let Some(value) = value {
                file.set(&mut edits, "meta", key, value)?;
            }
        }
    } else {
        let mut content = String::new();
        for (key, value) in changes {
            if let Some(value) = value {
                content += &format!("  {key}: {}{}", encode_value(value, file.nl)?, file.nl);
            }
        }
        // Bruno writes meta first. Keep any leading comments above it.
        let pos = file.blocks.first().map_or(text.len(), |b| b.start);
        let gap = if pos == text.len() && !text.is_empty() && !text.ends_with('\n') {
            file.nl
        } else {
            ""
        };
        let tail = if pos < text.len() { file.nl } else { "" };
        edits.push((
            pos..pos,
            format!("{gap}meta {{{}{content}}}{}{tail}", file.nl, file.nl),
        ));
    }
    apply(text, edits)
}

pub(super) fn scope(text: &str) -> Result<Scope> {
    let file = Bru::parse(text)?;
    let auth_type = file.scalar("auth", "mode", "inherit")?;
    Ok(Scope {
        docs: file.content("docs").unwrap_or_default(),
        post_vars: file.fields("vars:post-response")?,
        vars: file.fields("vars:pre-request")?,
        headers: file.fields("headers")?,
        auth: file.auth(&auth_type)?,
        auth_type,
        pre_script: file.content("script:pre-request")?,
        post_script: file.content("script:post-response")?,
        tests: file.content("tests")?,
    })
}

/// The tags of a folder.bru's `meta` block.
pub(super) fn folder_tags(text: &str) -> Result<Vec<String>> {
    Bru::parse(text)?.tags()
}

/// Replace the tags of a folder.bru's `meta` block.
pub(super) fn edit_tags(text: &str, tags: &[String]) -> Result<String> {
    let file = Bru::parse(text)?;
    let mut edits = vec![];
    file.set_tags(&mut edits, tags)?;
    apply(text, edits)
}

pub(super) fn edit_collection_settings(text: &str, old: &Scope, new: &Scope) -> Result<String> {
    let file = Bru::parse_collection(text)?;
    let mut edits = Vec::new();
    // jsonToCollectionBru writes a block only when it has content.
    let mut emptied = Vec::new();
    for (name, before, after) in [
        ("headers", &old.headers, &new.headers),
        ("vars:pre-request", &old.vars, &new.vars),
        ("vars:post-response", &old.post_vars, &new.post_vars),
    ] {
        if before != after {
            if after.is_empty() && file.removable(name)? {
                emptied.push(name);
            } else {
                file.set_fields(&mut edits, name, after)?;
            }
        }
    }
    for (name, before, after) in [
        ("script:pre-request", &old.pre_script, &new.pre_script),
        ("script:post-response", &old.post_script, &new.post_script),
        ("tests", &old.tests, &new.tests),
        ("docs", &old.docs, &new.docs),
    ] {
        if before != after {
            if after.is_empty() {
                emptied.push(name);
            } else {
                file.set_text(&mut edits, name, after)?;
            }
        }
    }
    let mut output = apply(text, edits)?;
    // One block at a time, so the blank lines between neighbours are
    // removed once.
    for name in emptied {
        let file = Bru::parse_collection(&output)?;
        let mut edits = Vec::new();
        file.remove_block(&mut edits, name)?;
        output = apply(&output, edits)?;
    }
    Ok(output)
}

pub(super) fn edit(text: &str, old: &Request, new: &Request) -> Result<String> {
    let mut out = edit_without_omit_headers(text, old, new)?;
    if old.oauth2_params != new.oauth2_params {
        out = set_oauth2_params(&out, &new.oauth2_params)?;
    }
    if old.settings.omit_headers == new.settings.omit_headers {
        return Ok(out);
    }
    set_omit_headers(&out, &new.settings.omit_headers)
}

/// Write the OAuth 2.0 additional parameters as jsonToBru does: one block
/// per request kind and placement, nameless rows left out, no block when
/// it has no rows; blocks already in the file are edited in place and new
/// ones go after the `auth:oauth2` block.
fn set_oauth2_params(text: &str, params: &[crate::OAuth2Param]) -> Result<String> {
    let file = Bru::parse(text)?;
    let nl = file.nl;
    let mut edits = vec![];
    let mut added = String::new();
    for (block, kind, send_in) in crate::OAUTH2_PARAM_BLOCKS {
        let rows: Vec<Field> = params
            .iter()
            .filter(|p| p.kind == kind && p.send_in == send_in && !p.name.is_empty())
            .map(|p| Field {
                name: p.name.clone(),
                value: p.value.clone(),
                enabled: p.enabled,
                ..Field::default()
            })
            .collect();
        if file.block(block)?.is_some() {
            if file.fields(block)? == rows {
                continue;
            }
            if rows.is_empty() {
                if file
                    .rows(block)?
                    .iter()
                    .any(|r| r.unknown != 0 || r.annotations != 0)
                {
                    return Err(Unsupported("removing annotated OAuth parameters"));
                }
                file.remove_block(&mut edits, block)?;
            } else {
                file.set_fields(&mut edits, block, &rows)?;
            }
        } else if !rows.is_empty() {
            added += &format!("{nl}{block} {{{nl}");
            for row in &rows {
                added += &format!(
                    "  {}: {}{nl}",
                    encode_key(row)?,
                    encode_value(&row.value, nl)?
                );
            }
            added += &format!("}}{nl}");
        }
    }
    if !added.is_empty() {
        match file.block("auth:oauth2")? {
            Some(b) => {
                // After the block's closing line.
                let end = text[b.inner.end..]
                    .find('\n')
                    .map_or(text.len(), |i| b.inner.end + i + 1);
                if end == text.len() && !text.ends_with('\n') {
                    added.insert_str(0, nl);
                }
                edits.push((end..end, added));
            }
            None => {
                let prefix = if text.is_empty() || text.ends_with('\n') {
                    ""
                } else {
                    nl
                };
                let at = text.len();
                edits.push((at..at, format!("{prefix}{added}")));
            }
        }
    }
    apply(text, edits)
}

/// Write Bruno's `omitHeaders` list as jsonToBru does: `omitHeaders: [`,
/// one name per line, `]`, last in the settings block; no list when empty.
fn set_omit_headers(text: &str, names: &[String]) -> Result<String> {
    let file = Bru::parse(text)?;
    let nl = file.nl;
    let names = crate::normalize_omit_headers(names.iter().map(String::as_str));
    if names.iter().any(|n| {
        !n.chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    }) {
        // bru-lang's list items take letters, digits, `_` and `-` only.
        return Err(Unsupported("a header name bru-lang cannot list"));
    }
    let mut list = String::new();
    if !names.is_empty() {
        list = format!("  omitHeaders: [{nl}");
        for name in &names {
            list += &format!("    {name}{nl}");
        }
        list += &format!("  ]{nl}");
    }
    let rows = file.rows("settings")?;
    let mut edits = vec![];
    if let Some(row) = rows.iter().find(|r| r.field.name == "omitHeaders") {
        if row.unknown != 0 || row.annotations != 0 {
            return Err(Unsupported("an annotated omitHeaders list"));
        }
        // The row's lines end after its `]` line (or its value).
        let end = text[row.line.end..]
            .find('\n')
            .filter(|_| !text[row.line.start..row.line.end].ends_with('\n'))
            .map_or(row.line.end, |i| row.line.end + i + 1);
        edits.push((row.line.start..end, list));
    } else if names.is_empty() {
        return Ok(text.to_owned());
    } else if let Some(block) = file.block("settings")? {
        let at = block.inner.end;
        edits.push((at..at, list));
    } else {
        file.append(&mut edits, "settings", list);
    }
    apply(text, edits)
}

fn edit_without_omit_headers(text: &str, old: &Request, new: &Request) -> Result<String> {
    let file = Bru::parse(text)?;
    let http = file.http()?;
    let mut edits = vec![];
    let same_settings = Settings {
        omit_headers: Vec::new(),
        ..old.settings.clone()
    } == Settings {
        omit_headers: Vec::new(),
        ..new.settings.clone()
    };
    let no_block = file.block("settings")?.is_none();
    // A file with no settings block that gains an omitHeaders list gets the
    // whole block jsonToBru writes (encodeUrl, timeout), so the block reads
    // back as the same settings (a block without a timeout reads as 0).
    let gains_list = no_block
        && old.settings.omit_headers != new.settings.omit_headers
        && !crate::normalize_omit_headers(new.settings.omit_headers.iter().map(String::as_str))
            .is_empty();
    if !same_settings || gains_list {
        let mut fields = file.fields("settings")?;
        let before = &old.settings;
        let after = &new.settings;
        for (key, changed, value) in [
            (
                "encodeUrl",
                before.encode_url != after.encode_url || gains_list,
                after.encode_url.to_string(),
            ),
            (
                "timeout",
                before.timeout_ms != after.timeout_ms || (after.timeout_ms.is_none() && no_block),
                timeout_text(after.timeout_ms),
            ),
            (
                "maxRedirects",
                before.max_redirects != after.max_redirects,
                after.max_redirects.to_string(),
            ),
            (
                "followRedirects",
                before.follow_redirects != after.follow_redirects,
                after.follow_redirects.to_string(),
            ),
            (
                "forwardAuthorizationHeader",
                before.forward_authorization != after.forward_authorization,
                after.forward_authorization.to_string(),
            ),
        ] {
            if !changed {
                continue;
            }
            if let Some(item) = fields.iter_mut().find(|f| f.name == key) {
                item.value = value;
            } else {
                fields.push(Field {
                    name: key.into(),
                    value,
                    ..Field::default()
                });
            }
        }
        file.set_fields(&mut edits, "settings", &fields)?;
    }
    if old.name != new.name {
        file.set(&mut edits, "meta", "name", &new.name)?;
    }
    if (old.body_type == "graphql") != (new.body_type == "graphql") {
        let kind = if new.body_type == "graphql" {
            "graphql"
        } else {
            "http"
        };
        file.set(&mut edits, "meta", "type", kind)?;
    }
    if new.body_type == "graphql" {
        let before = &old.graphql;
        let after = &new.graphql;
        for (name, from, to) in [
            ("body:graphql", &before.query, &after.query),
            ("body:graphql:vars", &before.variables, &after.variables),
        ] {
            if old.body_type != "graphql"
                && file.block(name)?.is_some()
                && file.content(name)? != *to
            {
                return Err(Unsupported("would overwrite an inactive GraphQL body"));
            }
            if from != to {
                file.set_text(&mut edits, name, to)?;
            }
        }
        if file.scalar(http.name, "operationName", "")? != after.operation_name {
            file.set(
                &mut edits,
                http.name,
                "operationName",
                &after.operation_name,
            )?;
        }
    }
    if old.method != new.method {
        let lower = new.method.to_ascii_lowercase();
        if http.name == "http" || !METHODS.contains(&lower.as_str()) {
            if http.name != "http" {
                if file
                    .rows(http.name)?
                    .iter()
                    .any(|r| r.field.name == "method")
                {
                    return Err(Unsupported("conflicting method field"));
                }
                edits.push((http.start..http.start + http.name.len(), "http".into()));
            }
            file.set(&mut edits, http.name, "method", &new.method)?;
        } else {
            edits.push((http.start..http.start + http.name.len(), lower));
        }
    }
    for (key, before, after) in [
        ("url", &old.url, &new.url),
        ("body", &old.body_type, &new.body_type),
        ("auth", &old.auth_type, &new.auth_type),
    ] {
        if before != after {
            file.set(&mut edits, http.name, key, after)?;
        }
    }
    for (name, before, after) in [
        ("headers", &old.headers, &new.headers),
        (file.query()?, &old.params, &new.params),
        ("params:path", &old.path_params, &new.path_params),
        ("vars:pre-request", &old.vars, &new.vars),
        ("vars:post-response", &old.post_vars, &new.post_vars),
        ("assert", &old.assertions, &new.assertions),
    ] {
        if before != after {
            file.set_fields(&mut edits, name, after)?;
        }
    }
    for (name, before, after) in [
        ("script:pre-request", &old.pre_script, &new.pre_script),
        ("script:post-response", &old.post_script, &new.post_script),
        ("tests", &old.tests, &new.tests),
    ] {
        if before != after {
            file.set_text(&mut edits, name, after)?;
        }
    }
    if old.tags != new.tags {
        file.set_tags(&mut edits, &new.tags)?;
    }
    if old.docs != new.docs {
        if new.docs.is_empty() {
            file.remove_block(&mut edits, "docs")?;
        } else {
            file.set_text(&mut edits, "docs", &new.docs)?;
        }
    }
    upload::edit(&file, &mut edits, old, new)?;
    if new.body_type == "formUrlEncoded" && (old.body_type != new.body_type || old.form != new.form)
    {
        let block = "body:form-urlencoded";
        if old.body_type != new.body_type
            && file.block(block)?.is_some()
            && file.fields(block)? != new.form
        {
            return Err(Unsupported("would overwrite a stored inactive form"));
        }
        file.set_fields(&mut edits, block, &new.form)?;
    }
    if raw(&new.body_type) && (old.body_type != new.body_type || old.body != new.body) {
        let block = file.body_block(&new.body_type)?;
        // A block the editor did not show (not read as an inactive body).
        if old.body_type != new.body_type
            && !old.inactive_bodies.contains_key(&new.body_type)
            && file.block(&block)?.is_some()
            && file.content(&block)? != new.body
        {
            return Err(Unsupported("would overwrite a stored inactive body"));
        }
        file.set_text(&mut edits, &block, &new.body)?;
    }
    // The other raw modes' own text, kept apart as Bruno's body.json,
    // body.xml… are.
    for mode in RAW_BODY_MODES.into_iter().filter(|m| *m != new.body_type) {
        if let Some(text) = new.inactive_bodies.get(mode) {
            if old.raw_body(mode) != Some(text.as_str()) {
                file.set_text(&mut edits, &file.body_block(mode)?, text)?;
            }
        }
    }
    set_auth(&file, &mut edits, old, new)?;
    apply(text, edits)
}

fn set_auth(file: &Bru<'_>, edits: &mut Vec<Edit>, old: &Request, new: &Request) -> Result<()> {
    if (old.auth_type != new.auth_type || old.auth != new.auth)
        && !auth_keys(&new.auth_type).is_empty()
    {
        let block = format!("auth:{}", new.auth_type);
        if old.auth_type != new.auth_type
            && !file.fields(&block)?.is_empty()
            && file.auth(&new.auth_type)? != new.auth
        {
            return Err(Unsupported(
                "would overwrite stored inactive authentication",
            ));
        }
        let mut fields = new.auth.clone();
        for f in &mut fields {
            if new.auth_type == "oauth1" {
                f.name = oauth1::to_bru(&f.name).into();
            } else if f.name == "placement" && f.value == "query" {
                f.value = "queryparams".into();
            }
        }
        if file.fields(&block)?.iter().any(|f| {
            let name = if new.auth_type == "oauth1" {
                oauth1::from_bru(&f.name)
            } else {
                &f.name
            };
            !auth_keys(&new.auth_type).contains(&name)
        }) {
            for f in &fields {
                if !file.fields(&block)?.contains(f) {
                    file.set(edits, &block, &f.name, &f.value)?;
                }
            }
        } else if new.auth_type == "ntlm" && file.block(&block)?.is_none() {
            // jsonToBru ends a new ntlm block with a blank line.
            let nl = file.nl;
            let mut content = String::new();
            for f in &fields {
                content.push_str(&format!(
                    "  {}: {}{nl}",
                    encode_key(f)?,
                    encode_value(&f.value, nl)?
                ));
            }
            content.push_str(nl);
            file.append(edits, &block, content);
        } else {
            file.set_fields(edits, &block, &fields)?;
        }
    }
    Ok(())
}

pub(super) fn edit_collection_auth(text: &str, old: &Request, new: &Request) -> Result<String> {
    let file = Bru::parse_collection(text)?;
    let mut edits = vec![];
    if old.auth_type != new.auth_type {
        // Never leave credentials from the previous active mode in the file.
        if !auth_keys(&old.auth_type).is_empty() {
            let name = format!("auth:{}", old.auth_type);
            if let Some(block) = file.block(&name)? {
                let rows = file.rows(&name)?;
                if rows.len() != old.auth.len() || rows.iter().any(|r| r.annotations != 0) {
                    return Err(Unsupported("removing collection auth with extra metadata"));
                }
                if text[block.inner.clone()].lines().any(|l| comment(l.trim())) {
                    file.set_fields(&mut edits, &name, &[])?;
                } else {
                    file.remove_block(&mut edits, &name)?;
                }
            }
        }
        file.set(&mut edits, "auth", "mode", &new.auth_type)?;
    }
    set_auth(&file, &mut edits, old, new)?;
    apply(text, edits)
}

/// The names of the file's top-level blocks, in file order (B22: the
/// migration to YML refuses blocks it cannot carry over).
pub(super) fn block_names(text: &str) -> Result<Vec<String>> {
    Ok(Bru::parse(text)?
        .blocks
        .iter()
        .map(|b| b.name.to_owned())
        .collect())
}

/// B22: the parts of a gRPC or WebSocket request that its own editor
/// does not write, and the auth it names, read for the migration.
pub(super) struct ProtocolParts {
    pub vars: Vec<Field>,
    pub post_vars: Vec<Field>,
    pub assertions: Vec<Field>,
    pub post_script: String,
    pub tests: String,
    /// The `auth` key of the `grpc`/`ws` block.
    pub auth_mode: String,
    /// The keys of that mode's `auth:<mode>` block.
    pub auth_keys: Vec<String>,
}

pub(super) fn protocol_parts(text: &str, block: &str) -> Result<ProtocolParts> {
    let file = Bru::parse(text)?;
    let auth_mode = file.scalar(block, "auth", "")?;
    let auth_keys = file
        .rows(&format!("auth:{auth_mode}"))?
        .into_iter()
        .map(|r| r.field.name)
        .collect();
    Ok(ProtocolParts {
        vars: file.fields("vars:pre-request")?,
        post_vars: file.fields("vars:post-response")?,
        assertions: file.fields("assert")?,
        post_script: file.content("script:post-response")?,
        tests: file.content("tests")?,
        auth_mode,
        auth_keys,
    })
}

/// The `meta` block's name and sequence text.
pub(super) fn meta_name_seq(text: &str) -> Result<(String, String)> {
    let file = Bru::parse(text)?;
    Ok((
        file.scalar("meta", "name", "")?,
        file.scalar("meta", "seq", "")?,
    ))
}

/// The `meta` block's type, http when it names none.
pub(super) fn meta_type(text: &str) -> Result<String> {
    Bru::parse(text)?.scalar("meta", "type", "http")
}
