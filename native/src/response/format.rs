//! Pure helpers behind the response pane: badges, content-type detection,
//! format choice and the text each format shows. They follow Bruno's
//! `utils/common` and `utils/response` so the two apps label and pick the
//! same things.
use std::time::Duration;

/// A response format of Bruno's format selector.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Format {
    Json,
    Html,
    Xml,
    JavaScript,
    Raw,
    Hex,
    Base64,
}

impl Format {
    pub const BYTES: [Format; 3] = [Format::Raw, Format::Hex, Format::Base64];

    pub fn label(self) -> &'static str {
        match self {
            Format::Json => "JSON",
            Format::Html => "HTML",
            Format::Xml => "XML",
            Format::JavaScript => "JavaScript",
            Format::Raw => "Raw",
            Format::Hex => "Hex",
            Format::Base64 => "Base64",
        }
    }
}

/// What the preview shows for a format, as `QueryResult`'s `previewMode`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Preview {
    Web,
    Json,
    Xml,
    Text,
    Image,
    Pdf,
    Audio,
    Video,
}

pub fn preview_mode(format: Format, detected: Option<&str>) -> Preview {
    match format {
        Format::Html | Format::JavaScript => Preview::Web,
        Format::Json => Preview::Json,
        Format::Xml => Preview::Xml,
        Format::Raw => Preview::Text,
        Format::Hex | Format::Base64 => match detected {
            Some(t) if t.contains("image") => Preview::Image,
            Some(t) if t.contains("pdf") => Preview::Pdf,
            Some(t) if t.contains("audio") => Preview::Audio,
            Some(t) if t.contains("video") => Preview::Video,
            _ => Preview::Text,
        },
    }
}

pub fn status_phrase(code: u16) -> Option<&'static str> {
    Some(match code {
        100 => "Continue",
        101 => "Switching Protocols",
        102 => "Processing",
        103 => "Early Hints",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        203 => "Non-Authoritative Information",
        204 => "No Content",
        205 => "Reset Content",
        206 => "Partial Content",
        207 => "Multi-Status",
        208 => "Already Reported",
        226 => "IM Used",
        300 => "Multiple Choice",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        305 => "Use Proxy",
        306 => "unused",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        407 => "Proxy Authentication Required",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Payload Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        417 => "Expectation Failed",
        418 => "I'm a teapot",
        421 => "Misdirected Request",
        422 => "Unprocessable Entity",
        423 => "Locked",
        424 => "Failed Dependency",
        425 => "Too Early",
        426 => "Upgrade Required",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        451 => "Unavailable For Legal Reasons",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        506 => "Variant Also Negotiates",
        507 => "Insufficient Storage",
        508 => "Loop Detected",
        510 => "Not Extended",
        511 => "Network Authentication Required",
        _ => return None,
    })
}

/// "{code} {phrase}", with " - STREAMING" while a stream is open.
pub fn status_text(code: u16, streaming: bool) -> String {
    let mut text = match status_phrase(code) {
        Some(phrase) => format!("{code} {phrase}"),
        None => code.to_string(),
    };
    if streaming {
        text.push_str(" - STREAMING");
    }
    text
}

/// Success codes read green, redirects and errors red.
pub fn status_ok(code: u16) -> Option<bool> {
    match code {
        100..300 => Some(true),
        300..600 => Some(false),
        _ => None,
    }
}

/// `Number.prototype.toFixed` for a non-negative number: like Rust's
/// `{:.N}`, except that an exact tie rounds up instead of to even.
pub fn to_fixed(x: f64, digits: usize) -> String {
    let fixed = format!("{x:.digits$}");
    if !(x.is_finite() && x > 0.) {
        return fixed;
    }
    // A double's value is exact in decimal; 25 more digits show a tie as
    // "5" followed by zeros (no nearby double comes that close to one).
    let long = format!("{x:.prec$}", prec = digits + 25);
    let tail = &long[long.len() - 25..];
    if tail.starts_with('5') && tail[1..].bytes().all(|b| b == b'0') {
        format!("{:.digits$}", f64::from_bits(x.to_bits() + 1))
    } else {
        fixed
    }
}

