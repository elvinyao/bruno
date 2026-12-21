//! Bruno's cURL import (`utils/curl`): a shell tokenizer in the manner of
//! `shell-quote`, the `parse-curl` flag state machine, and the
//! `curl-to-json` / `getRequestFromCurlCommand` steps that turn the parsed
//! command into a request.
#[cfg(test)]
mod b13b_qa_tests;
mod dialog;
mod import;
#[cfg(test)]
mod tests;

pub use dialog::{invalid_message, Detect, Dialog};
pub use import::{apply_paste, detect_graphql, is_curl, request_from_curl};

/// Longest command the importer reads (1 MiB); a longer one is refused
/// as invalid rather than parsed.
pub const MAX_COMMAND: usize = 1 << 20;

/// One shell word, a control operator such as `&`, or an unquoted word
/// with `*` or `?` (shell-quote's glob).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arg {
    Word(String),
    Op(String),
    Glob(String),
}

/// shell-quote's `Bad substitution` (`${`, `${}`): the command is invalid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadSubstitution;

/// JavaScript's `\s`.
fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// JavaScript's line terminators (what `.` does not match).
fn js_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// Bruno's `decodeAnsiEscapes`: `\\ \' \n \r \t \v \f \a \b \xHH \uHHHH`;
/// other escapes stay as written. `\u` gives UTF-16 code units, so a
/// surrogate pair makes one character.
fn decode_ansi(body: &[char]) -> String {
    let hex = |from: usize, len: usize| -> Option<u16> {
        let digits: String = body.get(from..from + len)?.iter().collect();
        if digits.chars().all(|d| d.is_ascii_hexdigit()) {
            u16::from_str_radix(&digits, 16).ok()
        } else {
            None
        }
    };
    let mut units: Vec<u16> = Vec::with_capacity(body.len());
    let push = |units: &mut Vec<u16>, c: char| {
        let mut buf = [0u16; 2];
        units.extend_from_slice(c.encode_utf16(&mut buf));
    };
    let mut i = 0;
    while i < body.len() {
        let c = body[i];
        if c == '\\' {
            let simple = match body.get(i + 1) {
                Some('\\') => Some('\\'),
                Some('\'') => Some('\''),
                Some('n') => Some('\n'),
                Some('r') => Some('\r'),
                Some('t') => Some('\t'),
                Some('v') => Some('\u{b}'),
                Some('f') => Some('\u{c}'),
                Some('a') => Some('\u{7}'),
                Some('b') => Some('\u{8}'),
                _ => None,
            };
            if let Some(s) = simple {
                push(&mut units, s);
                i += 2;
                continue;
            }
            let coded = match body.get(i + 1) {
                Some('x') => hex(i + 2, 2).map(|u| (u, 4)),
                Some('u') => hex(i + 2, 4).map(|u| (u, 6)),
                _ => None,
            };
            if let Some((unit, len)) = coded {
                units.push(unit);
                i += len;
                continue;
            }
        }
        push(&mut units, c);
        i += 1;
    }
    String::from_utf16_lossy(&units)
}

/// Bruno's `quoteForShell`.
fn quote_for_shell(value: &str, out: &mut String) {
    out.push('\'');
    out.push_str(&value.replace('\'', "'\\''"));
    out.push('\'');
}

