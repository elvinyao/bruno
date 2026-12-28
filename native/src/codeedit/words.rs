//! Bruno's "anyword" completion of one-line fields (B20): a fixed list of
//! words, such as standard header names or MIME types, offered while a
//! word is typed (`utils/codemirror/autocomplete.js`).
use super::marks::{Completion, Insert};

/// The standard HTTP header names Bruno offers (`know-your-http-well`
/// 0.5.0 `headers`).
pub const HEADER_NAMES: &[&str] = &[
    "A-IM",
    "Accept",
    "Accept-Additions",
    "Accept-Charset",
    "Accept-Datetime",
    "Accept-Encoding",
    "Accept-Features",
    "Accept-Language",
    "Accept-Patch",
    "Accept-Ranges",
    "Age",
    "Allow",
    "ALPN",
    "Alt-Svc",
    "Alt-Used",
    "Alternates",
    "Apply-To-Redirect-Ref",
    "Authentication-Control",
    "Authentication-Info",
    "Authorization",
    "C-Ext",
    "C-Man",
    "C-Opt",
    "C-PEP",
    "C-PEP-Info",
    "Cache-Control",
    "CalDAV-Timezones",
    "Close",
    "Connection",
    "Content-Base",
    "Content-Disposition",
    "Content-Encoding",
    "Content-ID",
    "Content-Language",
    "Content-Length",
    "Content-Location",
    "Content-MD5",
    "Content-Range",
    "Content-Script-Type",
    "Content-Style-Type",
    "Content-Type",
    "Content-Version",
    "Cookie",
    "Cookie2",
    "DASL",
    "DAV",
    "Date",
    "Default-Style",
    "Delta-Base",
    "Depth",
    "Derived-From",
    "Destination",
    "Differential-ID",
    "Digest",
    "ETag",
    "Expect",
    "Expires",
    "Ext",
    "Forwarded",
    "From",
    "GetProfile",
    "Hobareg",
    "Host",
    "HTTP2-Settings",
    "IM",
    "If",
    "If-Match",
    "If-Modified-Since",
    "If-None-Match",
    "If-Range",
    "If-Schedule-Tag-Match",
    "If-Unmodified-Since",
    "Keep-Alive",
    "Label",
    "Last-Modified",
    "Link",
    "Location",
    "Lock-Token",
    "Man",
    "Max-Forwards",
    "Memento-Datetime",
    "Meter",
    "MIME-Version",
    "Negotiate",
    "Opt",
    "Optional-WWW-Authenticate",
    "Ordering-Type",
    "Origin",
    "Overwrite",
    "P3P",
    "PEP",
    "PICS-Label",
    "Pep-Info",
    "Position",
    "Pragma",
    "Prefer",
    "Preference-Applied",
    "ProfileObject",
    "Protocol",
    "Protocol-Info",
    "Protocol-Query",
    "Protocol-Request",
    "Proxy-Authenticate",
    "Proxy-Authentication-Info",
    "Proxy-Authorization",
    "Proxy-Features",
    "Proxy-Instruction",
    "Public",
    "Public-Key-Pins",
    "Public-Key-Pins-Report-Only",
    "Range",
    "Redirect-Ref",
    "Referer",
    "Retry-After",
    "Safe",
    "Schedule-Reply",
    "Schedule-Tag",
    "Sec-WebSocket-Accept",
    "Sec-WebSocket-Extensions",
    "Sec-WebSocket-Key",
    "Sec-WebSocket-Protocol",
    "Sec-WebSocket-Version",
    "Security-Scheme",
    "Server",
    "Set-Cookie",
    "Set-Cookie2",
    "SetProfile",
    "SLUG",
    "SoapAction",
    "Status-URI",
    "Strict-Transport-Security",
    "Surrogate-Capability",
    "Surrogate-Control",
    "TCN",
    "TE",
    "Timeout",
    "Topic",
    "Trailer",
    "Transfer-Encoding",
    "TTL",
    "Urgency",
    "URI",
    "Upgrade",
    "User-Agent",
    "Variant-Vary",
    "Vary",
    "Via",
    "WWW-Authenticate",
    "Want-Digest",
    "Warning",
    "X-Frame-Options",
];

/// Bruno's `MimeTypes` (`utils/codemirror/autocompleteConstants.js`).
pub const MIME_TYPES: &[&str] = &[
    "application/atom+xml",
    "application/ecmascript",
    "application/json",
    "application/vnd.api+json",
    "application/javascript",
    "application/octet-stream",
    "application/ogg",
    "application/pdf",
    "application/postscript",
    "application/rdf+xml",
    "application/rss+xml",
    "application/soap+xml",
    "application/font-woff",
    "application/x-yaml",
    "application/xhtml+xml",
    "application/xml",
    "application/xml-dtd",
    "application/xop+xml",
    "application/zip",
    "application/gzip",
    "application/graphql",
    "application/x-www-form-urlencoded",
    "audio/basic",
    "audio/L24",
    "audio/mp4",
    "audio/mpeg",
    "audio/ogg",
    "audio/vorbis",
    "audio/vnd.rn-realaudio",
    "audio/vnd.wave",
    "audio/webm",
    "image/gif",
    "image/jpeg",
    "image/pjpeg",
    "image/png",
    "image/svg+xml",
    "image/tiff",
    "message/http",
    "message/imdn+xml",
    "message/partial",
    "message/rfc822",
    "multipart/mixed",
    "multipart/alternative",
    "multipart/related",
    "multipart/form-data",
    "multipart/signed",
    "multipart/encrypted",
    "text/cmd",
    "text/css",
    "text/csv",
    "text/html",
    "text/plain",
    "text/vcard",
    "text/xml",
];