/// Bruno's `formatSize`.
pub fn format_size(bytes: u64, precision: usize) -> String {
    const K: f64 = 1024.;
    let b = bytes as f64;
    if b < K {
        format!("{bytes}B")
    } else if b < K * K {
        format!("{}KB", to_fixed(b / K, precision))
    } else if b < K * K * K {
        format!("{}MB", to_fixed(b / (K * K), precision))
    } else {
        format!("{}GB", to_fixed(b / (K * K * K), precision))
    }
}

/// Bruno's `formatDuration`: whole milliseconds under a second, else seconds.
pub fn format_duration(elapsed: Duration) -> String {
    let ms = (elapsed.as_secs_f64() * 1000.).round();
    if ms < 1000. {
        format!("{ms}ms")
    } else {
        format!("{}s", to_fixed(ms / 1000., 2))
    }
}

/// Bruno's `StopWatch`: "Loading..." for the first 250 ms, then seconds
/// from whole milliseconds, as `Date.now()` differences are.
pub fn stopwatch(elapsed: Duration) -> String {
    if elapsed < Duration::from_millis(250) {
        "Loading...".into()
    } else {
        format!("{}s", to_fixed(elapsed.as_millis() as f64 / 1000., 1))
    }
}

/// `Number.toLocaleString()` in an English locale: digits in groups of three.
pub fn group_digits(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// Whether `text` starts with `type/` then a subtype ending in `suffix`,
/// optionally with a `name+` prefix (`/^[\w\-]+\/([\w\-]+\+)?json/`).
fn structured(text: &str, suffix: &str) -> bool {
    let Some((kind, rest)) = text.split_once('/') else {
        return false;
    };
    if kind.is_empty() || !kind.chars().all(is_word) {
        return false;
    }
    if rest.starts_with(suffix) {
        return true;
    }
    let name_len = rest.chars().take_while(|c| is_word(*c)).count();
    name_len > 0 && rest[name_len..].starts_with('+') && rest[name_len + 1..].starts_with(suffix)
}

/// Bruno's `getContentType`: the Content-Type header, normalised for the
/// code editor's modes.
pub fn content_type(headers: &[(String, String)]) -> String {
    let Some(value) = header(headers, "content-type") else {
        return String::new();
    };
    let lower = value.to_ascii_lowercase();
    if structured(value, "json") {
        "application/ld+json".into()
    } else if lower.starts_with("image/svg") {
        "image/svg+xml".into()
    } else if structured(value, "xml") {
        "application/xml".into()
    } else if ["application/", "text/"]
        .iter()
        .any(|p| lower.starts_with(p))
        && ["javascript", "ecmascript"]
            .iter()
            .any(|s| lower.split_once('/').is_some_and(|(_, r)| r.starts_with(s)))
    {
        "application/javascript".into()
    } else {
        value.to_owned()
    }
}

pub fn extract_mime(content_type: &str) -> String {
    let cleaned = content_type.trim().to_ascii_lowercase();
    cleaned.split(';').next().unwrap_or_default().to_owned()
}

/// Bruno's `getDefaultResponseFormat`: the format and whether the preview
/// starts on.
pub fn default_format(content_type: &str) -> (Format, bool) {
    let mime = extract_mime(content_type);
    let (kind, sub) = mime.split_once('/').unwrap_or((&mime, ""));
    let custom = |suffix: &str| {
        sub == suffix || (sub.len() > suffix.len() + 1 && sub.ends_with(&format!("+{suffix}")))
    };
    match kind {
        "text" if sub == "html" => (Format::Html, true),
        "application" | "text" if custom("json") => (Format::Json, false),
        "application" | "text" if custom("xml") => (Format::Xml, false),
        "application" | "text" if sub == "javascript" => (Format::JavaScript, false),
        "image" | "audio" | "video" => (Format::Base64, true),
        "application" if sub == "pdf" => (Format::Base64, true),
        _ => (Format::Raw, false),
    }
}

/// Bruno's `detectContentTypeFromBuffer`: a MIME type from magic numbers.
pub fn magic_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 4 {
        return None;
    }
    let mut b = [0u8; 12];
    let n = bytes.len().min(12);
    b[..n].copy_from_slice(&bytes[..n]);
    let at = |i: usize, s: &[u8]| b[i..i + s.len()] == *s;
    Some(match () {
        _ if at(0, &[0xFF, 0xD8, 0xFF]) => "image/jpeg",
        _ if at(0, &[0x89, b'P', b'N', b'G']) => "image/png",
        _ if at(0, b"GIF") => "image/gif",
        _ if at(8, b"WEBP") => "image/webp",
        _ if at(4, b"ftypavif") => "image/avif",
        _ if at(0, b"BM") => "image/bmp",
        _ if at(0, &[0x49, 0x49, 0x2A, 0]) || at(0, &[0x4D, 0x4D, 0, 0x2A]) => "image/tiff",
        _ if at(0, &[0, 0, 1, 0]) => "image/x-icon",
        _ if at(0, b"<svg ") => "image/svg+xml",
        _ if at(0, b"%PDF") => "application/pdf",
        _ if at(0, &[0, 0, 0]) && matches!(b[3], 0x18 | 0x20) && at(4, b"ftyp") => "video/mp4",
        _ if at(0, &[0x1A, 0x45, 0xDF, 0xA3]) => "video/webm",
        _ if at(0, b"RIFF") && at(8, b"AVI ") => "video/x-msvideo",
        _ if b[0] == 0xFF && b[1] & 0xE0 == 0xE0 => "audio/mpeg",
        _ if at(0, b"RIFF") && at(8, b"WAVE") => "audio/wav",
        _ if at(0, b"OggS") => "audio/ogg",
        _ if at(4, b"ftypM4A") => "audio/m4a",
        _ if at(0, b"PK") && matches!(b[2], 3 | 5 | 7) => "application/zip",
        _ if at(0, &[0x1F, 0x8B]) => "application/gzip",
        _ => return None,
    })
}