/// Bruno's `cleanCurlCommand`: `$'..'` decoded and requoted (the regex
/// `\$'((?:\\.|[^'])*)'`, wherever it stands), then `\'` not followed by
/// `'` written as `'\''`, then trimmed. The concatenated `-XPOST` fix-up
/// is not needed: any `-X<METHOD>` is read as a method.
fn clean_command(command: &str) -> String {
    let chars: Vec<char> = command.chars().collect();
    let last_quote = chars.iter().rposition(|c| *c == '\'');
    let mut decoded = String::with_capacity(command.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' && chars.get(i + 1) == Some(&'\'') {
            // Greedy body: escape pairs (not before a line end) or
            // anything but a quote; when it runs to the end with no bare
            // quote, the regex backtracks to the last quote.
            let mut j = i + 2;
            let mut end = None;
            while j < chars.len() {
                match chars[j] {
                    '\\' if chars.get(j + 1).is_some_and(|n| !js_line_end(*n)) => j += 2,
                    '\'' => {
                        end = Some(j);
                        break;
                    }
                    _ => j += 1,
                }
            }
            let end = end.or(last_quote.filter(|q| *q >= i + 2));
            if let Some(end) = end {
                quote_for_shell(&decode_ansi(&chars[i + 2..end]), &mut decoded);
                i = end + 1;
                continue;
            }
        }
        decoded.push(chars[i]);
        i += 1;
    }
    let chars: Vec<char> = decoded.chars().collect();
    let mut out = String::with_capacity(decoded.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && chars.get(i + 1) == Some(&'\'') && chars.get(i + 2) != Some(&'\'') {
            out.push_str("'\\''");
            i += 2;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out.trim_matches(js_space).to_owned()
}

/// shell-quote's control operators, in its alternation order.
const CONTROL: [&str; 9] = ["||", "&&", ";;", "|&", "<(", "<<<", ">>", ">&", "<&"];

fn is_control(c: char) -> bool {
    matches!(c, '&' | ';' | '(' | ')' | '|' | '<' | '>')
}

/// The control operator at `chars[at]`, first match in shell-quote's order.
fn control_at(chars: &[char], at: usize) -> Option<String> {
    for op in CONTROL {
        let len = op.chars().count();
        if chars
            .get(at..at + len)
            .is_some_and(|s| s.iter().copied().eq(op.chars()))
        {
            return Some(op.to_owned());
        }
    }
    chars
        .get(at)
        .filter(|c| is_control(**c))
        .map(char::to_string)
}

/// The end of a quoted chunk unit (shell-quote's lazy
/// `"((\\"|[^"])*?)"`): `\"` is skipped only while a later quote can
/// still close the string. `None` when nothing closes it.
fn quoted_end(chars: &[char], at: usize, quote: char, last: Option<usize>) -> Option<usize> {
    let last = last.filter(|l| *l > at)?;
    let mut j = at + 1;
    while j < chars.len() {
        if chars[j] == quote {
            return Some(j);
        }
        if chars[j] == '\\' && chars.get(j + 1) == Some(&quote) && last > j + 1 {
            j += 2;
        } else {
            j += 1;
        }
    }
    None
}

/// shell-quote's `parseEnvVar` at `s[*i]` (the `$`), with an empty
/// environment: a named variable is empty, a lone `$` stays. A special
/// one-character name also drops the character after it (shell-quote
/// steps past it twice).
fn env_var(s: &[char], i: &mut usize, out: &mut String) -> Result<(), BadSubstitution> {
    *i += 1;
    match s.get(*i) {
        Some('{') => {
            *i += 1;
            if s.get(*i) == Some(&'}') {
                return Err(BadSubstitution);
            }
            let close = s[*i..]
                .iter()
                .position(|c| *c == '}')
                .ok_or(BadSubstitution)?;
            *i += close;
        }
        Some(c) if "*@#?$!_-".contains(*c) => *i += 1,
        _ => {
            let name = s[*i..]
                .iter()
                .take_while(|c| c.is_ascii_alphanumeric() || **c == '_')
                .count();
            if name == 0 {
                out.push('$');
            }
            if *i + name >= s.len() {
                *i = s.len();
            } else {
                *i = *i + name - 1;
            }
        }
    }
    Ok(())
}

enum Chunk {
    Arg(Arg),
    /// A `#` comment: the word before it, if any, and nothing after.
    Comment(Option<String>),
}

/// shell-quote's handling of one chunk.
fn read_chunk(s: &[char]) -> Result<Chunk, BadSubstitution> {
    let mut quote: Option<char> = None;
    let mut esc = false;
    let mut out = String::new();
    let mut glob = false;
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        glob |= quote.is_none() && (c == '*' || c == '?');
        if esc {
            out.push(c);
            esc = false;
        } else if let Some(q) = quote {
            if c == q {
                quote = None;
            } else if q == '\'' {
                out.push(c);
            } else if c == '\\' {
                i += 1;
                match s.get(i) {
                    Some(&n) if matches!(n, '"' | '\\' | '$') => out.push(n),
                    Some(&n) => {
                        out.push('\\');
                        out.push(n);
                    }
                    None => out.push('\\'),
                }
            } else if c == '$' {
                env_var(s, &mut i, &mut out)?;
            } else {
                out.push(c);
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
        } else if is_control(c) {
            return Ok(Chunk::Arg(Arg::Op(s.iter().collect())));
        } else if c == '#' {
            return Ok(Chunk::Comment((!out.is_empty()).then_some(out)));
        } else if c == '\\' {
            esc = true;
        } else if c == '$' {
            env_var(s, &mut i, &mut out)?;
        } else {
            out.push(c);
        }
        i += 1;
    }
    Ok(Chunk::Arg(if glob {
        Arg::Glob(out)
    } else {
        Arg::Word(out)
    }))
}

/// Split a command into words and control operators as Bruno does:
/// its `cleanCurlCommand` pre-pass, then shell-quote's `parse` with an
/// empty environment. A quote with nothing to close it is skipped, an
/// unquoted `#` ends the command, and a backslash before a line break
/// makes an empty word. Linear in the command's length.
pub fn tokenize(command: &str) -> Result<Vec<Arg>, BadSubstitution> {
    let chars: Vec<char> = clean_command(command).chars().collect();
    let last_single = chars.iter().rposition(|c| *c == '\'');
    let last_double = chars.iter().rposition(|c| *c == '"');
    let mut args = Vec::new();
    let mut p = 0;
    while p < chars.len() {
        if let Some(op) = control_at(&chars, p) {
            p += op.chars().count();
            args.push(Arg::Op(op));
            continue;
        }
        let start = p;
        let mut q = p;
        while q < chars.len() {
            let c = chars[q];
            if c == '\\'
                && chars
                    .get(q + 1)
                    .is_some_and(|n| "'\"|&;()<> \t".contains(*n))
            {
                q += 2;
            } else if c == '"' || c == '\'' {
                let last = if c == '"' { last_double } else { last_single };
                match quoted_end(&chars, q, c, last) {
                    Some(end) => q = end + 1,
                    None => break,
                }
            } else if js_space(c) || is_control(c) {
                break;
            } else {
                q += 1;
            }
        }
        if q == start {
            p += 1;
            continue;
        }
        match read_chunk(&chars[start..q])? {
            Chunk::Arg(arg) => args.push(arg),
            Chunk::Comment(word) => {
                args.extend(word.map(Arg::Word));
                break;
            }
        }
        p = q;
    }
    Ok(args)
}

/// A `-F` / `--form` part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormPart {
    pub name: String,
    pub value: String,
    pub file: bool,
}