/// Bruno's `WORD_PATTERN` (`/[\w.$/-]/`).
fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '$' | '/' | '-')
}

/// The word around byte `cursor` on its line and what completion would
/// replace (`extractWordFromLine` + `calculateWordReplacementPositions`).
pub fn word_at(text: &str, cursor: usize) -> Option<Completion> {
    let line_start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[cursor..].find('\n').map_or(text.len(), |i| cursor + i);
    let start = text[line_start..cursor]
        .char_indices()
        .rev()
        .take_while(|(_, c)| word_char(*c))
        .last()
        .map_or(cursor, |(i, _)| line_start + i);
    let end = cursor
        + text[cursor..line_end]
            .chars()
            .take_while(|c| word_char(*c))
            .map(char::len_utf8)
            .sum::<usize>();
    if start == end {
        return None;
    }
    let word = &text[start..end];
    let (from, to) = if word.ends_with('.') {
        (end, cursor)
    } else if let Some(dot) = word.rfind('.') {
        (start + dot + 1, end)
    } else {
        (start, end)
    };
    Some(Completion {
        from,
        to,
        word: word.to_owned(),
        insert: Insert::Word,
    })
}

/// Bruno's `HINT_ROOTS` decide a word is a script API word
/// (`determineWordContext`), for which these fields offer nothing.
fn api_word(word: &str) -> bool {
    let lower = word.to_lowercase();
    ["bru", "req", "res"]
        .iter()
        .any(|root| root.starts_with(&lower) || lower.starts_with(root))
}

/// `generateProgressiveHints`: `a.b.c` gives `a`, `a.b`, `a.b.c`.
fn progressive(hint: &str) -> Vec<String> {
    let parts: Vec<&str> = hint.split('.').collect();
    (1..=parts.len()).map(|i| parts[..i].join(".")).collect()
}

fn order(a: &String, b: &String) -> std::cmp::Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| a.cmp(b))
}

/// The hints for `word` from `words`: those holding it (any case), the
/// ones it starts offered segment by segment first, at most 50
/// (`filterHintsByContext` + `extractNextSegmentSuggestions`).
pub fn hints(words: &[&str], word: &str) -> Vec<String> {
    if word.is_empty() || api_word(word) {
        return Vec::new();
    }
    let mut all: Vec<String> = words.iter().flat_map(|w| progressive(w)).collect();
    all.sort();
    all.dedup();
    let lower = word.to_lowercase();
    let mut prefix: Vec<String> = Vec::new();
    let mut substring: Vec<String> = Vec::new();
    for hint in all.iter().filter(|h| h.to_lowercase().contains(&lower)) {
        let lower_hint = hint.to_lowercase();
        if lower_hint.starts_with(&lower) {
            let segment = if lower_hint == lower {
                hint[hint.rfind('.').map_or(0, |i| i + 1)..].to_owned()
            } else if word.ends_with('.') {
                let after = &hint[word.len()..];
                after.split('.').next().unwrap_or_default().to_owned()
            } else {
                let start = word.rfind('.').map_or(0, |i| i + 1);
                let rest = &hint[start..];
                rest.split('.').next().unwrap_or_default().to_owned()
            };
            if !prefix.contains(&segment) {
                prefix.push(segment);
            }
        } else if !substring.contains(hint) {
            substring.push(hint.clone());
        }
    }
    prefix.sort_by(order);
    substring.sort_by(order);
    prefix.extend(substring);
    prefix.truncate(50);
    prefix
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_complete_as_bruno_offers_them() {
        let found = hints(HEADER_NAMES, "content-t");
        assert_eq!(found, vec!["Content-Type"]);
        let found = hints(HEADER_NAMES, "auth");
        assert_eq!(
            found,
            [
                "Authentication-Control",
                "Authentication-Info",
                "Authorization",
                "Optional-WWW-Authenticate",
                "Proxy-Authenticate",
                "Proxy-Authentication-Info",
                "Proxy-Authorization",
                "WWW-Authenticate",
            ]
        );
        // Words Bruno takes for script API roots offer nothing.
        assert!(hints(HEADER_NAMES, "re").is_empty());
        assert!(hints(HEADER_NAMES, "").is_empty());
        // MIME types: `application/vnd.` offers the next segment.
        assert_eq!(hints(MIME_TYPES, "application/vnd."), vec!["api+json"]);
        assert_eq!(
            hints(MIME_TYPES, "json")[..2],
            ["application/json", "application/vnd.api+json"]
        );
    }

    #[test]
    fn word_at_finds_what_completion_replaces() {
        let c = word_at("Content-Ty", 10).unwrap();
        assert_eq!((c.from, c.to, c.word.as_str()), (0, 10, "Content-Ty"));
        let c = word_at("x application/vnd.ap", 20).unwrap();
        assert_eq!((c.from, c.to), (18, 20));
        assert_eq!(c.word, "application/vnd.ap");
        let c = word_at("a.", 2).unwrap();
        assert_eq!((c.from, c.to), (2, 2));
        assert!(word_at("a ", 2).is_none());
    }
}
