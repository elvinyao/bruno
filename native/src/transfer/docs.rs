//! Generate Documentation: a standalone HTML page that loads Bruno's API
//! docs renderer and embeds the collection as OpenCollection YAML
//! (`generateApiDocsHtml` in @usebruno/common).
use std::path::Path;

pub const RENDERER_BASE_URL: &str = "https://cdn.usebruno.com";
pub const FEATURES: [&str; 3] = [
    "Standalone HTML file - no server required",
    "Interactive API playground",
    "Host on any static file server",
];

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `hardenScriptSequences`: nothing in the data can end the script tag.
fn harden(text: &str) -> String {
    text.replace("</", "<\\/").replace("<!--", "<\\!--")
}

/// jsesc with `{ quotes: 'double', wrap: true }`: a double-quoted JavaScript
/// string with everything outside printable ASCII escaped.
pub fn js_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (' '..='~').contains(&c) => out.push(c),
            c if (c as u32) < 0x100 => out.push_str(&format!("\\x{:02X}", c as u32)),
            c => {
                let mut units = [0u16; 2];
                for u in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{:04X}", u));
                }
            }
        }
    }
    out.push('"');
    out
}

/// `stripGitCredentials`.
pub fn strip_git_credentials(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(mut u)
            if matches!(u.scheme(), "http" | "https")
                && (!u.username().is_empty() || u.password().is_some()) =>
        {
            let _ = u.set_username("");
            let _ = u.set_password(None);
            u.to_string()
        }
        _ => url.to_owned(),
    }
}

/// `buildApiDocsHtml`.
pub fn html(collection_name: &str, yaml: &str, git_url: Option<&str>) -> String {
    let data = harden(&js_string(yaml));
    let git = git_url
        .map(|u| {
            format!(
                "\n            repositoryUrl: {},",
                harden(&serde_json::to_string(&strip_git_credentials(u)).unwrap_or_default())
            )
        })
        .unwrap_or_default();
    let base = RENDERER_BASE_URL;
    format!(
        "<!DOCTYPE html>
<html lang=\"en\">
<head>
    <meta charset=\"UTF-8\">
    <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">
    <title>{} - API Documentation</title>
    <style>
        body {{ margin: 0; padding: 0; }}
        #bruno-api-docs {{ width: 100vw; height: 100vh; }}
    </style>
    <link rel=\"stylesheet\" href=\"{base}/api-docs/api-docs.css\">
    <script src=\"{base}/api-docs/api-docs.js\"></script>
</head>
<body>
    <div id=\"bruno-api-docs\"></div>
    <script>
        const collectionData = {data};
        Bruno.apiDocs(document.getElementById('bruno-api-docs'), {{
            content: collectionData,{git}
            theme: 'light'
        }});
    </script>
</body>
</html>",
        escape_html(collection_name)
    )
}

/// `getApiDocsFileName`.
pub fn file_name(collection_name: &str) -> String {
    let replaced: String = collection_name
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                || (c as u32) < 0x20
            {
                '-'
            } else {
                c
            }
        })
        .collect();
    let trimmed = replaced.trim_start_matches(|c: char| c == '.' || c == '-' || c.is_whitespace());
    let trimmed = trimmed.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    let base = if trimmed.is_empty() {
        "collection"
    } else {
        trimmed
    };
    format!("{base}-documentation.html")
}

/// Options of the Generate Documentation dialog.
#[derive(Clone, Debug, Default)]
pub struct DocsOptions {
    /// Filter by Tags: requests kept by include / dropped by exclude tags.
    pub include_tags: Vec<String>,
    pub exclude_tags: Vec<String>,
    pub environments: Vec<String>,
    pub git_url: Option<String>,
    pub version: String,
    pub exported_at: String,
}

/// Whether a request with `tags` (its own and inherited) passes the filter
/// (`isRequestTagsIncluded`).
pub fn tags_included(tags: &[String], include: &[String], exclude: &[String]) -> bool {
    if exclude.iter().any(|t| tags.contains(t)) {
        return false;
    }
    include.is_empty() || include.iter().any(|t| tags.contains(t))
}

/// Build the documentation page for the collection at `root`.
pub fn generate(root: &Path, options: &DocsOptions) -> anyhow::Result<String> {
    let tree = crate::workspace::Tree::scan(root)?;
    let filtering = !options.include_tags.is_empty() || !options.exclude_tags.is_empty();
    let keep = |path: &Path| {
        if !filtering {
            return true;
        }
        let mut tags: Vec<String> = tree
            .rows
            .iter()
            .filter(|r| path.starts_with(&r.path))
            .flat_map(|r| r.tags.iter().cloned())
            .collect();
        tags.dedup();
        tags_included(&tags, &options.include_tags, &options.exclude_tags)
    };
    let mut bundle = super::export::opencollection(root, &keep, Some(&options.environments))?;
    if let Some(m) = bundle.as_mapping_mut() {
        if let Some(info) = m.get_mut("info").and_then(|i| i.as_mapping_mut()) {
            if options.version.is_empty() {
                info.shift_remove("version");
            } else {
                info.insert("version".into(), options.version.clone().into());
            }
        }
        let mut bruno = serde_yaml_ng::Mapping::new();
        if !options.exported_at.is_empty() {
            bruno.insert("exportedAt".into(), options.exported_at.clone().into());
        }
        bruno.insert(
            "exportedUsing".into(),
            format!("Bruno Native/{}", env!("CARGO_PKG_VERSION")).into(),
        );
        let ext = m
            .entry("extensions".into())
            .or_insert_with(|| serde_yaml_ng::Value::Mapping(Default::default()));
        if let Some(ext) = ext.as_mapping_mut() {
            let entry = ext
                .entry("bruno".into())
                .or_insert_with(|| serde_yaml_ng::Value::Mapping(Default::default()));
            if let Some(b) = entry.as_mapping_mut() {
                for (k, v) in bruno {
                    b.insert(k, v);
                }
            }
        }
    }
    let yaml = serde_yaml_ng::to_string(&bundle)?;
    Ok(html(&tree.title, &yaml, options.git_url.as_deref()))
}

/// The repository URL of the collection's Git remote `origin`, if any.
pub fn git_remote(root: &Path) -> Option<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["config", "--get", "remote.origin.url"])
        .output()
        .ok()?;
    let url = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !url.is_empty()).then_some(url)
}
