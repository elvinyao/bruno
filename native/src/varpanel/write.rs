//! Changing a variable where it is defined, as Bruno's
//! `updateVariableInScope` does: an enabled variable of that name gets the
//! value, otherwise a new enabled one is added. Every file goes through the
//! files crate's checked, atomic writers.
use anyhow::{anyhow, Result};
use bruno_files::{EnvironmentDocument, Field};
use std::path::Path;

/// How a write treats the data type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DataType<'a> {
    /// Request, folder and collection variables: Bruno spreads
    /// `dataType: data.dataType`, so no type means the string type.
    Set(Option<&'a str>),
}

fn stored(data_type: &str) -> String {
    bruno_files::stored_data_type(data_type).to_owned()
}

/// Set `name` among `fields`: its last enabled row, or a new enabled row.
/// Returns whether one existed.
pub fn set_field(
    fields: &mut Vec<Field>,
    name: &str,
    value: &str,
    data_type: DataType<'_>,
) -> bool {
    let apply = |field: &mut Field| {
        field.value = value.to_owned();
        match data_type {
            DataType::Set(kind) => field.data_type = kind.map(stored).unwrap_or_default(),
        }
    };
    if let Some(field) = fields
        .iter_mut()
        .rev()
        .find(|f| f.enabled && f.name == name)
    {
        apply(field);
        return true;
    }
    let mut field = Field {
        name: name.to_owned(),
        ..Default::default()
    };
    apply(&mut field);
    fields.push(field);
    false
}

/// Set `name` in the environment `file` under `root` (a collection, or the
/// workspace for a global environment). As Bruno's `withDataType`, no type
/// keeps the row's type. A secret keeps no value here (D10).
pub fn write_environment(
    root: &Path,
    file: &str,
    name: &str,
    value: &str,
    data_type: Option<&str>,
) -> Result<bool> {
    let mut doc = EnvironmentDocument::open(root, file)?;
    if doc.active_secret_names().iter().any(|s| s == name) {
        return Err(anyhow!(
            "\"{name}\" is a secret: Bruno Native keeps secret values only in .env files"
        ));
    }
    let existing = doc
        .variables_mut()
        .filter(|(_, f)| f.enabled && f.name == name)
        .map(|(i, _)| i)
        .last();
    let existed = existing.is_some();
    match existing {
        Some(index) => {
            if let Some((_, field)) = doc.variables_mut().find(|(i, _)| *i == index) {
                field.value = value.to_owned();
                if let Some(kind) = data_type {
                    field.data_type = stored(kind);
                }
            }
        }
        None => doc.push(Field {
            name: name.to_owned(),
            value: value.to_owned(),
            data_type: data_type.map(stored).unwrap_or_default(),
            ..Default::default()
        }),
    }
    doc.save()?;
    Ok(existed)
}

/// Set a collection variable in `collection.bru` / `opencollection.yml`.
pub fn write_collection(
    root: &Path,
    name: &str,
    value: &str,
    data_type: Option<&str>,
) -> Result<bool> {
    let mut doc = bruno_files::CollectionSettings::open(root)?;
    let existed = set_field(
        &mut doc.scope_mut().vars,
        name,
        value,
        DataType::Set(data_type),
    );
    doc.save()?;
    Ok(existed)
}

/// Set a folder variable in the folder's settings file, made on the
/// first write as a new folder's file would be.
pub fn write_folder(
    root: &Path,
    dir: &Path,
    name: &str,
    value: &str,
    data_type: Option<&str>,
) -> Result<bool> {
    let seed = crate::fsops::folder_seed(root, dir)?;
    let mut doc = bruno_files::FolderSettings::open(dir, seed)?;
    let existed = set_field(
        &mut doc.scope_mut().vars,
        name,
        value,
        DataType::Set(data_type),
    );
    doc.save()?;
    Ok(existed)
}

/// Bruno's toast after a variable was saved.
pub fn saved_toast(name: &str, existed: bool) -> String {
    format!(
        "Variable \"{name}\" {}",
        if existed { "updated" } else { "created" }
    )
}
