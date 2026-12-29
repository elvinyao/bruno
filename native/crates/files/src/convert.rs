//! B22: Bruno's "Migrate to YML" for single files. Each function turns the
//! text of one `.bru` file into the text of its OpenCollection YAML
//! counterpart with the YAML writers the editor saves with, then reads the
//! result back and refuses when it does not hold the same data, so a file
//! is never converted with something left behind.
use super::*;

/// Request blocks a `.yml` request carries over. Others (an unknown block)
/// would be dropped, so the file is refused.
fn request_block(name: &str) -> bool {
    bru_block(name)
        || matches!(
            name,
            "http"
                | "query"
                | "params:query"
                | "params:path"
                | "body"
                | "body:json"
                | "body:text"
                | "body:xml"
                | "body:sparql"
                | "body:graphql"
                | "body:graphql:vars"
                | "body:form-urlencoded"
                | "body:multipart-form"
                | "body:file"
                | "assert"
                | "settings"
                | "example"
        )
        || bru::METHODS.contains(&name)
}

/// Blocks a folder, the collection and a request share.
fn bru_block(name: &str) -> bool {
    matches!(
        name,
        "meta"
            | "headers"
            | "auth"
            | "vars"
            | "vars:pre-request"
            | "vars:post-response"
            | "script:pre-request"
            | "script:post-response"
            | "tests"
            | "docs"
    ) || name
        .strip_prefix("auth:")
        .is_some_and(|mode| !auth_keys(mode).is_empty() || mode.starts_with("oauth2:"))
}

fn check_blocks(text: &str, known: fn(&str) -> bool) -> Result<()> {
    for name in bru::block_names(text)? {
        if !known(&name) {
            return Err(Unsupported("a block with no YML form"));
        }
    }
    Ok(())
}

/// A `.bru` file's `meta` name and sequence text.
pub fn bru_meta(bru_text: &str) -> Result<(String, String)> {
    bru::meta_name_seq(strip_bom(bru_text))
}

/// A `.bru` request's `meta.type` (http when missing).
pub fn bru_kind(bru_text: &str) -> Result<String> {
    bru::meta_type(strip_bom(bru_text))
}

/// The sequence a `.bru` `meta.seq` reads as: bruToJson's `Number(seq)`,
/// 1 when it is missing or not a number.
pub fn seq_of(raw: &str) -> usize {
    raw.trim()
        .parse::<usize>()
        .ok()
        .filter(|n| *n > 0)
        .unwrap_or(1)
}

/// The `.yml` text of an HTTP or GraphQL `.bru` request. `rewrite` changes
/// the scripts and tests on the way (the migration drops the `.bru` of
/// `bru.runRequest("x.bru")` paths).
pub fn request_to_yml(bru_text: &str, rewrite: impl Fn(&str) -> String) -> Result<String> {
    let text = strip_bom(bru_text);
    check_blocks(text, request_block)?;
    let mut request = bru::request(text)?;
    request.pre_script = rewrite(&request.pre_script);
    request.post_script = rewrite(&request.post_script);
    request.tests = rewrite(&request.tests);
    let (_, seq) = bru::meta_name_seq(text)?;
    let seq = seq_of(&seq);
    let yml_path = Path::new("request.yml");
    // The seed holds the name, method and URL already, so they are written
    // as Bruno's YAML writer writes them (plain where they can be).
    let one_line = |t: &str| !t.contains(['\n', '\r']);
    let seed =
        if request.body_type != "graphql" && one_line(&request.name) && one_line(&request.url) {
            format!(
                "info:\n  name: {}\n  type: http\n  seq: {seq}\n\nhttp:\n  method: {}\n  url: {}\n",
                yaml_text::inline(&request.name, false),
                yaml_text::inline(&request.method.to_ascii_uppercase(), false),
                yaml_text::inline(&request.url, false),
            )
        } else {
            format!(
            "info:\n  name: ''\n  type: http\n  seq: {seq}\n\nhttp:\n  method: GET\n  url: ''\n"
        )
        };
    let doc = Document {
        path: yml_path.to_owned(),
        original: yaml::request(&seed)?,
        source: seed,
        request: request.clone(),
    };
    let mut output = doc.render_as_is()?;
    let examples = example::parse_examples(Path::new("request.bru"), text)?;
    if !examples.is_empty() {
        output = example::edit_examples(yml_path, &output, &examples)?;
    }
    // Read it back: the same request (a .yml keeps only the active body,
    // as Bruno's OpenCollection files do) and the same examples.
    let mut back = yaml::request(&output)?;
    back.inactive_bodies.clone_from(&request.inactive_bodies);
    let mut expected = request;
    expected.oauth2_params = normalize_oauth2_params(&expected.oauth2_params);
    for param in &mut expected.oauth2_params {
        param.enabled = true;
    }
    if back.auth_type == "oauth2" {
        back.auth
            .sort_by_key(|f| expected.auth.iter().position(|e| e.name == f.name));
    }
    if back != expected && back != assertions_trimmed(&expected) {
        return Err(Unsupported("the request would change in YML"));
    }
    let back_examples = example::parse_examples(yml_path, &output)?;
    // OpenCollection stores an example's method in capitals.
    let plain = |e: &Example| {
        let mut e = example::normalized(e);
        e.request.method = e.request.method.to_ascii_uppercase();
        e
    };
    let want: Vec<Example> = examples.iter().map(plain).collect();
    let got: Vec<Example> = back_examples.iter().map(plain).collect();
    if want != got {
        return Err(Unsupported("the request's examples would change in YML"));
    }
    if yaml::set_meta(&output, None, Some(seq))? != output {
        return Err(Unsupported("the request's sequence would change in YML"));
    }
    Ok(output)
}

