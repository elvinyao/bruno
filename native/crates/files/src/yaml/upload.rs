use super::*;

fn file_paths(value: &Value) -> Result<Vec<String>> {
    match value {
        Value::Sequence(items) => items.iter().map(|v| scalar(v, "")).collect(),
        Value::Null => Ok(Vec::new()),
        Value::String(path) => Ok(vec![path.clone()]),
        _ => Err(Invalid("expected multipart file paths")),
    }
}

pub(super) fn read(
    data: &Value,
    mode: &mut String,
) -> Result<(Vec<MultipartField>, Vec<BinaryFile>)> {
    let mut multipart = Vec::new();
    let mut binary = Vec::new();
    match mode.as_str() {
        "multipart-form" | "multipartForm" => {
            *mode = "multipartForm".into();
            for row in list(data)? {
                let value = match scalar(&row["type"], "text")?.as_str() {
                    "text" => MultipartValue::Text(read_field(row)?.value),
                    "file" => MultipartValue::Files(file_paths(&row["value"])?),
                    _ => return Err(Unsupported("unknown multipart field type")),
                };
                multipart.push(MultipartField {
                    name: scalar(&row["name"], "")?,
                    value,
                    content_type: scalar(&row["contentType"], "")?,
                    enabled: row["disabled"] != true,
                });
            }
        }
        "file" => {
            for row in list(data)? {
                binary.push(BinaryFile {
                    file_path: scalar(&row["filePath"], "")?,
                    selected: row["selected"] == true,
                    content_type: scalar(&row["contentType"], "")?,
                });
            }
        }
        _ => {}
    }
    Ok((multipart, binary))
}

pub(super) fn changed(old: &Request, new: &Request) -> bool {
    old.multipart != new.multipart
        || old.binary != new.binary
        || (old.body_type != new.body_type
            && [&old.body_type, &new.body_type]
                .iter()
                .any(|m| matches!(m.as_str(), "file" | "multipartForm")))
}

fn multipart_row(field: &MultipartField) -> Value {
    let mut row = Value::Mapping(Mapping::new());
    row["name"] = field.name.clone().into();
    let (kind, value) = match &field.value {
        MultipartValue::Text(text) => ("text", Value::String(text.clone())),
        MultipartValue::Files(paths) => (
            "file",
            Value::Sequence(paths.iter().cloned().map(Value::String).collect()),
        ),
    };
    row["type"] = kind.into();
    row["value"] = value;
    if !field.enabled {
        row["disabled"] = true.into();
    }
    if !field.content_type.is_empty() {
        row["contentType"] = field.content_type.clone().into();
    }
    row
}

fn binary_row(file: &BinaryFile) -> Value {
    let mut row = Value::Mapping(Mapping::new());
    row["filePath"] = file.file_path.clone().into();
    row["selected"] = file.selected.into();
    if !file.content_type.is_empty() {
        row["contentType"] = file.content_type.clone().into();
    }
    row
}

fn rows(req: &Request) -> Vec<Value> {
    match req.body_type.as_str() {
        "file" => req.binary.iter().map(binary_row).collect(),
        "multipartForm" => req.multipart.iter().map(multipart_row).collect(),
        _ => Vec::new(),
    }
}

fn removable(row: &Value) -> bool {
    row.as_mapping().is_some_and(|map| {
        map.iter().all(|(key, value)| {
            matches!(
                key.as_str(),
                Some(
                    "filePath"
                        | "selected"
                        | "name"
                        | "type"
                        | "value"
                        | "disabled"
                        | "contentType"
                )
            ) && !value.is_mapping()
        })
    })
}

// Only change properties the user edited. Keep descriptions, extension keys,
// explicit defaults, scalar styles and typed text wrappers in the source tree.
fn update_rows(data: &Value, before: &[Value], after: &[Value]) -> Result<Value> {
    let mut result = Vec::new();
    let original_rows = list(data)?;
    if original_rows.len() != before.len() {
        return Err(Invalid("inconsistent upload list"));
    }
    for (i, original) in original_rows.iter().enumerate() {
        let j = result.len();
        let old = &before[i];
        if before.len() - i > after.len() - j
            && after.get(j).is_none_or(|new| {
                old["name"] != new["name"]
                    || old["filePath"] != new["filePath"]
                    || (old != new && before.get(i + 1) == Some(new))
            })
        {
            if !removable(original) {
                return Err(Unsupported("deleting an upload with metadata"));
            }
            continue;
        }
        let new = &after[j];
        let mut row = original.clone();
        for key in [
            "name",
            "filePath",
            "type",
            "value",
            "selected",
            "disabled",
            "contentType",
        ] {
            if old[key] == new[key] {
                continue;
            }
            if key == "value" && row[key].is_mapping() {
                if new["type"] != "text" {
                    return Err(Unsupported("replacing a typed multipart value"));
                }
                row[key]["data"] = new[key].clone();
            } else {
                row[key] = match key {
                    "disabled" => Value::Bool(new[key] == true),
                    "contentType" if new[key].is_null() => Value::String(String::new()),
                    _ => new[key].clone(),
                };
            }
        }
        result.push(row);
    }
    result.extend_from_slice(&after[result.len()..]);
    Ok(Value::Sequence(result))
}

pub(super) fn edit(http: &mut Value, old: &Request, new: &Request) -> Result<()> {
    let body = &mut http["body"];
    if old.body_type == new.body_type {
        body["data"] = update_rows(&body["data"], &rows(old), &rows(new))?;
        return Ok(());
    }
    if matches!(
        old.body_type.as_str(),
        "file" | "multipartForm" | "formUrlEncoded"
    ) && !list(&body["data"])?.iter().all(removable)
    {
        return Err(Unsupported("replacing form data with metadata"));
    }
    match new.body_type.as_str() {
        "none" => {
            if body.as_mapping().is_none_or(|m| {
                m.keys()
                    .any(|key| !matches!(key.as_str(), Some("type" | "data")))
            }) {
                return Err(Unsupported("removing body with metadata"));
            }
            http.as_mapping_mut().unwrap().remove("body");
        }
        "formUrlEncoded" => {
            body["type"] = "form-urlencoded".into();
            body["data"] = Value::Sequence(vec![]);
            set_fields(&mut body["data"], None, &[], &new.form)?;
        }
        "file" | "multipartForm" => {
            body["type"] = if new.body_type == "file" {
                "file"
            } else {
                "multipart-form"
            }
            .into();
            body["data"] = Value::Sequence(rows(new));
        }
        _ => {
            body["type"] = new.body_type.clone().into();
            body["data"] = new.body.clone().into();
        }
    }
    Ok(())
}