/// What `-u` gave, and the mode `--digest` / `--ntlm` chose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credentials {
    pub mode: &'static str,
    pub username: String,
    pub password: String,
}

/// Bruno's `parseCurlCommand` result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    /// Lower case, as Bruno keeps it.
    pub method: String,
    pub url: String,
    pub url_without_query: String,
    /// In first-set order; setting a header again replaces its value.
    pub headers: Vec<(String, String)>,
    /// `None` for a key without `=`.
    pub queries: Vec<(String, Option<String>)>,
    pub data: Option<String>,
    pub data_raw: bool,
    pub data_binary: bool,
    pub multipart: Vec<FormPart>,
    pub auth: Option<Credentials>,
    pub insecure: bool,
    pub cookies: Vec<(String, String)>,
}

/// The request as it is built: Bruno's `request` object, with indexes
/// that keep every step linear.
#[derive(Default)]
struct Builder {
    request: Parsed,
    /// Header name to its place (JS object keys: setting one again keeps
    /// its place).
    header_at: std::collections::HashMap<String, usize>,
    cookie_at: std::collections::HashMap<String, usize>,
    /// Every `-b` value joined with `; ` (Bruno's `cookieString`).
    cookie_string: Option<String>,
    /// The URL pieces as written, formatted once at the end.
    url: String,
    digest: bool,
    ntlm: bool,
    query: bool,
    credentials: Option<(String, String)>,
}

