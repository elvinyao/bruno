use super::*;

const MULTIPART: &str = "body:multipart-form";
const BINARY: &str = "body:file";

fn split_type(value: &str) -> (&str, &str) {
    if let Some((text, mime)) = value
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once("@contentType("))
    {
        (text.trim_end_matches([' ', '\t']), mime.trim())
    } else {
        (value, "")
    }
}

fn paths(value: &str) -> Option<&str> {
    value.strip_prefix("@file(")?.strip_suffix(')')
}

pub(super) fn read(file: &Bru<'_>, mode: &str) -> Result<(Vec<MultipartField>, Vec<BinaryFile>)> {
    let mut multipart = vec![];
    let mut binary = vec![];
    match mode {
        "multipartForm" => {
            for row in file.fields(MULTIPART)? {
                let (text, mime) = split_type(&row.value);
                let value = match paths(text) {
                    Some(list) => MultipartValue::Files(
                        list.split('|')
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                            .collect(),
                    ),
                    None => MultipartValue::Text(text.into()),
                };
                multipart.push(MultipartField {
                    name: row.name,
                    value,
                    content_type: mime.into(),
                    enabled: row.enabled,
                });
            }
        }
        "file" => {
            for row in file.fields(BINARY)? {
                let (text, mime) = split_type(&row.value);
                binary.push(BinaryFile {
                    file_path: paths(text).ok_or(Invalid("expected @file(path)"))?.into(),
                    selected: row.enabled,
                    content_type: mime.into(),
                });
            }
        }
        _ => {}
    }
    Ok((multipart, binary))
}

fn with_type(value: String, mime: &str) -> Result<String> {
    if mime.contains(['\n', '\r', ')']) {
        return Err(Invalid("invalid @contentType annotation"));
    }
    Ok(if mime.is_empty() {
        value
    } else if value.is_empty() {
        format!("@contentType({mime})")
    } else {
        format!("{value} @contentType({mime})")
    })
}

// Multiline text closes before the MIME annotation, on the same line.
pub(super) fn encode(value: &str, nl: &str) -> Result<String> {
    let (text, mime) = split_type(value);
    with_type(encode_value(text, nl)?, mime)
}

fn multipart_field(part: &MultipartField) -> Result<Field> {
    let value = match &part.value {
        MultipartValue::Text(s) => s.clone(),
        MultipartValue::Files(paths) => {
            if paths.iter().any(|p| p.contains(['|', '\n', '\r'])) {
                return Err(Invalid("invalid Bruno multipart file path"));
            }
            format!("@file({})", paths.join("|"))
        }
    };
    Ok(Field {
        data_type: String::new(),
        description: String::new(),
        name: part.name.clone(),
        enabled: part.enabled,
        value: with_type(value, &part.content_type)?,
    })
}

pub(super) fn edit(
    file: &Bru<'_>,
    edits: &mut Vec<Edit>,
    old: &Request,
    new: &Request,
) -> Result<()> {
    let switched = old.body_type != new.body_type;
    let (block, fields) = match new.body_type.as_str() {
        "multipartForm" if switched || old.multipart != new.multipart => (
            MULTIPART,
            new.multipart
                .iter()
                .map(multipart_field)
                .collect::<Result<Vec<_>>>()?,
        ),
        "file" if switched || old.binary != new.binary => {
            let original = file.fields(BINARY)?;
            let mut fields = Vec::new();
            for (i, item) in new.binary.iter().enumerate() {
                if item.file_path.contains(['\n', '\r']) {
                    return Err(Invalid("invalid Bruno file path"));
                }
                // Older files use file1, file2, ... instead of repeated file keys.
                let slot = if new.binary.len() < old.binary.len() {
                    old.binary
                        .iter()
                        .position(|f| f.file_path == item.file_path)
                        .unwrap_or(i)
                } else {
                    i
                };
                let name = original.get(slot).map_or("file", |f| f.name.as_str());
                fields.push(Field {
                    data_type: String::new(),
                    description: String::new(),
                    name: name.into(),
                    enabled: item.selected,
                    value: with_type(format!("@file({})", item.file_path), &item.content_type)?,
                });
            }
            (BINARY, fields)
        }
        _ => return Ok(()),
    };
    if switched && file.block(block)?.is_some() {
        let (multipart, binary) = read(file, &new.body_type)?;
        if multipart != new.multipart || binary != new.binary {
            return Err(Unsupported("would overwrite a stored inactive upload"));
        }
        return Ok(());
    }
    file.set_fields(edits, block, &fields)
}