/// Write `scope` and `tags` into YAML `seed` (a folder.yml or
/// opencollection.yml text), checking that it reads back.
fn scope_into_yaml(seed: &str, scope: &Scope, tags: Option<&[String]>) -> Result<String> {
    let old = yaml::scope(seed)?;
    let settings = Scope {
        auth_type: old.auth_type.clone(),
        auth: old.auth.clone(),
        ..scope.clone()
    };
    let mut output = yaml::edit_collection_settings(seed, &old, &settings)?;
    let auth = |s: &Scope| Request {
        auth_type: s.auth_type.clone(),
        auth: s.auth.clone(),
        ..Default::default()
    };
    if auth(&old) != auth(scope) {
        output = yaml::edit_collection_auth(&output, &auth(&old), &auth(scope))?;
    }
    if let Some(tags) = tags {
        if yaml::folder_tags(&output)? != tags {
            output = yaml::edit_tags(&output, tags)?;
        }
    }
    let mut back = yaml::scope(&output)?;
    if back.auth_type == "oauth2" {
        back.auth
            .sort_by_key(|f| scope.auth.iter().position(|e| e.name == f.name));
    }
    if back != *scope {
        return Err(Unsupported("the settings would change in YML"));
    }
    if let Some(tags) = tags {
        if yaml::folder_tags(&output)? != tags {
            return Err(Unsupported("the tags would change in YML"));
        }
    }
    Ok(output)
}

/// A folder's scripts, headers, variables, auth and docs, its `meta`
/// name, sequence text and tags, read from folder.bru text.
pub struct BruFolder {
    pub scope: Scope,
    pub name: String,
    pub seq: String,
    pub tags: Vec<String>,
}

/// Read folder.bru (or collection.bru) text for the migration.
pub fn read_bru_folder(bru_text: &str) -> Result<BruFolder> {
    let text = strip_bom(bru_text);
    check_blocks(text, bru_block)?;
    let (name, seq) = bru::meta_name_seq(text)?;
    Ok(BruFolder {
        scope: bru::scope(text)?,
        tags: bru::folder_tags(text)?,
        name,
        seq,
    })
}

/// The folder.yml text of a folder: `seed` is the folder file a new
/// folder of a YML collection starts with (its name and sequence).
pub fn folder_to_yml(
    seed: &str,
    folder: &BruFolder,
    rewrite: impl Fn(&str) -> String,
) -> Result<String> {
    let mut scope = folder.scope.clone();
    scope.pre_script = rewrite(&scope.pre_script);
    scope.post_script = rewrite(&scope.post_script);
    scope.tests = rewrite(&scope.tests);
    scope_into_yaml(seed, &scope, Some(&folder.tags))
}

