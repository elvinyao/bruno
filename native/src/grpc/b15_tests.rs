//! B15: the gRPC Docs tab is read and written in .bru and .yml.
use super::document::Document;
use anyhow::Result;
use std::fs;

#[test]
fn docs_round_trip_in_every_format() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for ext in ["bru", "yml"] {
        let path = dir.path().join(format!("Echo.{ext}"));
        let mut doc = Document::new();
        doc.request.name = "Echo".into();
        doc.request.docs = "# Echo\n\nCalls {{host}}".into();
        doc.save(&path)?;
        let mut edit = Document::open(&path)?;
        assert_eq!(edit.request.docs, "# Echo\n\nCalls {{host}}", "{ext}");
        edit.request.docs = "changed".into();
        edit.request.url = "grpc://other:1".into();
        edit.save(&path)?;
        let reopened = Document::open(&path)?;
        assert_eq!(reopened.request.docs, "changed", "{ext}");
        assert_eq!(reopened.request.url, "grpc://other:1", "{ext}");
        edit.request.docs.clear();
        edit.save(&path)?;
        assert!(!fs::read_to_string(&path)?.contains("docs"), "{ext}");
        assert!(Document::open(&path)?.request.docs.is_empty());
    }
    Ok(())
}

#[test]
fn bru_docs_skip_blank_lines_after_the_brace() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.bru");
    let mut doc = Document::new();
    doc.request.name = "Echo".into();
    doc.save(&path)?;
    let text = fs::read_to_string(&path)? + "\ndocs {\n\n  a\n    b\n}\n";
    fs::write(&path, &text)?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.docs, "a\n  b");
    doc.request.docs = "\nx".into();
    doc.save(&path)?;
    assert_eq!(doc.request.docs, "x");
    assert!(fs::read_to_string(&path)?.ends_with("docs {\n  x\n}\n"));
    Ok(())
}

#[test]
fn yaml_docs_mapping_keeps_its_type() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Echo.yml");
    let mut doc = Document::new();
    doc.request.name = "Echo".into();
    doc.save(&path)?;
    let text = fs::read_to_string(&path)? + "docs:\n  type: text/markdown\n  content: one\n";
    fs::write(&path, &text)?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.docs, "one");
    doc.request.docs = "two".into();
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    assert!(
        text.contains("type: text/markdown") && text.contains("content: \"two\""),
        "{text}"
    );
    Ok(())
}
