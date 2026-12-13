use bruno_files::{BinaryFile, Document, MultipartField, MultipartValue, Request, Result};
use std::fs;

#[test]
fn multiline_text_and_multiple_files_keep_metadata() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for (ext, source, preserved) in [
        (
            "bru",
            r#"post {
  body: multipartForm
}
body:multipart-form {
  @description('''leave alone''')
  "first key": '''
    hello
    world
  ''' @contentType(text/plain)
  ~images: @file(a.png|C:\images\b.png) @contentType(image/png)
}
body:json {
  {"inactive": true}
}
"#,
            "body:json {\n  {\"inactive\": true}\n}",
        ),
        (
            "yml",
            r#"http:
  method: POST
  body:
    type: multipart-form
    data:
      - name: first key
        description: leave alone
        value: |-
          hello
          world
        type: text
        contentType: text/plain
      - name: images
        type: file
        value: [a.png, 'C:\images\b.png']
        disabled: true
        contentType: image/png
        extra: 'keep this' # extension
"#,
            "extra: 'keep this' # extension",
        ),
    ] {
        let path = dir.path().join(format!("multipart.{ext}"));
        fs::write(&path, source.replace('\n', "\r\n"))?;
        let mut doc = Document::open(&path)?;
        assert_eq!(doc.render()?, source.replace('\n', "\r\n"));
        let rows = &mut doc.request.multipart;
        assert_eq!(rows[0].value, MultipartValue::Text("hello\nworld".into()));
        assert_eq!(rows[0].content_type, "text/plain");
        rows[0].value = MultipartValue::Text("new\nvalue".into());
        rows[0].content_type = "text/html".into();
        assert!(!rows[1].enabled);
        rows[1].enabled = true;
        let MultipartValue::Files(paths) = &mut rows[1].value else {
            panic!()
        };
        assert_eq!(paths, &["a.png", r"C:\images\b.png"]);
        paths.remove(0);
        paths.push("three.png".into());
        doc.save()?;
        assert_eq!(doc.request, Document::open(&path)?.request);
        let out = doc.render()?;
        assert!(out.contains("leave alone"));
        assert!(out.contains(&preserved.replace('\n', "\r\n")));
        if ext == "bru" {
            assert!(out.contains("''' @contentType(text/html)"));
        }
        doc.request.multipart.remove(0);
        assert!(doc.save().is_err());
        assert_eq!(fs::read_to_string(path)?, out);
    }
    Ok(())
}

#[test]
fn binary_selection_preserves_descriptions_and_original_keys() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for (ext, source) in [
        ("bru", "post {\n  body: file\n}\nbody:file {\n  @description('''report''')\n  file1: @file(a.pdf)\n  ~file2: @file(b.txt)\n}\n"),
        ("yaml", "http:\n  method: POST\n  body:\n    type: file\n    data:\n      - filePath: a.pdf\n        description: report\n        selected: true\n      - filePath: b.txt\n        selected: false\n"),
    ] {
        let path = dir.path().join(format!("binary.{ext}"));
        fs::write(&path, source)?;
        let mut doc = Document::open(&path)?;
        let files = &mut doc.request.binary;
        assert!(files[0].selected && !files[1].selected);
        files[0].selected = false;
        files[0].file_path = "replaced.pdf".into();
        files[1].selected = true;
        files[1].content_type = "text/plain".into();
        doc.save()?;
        assert!(doc.render()?.contains("report"));
        if ext == "bru" {
            assert!(doc.render()?.contains("~file1: @file(replaced.pdf)"));
        }
        assert_eq!(doc.request, Document::open(&path)?.request);
    }
    Ok(())
}

#[test]
fn create_append_delete_and_switch_upload_modes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for ext in ["bru", "yml"] {
        let path = dir.path().join(format!("new.{ext}"));
        let mut doc = Document::create(
            &path,
            Request {
                body_type: "multipartForm".into(),
                multipart: vec![MultipartField {
                    name: "docs".into(),
                    value: MultipartValue::Files(vec!["a.txt".into(), "b.txt".into()]),
                    content_type: String::new(),
                    enabled: true,
                }],
                ..Default::default()
            },
        )?;
        doc.request.multipart.push(MultipartField {
            name: "docs".into(),
            value: MultipartValue::Text("description".into()),
            content_type: String::new(),
            enabled: false,
        });
        doc.save()?;
        doc.request.multipart.remove(0);
        doc.save()?;
        doc.request.multipart.clear();
        doc.request.body_type = "file".into();
        doc.request.binary.push(BinaryFile {
            file_path: "fixtures/abc.bin".into(),
            content_type: "application/octet-stream".into(),
            selected: true,
        });
        doc.save()?;
        assert_eq!(Document::open(&path)?.request, doc.request);
    }
    Ok(())
}