impl Builder {
    fn set_header(&mut self, name: &str, value: String) {
        match self.header_at.get(name) {
            Some(&at) => self.request.headers[at].1 = value,
            None => {
                self.header_at
                    .insert(name.to_owned(), self.request.headers.len());
                self.request.headers.push((name.to_owned(), value));
            }
        }
    }

    fn header_value(&self, name: &str) -> Option<&str> {
        self.header_at
            .get(name)
            .map(|at| self.request.headers[*at].1.as_str())
    }

    /// Bruno's `setURL`: a piece joins the URL; the first one without a
    /// scheme gets `https://`.
    fn url_piece(&mut self, part: &str) {
        if part.is_empty() {
            return;
        }
        if self.url.is_empty() && !has_scheme(part) && !part.starts_with("{{") {
            self.url.push_str("https://");
        }
        self.url.push_str(part);
    }

    /// Bruno's `setCookie`: `cookie.parse` merged over earlier cookies
    /// (first of a name within one value), and the Cookie header set to
    /// every `-b` value so far.
    fn cookie(&mut self, value: String) {
        let mut seen = std::collections::HashSet::new();
        for pair in value.split(';') {
            let Some((name, v)) = pair.split_once('=') else {
                continue;
            };
            let (name, v) = (name.trim(), v.trim());
            if name.is_empty() || !seen.insert(name) {
                continue;
            }
            let v = v
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(v);
            match self.cookie_at.get(name) {
                Some(&at) => self.request.cookies[at].1 = v.to_owned(),
                None => {
                    self.cookie_at
                        .insert(name.to_owned(), self.request.cookies.len());
                    self.request.cookies.push((name.to_owned(), v.to_owned()));
                }
            }
        }
        let joined = match self.cookie_string.take() {
            Some(mut previous) => {
                previous.push_str("; ");
                previous.push_str(&value);
                previous
            }
            None => value,
        };
        self.set_header("Cookie", joined.clone());
        self.cookie_string = Some(joined);
    }
}

