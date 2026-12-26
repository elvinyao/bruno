//! Minimal ZIP reading and writing for collection archives (Share as "Bruno
//! Collection (ZIP)" and importing one), with DEFLATE from flate2. Reading
//! refuses entries that would land outside the target folder, links and
//! archives that expand past a size limit.
use anyhow::{bail, Context, Result};
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

/// Largest total size an imported archive may expand to.
pub const MAX_EXPANDED: u64 = 512 * 1024 * 1024;
const MAX_ENTRIES: usize = 100_000;

struct Entry {
    name: String,
    crc: u32,
    compressed: u32,
    size: u32,
    offset: u32,
    method: u16,
}

/// A ZIP archive being written in memory.
#[derive(Default)]
pub struct Writer {
    data: Vec<u8>,
    entries: Vec<Entry>,
    /// Bytes of the central directory written so far by `finish`.
    directory: u64,
}

fn dos_time() -> (u16, u16) {
    // 1980-01-01 00:00: archives are reproducible and carry no local time.
    (0, (1 << 5) | 1)
}

impl Writer {
    /// Add one file. Every size the format stores in 16 or 32 bits is
    /// checked here (ZIP64 is not written), so [`Writer::finish`] cannot
    /// overflow: an archive too large for the format is an error.
    pub fn add(&mut self, name: &str, contents: &[u8]) -> Result<()> {
        const TOO_LARGE: &str = "The collection is too large for a ZIP archive";
        if self.entries.len() >= usize::from(u16::MAX) {
            bail!("The collection has too many files for a ZIP archive");
        }
        let name_len =
            u16::try_from(name.len()).context("A file name is too long for a ZIP archive")?;
        let size = u32::try_from(contents.len()).context(TOO_LARGE)?;
        let deflated = if contents.is_empty() {
            vec![]
        } else {
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
            encoder.write_all(contents)?;
            encoder.finish()?
        };
        let (method, body) = if deflated.len() < contents.len() {
            (8u16, deflated)
        } else {
            (0u16, contents.to_vec())
        };
        let compressed = u32::try_from(body.len()).context(TOO_LARGE)?;
        let crc = crc32fast::hash(contents);
        let offset = u32::try_from(self.data.len()).context(TOO_LARGE)?;
        let end = self.data.len() as u64 + 30 + name.len() as u64 + body.len() as u64;
        // This entry's central directory record, and the end record.
        let directory = self.directory + 46 + name.len() as u64;
        if end + directory + 22 > u64::from(u32::MAX) {
            bail!(TOO_LARGE);
        }
        let (time, date) = dos_time();
        let name_bytes = name.as_bytes();
        let d = &mut self.data;
        d.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        d.extend_from_slice(&20u16.to_le_bytes());
        d.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
        d.extend_from_slice(&method.to_le_bytes());
        d.extend_from_slice(&time.to_le_bytes());
        d.extend_from_slice(&date.to_le_bytes());
        d.extend_from_slice(&crc.to_le_bytes());
        d.extend_from_slice(&compressed.to_le_bytes());
        d.extend_from_slice(&size.to_le_bytes());
        d.extend_from_slice(&name_len.to_le_bytes());
        d.extend_from_slice(&0u16.to_le_bytes());
        d.extend_from_slice(name_bytes);
        d.extend_from_slice(&body);
        self.directory = directory;
        self.entries.push(Entry {
            name: name.to_owned(),
            crc,
            compressed,
            size,
            offset,
            method,
        });
        Ok(())
    }

