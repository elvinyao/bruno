//! Paths as Windows' `canonicalize` gives them, without the verbatim
//! prefix (`\\?\`) where they can do without it, so a canonical path
//! compares equal to the same folder as the user, a file dialog or a
//! stored setting spells it.
//!
//! The text work is in pure functions over `&str`, the same on every
//! system, so it is tested everywhere; the `Path` wrappers only choose
//! whether to apply it (on Windows).
use std::path::{Path, PathBuf};

/// MAX_PATH less the terminating NUL.
const MAX_PATH: usize = 260;

/// The verbatim prefix a path's text starts with, either slash, with the
/// rest of the text and the separator the prefix used.
fn verbatim(text: &str) -> Option<(&str, char)> {
    [(r"\\?\", '\\'), ("//?/", '/')]
        .into_iter()
        .find_map(|(prefix, sep)| text.strip_prefix(prefix).map(|rest| (rest, sep)))
}

/// A drive (`C:`) at the start of `rest`, followed by a separator.
fn drive(rest: &str, sep: char) -> bool {
    let bytes = rest.as_bytes();
    bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == sep as u8
}

/// A UNC `server` and `share` at the start of `rest` (after `UNC\`), both
/// there and the server not `?` or `.` (which would read as another
/// verbatim or device path once the prefix is gone).
fn unc_parts(rest: &str, sep: char) -> bool {
    let mut parts = rest.split(sep);
    let server = parts.next().unwrap_or("");
    let share = parts.next().unwrap_or("");
    !server.is_empty() && !share.is_empty() && !matches!(server, "?" | ".")
}

/// Whether a name means the same with and without the verbatim prefix
/// (`dunce`'s rules): no character Windows refuses in a name, not a
/// device name Windows reserves (also with an extension), not ending in
/// a dot or a space.
fn plain_name(part: &str) -> bool {
    let refused = |c: char| {
        c.is_control() || matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*' | '/' | '\\')
    };
    if part.is_empty() || part.chars().any(refused) || part.ends_with(['.', ' ']) {
        return false;
    }
    let stem = part
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && matches!(stem.as_bytes()[3], b'1'..=b'9'));
    !reserved
}

/// Windows' verbatim prefix taken off a path's text, as `dunce` does:
/// `\\?\C:\x` is `C:\x` and `\\?\UNC\server\share` is
/// `\\server\share`, with either slash. `None` when there is no such prefix
/// or the path needs it (another kind of volume, a drive with no folder
/// after it, a name Windows reserves or refuses, a part ending in a dot or
/// a space, or a path too long without it). Plain string work, so it is
/// the same on every system.
pub fn simplified_str(text: &str) -> Option<String> {
    let (rest, sep) = verbatim(text)?;
    let names_ok = |path: &str| path.split(sep).filter(|p| !p.is_empty()).all(plain_name);
    let unc = format!("UNC{sep}");
    let out = if let Some(share) = rest.strip_prefix(&unc) {
        if !unc_parts(share, sep) || !names_ok(share) {
            return None;
        }
        format!("{sep}{sep}{share}")
    } else {
        if !drive(rest, sep) || !names_ok(&rest[3..]) {
            return None;
        }
        rest.to_owned()
    };
    (out.encode_utf16().count() < MAX_PATH).then_some(out)
}

/// A path's text for comparing paths only, never for opening one: any
/// verbatim prefix on a drive or a UNC share is taken off, also where the
/// path needs it to be opened (deep or with reserved names), so
/// `\\?\C:\deep\...` and `C:\deep\...` compare equal and a folder's
/// short spelling contains its verbatim children. Plain string work.
pub fn key_str(text: &str) -> String {
    let Some((rest, sep)) = verbatim(text) else {
        return text.to_owned();
    };
    let unc = format!("UNC{sep}");
    if let Some(share) = rest.strip_prefix(&unc) {
        return format!("{sep}{sep}{share}");
    }
    let bytes = rest.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        // `\\?\C:` is the drive's root, never `C:`'s current folder.
        if bytes.len() == 2 {
            return format!("{rest}{sep}");
        }
        if bytes[2] == sep as u8 {
            return rest.to_owned();
        }
    }
    text.to_owned()
}

