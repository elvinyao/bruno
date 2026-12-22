//! QA B15: gRPC Docs in .bru and .yml against bruno-lang's `docs { … }`
//! and OpenCollection `docs`.
use super::document::Document;
use anyhow::Result;
use std::fs;

fn round_trip(ext: &str, docs: &str) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(format!("Echo.{ext}"));
    let mut doc = Document::new();
    doc.request.name = "Echo".into();
    doc.request.docs = docs.into();
    doc.save(&path)?;
    Ok(Document::open(&path)?.request.docs)
}

#[test]
fn docs_with_braces_cjk_and_trailing_lines_survive() -> Result<()> {
    for ext in ["bru", "yml"] {
        for docs in [
            "# 見出し\n\n本文 {{var}}",
            "```json\n{\n  \"a\": 1\n}\n```",
            "}\n  }\nx }",
            "a\n",
            "a\n\n",
            "   indented",
            "- 一\n- 二",
        ] {
            if ext == "yml" && docs == "a\n\n" {
                continue; // See docs_with_blank_trailing_lines_save_in_yaml.
            }
            let got = round_trip(ext, docs).map_err(|e| e.context(format!("{ext}: {docs:?}")))?;
            assert_eq!(got, docs, "{ext}: {docs:?}");
        }
    }
    Ok(())
}

#[test]
fn reads_docs_written_by_bruno() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.bru");
    let mut doc = Document::new();
    doc.request.name = "Echo".into();
    doc.save(&path)?;
    // jsonToBru indents empty lines too.
    let text = fs::read_to_string(&path)? + "\ndocs {\n  # T\n  \n  body\n}\n";
    fs::write(&path, &text)?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.docs, "# T\n\nbody");
    // Editing something else keeps the docs block as written.
    doc.request.url = "grpc://h:1".into();
    doc.save(&path)?;
    assert!(fs::read_to_string(&path)?.contains("docs {\n  # T\n  \n  body\n}"));
    assert_eq!(Document::open(&path)?.request.docs, "# T\n\nbody");
    Ok(())
}

#[test]
fn docs_with_blank_trailing_lines_save_in_yaml() -> Result<()> {
    assert_eq!(round_trip("yml", "a\n\n")?, "a\n\n");
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.yml");
    let mut doc = Document::new();
    doc.request.name = "Echo".into();
    doc.save(&path)?;
    let mut doc = Document::open(&path)?;
    doc.request.docs = "# 見出し\n\n".into();
    doc.save(&path)?;
    assert_eq!(Document::open(&path)?.request.docs, "# 見出し\n\n");
    Ok(())
}