    /// The archive's bytes. [`Writer::add`] has checked that every offset,
    /// size and count below fits its field.
    pub fn finish(mut self) -> Vec<u8> {
        let start = self.data.len() as u32;
        let (time, date) = dos_time();
        for e in &self.entries {
            let d = &mut self.data;
            d.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            d.extend_from_slice(&20u16.to_le_bytes());
            d.extend_from_slice(&20u16.to_le_bytes());
            d.extend_from_slice(&0x0800u16.to_le_bytes());
            d.extend_from_slice(&e.method.to_le_bytes());
            d.extend_from_slice(&time.to_le_bytes());
            d.extend_from_slice(&date.to_le_bytes());
            d.extend_from_slice(&e.crc.to_le_bytes());
            d.extend_from_slice(&e.compressed.to_le_bytes());
            d.extend_from_slice(&e.size.to_le_bytes());
            d.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
            d.extend_from_slice(&[0; 8]); // extra, comment, disk, internal attrs
            d.extend_from_slice(&0u32.to_le_bytes());
            d.extend_from_slice(&e.offset.to_le_bytes());
            d.extend_from_slice(e.name.as_bytes());
        }
        let size = self.data.len() as u32 - start;
        let count = self.entries.len() as u16;
        let d = &mut self.data;
        d.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        d.extend_from_slice(&[0; 4]);
        d.extend_from_slice(&count.to_le_bytes());
        d.extend_from_slice(&count.to_le_bytes());
        d.extend_from_slice(&size.to_le_bytes());
        d.extend_from_slice(&start.to_le_bytes());
        d.extend_from_slice(&0u16.to_le_bytes());
        self.data
    }
}

fn u16_at(b: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        b.get(at..at + 2).context("truncated archive")?.try_into()?,
    ))
}
fn u32_at(b: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        b.get(at..at + 4).context("truncated archive")?.try_into()?,
    ))
}

/// One file of an archive, with its relative path checked.
pub struct File {
    pub path: PathBuf,
    pub contents: Vec<u8>,
}