fn utf8_sequence(bytes: &[u8], i: usize, end: usize) -> usize {
    let byte = bytes[i];
    let len = match byte {
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return 0,
    };
    if i + len > end {
        return 0;
    }
    let second = bytes[i + 1];
    if (byte == 0xE0 && second < 0xA0)
        || (byte == 0xED && second > 0x9F)
        || (byte == 0xF0 && second < 0x90)
        || (byte == 0xF4 && second > 0x8F)
    {
        return 0;
    }
    if bytes[i + 1..i + len].iter().all(|b| b & 0xC0 == 0x80) {
        len
    } else {
        0
    }
}

fn likely_text(bytes: &[u8]) -> bool {
    let sample = bytes.len().min(512);
    if sample == 0 {
        return false;
    }
    let mut text = 0;
    let mut i = 0;
    while i < sample {
        let byte = bytes[i];
        if (0x20..=0x7E).contains(&byte) || matches!(byte, 0x09 | 0x0A | 0x0D) {
            text += 1;
        } else {
            let len = utf8_sequence(bytes, i, sample);
            if len > 0 {
                text += len;
                i += len - 1;
            }
        }
        i += 1;
    }
    text as f64 / sample as f64 > 0.85
}

fn svg_content(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(512)];
    if head.len() < 4 || head[0] != b'<' {
        return false;
    }
    if head.starts_with(b"<svg") {
        return true;
    }
    if !matches!(head[1], b'?' | b'!') {
        return false;
    }
    // JS decodes a 512-byte head and scans it up to `length - 3`, so a tag
    // must start and end inside the head.
    (2..head.len() - 3).any(|i| &head[i..i + 4] == b"<svg")
}

/// Bruno's `detectContentTypeFromBase64`, on the decoded bytes.
pub fn detect(bytes: &[u8]) -> Option<&'static str> {
    if bytes.is_empty() {
        return None;
    }
    if let Some(found) = magic_type(bytes) {
        return Some(found);
    }
    if svg_content(bytes) {
        return Some("image/svg+xml");
    }
    likely_text(bytes).then_some("text/plain")
}

/// The format and preview a new response opens with
/// (`useInitialResponseFormat`); an empty or unknown binary body starts raw.
pub fn initial_format(raw: &[u8], headers: &[(String, String)]) -> (Format, bool) {
    if detect(raw).is_none() {
        return (Format::Raw, false);
    }
    default_format(&content_type(headers))
}

