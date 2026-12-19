//! JSON lint of a code editor, as Bruno's `jsonlint` helper does it:
//! comments are allowed and a `{{variable}}` outside a string counts as a
//! value. The first error marks its line.

/// One lint error: its line (from 0) and message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub line: usize,
    pub message: String,
}

/// The text with comments blanked and every `{{variable}}` outside a
/// string turned into the number `1`, padded with spaces, so that lines
/// and columns stay where they were.
fn prepare(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let blank = |out: &mut Vec<u8>, part: &[u8]| {
        out.extend(part.iter().map(|b| if *b == b'\n' { b'\n' } else { b' ' }));
    };
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' && bytes[i] != b'\n' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(bytes.len());
                out.extend_from_slice(&bytes[start..i]);
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                let end = text[i..].find('\n').map_or(bytes.len(), |n| i + n);
                blank(&mut out, &bytes[i..end]);
                i = end;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                let end = text[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |n| i + 2 + n + 2);
                blank(&mut out, &bytes[i..end]);
                i = end;
            }
            b'{' if bytes.get(i + 1) == Some(&b'{') => {
                match text[i + 2..].find('}').map(|n| i + 2 + n) {
                    Some(close) if bytes.get(close + 1) == Some(&b'}') => {
                        let end = close + 2;
                        out.push(b'1');
                        blank(&mut out, &bytes[i + 1..end]);
                        i = end;
                    }
                    _ => {
                        out.push(b'{');
                        i += 1;
                    }
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    // Only ASCII was replaced, and only by ASCII, so the bytes stay UTF-8.
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// The first JSON error of `text`, if any. Blank text is not linted.
pub fn json(text: &str) -> Option<Error> {
    if text.trim().is_empty() {
        return None;
    }
    let prepared = prepare(text);
    let error = serde_json::from_str::<serde::de::IgnoredAny>(&prepared).err()?;
    // serde_json reports a token cut short by a line break (`tru⏎`) at
    // that break, column 0 of the next line; jsonlint reports the token's
    // own line.
    let mut line = error.line().saturating_sub(1);
    if error.column() == 0 && !error.is_eof() {
        line = line.saturating_sub(1);
    }
    let message = error.to_string();
    Some(Error { line, message })
}
