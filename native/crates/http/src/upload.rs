use crate::{interpolate, Error};
use futures_util::StreamExt;
use reqwest::multipart::{Form, Part};
use std::collections::BTreeMap;

pub const MAX_UPLOAD_BYTES: usize = 64 * 1024 * 1024;
// reqwest chains part streams recursively. Bound depth as well as total bytes.
pub const MAX_UPLOAD_PARTS: usize = 256;

/// One wire part per file, even when several share the same field name.
/// Only literal bytes cross the file authorization boundary.
#[derive(Clone)]
pub enum UploadPart {
    Text {
        name: String,
        value: String,
        content_type: String,
    },
    File {
        name: String,
        filename: String,
        bytes: Vec<u8>,
        content_type: String,
    },
}

pub(crate) async fn multipart(
    parts: Vec<UploadPart>,
    vars: &BTreeMap<String, String>,
) -> Result<(String, Vec<u8>), Error> {
    if parts.is_empty() || parts.len() > MAX_UPLOAD_PARTS {
        return Err(Error::InvalidUpload("expected 1 to 256 multipart parts"));
    }
    let mut form = Form::new().percent_encode_noop();
    for part in parts {
        let (name, mut part, mime) = match part {
            UploadPart::Text {
                name,
                value,
                content_type,
            } => (
                name,
                Part::text(interpolate(&value, vars)),
                interpolate(&content_type, vars),
            ),
            UploadPart::File {
                name,
                filename,
                bytes,
                content_type,
            } => {
                if filename.is_empty()
                    || filename.contains(['/', '\\'])
                    || filename.contains(char::is_control)
                {
                    return Err(Error::InvalidUpload("expected a file basename"));
                }
                let mut mime = interpolate(&content_type, vars);
                if mime.is_empty() {
                    mime = mime_guess::from_path(&filename)
                        .first_or_octet_stream()
                        .to_string();
                }
                (name, Part::bytes(bytes).file_name(filename), mime)
            }
        };
        let name = interpolate(&name, vars);
        if name.trim().is_empty() || name.contains(char::is_control) {
            return Err(Error::InvalidUpload("invalid multipart field name"));
        }
        if !mime.is_empty() {
            if mime.contains(char::is_control) {
                return Err(Error::InvalidUpload("invalid part content type"));
            }
            part = part
                .mime_str(&mime)
                .map_err(|_| Error::InvalidUpload("invalid part content type"))?;
        }
        // Keep spaces and UTF-8 in quoted names while escaping quoted-pairs.
        form = form.part(name.replace('\\', "\\\\").replace('"', "\\\""), part);
    }
    let mime = format!("multipart/form-data; boundary={}", form.boundary());
    // Freeze the generated boundary and body together for 307/308 replay.
    let mut stream = std::pin::pin!(form.into_stream());
    let mut body = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if chunk.len() > MAX_UPLOAD_BYTES - body.len() {
            return Err(Error::InvalidUpload("multipart body exceeds 64 MiB"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok((mime, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn multipart_limits_and_quoted_names() {
        let vars = BTreeMap::new();
        let part = UploadPart::Text {
            name: "a\"b".into(),
            value: "value".into(),
            content_type: String::new(),
        };
        let (_, bytes) = multipart(vec![part.clone(); MAX_UPLOAD_PARTS], &vars)
            .await
            .unwrap();
        assert_eq!(
            String::from_utf8(bytes)
                .unwrap()
                .matches("name=\"a\\\"b\"")
                .count(),
            MAX_UPLOAD_PARTS
        );
        assert!(multipart(vec![part; MAX_UPLOAD_PARTS + 1], &vars)
            .await
            .is_err());
        let invalid = UploadPart::Text {
            name: "bad\r\nname".into(),
            value: "value".into(),
            content_type: String::new(),
        };
        assert!(multipart(vec![invalid], &vars).await.is_err());
    }
}