/// The selector's options: byte formats only for binary media
/// (`useResponsePreviewFormatOptions`).
pub fn options(raw: &[u8], headers: &[(String, String)]) -> &'static [Format] {
    const ALL: [Format; 7] = [
        Format::Json,
        Format::Html,
        Format::Xml,
        Format::JavaScript,
        Format::Raw,
        Format::Hex,
        Format::Base64,
    ];
    let checked = detect(raw)
        .map(str::to_owned)
        .unwrap_or_else(|| content_type(headers));
    let binary = !checked.to_ascii_lowercase().contains("svg")
        && ["image", "video", "audio", "pdf", "zip"]
            .iter()
            .any(|t| checked.contains(t));
    if binary {
        &ALL[4..]
    } else {
        &ALL
    }
}

/// Bruno's `formatHexView`.
pub fn hex_view(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 5);
    for (row, chunk) in bytes.chunks(16).enumerate() {
        let hex = chunk
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ");
        let ascii: String = chunk
            .iter()
            .map(|&b| {
                if (32..=126).contains(&b) {
                    b as char
                } else {
                    '.'
                }
            })
            .collect();
        let _ = writeln!(out, "{:08x}: {hex:<48} {ascii}", row * 16);
    }
    out
}

/// The request error without Electron's IPC prefix, as `formatErrorMessage`.
pub fn error_message(error: &str) -> &str {
    const PREFIX: &str = "Error invoking remote method 'send-http-request':";
    match error.split_once(PREFIX) {
        Some((_, rest)) if !rest.trim().is_empty() => rest.trim(),
        _ => error,
    }
}

/// `mime.extension` for the types a response commonly carries.
pub fn mime_extension(content_type: &str) -> Option<&'static str> {
    Some(match extract_mime(content_type).as_str() {
        "application/json" => "json",
        "application/ld+json" => "jsonld",
        "application/xml" | "text/xml" => "xml",
        "text/html" => "html",
        "text/plain" => "txt",
        "text/css" => "css",
        "text/csv" => "csv",
        "text/markdown" => "md",
        "application/javascript" | "text/javascript" => "js",
        "application/yaml" | "text/yaml" | "application/x-yaml" => "yaml",
        "application/pdf" => "pdf",
        "application/zip" => "zip",
        "application/gzip" => "gz",
        "application/octet-stream" => "bin",
        "image/png" => "png",
        "image/jpeg" => "jpeg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/avif" => "avif",
        "image/bmp" => "bmp",
        "image/tiff" => "tif",
        "image/x-icon" => "ico",
        "image/svg+xml" => "svg",
        "audio/mpeg" => "mp3",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/ogg" => "ogg",
        "audio/m4a" | "audio/mp4" => "m4a",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/x-msvideo" => "avi",
        _ => return None,
    })
}

/// The parameters of a Content-Disposition value after its type:
/// `key=token` or `key="quoted \\" string"`, separated by `;`. A part
/// without `=` is skipped.
fn disposition_params(value: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = match value.find(';') {
        Some(at) => &value[at + 1..],
        None => return out,
    };
    loop {
        rest = rest.trim_start_matches([' ', '\t', ';']);
        if rest.is_empty() {
            return out;
        }
        let key_end = rest.find(['=', ';']).unwrap_or(rest.len());
        let key = rest[..key_end].trim().to_ascii_lowercase();
        if !rest[key_end..].starts_with('=') {
            rest = &rest[key_end..];
            continue;
        }
        rest = rest[key_end + 1..].trim_start_matches([' ', '\t']);
        let mut parsed = String::new();
        if let Some(quoted) = rest.strip_prefix('"') {
            let mut chars = quoted.char_indices();
            let mut end = quoted.len();
            while let Some((i, c)) = chars.next() {
                match c {
                    '\\' => {
                        if let Some((_, next)) = chars.next() {
                            parsed.push(next);
                        }
                    }
                    '"' => {
                        end = i + 1;
                        break;
                    }
                    c => parsed.push(c),
                }
            }
            rest = &quoted[end..];
            let skip = rest.find(';').unwrap_or(rest.len());
            rest = &rest[skip..];
        } else {
            let end = rest.find(';').unwrap_or(rest.len());
            parsed = rest[..end].trim().to_owned();
            rest = &rest[end..];
        }
        out.push((key, parsed));
    }
}

