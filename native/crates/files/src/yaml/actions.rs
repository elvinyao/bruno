use super::*;

fn supported(row: &Value) -> bool {
    row["type"] == "set-variable"
        && row["phase"] == "after-response"
        && (row["selector"]["method"].is_null() || row["selector"]["method"] == "jsonq")
}

pub(super) fn read(node: &Value) -> Result<Vec<Field>> {
    list(node)?
        .iter()
        .filter(|row| supported(row))
        .map(|row| {
            let mut field = described_field(row)?;
            field.name = scalar(&row["variable"]["name"], "")?;
            field.value = scalar(&row["selector"]["expression"], "")?;
            Ok(field)
        })
        .collect()
}

fn removable(row: &Value) -> bool {
    let mut other = row.clone();
    let Some(map) = other.as_mapping_mut() else {
        return false;
    };
    map.remove("variable");
    map.remove("selector");
    simple(&other, &["type", "phase", "disabled", "description"])
        && simple(&row["selector"], &["method", "expression"])
        && simple(&row["variable"], &["name", "scope"])
}

pub(super) fn write(node: &mut Value, old: &[Field], new: &[Field]) -> Result<()> {
    let (keep, extra) = align(old, new);
    let mut edits = old.iter().zip(keep);
    let mut rows = vec![];
    for mut row in list(node)?.iter().cloned() {
        if !supported(&row) {
            rows.push(row);
            continue;
        }
        let (before, next) = edits
            .next()
            .ok_or(Invalid("inconsistent variable actions"))?;
        let Some(field) = next else {
            if !removable(&row) {
                return Err(Unsupported("deleting a variable action with metadata"));
            }
            continue;
        };
        if before.name != field.name {
            if !row["variable"].is_mapping() {
                return Err(Invalid("expected variable mapping"));
            }
            row["variable"]["name"] = field.name.clone().into();
        }
        if before.value != field.value {
            if !row["selector"].is_mapping() {
                return Err(Invalid("expected selector mapping"));
            }
            row["selector"]["expression"] = field.value.clone().into();
        }
        if before.enabled != field.enabled {
            row["disabled"] = (!field.enabled).into();
        }
        if before.description != field.description {
            set_description(&mut row, &field.description)?;
        }
        rows.push(row);
    }
    for field in extra {
        let mut row = Value::Mapping(Mapping::new());
        row["type"] = "set-variable".into();
        row["phase"] = "after-response".into();
        row["selector"]["method"] = "jsonq".into();
        row["selector"]["expression"] = field.value.clone().into();
        row["variable"]["scope"] = "runtime".into();
        row["variable"]["name"] = field.name.clone().into();
        if !field.enabled {
            row["disabled"] = true.into();
        }
        if !field.description.is_empty() {
            set_description(&mut row, &field.description)?;
        }
        rows.push(row);
    }
    *node = Value::Sequence(rows);
    Ok(())
}
