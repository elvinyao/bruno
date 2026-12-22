//! B15: the WebSocket Docs tab is read and written in .bru and .yml.
use super::*;

#[test]
fn docs_round_trip_in_bru() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("socket.bru");
    let raw = "meta {\n  name: socket\n  type: ws\n  seq: 1\n}\n\nws {\n  url: ws://localhost\n  body: ws\n  auth: none\n}\n\ndocs {\n\n  # Title\n  \n  - item\n}\n";
    fs::write(&path, raw)?;
    let mut doc = Document::open(&path)?;
    // Empty lines right after the brace are skipped, as Bruno reads docs.
    assert_eq!(doc.request.docs, "# Title\n\n- item");
    doc.request.docs = "# New\n\nText {{var}}".into();
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    assert!(
        text.ends_with("docs {\n  # New\n\n  Text {{var}}\n}\n"),
        "{text}"
    );
    assert_eq!(Document::open(&path)?.request.docs, "# New\n\nText {{var}}");
    // Emptied docs drop the block; adding them again appends one.
    doc.request.docs.clear();
    doc.save(&path)?;
    assert!(!fs::read_to_string(&path)?.contains("docs {"));
    doc.request.docs = "\n\nback".into();
    doc.save(&path)?;
    assert_eq!(doc.request.docs, "back");
    assert!(fs::read_to_string(&path)?.ends_with("\ndocs {\n  back\n}\n"));
    // A new file with docs.
    let fresh = dir.path().join("fresh.bru");
    let mut doc = Document::default();
    doc.request.docs = "hello".into();
    doc.save(&fresh)?;
    assert_eq!(Document::open(&fresh)?.request.docs, "hello");
    Ok(())
}

#[test]
fn docs_round_trip_in_yaml() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("socket.yml");
    fs::write(
        &path,
        "info:\n  name: socket\n  type: websocket\n  seq: 1\nwebsocket:\n  url: ws://localhost\n# keep\ndocs:\n  type: text/markdown\n  content: old\n",
    )?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.docs, "old");
    doc.request.docs = "line 1\nline 2".into();
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    assert!(
        text.contains("# keep") && text.contains("type: text/markdown"),
        "{text}"
    );
    assert_eq!(Document::open(&path)?.request.docs, "line 1\nline 2");
    doc.request.docs.clear();
    doc.save(&path)?;
    assert!(!fs::read_to_string(&path)?.contains("docs"));
    doc.request.docs = "plain".into();
    doc.save(&path)?;
    assert!(fs::read_to_string(&path)?.contains("docs: \"plain\""));
    assert_eq!(Document::open(&path)?.request.docs, "plain");
    let fresh = dir.path().join("fresh.yml");
    let mut doc = Document::default();
    doc.request.docs = "# Hi".into();
    doc.save(&fresh)?;
    assert_eq!(Document::open(&fresh)?.request.docs, "# Hi");
    Ok(())
}