/// An RFC 5987 extended value, `charset'lang'percent-encoded`.
fn decode_extended(value: &str) -> Option<String> {
    let mut parts = value.splitn(3, '\'');
    let charset = parts.next()?.to_ascii_lowercase();
    let _lang = parts.next()?;
    let encoded = parts.next()?;
    let mut bytes = Vec::with_capacity(encoded.len());
    let raw = encoded.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' {
            let hex = std::str::from_utf8(raw.get(i + 1..i + 3)?).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            bytes.push(raw[i]);
            i += 1;
        }
    }
    match charset.as_str() {
        "utf-8" => String::from_utf8(bytes).ok(),
        "iso-8859-1" => Some(bytes.into_iter().map(char::from).collect()),
        _ => None,
    }
}

/// The disposition's file name, `filename*` before `filename`, reduced to
/// its last path component so it cannot point outside the chosen folder.
fn disposition_name(value: &str) -> Option<String> {
    let params = disposition_params(value);
    let get = |key: &str| params.iter().find(|(k, _)| k == key).map(|(_, v)| v);
    let name = get("filename*")
        .and_then(|v| decode_extended(v))
        .or_else(|| get("filename").cloned())?;
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim();
    (!name.is_empty() && name != "." && name != "..").then(|| name.to_owned())
}

/// The suggested file name of Bruno's "Save response to file": the
/// Content-Disposition name, else the URL's last path segment when it has
/// an extension, else `response.{ext}` from the Content-Type.
pub fn download_name(headers: &[(String, String)], url: &str) -> String {
    if let Some(name) = header(headers, "content-disposition").and_then(disposition_name) {
        return name;
    }
    if let Ok(parsed) = url::Url::parse(url) {
        let last = parsed.path().rsplit('/').next().unwrap_or_default();
        if last.find('.').is_some_and(|dot| dot + 1 < last.len()) {
            return last.to_owned();
        }
    }
    let extension = header(headers, "content-type")
        .and_then(mime_extension)
        .unwrap_or("txt");
    format!("response.{extension}")
}

/// Bruno's `isHttpUrl`.
pub fn is_http_url(text: &str) -> bool {
    url::Url::parse(text.trim())
        .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}

/// The byte ranges of the http(s) links in `text`, as the text preview
/// underlines them. Trailing punctuation stays outside a link, except a
/// closing bracket that closes one inside it, as linkify-it keeps
/// `/wiki/Foo_(bar)`. One pass over the text.
pub fn links(text: &str) -> Vec<std::ops::Range<usize>> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    while from + 7 <= bytes.len() {
        let Some(found) = find_http(&bytes[from..]) else {
            break;
        };
        let start = from + found;
        let after = &bytes[start + 4..];
        let scheme = if after.starts_with(b"://") {
            7
        } else if after.len() >= 4
            && after[0].eq_ignore_ascii_case(&b's')
            && after[1..].starts_with(b"://")
        {
            8
        } else {
            from = start + 4;
            continue;
        };
        let boundary = start == 0
            || !text[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric());
        let mut end = text[start + scheme..]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '<' | '>' | '`' | '\\'))
            .map_or(text.len(), |e| start + scheme + e);
        // Bracket counts inside the link, kept as closers are trimmed.
        let pairs = [(b'(', b')'), (b'[', b']'), (b'{', b'}')];
        let mut balance = [0i64; 3];
        for b in &bytes[start..end] {
            for (k, (open, close)) in pairs.iter().enumerate() {
                if b == open {
                    balance[k] += 1;
                } else if b == close {
                    balance[k] -= 1;
                }
            }
        }
        while end > start {
            let last = bytes[end - 1];
            let trim = match pairs.iter().position(|(_, close)| *close == last) {
                Some(k) if balance[k] < 0 => {
                    balance[k] += 1;
                    true
                }
                Some(_) => false,
                None => matches!(last, b'.' | b',' | b';' | b':' | b'!' | b'?' | b'\''),
            };
            if !trim {
                break;
            }
            end -= 1;
        }
        if boundary && is_http_url(&text[start..end]) {
            out.push(start..end);
        }
        from = end.max(start + scheme);
    }
    out
}

