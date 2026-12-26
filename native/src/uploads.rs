//! Per-tab capabilities. Collection paths are just keys, never inputs to
//! filesystem calls. Only the native picker can add an open file handle.
mod editor;
#[cfg(test)]
mod tests;

use anyhow::{ensure, Context, Result};
use bruno_files::{MultipartValue, Request};
use bruno_http::{BodyKind, UploadPart, MAX_UPLOAD_BYTES, MAX_UPLOAD_PARTS};
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek},
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Default, Clone)]
pub struct Uploads {
    files: HashMap<String, Arc<Mutex<File>>>,
    error: Option<String>,
}

impl Uploads {
    fn selected(&mut self, picked: &Path, root: Option<&Path>) -> Result<String> {
        ensure!(picked.is_file(), "Choose a regular file");
        let file = File::open(picked)?;
        ensure!(file.metadata()?.is_file(), "Choose a regular file");
        let relative = root.and_then(|root| {
            let path = bruno_files::paths::canonical(picked).ok()?;
            bruno_files::paths::relative_to(&path, root)
        });
        let mut key = relative
            .as_deref()
            .unwrap_or(picked)
            .to_str()
            .context("Choose a file with a UTF-8 path")?
            .to_owned();
        if cfg!(windows) {
            key = key.replace('\\', "/");
        }
        self.files.insert(key.clone(), Arc::new(Mutex::new(file)));
        Ok(key)
    }

    // Called by the engine's blocking worker. Keep the handle selected by the
    // user so a later rename or symlink swap cannot redirect a read.
    fn read(&self, key: &str, remaining: &mut usize) -> Result<Vec<u8>> {
        let handle = self.files.get(key)
            .context("Choose each upload file in Body before sending. Imported paths require selection in this tab.")?;
        let mut file = handle
            .lock()
            .map_err(|_| anyhow::anyhow!("Upload file unavailable"))?;
        let len = file.metadata()?.len();
        ensure!(len <= *remaining as u64, "Upload exceeds 64 MiB");
        file.rewind()?;
        let mut bytes = Vec::with_capacity(len as usize);
        (&mut *file)
            .take(*remaining as u64 + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= *remaining, "Upload exceeds 64 MiB");
        *remaining -= bytes.len();
        Ok(bytes)
    }

    pub fn body(&self, req: &Request) -> Result<BodyKind> {
        let mut remaining = MAX_UPLOAD_BYTES;
        if req.body_type == "file" {
            let mut selected = req.binary.iter().filter(|item| item.selected);
            let item = selected.next().context("Select one binary file")?;
            ensure!(selected.next().is_none(), "Select only one binary file");
            return Ok(BodyKind::Binary {
                bytes: self.read(&item.file_path, &mut remaining)?,
                content_type: item.content_type.clone(),
            });
        }
        let mut parts = Vec::new();
        for field in req.multipart.iter().filter(|item| item.enabled) {
            let count = match &field.value {
                MultipartValue::Text(_) => 1,
                MultipartValue::Files(paths) => paths.len(),
            };
            ensure!(count > 0, "Choose files for each enabled file field");
            ensure!(
                count <= MAX_UPLOAD_PARTS - parts.len(),
                "Too many multipart parts (maximum 256)"
            );
            match &field.value {
                MultipartValue::Text(text) => parts.push(UploadPart::Text {
                    name: field.name.clone(),
                    value: text.clone(),
                    content_type: field.content_type.clone(),
                }),
                MultipartValue::Files(paths) => {
                    for path in paths {
                        let bytes = self.read(path, &mut remaining)?;
                        let filename = Path::new(path)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .context("Missing upload filename")?;
                        parts.push(UploadPart::File {
                            name: field.name.clone(),
                            filename: filename.into(),
                            bytes,
                            content_type: field.content_type.clone(),
                        });
                    }
                }
            }
        }
        Ok(BodyKind::Multipart(parts))
    }
}