/// opencollection.yml text: `seed` holds the collection's config; the
/// collection.bru layer (headers, auth, variables, scripts, docs) is
/// written into it.
pub fn collection_scope_to_yml(seed: &str, scope: &Scope) -> Result<String> {
    scope_into_yaml(seed, scope, None)
}

/// The `.yml` text of an environment `.bru` file named `name`.
pub fn environment_to_yml(bru_text: &str, name: &str) -> Result<String> {
    let text = strip_bom(bru_text);
    let env = bru::environment(text, true)?;
    let yml_path = PathBuf::from(format!("{name}.yml"));
    let seed = environment::EnvironmentSeed {
        fields: env.fields.clone(),
        // The rows as written: a `~name` stays a disabled secret.
        secrets: bru::environment_secret_rows(text)?
            .iter()
            .map(|s| match s.strip_prefix('~') {
                Some(name) => (name.to_owned(), false),
                None => (s.clone(), true),
            })
            .collect(),
        color: env.color.clone(),
        parent: env.parent.clone(),
    };
    environment::seeded_text(&yml_path, name, &seed)
}

/// B22: a gRPC or WebSocket `.bru` request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Grpc,
    WebSocket,
}

impl Protocol {
    fn block(self) -> &'static str {
        match self {
            Protocol::Grpc => "grpc",
            Protocol::WebSocket => "ws",
        }
    }

    /// The blocks its YML form carries over (by its editor or by
    /// `add_protocol_extras`).
    fn known(self, name: &str) -> bool {
        let common = matches!(
            name,
            "meta" | "tests" | "docs" | "vars:pre-request" | "vars:post-response"
        ) || name
            .strip_prefix("auth:")
            .is_some_and(|mode| !auth_keys(mode).is_empty() || mode.starts_with("oauth2"));
        common
            || match self {
                Protocol::Grpc => {
                    matches!(name, "grpc" | "metadata" | "body:grpc" | "assert")
                        || matches!(
                            name.strip_prefix("script:grpc:"),
                            Some(
                                "before-call-start"
                                    | "before-message-send"
                                    | "after-message-receive"
                                    | "after-call-end"
                            )
                        )
                }
                Protocol::WebSocket => matches!(
                    name,
                    "ws" | "headers"
                        | "body:ws"
                        | "script:pre-request"
                        | "script:post-response"
                        | "settings"
                ),
            }
    }
}

/// What a gRPC or WebSocket `.bru` request holds that its own editor does
/// not write, in the YML form Bruno's writer gives it: the pre-request
/// variables (`runtime.variables`), a gRPC request's assertions
/// (`runtime.assertions`) and a WebSocket request's post-response script
/// and tests (`runtime.scripts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProtocolExtras {
    pub vars: Vec<Field>,
    pub assertions: Vec<Field>,
    pub scripts: Vec<(&'static str, String)>,
}

/// Read a gRPC or WebSocket `.bru` request for the migration, refusing
/// what its YML form cannot hold rather than dropping it (D44③): a block
/// it does not know (the error names it), post-response variables (Bruno
/// drops them), and fields of the active auth mode that `editor_keys`
/// (the keys the protocol's editor keeps for a mode) does not cover.
/// Scripts pass through `rewrite`.
pub fn protocol_extras(
    bru_text: &str,
    protocol: Protocol,
    editor_keys: impl Fn(&str) -> &'static [&'static str],
    rewrite: impl Fn(&str) -> String,
) -> std::result::Result<ProtocolExtras, String> {
    let text = strip_bom(bru_text);
    let fail = |e: Error| format!("{e}");
    for name in bru::block_names(text).map_err(fail)? {
        if !protocol.known(&name) {
            return Err(format!("its `{name}` block has no YML form"));
        }
    }
    let parts = bru::protocol_parts(text, protocol.block()).map_err(fail)?;
    if !parts.post_vars.is_empty() {
        return Err("its post-response variables have no YML form".into());
    }
    if !matches!(parts.auth_mode.as_str(), "" | "none" | "inherit") {
        let keys = editor_keys(&parts.auth_mode);
        if parts.auth_keys.iter().any(|k| !keys.contains(&k.as_str())) {
            return Err(format!(
                "its {} auth settings have no YML form here",
                parts.auth_mode
            ));
        }
    }
    let mut extras = ProtocolExtras {
        vars: parts.vars,
        ..Default::default()
    };
    match protocol {
        Protocol::Grpc => extras.assertions = parts.assertions,
        Protocol::WebSocket => {
            extras.scripts = vec![
                ("after-response", rewrite(&parts.post_script)),
                ("tests", rewrite(&parts.tests)),
            ];
            extras.scripts.retain(|(_, code)| !code.is_empty());
        }
    }
    Ok(extras)
}