/// The offset of the next "http", any case.
fn find_http(bytes: &[u8]) -> Option<usize> {
    let mut at = 0;
    while at + 4 <= bytes.len() {
        let rest = &bytes[at..];
        let next = rest.iter().position(|b| matches!(b, b'h' | b'H'))?;
        let i = at + next;
        if bytes.len() - i >= 4 && bytes[i..i + 4].eq_ignore_ascii_case(b"http") {
            return Some(i);
        }
        at = i + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(name: &str, value: &str) -> Vec<(String, String)> {
        vec![(name.into(), value.into())]
    }

    #[test]
    fn badges_format_like_bruno() {
        assert_eq!(status_text(200, false), "200 OK");
        assert_eq!(status_text(404, false), "404 Not Found");
        assert_eq!(status_text(299, true), "299 - STREAMING");
        assert_eq!(status_ok(204), Some(true));
        assert_eq!(status_ok(302), Some(false));
        assert_eq!(status_ok(0), None);
        assert_eq!(format_size(0, 2), "0B");
        assert_eq!(format_size(1023, 2), "1023B");
        assert_eq!(format_size(1536, 2), "1.50KB");
        assert_eq!(format_size(5 * 1024 * 1024, 1), "5.0MB");
        assert_eq!(format_size(3 * 1024 * 1024 * 1024, 2), "3.00GB");
        assert_eq!(format_duration(Duration::from_micros(12_400)), "12ms");
        assert_eq!(format_duration(Duration::from_micros(999_600)), "1.00s");
        assert_eq!(format_duration(Duration::from_millis(1234)), "1.23s");
        assert_eq!(stopwatch(Duration::from_millis(249)), "Loading...");
        assert_eq!(stopwatch(Duration::from_millis(1260)), "1.3s");
        assert_eq!(group_digits(1234567), "1,234,567");
        assert_eq!(group_digits(999), "999");
    }

    #[test]
    fn content_types_normalise_and_pick_formats() {
        assert_eq!(
            content_type(&h("Content-Type", "application/hal+json; charset=utf-8")),
            "application/ld+json"
        );
        // Bruno's pattern stops at the dot, so this one passes through.
        assert_eq!(
            content_type(&h("content-type", "application/vnd.api+json")),
            "application/vnd.api+json"
        );
        assert_eq!(
            content_type(&h("content-type", "text/json")),
            "application/ld+json"
        );
        assert_eq!(
            content_type(&h("content-type", "image/svg+xml")),
            "image/svg+xml"
        );
        assert_eq!(
            content_type(&h("content-type", "application/atom+xml")),
            "application/xml"
        );
        assert_eq!(
            content_type(&h("content-type", "text/ecmascript")),
            "application/javascript"
        );
        assert_eq!(content_type(&h("content-type", "text/plain")), "text/plain");
        assert_eq!(content_type(&[]), "");
        assert_eq!(
            default_format("text/html; charset=utf-8"),
            (Format::Html, true)
        );
        assert_eq!(default_format("application/ld+json"), (Format::Json, false));
        assert_eq!(
            default_format("application/problem+json"),
            (Format::Json, false)
        );
        assert_eq!(default_format("application/xml"), (Format::Xml, false));
        assert_eq!(
            default_format("application/javascript"),
            (Format::JavaScript, false)
        );
        assert_eq!(default_format("image/png"), (Format::Base64, true));
        assert_eq!(default_format("application/pdf"), (Format::Base64, true));
        assert_eq!(default_format("text/csv"), (Format::Raw, false));
        assert_eq!(
            default_format("application/octet-stream"),
            (Format::Raw, false)
        );
        let json = h("Content-Type", "application/json");
        assert_eq!(initial_format(br#"{"a":1}"#, &json), (Format::Json, false));
        assert_eq!(initial_format(b"", &json), (Format::Raw, false));
        assert_eq!(
            initial_format(&[0, 1, 2, 3, 4, 5], &json),
            (Format::Raw, false)
        );
    }

    #[test]
    fn detection_and_options_follow_magic_numbers() {
        let png = [0x89, b'P', b'N', b'G', 13, 10, 26, 10];
        assert_eq!(detect(&png), Some("image/png"));
        assert_eq!(detect(b"%PDF-1.7"), Some("application/pdf"));
        assert_eq!(
            detect(b"<?xml version=\"1.0\"?><svg/>"),
            Some("image/svg+xml")
        );
        assert_eq!(detect("中文 text".as_bytes()), Some("text/plain"));
        assert_eq!(detect(&[0u8; 40]), None);
        assert_eq!(options(&png, &[]), &Format::BYTES);
        assert_eq!(
            options(b"<svg xmlns='x'/>", &h("content-type", "image/svg+xml")).len(),
            7
        );
        assert_eq!(
            options(&[0u8; 40], &h("content-type", "application/zip")).len(),
            3
        );
        // A detected text type wins over the header, as in Bruno.
        assert_eq!(
            options(b"{}", &h("content-type", "application/zip")).len(),
            7
        );
        assert_eq!(
            preview_mode(Format::Base64, Some("image/png")),
            Preview::Image
        );
        assert_eq!(preview_mode(Format::Hex, Some("text/plain")), Preview::Text);
        assert_eq!(preview_mode(Format::JavaScript, None), Preview::Web);
    }

    #[test]
    fn hex_view_matches_bruno() {
        let out = hex_view(b"Hello World!\x00\x01");
        assert_eq!(
            out,
            "00000000: 48 65 6C 6C 6F 20 57 6F 72 6C 64 21 00 01        Hello World!..\n"
        );
        assert_eq!(
            hex_view(&[b'a'; 17]).lines().nth(1).unwrap(),
            format!("00000010: 61{} a", " ".repeat(46))
        );
    }

    #[test]
    fn links_are_http_only() {
        let text = "see https://a.test/x?y=1, or (http://b.test). not ftp://c.test nor xhttp://d.test or https://";
        let found: Vec<&str> = links(text).into_iter().map(|r| &text[r]).collect();
        assert_eq!(found, ["https://a.test/x?y=1", "http://b.test"]);
        let text = "see https://en.wikipedia.org/wiki/Foo_(bar) and (https://x.test/a(b)).";
        let found: Vec<&str> = links(text).into_iter().map(|r| &text[r]).collect();
        assert_eq!(
            found,
            [
                "https://en.wikipedia.org/wiki/Foo_(bar)",
                "https://x.test/a(b)"
            ]
        );
        assert!(is_http_url(" https://x.test "));
        assert!(!is_http_url("mailto:a@b.c"));
    }

    #[test]
    fn errors_and_download_names() {
        assert_eq!(
            error_message("Error invoking remote method 'send-http-request': Error: boom"),
            "Error: boom"
        );
        assert_eq!(error_message("plain"), "plain");
        let disposition = vec![
            (
                "content-disposition".into(),
                "attachment; filename=\"report.csv\"".into(),
            ),
            ("content-type".into(), "text/csv".into()),
        ];
        assert_eq!(
            download_name(&disposition, "https://x.test/a"),
            "report.csv"
        );
        assert_eq!(
            download_name(&[], "https://x.test/files/data.tar.gz?x=1"),
            "data.tar.gz"
        );
        assert_eq!(
            download_name(
                &h("content-type", "application/json; charset=utf-8"),
                "https://x.test/api/"
            ),
            "response.json"
        );
        assert_eq!(
            download_name(&h("content-type", "weird/type"), "not a url"),
            "response.txt"
        );
        let named = |value: &str| disposition_name(value);
        assert_eq!(
            named("attachment; filename=../../etc/passwd").as_deref(),
            Some("passwd")
        );
        assert_eq!(
            named("attachment; filename=..\\..\\a.txt").as_deref(),
            Some("a.txt")
        );
        assert_eq!(named("attachment; filename=.."), None);
        assert_eq!(
            named("attachment; junk; filename=a.txt").as_deref(),
            Some("a.txt")
        );
        assert_eq!(
            named("attachment; filename=\"fallback.txt\"; filename*=UTF-8''%E2%82%AC.txt")
                .as_deref(),
            Some("€.txt")
        );
        assert_eq!(
            named("attachment; filename*=UTF-8''..%2F..%2Fx").as_deref(),
            Some("x")
        );
        assert_eq!(named("inline"), None);
    }
}