/// A relative path made of plain parts, or None for `..`, roots, drives,
/// and any part that is not a valid file name on every platform (Bruno's
/// name rules: no reserved characters or device names such as `CON` or
/// `nul.bru`, no trailing dot or space).
pub fn safe_relative(name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    if name.starts_with('/') || name.contains('\0') {
        return None;
    }
    let mut out = PathBuf::new();
    for part in Path::new(&name).components() {
        match part {
            Component::Normal(p) => {
                let text = p.to_str()?;
                let stem = text.split('.').next().unwrap_or(text);
                if crate::fsops::name_error(text).is_some()
                    || (stem != text
                        && !stem.is_empty()
                        && crate::fsops::name_error(stem).is_some())
                {
                    return None;
                }
                out.push(p);
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Read every file of an archive. Directories are skipped; any entry with an
/// unsafe path, a symlink mode or an unknown method fails the whole read.
pub fn read(bytes: &[u8]) -> Result<Vec<File>> {
    let tail_start = bytes.len().saturating_sub(65_557);
    let eocd = (tail_start..bytes.len().saturating_sub(21))
        .rev()
        .find(|&i| bytes[i..].starts_with(&0x0605_4b50u32.to_le_bytes()))
        .context("The file is not a ZIP archive")?;
    let count = u16_at(bytes, eocd + 10)? as usize;
    let mut at = u32_at(bytes, eocd + 16)? as usize;
    if count > MAX_ENTRIES {
        bail!("The archive has too many entries");
    }
    let mut total: u64 = 0;
    let mut files = vec![];
    for _ in 0..count {
        if u32_at(bytes, at)? != 0x0201_4b50 {
            bail!("The ZIP archive is damaged");
        }
        let flags = u16_at(bytes, at + 8)?;
        let method = u16_at(bytes, at + 10)?;
        let compressed = u32_at(bytes, at + 20)? as usize;
        let size = u32_at(bytes, at + 24)? as u64;
        let name_len = u16_at(bytes, at + 28)? as usize;
        let extra_len = u16_at(bytes, at + 30)? as usize;
        let comment_len = u16_at(bytes, at + 32)? as usize;
        let external = u32_at(bytes, at + 38)?;
        let local = u32_at(bytes, at + 42)? as usize;
        let raw_name = bytes
            .get(at + 46..at + 46 + name_len)
            .context("truncated archive")?;
        let name = String::from_utf8_lossy(raw_name).into_owned();
        at += 46 + name_len + extra_len + comment_len;
        if flags & 1 != 0 {
            bail!("Encrypted archives are not supported");
        }
        if (external >> 16) & 0o170000 == 0o120000 {
            bail!("The archive contains a link ({name}), which is not imported");
        }
        if name.ends_with('/') || name.ends_with('\\') {
            continue;
        }
        let Some(path) = safe_relative(&name) else {
            bail!("The archive contains an unsafe path: {name}");
        };
        total += size;
        if total > MAX_EXPANDED {
            bail!("The archive is too large to import");
        }
        if u32_at(bytes, local)? != 0x0403_4b50 {
            bail!("The ZIP archive is damaged");
        }
        let data_at =
            local + 30 + u16_at(bytes, local + 26)? as usize + u16_at(bytes, local + 28)? as usize;
        let raw = bytes
            .get(data_at..data_at + compressed)
            .context("truncated archive")?;
        let contents = match method {
            0 => raw.to_vec(),
            8 => {
                let mut out = Vec::with_capacity(size.min(1 << 24) as usize);
                DeflateDecoder::new(raw)
                    .take(size + 1)
                    .read_to_end(&mut out)?;
                out
            }
            _ => bail!("Unsupported compression in {name}"),
        };
        if contents.len() as u64 != size {
            bail!("The ZIP archive is damaged ({name})");
        }
        files.push(File { path, contents });
    }
    Ok(files)
}

/// One entry of an archive's central directory, as listed by [`list`]
/// (nothing is unpacked).
pub struct Listed {
    /// The entry's name as stored (folders end with `/`).
    pub name: String,
    flags: u16,
    method: u16,
    compressed: usize,
    pub size: u64,
    local: usize,
}

/// The names in an archive's central directory, read without unpacking
/// any entry (like adm-zip's `getEntries`).
pub fn list(bytes: &[u8]) -> Result<Vec<Listed>> {
    let tail_start = bytes.len().saturating_sub(65_557);
    let eocd = (tail_start..bytes.len().saturating_sub(21))
        .rev()
        .find(|&i| bytes[i..].starts_with(&0x0605_4b50u32.to_le_bytes()))
        .context("The file is not a ZIP archive")?;
    let count = u16_at(bytes, eocd + 10)? as usize;
    let mut at = u32_at(bytes, eocd + 16)? as usize;
    if count > MAX_ENTRIES {
        bail!("The archive has too many entries");
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if u32_at(bytes, at)? != 0x0201_4b50 {
            bail!("The ZIP archive is damaged");
        }
        let name_len = u16_at(bytes, at + 28)? as usize;
        let raw_name = bytes
            .get(at + 46..at + 46 + name_len)
            .context("truncated archive")?;
        out.push(Listed {
            name: String::from_utf8_lossy(raw_name).into_owned(),
            flags: u16_at(bytes, at + 8)?,
            method: u16_at(bytes, at + 10)?,
            compressed: u32_at(bytes, at + 20)? as usize,
            size: u32_at(bytes, at + 24)? as u64,
            local: u32_at(bytes, at + 42)? as usize,
        });
        at += 46 + name_len + u16_at(bytes, at + 30)? as usize + u16_at(bytes, at + 32)? as usize;
    }
    Ok(out)
}

/// Unpack one listed entry, refusing one larger than `max` bytes.
pub fn read_listed(bytes: &[u8], entry: &Listed, max: u64) -> Result<Vec<u8>> {
    if entry.flags & 1 != 0 {
        bail!("Encrypted archives are not supported");
    }
    if entry.size > max {
        bail!("The entry is too large");
    }
    let local = entry.local;
    if u32_at(bytes, local)? != 0x0403_4b50 {
        bail!("The ZIP archive is damaged");
    }
    let data_at =
        local + 30 + u16_at(bytes, local + 26)? as usize + u16_at(bytes, local + 28)? as usize;
    let raw = bytes
        .get(data_at..data_at + entry.compressed)
        .context("truncated archive")?;
    let contents = match entry.method {
        0 => raw.to_vec(),
        8 => {
            let mut out = Vec::with_capacity(entry.size as usize);
            DeflateDecoder::new(raw)
                .take(entry.size + 1)
                .read_to_end(&mut out)?;
            out
        }
        _ => bail!("Unsupported compression in {}", entry.name),
    };
    if contents.len() as u64 != entry.size {
        bail!("The ZIP archive is damaged ({})", entry.name);
    }
    Ok(contents)
}

/// Folder levels a collection export follows before it gives up with an
/// error (far beyond what a file system path can usually hold).
pub const MAX_ARCHIVE_DEPTH: usize = 1_000;

/// Archive every regular file under `dir` (links and ignored names skipped),
/// with paths relative to `dir`'s parent so the archive opens to one folder.
/// Every folder level is archived, as Bruno does; a tree deeper than
/// [`MAX_ARCHIVE_DEPTH`] is an error rather than a partial archive.
#[cfg(test)]
pub fn archive_dir(dir: &Path, skip: &dyn Fn(&str) -> bool) -> Result<Vec<u8>> {
    archive_dir_with(dir, &|name, _| skip(name))
}

/// Whether a path part names a `.git` folder as Windows or macOS would
/// open it: in any case, with the trailing dots and spaces Windows drops,
/// with an NTFS stream suffix (`.git::$INDEX_ALLOCATION`), or as its 8.3
/// short name (`GIT~1`). One check for every archive import and export.
pub fn is_git_name(name: &str) -> bool {
    let name = name.split(':').next().unwrap_or("");
    let lower = name.trim_end_matches(['.', ' ']).to_ascii_lowercase();
    lower == ".git"
        || lower
            .strip_prefix("git~")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether a collection ZIP export leaves an entry out: `node_modules` and
/// `.git` (as Bruno does) and, unlike Bruno, every `.env` / `.env.*` file at
/// any level, so secrets never travel with a shared archive (decision D14).
pub fn export_skips(name: &str, is_dir: bool) -> bool {
    let lower = name.to_lowercase();
    if is_dir {
        return lower == "node_modules" || is_git_name(name);
    }
    lower == "node_modules" || is_git_name(name) || is_dotenv_name(name)
}

/// `.env` or `.env.<anything>` (`.env.local`, `.env.production`, …), in
/// any case: `.ENV` is the same file as `.env` on macOS and Windows.
pub fn is_dotenv_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == ".env" || lower.starts_with(".env.")
}

/// The collection export Bruno's "Share → ZIP" makes, with the files
/// [`export_skips`] names left out.
pub fn archive_collection(dir: &Path) -> Result<Vec<u8>> {
    archive_dir_with(dir, &export_skips)
}

/// [`archive_dir`] with a skip test that also sees whether the entry is a
/// folder (`true`) or a file.
pub fn archive_dir_with(dir: &Path, skip: &dyn Fn(&str, bool) -> bool) -> Result<Vec<u8>> {
    let base = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "collection".into());
    archive_tree(dir, base, skip)
}

/// [`archive_dir_with`] with paths relative to `dir` itself, as Bruno's
/// workspace export writes them (no enclosing folder).
pub fn archive_contents_with(dir: &Path, skip: &dyn Fn(&str, bool) -> bool) -> Result<Vec<u8>> {
    archive_tree(dir, String::new(), skip)
}

fn archive_tree(dir: &Path, base: String, skip: &dyn Fn(&str, bool) -> bool) -> Result<Vec<u8>> {
    let mut writer = Writer::default();
    // Depth first, in name order (a folder's contents right where the
    // folder sorts), without recursion: one frame per open folder.
    let listing = |dir: &Path| -> Result<std::vec::IntoIter<fs::DirEntry>> {
        let mut entries: Vec<_> = fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
        entries.sort_by_key(|e| e.file_name());
        Ok(entries.into_iter())
    };
    let mut frames = vec![(listing(dir)?, base)];
    while let Some((entries, rel)) = frames.last_mut() {
        let Some(e) = entries.next() else {
            frames.pop();
            continue;
        };
        let name = e.file_name().to_string_lossy().into_owned();
        let meta = fs::symlink_metadata(e.path())?;
        if skip(&name, meta.is_dir()) {
            continue;
        }
        let path = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        if meta.is_dir() {
            if frames.len() > MAX_ARCHIVE_DEPTH {
                bail!(
                    "The collection's folders are nested more than {MAX_ARCHIVE_DEPTH} levels deep"
                );
            }
            frames.push((listing(&e.path())?, path));
        } else if meta.is_file() {
            writer.add(&path, &fs::read(e.path())?)?;
        }
    }
    Ok(writer.finish())
}

/// Extract files below `target` (which must exist). Nothing is written when
/// any entry is unsafe; an existing file is never replaced.
pub fn extract(files: &[File], target: &Path) -> Result<()> {
    let target = target.canonicalize()?;
    for f in files {
        let out = target.join(&f.path);
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
            if !parent.canonicalize()?.starts_with(&target) {
                bail!("refusing to write outside {}", target.display());
            }
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out)?;
        file.write_all(&f.contents)?;
    }
    Ok(())
}