/// Add `extras` to the `.yml` text the protocol's editor wrote, checking
/// that they read back.
pub fn add_protocol_extras(yml: &str, extras: &ProtocolExtras) -> Result<String> {
    let scripts: Vec<(&str, &str)> = extras
        .scripts
        .iter()
        .map(|(kind, code)| (*kind, code.as_str()))
        .collect();
    yaml::add_runtime(yml, &extras.vars, &extras.assertions, &scripts)
}

/// Bruno's `stripBruExtInRunRequest`: drop the `.bru` of every
/// `bru.runRequest("path.bru")` call whose only argument is one string
/// literal, leaving comments, strings, template text and regular
/// expressions as they are.
pub fn strip_bru_ext_in_run_request(code: &str) -> String {
    if !code.contains("runRequest") {
        return code.to_owned();
    }
    let c: Vec<char> = code.chars().collect();
    let n = c.len();
    let mut out = String::with_capacity(code.len());
    // (is_template, brace_depth)
    let mut frames: Vec<(bool, usize)> = vec![(false, 0)];
    let mut prev = '\0';
    let mut i = 0;
    let slice = |a: usize, b: usize| c[a.min(n)..b.min(n)].iter().collect::<String>();
    while i < n {
        let (template, _) = *frames.last().unwrap();
        let ch = c[i];
        if template {
            if ch == '\\' {
                out.push_str(&slice(i, i + 2));
                i += 2;
                continue;
            }
            if ch == '`' {
                out.push(ch);
                i += 1;
                frames.pop();
                prev = '`';
                continue;
            }
            if ch == '$' && c.get(i + 1) == Some(&'{') {
                out.push_str("${");
                i += 2;
                frames.push((false, 1));
                prev = '\0';
                continue;
            }
            out.push(ch);
            i += 1;
            continue;
        }
        let next = c.get(i + 1).copied();
        if ch == '/' && next == Some('/') {
            let end = (i + 2..n).find(|&k| c[k] == '\n').unwrap_or(n);
            out.push_str(&slice(i, end));
            i = end;
            continue;
        }
        if ch == '/' && next == Some('*') {
            let end = (i + 2..n.saturating_sub(1))
                .find(|&k| c[k] == '*' && c[k + 1] == '/')
                .map_or(n, |k| k + 2);
            out.push_str(&slice(i, end));
            i = end;
            continue;
        }
        if ch == '/' && starts_regex(&out, prev) {
            if let Some(end) = regex_end(&c, i) {
                out.push_str(&slice(i, end));
                i = end;
                prev = '/';
                continue;
            }
        }
        if ch == '"' || ch == '\'' {
            let end = string_end(&c, i, ch);
            out.push_str(&slice(i, end));
            i = end;
            prev = ch;
            continue;
        }
        if ch == '`' {
            out.push(ch);
            i += 1;
            frames.push((true, 0));
            continue;
        }
        if ch == '{' {
            out.push(ch);
            i += 1;
            let frame = frames.last_mut().unwrap();
            if frame.1 > 0 {
                frame.1 += 1;
            }
            prev = '{';
            continue;
        }
        if ch == '}' {
            let frame = frames.last_mut().unwrap();
            if frame.1 > 0 {
                frame.1 -= 1;
                if frame.1 == 0 {
                    out.push(ch);
                    i += 1;
                    frames.pop();
                    prev = '}';
                    continue;
                }
            }
            out.push(ch);
            i += 1;
            prev = '}';
            continue;
        }
        if ch == 'b' && run_request_at(&c, i) {
            if let Some((text, next)) = rewrite_call(&c, i) {
                out.push_str(&text);
                i = next;
                prev = ')';
                continue;
            }
        }
        out.push(ch);
        i += 1;
        if !js_space(ch) {
            prev = ch;
        }
    }
    out
}

