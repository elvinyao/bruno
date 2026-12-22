//! QA B15: WebSocket Docs in .bru and .yml against bruno-lang's
//! `docs { … }` (indentString / outdentString) and OpenCollection `docs`.
use super::*;

const HEAD: &str = "meta {\n  name: socket\n  type: ws\n  seq: 1\n}\n\nws {\n  url: ws://localhost\n  body: ws\n  auth: none\n}\n";

fn round_trip(ext: &str, docs: &str) -> Result<String> {
    let dir = tempdir()?;
    let path = dir.path().join(format!("socket.{ext}"));
    let mut doc = Document::default();
    doc.request.name = "socket".into();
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
            "tab\there",
            "- 一\n- 二",
        ] {
            assert_eq!(round_trip(ext, docs)?, docs, "{ext}: {docs:?}");
        }
    }
    Ok(())
}

#[test]
fn reads_docs_written_by_bruno() -> Result<()> {
    let dir = tempdir()?;
    // jsonToBru: indentString indents every line, empty ones too.
    let path = dir.path().join("socket.bru");
    fs::write(&path, format!("{HEAD}\ndocs {{\n  # T\n  \n  body\n}}\n"))?;
    assert_eq!(Document::open(&path)?.request.docs, "# T\n\nbody");
    // CRLF files.
    let crlf = format!("{HEAD}\ndocs {{\n  a\n  b\n}}\n").replace('\n', "\r\n");
    fs::write(&path, crlf)?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.request.docs, "a\nb");
    doc.request.docs = "c\nd".into();
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    assert!(text.contains("docs {\r\n  c\r\n  d\r\n}"), "{text:?}");
    assert!(
        !text.replace("\r\n", "").contains('\n'),
        "mixed line endings"
    );
    // OpenCollection writes docs as a plain string.
    let yml = dir.path().join("socket.yml");
    fs::write(
        &yml,
        "info:\n  name: socket\n  type: websocket\n  seq: 1\nwebsocket:\n  url: ws://localhost\ndocs: |-\n  # 見出し\n\n  text\n",
    )?;
    assert_eq!(Document::open(&yml)?.request.docs, "# 見出し\n\ntext");
    Ok(())
}

#[test]
fn editing_docs_leaves_other_blocks_alone() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().join("socket.bru");
    let raw = format!("{HEAD}\nscript:pre-request {{\n  bru.setVar('a', 1);\n}}\n\ndocs {{\n  old\n}}\n\nsettings {{\n  timeout: 5\n}}\n");
    fs::write(&path, &raw)?;
    let mut doc = Document::open(&path)?;
    doc.request.docs = "new".into();
    doc.save(&path)?;
    let text = fs::read_to_string(&path)?;
    assert_eq!(text, raw.replace("  old", "  new"));
    Ok(())
}