/// A path without Windows' verbatim prefix where it can do without
/// (`canonicalize` adds it on Windows). Unchanged on other systems.
pub fn simplified(path: PathBuf) -> PathBuf {
    if !cfg!(windows) {
        return path;
    }
    strip_verbatim(path)
}

/// [`simplified`] on every system: for text that may have been written on
/// Windows, such as a stored setting.
pub fn strip_verbatim(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(simplified_str) {
        Some(text) => PathBuf::from(text),
        None => path,
    }
}

/// `canonicalize` without the verbatim prefix.
pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    path.canonicalize().map(simplified)
}

/// A path for comparing only ([`key_str`] on Windows, the path itself
/// elsewhere). Never open the result.
pub fn key(path: &Path) -> PathBuf {
    if !cfg!(windows) {
        return path.to_owned();
    }
    match path.to_str() {
        Some(text) => PathBuf::from(key_str(text)),
        None => path.to_owned(),
    }
}

/// Whether two paths are the same, with or without a verbatim prefix.
pub fn same(a: &Path, b: &Path) -> bool {
    key(a) == key(b)
}

/// Whether `path` is `root` or inside it, by whole parts, with or without
/// a verbatim prefix on either.
pub fn within(path: &Path, root: &Path) -> bool {
    key(path).starts_with(key(root))
}

/// `path` relative to `root` when it is inside it, with or without a
/// verbatim prefix on either.
pub fn relative_to(path: &Path, root: &Path) -> Option<PathBuf> {
    key(path).strip_prefix(key(root)).ok().map(Path::to_owned)
}

/// Paths at least this long (UTF-16 units) go to [`long`]'s callers in
/// verbatim form. `std` adds the prefix itself past 248 units, but
/// `tempfile`'s rename hands its text to `MoveFileExW` as it is, which
/// fails past MAX_PATH (os error 3); a temporary file's own name adds
/// about a dozen units to its folder's, so this leaves room for it.
const LONG: usize = 200;

/// The verbatim form of an absolute drive or UNC path's text, as Windows'
/// own file calls take it past MAX_PATH: `C:\x` is `\\?\C:\x` and
/// `\\server\share\x` is `\\?\UNC\server\share\x`. `None` for text that
/// already has a prefix, a relative or drive-relative path, a forward
/// slash or a `.` or `..` part (the prefix turns off Windows' own
/// clean-up of those). Plain string work.
pub fn verbatim_str(text: &str) -> Option<String> {
    if verbatim(text).is_some() || text.starts_with(r"\\.\") || text.contains('/') {
        return None;
    }
    let tidy = |rest: &str| rest.split('\\').all(|p| p != "." && p != "..");
    if let Some(share) = text.strip_prefix(r"\\") {
        return (unc_parts(share, '\\') && tidy(share)).then(|| format!(r"\\?\UNC\{share}"));
    }
    (drive(text, '\\') && tidy(&text[3..])).then(|| format!(r"\\?\{text}"))
}

/// [`verbatim_str`] for text at least [`LONG`] units long, else `None`.
pub fn long_str(text: &str) -> Option<String> {
    (text.encode_utf16().count() >= LONG)
        .then(|| verbatim_str(text))
        .flatten()
}