const RUN_REQUEST: &str = "bru.runRequest";

fn js_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n' | '\r' | '\x0c' | '\x0b')
}

fn ident(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
}

fn string_end(c: &[char], start: usize, quote: char) -> usize {
    let mut j = start + 1;
    while j < c.len() {
        match c[j] {
            '\\' => j += 2,
            ch if ch == quote => return j + 1,
            '\n' | '\r' => return j,
            _ => j += 1,
        }
    }
    c.len()
}

fn template_or_string_end(c: &[char], start: usize, quote: char) -> usize {
    if quote != '`' {
        return string_end(c, start, quote);
    }
    let mut j = start + 1;
    while j < c.len() {
        match c[j] {
            '\\' => j += 2,
            '`' => return j + 1,
            _ => j += 1,
        }
    }
    c.len()
}

fn regex_end(c: &[char], start: usize) -> Option<usize> {
    let mut j = start + 1;
    let mut class = false;
    while j < c.len() {
        let ch = c[j];
        if ch == '\\' {
            j += 2;
            continue;
        }
        if ch == '\n' || ch == '\r' {
            return None;
        }
        if class {
            if ch == ']' {
                class = false;
            }
        } else if ch == '[' {
            class = true;
        } else if ch == '/' {
            j += 1;
            while j < c.len() && "dgimsuy".contains(c[j]) {
                j += 1;
            }
            return Some(j);
        }
        j += 1;
    }
    None
}

fn starts_regex(out: &str, prev: char) -> bool {
    const KEYWORDS: [&str; 14] = [
        "return",
        "typeof",
        "delete",
        "throw",
        "in",
        "of",
        "void",
        "new",
        "instanceof",
        "await",
        "yield",
        "do",
        "else",
        "case",
    ];
    if prev == '\0' {
        return true;
    }
    if matches!(prev, ')' | ']' | '`' | '"' | '\'' | '/') {
        return false;
    }
    if !ident(prev) {
        return true;
    }
    let word: String = out
        .chars()
        .rev()
        .take_while(|ch| ident(*ch))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    KEYWORDS.contains(&word.as_str())
}

fn run_request_at(c: &[char], i: usize) -> bool {
    if i > 0 && ident(c[i - 1]) {
        return false;
    }
    let token: Vec<char> = RUN_REQUEST.chars().collect();
    if c.len() < i + token.len() || c[i..i + token.len()] != token[..] {
        return false;
    }
    match c.get(i + token.len()) {
        Some('(') => true,
        Some(ch) => js_space(*ch),
        None => false,
    }
}

fn rewrite_call(c: &[char], start: usize) -> Option<(String, usize)> {
    let n = c.len();
    let mut j = start + RUN_REQUEST.chars().count();
    while j < n && js_space(c[j]) {
        j += 1;
    }
    if c.get(j) != Some(&'(') {
        return None;
    }
    j += 1;
    while j < n && js_space(c[j]) {
        j += 1;
    }
    let quote = *c.get(j)?;
    if !matches!(quote, '"' | '\'' | '`') {
        return None;
    }
    let end = template_or_string_end(c, j, quote);
    // A string cut short by a newline ends where it started: JS's slice is
    // then empty and the call is left as it is.
    if end > n || end < j + 2 || c[end - 1] != quote {
        return None;
    }
    let mut k = end;
    while k < n && js_space(c[k]) {
        k += 1;
    }
    if c.get(k) != Some(&')') {
        return None;
    }
    let content: String = c[j + 1..end - 1].iter().collect();
    let stripped = content.strip_suffix(".bru")?;
    let mut text: String = c[start..j + 1].iter().collect();
    text.push_str(stripped);
    text.extend(&c[end - 1..=k]);
    Some((text, k + 1))
}

#[cfg(test)]
#[path = "convert_tests.rs"]
mod tests;