/// Bruno's `setHeader` (`value.split(/:\s*(.+)/)`): the name before the
/// first colon and the rest of that line, spaces after the colon dropped
/// unless nothing else follows. Without a value the whole text is the name.
fn split_header(text: &str) -> (&str, Option<&str>) {
    let Some(colon) = text.find(':') else {
        return (text, None);
    };
    let rest = &text[colon + 1..];
    let skipped = rest.trim_start_matches(js_space);
    let value_start = if skipped.starts_with(|c: char| !js_line_end(c)) {
        Some(rest.len() - skipped.len())
    } else {
        // `\s*` gives back its last character that `.` can match.
        rest.char_indices()
            .rev()
            .find(|(_, c)| !js_line_end(*c))
            .map(|(at, _)| at)
    };
    match value_start {
        Some(at) => {
            let value = &rest[at..];
            let end = value.find(js_line_end).unwrap_or(value.len());
            (&text[..colon], Some(&value[..end]))
        }
        None => (text, None),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    UserAgent,
    Header,
    Data,
    Json,
    User,
    Method,
    Cookie,
    Form,
    Url,
    /// A curl option whose value Bruno does not use (`-o file`).
    Skip,
}

/// curl options that take a value Bruno has no use for: their values are
/// not mistaken for the URL.
const SKIPPED: [&str; 34] = [
    "-o",
    "--output",
    "-w",
    "--write-out",
    "-m",
    "--max-time",
    "--connect-timeout",
    "-x",
    "--proxy",
    "-U",
    "--proxy-user",
    "-e",
    "--referer",
    "--retry",
    "--retry-delay",
    "-r",
    "--range",
    "--cacert",
    "--capath",
    "--cert",
    "-E",
    "--key",
    "--resolve",
    "-T",
    "--upload-file",
    "--limit-rate",
    "-K",
    "--config",
    "--interface",
    "--max-redirs",
    "-c",
    "--cookie-jar",
    "--connect-to",
    "--proxy-header",
];

/// What a flag does: a state that takes the next word, or an action done
/// at once.
fn flag(arg: &str, b: &mut Builder) -> Option<Option<State>> {
    Some(Some(match arg {
        "-A" | "--user-agent" => State::UserAgent,
        "-H" | "--header" => State::Header,
        "-d" | "--data" | "--data-ascii" | "--data-urlencode" => State::Data,
        "--json" => State::Json,
        "-u" | "--user" => State::User,
        "-X" | "--request" => State::Method,
        "-b" | "--cookie" => State::Cookie,
        "-F" | "--form" => State::Form,
        "--url" => State::Url,
        "--data-raw" => {
            b.request.data_raw = true;
            State::Data
        }
        "--data-binary" => {
            b.request.data_binary = true;
            State::Data
        }
        "-I" | "--head" => {
            b.request.method = "HEAD".into();
            return Some(None);
        }
        "--compressed" => {
            // `headers['Accept-Encoding'] || 'deflate, gzip'`.
            if b.header_value("Accept-Encoding").is_none_or(str::is_empty) {
                b.set_header("Accept-Encoding", "deflate, gzip".into());
            }
            return Some(None);
        }
        "-k" | "--insecure" => {
            b.request.insecure = true;
            return Some(None);
        }
        "--digest" => {
            b.digest = true;
            return Some(None);
        }
        "--ntlm" => {
            b.ntlm = true;
            return Some(None);
        }
        "-G" | "--get" => {
            b.query = true;
            return Some(None);
        }
        // `-XPOST`: the method written against the flag.
        x if x.len() > 2 && x.starts_with("-X") && !x.starts_with("--") => {
            let method = &x[2..];
            if method != "null" {
                b.request.method = method.to_uppercase();
            }
            return Some(None);
        }
        x if SKIPPED.contains(&x) => State::Skip,
        _ => return None,
    }))
}

/// Bruno's `parseFormField`. A value is a file when it starts with `@`
/// (Bruno takes any `@` in the field).
fn form_part(field: &str) -> Option<FormPart> {
    let (name, value) = field.split_once('=')?;
    if name.is_empty() {
        return None;
    }
    let (file, value) = match value.strip_prefix('@') {
        Some(rest) => (true, rest),
        None => (false, value),
    };
    let value = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value);
    Some(FormPart {
        name: name.to_owned(),
        value: value.to_owned(),
        file,
    })
}

/// Bruno's `isURL`: a parseable URL with a host, or a bare domain with a
/// dot (`example.com/path?x=1`).
fn is_url(arg: &str) -> bool {
    // A Bruno variable that holds the base URL (`{{baseUrl}}/users`).
    if arg.starts_with("{{") && !arg.chars().any(char::is_whitespace) {
        return true;
    }
    if let Some((scheme, rest)) = arg.split_once(':') {
        let scheme_ok = scheme
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if scheme_ok {
            if let Some(host) = rest.strip_prefix("//") {
                if host.chars().next().is_some_and(|c| c != '/') {
                    return true;
                }
            } else if rest.chars().next().is_some_and(|c| c != '/') {
                // Node's url.parse takes `localhost:8080` as scheme and host.
                return true;
            }
        }
    }
    let (host, _) = arg.split_once(['/', '?']).unwrap_or((arg, ""));
    if arg.chars().any(char::is_whitespace) || !host.contains('.') {
        return false;
    }
    host.split('.').all(|label| {
        let bytes = label.as_bytes();
        !bytes.is_empty()
            && bytes.len() <= 63
            && bytes[0].is_ascii_alphanumeric()
            && bytes[bytes.len() - 1].is_ascii_alphanumeric()
            && bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
    })
}