/// A path that Windows' own file calls take also past MAX_PATH: on
/// Windows a long path, made absolute, in verbatim form ([`long_str`]);
/// otherwise the path itself. For calls that skip `std`'s long-path
/// handling, such as `tempfile`'s persist: give both the temporary
/// file's folder and the destination through this.
pub fn long(path: &Path) -> PathBuf {
    if !cfg!(windows) {
        return path.to_owned();
    }
    std::path::absolute(path)
        .ok()
        .and_then(|abs| abs.to_str().and_then(long_str))
        .map(PathBuf::from)
        .unwrap_or_else(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbatim_windows_paths_are_simplified_as_text() {
        assert_eq!(
            simplified_str(r"\\?\C:\Users\me\ws").as_deref(),
            Some(r"C:\Users\me\ws")
        );
        assert_eq!(simplified_str(r"\\?\d:\").as_deref(), Some(r"d:\"));
        assert_eq!(
            simplified_str(r"\\?\UNC\server\share\ws").as_deref(),
            Some(r"\\server\share\ws")
        );
        assert_eq!(
            simplified_str(r"\\?\UNC\server\share").as_deref(),
            Some(r"\\server\share")
        );
        // The same with forward slashes (a posixified stored path).
        assert_eq!(simplified_str("//?/C:/ws/a").as_deref(), Some("C:/ws/a"));
        assert_eq!(
            simplified_str("//?/UNC/server/share").as_deref(),
            Some("//server/share")
        );
        // Names that look reserved but are not.
        for ok in [
            r"\\?\C:\COM0",
            r"\\?\C:\console",
            r"\\?\C:\a.b\c",
            r"\\?\C:\CONINx",
        ] {
            assert!(simplified_str(ok).is_some(), "{ok}");
        }
        let just_short = format!(r"\\?\C:\{}", "a".repeat(MAX_PATH - 4));
        assert_eq!(
            simplified_str(&just_short).map(|s| s.len()),
            Some(MAX_PATH - 1)
        );
    }

    #[test]
    fn verbatim_paths_that_need_the_prefix_are_left_alone() {
        for keep in [
            r"C:\Users\me",
            "/home/me",
            r"\\server\share",
            r"\\?\Volume{0b1c}\x",
            r"\\.\C:\x",
            // A drive with nothing after it would become drive-relative.
            r"\\?\C:",
            r"\\?\d:",
            r"\\?\xC:\a",
            // Reserved names, with or without an extension or spaces.
            r"\\?\C:\dir\CON",
            r"\\?\C:\dir\lpt1.txt",
            r"\\?\C:\dir\com9",
            r"\\?\C:\dir\nul .txt",
            r"\\?\C:\CONIN$",
            r"\\?\C:\x\conout$.log",
            // Trailing dots or spaces, dot parts.
            r"\\?\C:\trailing.",
            r"\\?\C:\space ",
            r"\\?\C:\a\..\b",
            r"\\?\C:\a\.\b",
            // Characters Windows refuses in a name (and a literal slash).
            r"\\?\C:\a:b",
            r"\\?\C:\a<b",
            r"\\?\C:\a>b",
            r#"\\?\C:\a"b"#,
            r"\\?\C:\a|b",
            r"\\?\C:\a?b",
            r"\\?\C:\a*b",
            r"\\?\C:\a/b",
            "\\\\?\\C:\\a\u{1}b",
            // UNC without a server or a share, or a server Windows reads
            // as another prefix.
            r"\\?\UNC\",
            r"\\?\UNC\server",
            r"\\?\UNC\server\",
            r"\\?\UNC\\share",
            r"\\?\UNC\?\share",
            r"\\?\UNC\.\share",
        ] {
            assert_eq!(simplified_str(keep), None, "{keep}");
        }
        let long = format!(r"\\?\C:\{}", "a".repeat(MAX_PATH - 3));
        assert_eq!(simplified_str(&long), None);
    }

    #[test]
    fn comparison_keys_always_drop_the_prefix() {
        let deep = format!(r"C:\ws\{}", "d".repeat(300));
        assert_eq!(key_str(&format!(r"\\?\{deep}")), deep);
        assert_eq!(key_str(r"\\?\C:\dir\CON"), r"C:\dir\CON");
        assert_eq!(key_str(r"\\?\UNC\srv\share\x"), r"\\srv\share\x");
        assert_eq!(key_str("//?/UNC/srv/share/x"), "//srv/share/x");
        assert_eq!(key_str(r"\\?\C:"), r"C:\");
        assert_eq!(key_str(r"\\?\C:\"), r"C:\");
        for same in [r"C:\x", "/home/me", r"\\?\Volume{1}\x", r"\\.\C:\x"] {
            assert_eq!(key_str(same), same);
        }
        // Containment on the keys' parts: a deep verbatim child is inside
        // its short-spelled folder.
        let parts = |t: &str| {
            key_str(t)
                .split('\\')
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let root = parts(r"C:\ws");
        let child = parts(&format!(r"\\?\{deep}"));
        assert!(child.starts_with(&root));
        assert!(!parts(r"C:\wsx\a").starts_with(&root));
    }

    #[test]
    fn path_wrappers_only_change_paths_on_windows() {
        let verbatim = PathBuf::from(r"\\?\C:\x");
        let expected = if cfg!(windows) {
            PathBuf::from(r"C:\x")
        } else {
            verbatim.clone()
        };
        assert_eq!(simplified(verbatim.clone()), expected);
        assert_eq!(key(&verbatim), expected);
        assert_eq!(strip_verbatim(verbatim), PathBuf::from(r"C:\x"));
        assert_eq!(simplified(PathBuf::from("/a/b")), PathBuf::from("/a/b"));
        assert!(same(Path::new("/a/b"), Path::new("/a/b")));
        assert!(within(Path::new("/a/b/c"), Path::new("/a/b")));
        assert!(!within(Path::new("/a/bc"), Path::new("/a/b")));
        assert_eq!(
            relative_to(Path::new("/a/b/c"), Path::new("/a")),
            Some(PathBuf::from("b/c"))
        );
    }

    #[test]
    fn long_windows_paths_get_the_verbatim_prefix() {
        assert_eq!(verbatim_str(r"C:\x\y").as_deref(), Some(r"\\?\C:\x\y"));
        assert_eq!(
            verbatim_str(r"\\srv\share\x").as_deref(),
            Some(r"\\?\UNC\srv\share\x")
        );
        for keep in [
            r"\\?\C:\x",
            r"\\.\C:\x",
            "C:/x/y",
            r"C:x",
            r"x\y",
            "/home/me",
            r"C:\a\..\b",
            r"C:\a\.\b",
            r"\\srv",
            r"\\srv\",
            r"\\?\UNC\srv\share",
        ] {
            assert_eq!(verbatim_str(keep), None, "{keep}");
        }
        let short = format!(r"C:\{}", "a".repeat(LONG - 4));
        assert_eq!(long_str(&short), None);
        let deep = format!(r"C:\{}", "a".repeat(LONG - 3));
        assert_eq!(long_str(&deep), Some(format!(r"\\?\{deep}")));
        // The verbatim form compares equal to the plain one.
        assert_eq!(key_str(&long_str(&deep).unwrap()), deep);
        if !cfg!(windows) {
            let path = PathBuf::from(format!("/{}", "a".repeat(300)));
            assert_eq!(long(&path), path);
        }
    }

    #[cfg(windows)]
    #[test]
    fn deep_verbatim_paths_compare_with_short_ones_on_windows() {
        let deep = format!(r"C:\ws\{}", "d".repeat(300));
        let verbatim = PathBuf::from(format!(r"\\?\{deep}"));
        assert!(within(&verbatim, Path::new(r"C:\ws")));
        assert!(within(&verbatim, Path::new(r"\\?\C:\ws")));
        assert!(same(&verbatim, Path::new(&deep)));
        assert!(same(Path::new(r"\\?\C:\dir\CON"), Path::new(r"C:\dir\CON")));
        assert_eq!(
            relative_to(&verbatim, Path::new(r"C:\ws")),
            Some(PathBuf::from("d".repeat(300)))
        );
    }
}