/// Bruno's `isURLFragment` for a word: `key=value` after an unquoted `&`.
fn is_fragment(arg: &str) -> bool {
    match arg.split_once('=') {
        Some((key, value)) => !key.is_empty() && !value.contains('&'),
        None => false,
    }
}

fn has_scheme(url: &str) -> bool {
    url.split_once("://").is_some_and(|(scheme, _)| {
        scheme
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

/// What Node's legacy `url.parse` + `url.format` change in a URL Bruno
/// keeps: spaces and other unsafe characters are escaped, the scheme and
/// host are lower case and an empty path before `?` becomes `/`.
/// `{{variables}}` are left as written.
fn format_url(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for c in url.trim().chars() {
        match c {
            ' ' => out.push_str("%20"),
            '\t' => out.push_str("%09"),
            '\n' => out.push_str("%0A"),
            '\r' => out.push_str("%0D"),
            '"' => out.push_str("%22"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '`' => out.push_str("%60"),
            c => out.push(c),
        }
    }
    if let Some(at) = out.find("://") {
        let host_start = at + 3;
        let host_end = out[host_start..]
            .find(['/', '?', '#'])
            .map_or(out.len(), |i| host_start + i);
        if !out[..host_end].contains("{{") {
            let lower = out[..host_end].to_ascii_lowercase();
            out.replace_range(..host_end, &lower);
            // Node writes a non-ASCII host name in punycode.
            let name_start = out[host_start..host_end]
                .rfind('@')
                .map_or(host_start, |i| host_start + i + 1);
            let name_end = out[name_start..host_end]
                .rfind(':')
                .filter(|_| !out[name_start..host_end].starts_with('['))
                .map_or(host_end, |i| name_start + i);
            let name = &out[name_start..name_end];
            if !name.is_ascii() {
                if let Ok(url::Host::Domain(ascii)) = url::Host::parse(name) {
                    let host_end = host_end - name.len() + ascii.len();
                    out.replace_range(name_start..name_end, &ascii);
                    if out[host_end..].starts_with(['?', '#']) && host_end > host_start {
                        out.insert(host_end, '/');
                    }
                    return out;
                }
            }
        }
        if out[host_end..].starts_with(['?', '#']) && host_end > host_start {
            out.insert(host_end, '/');
        }
    }
    out
}

/// Bruno's `parseQueryParams` (without decoding).
pub fn query_params(query: &str) -> Vec<(String, Option<String>)> {
    let query = query.split('#').next().unwrap_or_default();
    query
        .split('&')
        .filter_map(|pair| {
            let (name, value) = match pair.split_once('=') {
                Some((n, v)) => (n, Some(v.to_owned())),
                None => (pair, None),
            };
            (!name.is_empty()).then(|| (name.to_owned(), value))
        })
        .collect()
}

/// Bruno's `parseUrl`: the formatted URL, its queries and the URL without
/// them.
fn parse_url(url: &str) -> (String, Vec<(String, Option<String>)>, String) {
    let formatted = format_url(url);
    let queries = formatted
        .split_once('?')
        .map(|(_, q)| query_params(q))
        .unwrap_or_default();
    let without = formatted.split('?').next().unwrap_or_default().to_owned();
    (formatted, queries, without)
}

/// Bruno's `parseCurlCommand`. `None` when the command has no URL, is
/// longer than [`MAX_COMMAND`] or has a bad `${` substitution.
pub fn parse(command: &str) -> Option<Parsed> {
    if command.len() > MAX_COMMAND {
        return None;
    }
    let mut b = Builder::default();
    let mut state: Option<State> = None;
    for (n, arg) in tokenize(command).ok()?.into_iter().enumerate() {
        let word = match arg {
            Arg::Word(word) => word,
            Arg::Glob(pattern) => {
                // A glob is a URL (never a fragment) when no flag waits.
                match state.take() {
                    Some(s) => value(&mut b, s, pattern),
                    None if is_url(&pattern) => b.url_piece(&pattern),
                    None => {}
                }
                continue;
            }
            Arg::Op(op) => {
                // An unquoted `&` in a URL splits it: it joins the parts.
                if op == "&" && state.is_none() {
                    b.url_piece("&");
                }
                state = None;
                continue;
            }
        };
        if n == 0 && word.eq_ignore_ascii_case("curl") {
            continue;
        }
        let action = flag(&word, &mut b);
        if let Some(Some(next)) = action {
            state = Some(next);
            continue;
        }
        // Bruno passes an empty word to no handler and ends the flag; a
        // flag with no value (`--compressed`) is still a waiting flag's
        // value.
        if word.is_empty() {
            state = None;
            continue;
        }
        match state.take() {
            Some(s) => value(&mut b, s, word),
            None if action.is_none() && (is_url(&word) || is_fragment(&word)) => {
                b.url_piece(&word);
            }
            None => {}
        }
    }
    if b.url.is_empty() {
        return None;
    }
    let mut request = std::mem::take(&mut b.request);
    // Post-build processing.
    if b.query && request.data.is_some() {
        let data = request.data.take().unwrap_or_default();
        let url = &mut b.url;
        if !url.contains('?') {
            url.push('?');
        } else if !url.ends_with('&') {
            url.push('&');
        }
        url.push_str(&data);
    } else if request.data.is_some() && (request.method.is_empty() || request.method == "HEAD") {
        request.method = "POST".into();
    }
    let (url, queries, without) = parse_url(&b.url);
    request.url = url;
    request.queries = queries;
    request.url_without_query = without;
    if let Some((username, password)) = b.credentials {
        let mode = if b.digest {
            "digest"
        } else if b.ntlm {
            "ntlm"
        } else {
            "basic"
        };
        request.auth = Some(Credentials {
            mode,
            username,
            password,
        });
    }
    if request.method.is_empty() {
        request.method = "GET".into();
    }
    request.method = request.method.to_lowercase();
    Some(request)
}

/// Bruno's `handleValue`: the word after a flag that takes one.
fn value(b: &mut Builder, state: State, word: String) {
    match state {
        State::Header => {
            let (name, value) = split_header(&word);
            if !name.is_empty() {
                b.set_header(name, value.unwrap_or_default().to_owned());
            }
        }
        State::UserAgent => b.set_header("User-Agent", word),
        State::Data => match &mut b.request.data {
            Some(data) => {
                data.push('&');
                data.push_str(&word);
            }
            None => b.request.data = Some(word),
        },
        State::Json => {
            if matches!(b.request.method.as_str(), "GET" | "HEAD") {
                b.request.method = "POST".into();
            }
            b.set_header("Content-Type", "application/json".into());
            b.request.data = Some(word);
        }
        State::Form => {
            if let Some(part) = form_part(&word) {
                b.request.multipart.push(part);
            }
            b.request.method = "POST".into();
        }
        State::User => {
            // curl splits at the first colon only.
            let (user, pass) = word.split_once(':').unwrap_or((word.as_str(), ""));
            b.credentials = Some((user.to_owned(), pass.to_owned()));
        }
        State::Method => b.request.method = word.to_uppercase(),
        State::Cookie => b.cookie(word),
        State::Url => {
            // `--url` replaces whatever was taken as the URL.
            b.url.clear();
            b.url_piece(&word);
        }
        State::Skip => {}
    }
}
