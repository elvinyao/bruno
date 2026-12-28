//! B20: the Variables sidebar, the hover card's actions and the settings
//! leftovers, driven through the real frame where they draw.
use super::smoke_tests::{opened, Harness};
use super::*;
use egui::Key;
use std::fs;

fn local(h: &Harness) -> bool {
    h.app
        .c
        .selection
        .environment
        .as_deref()
        .is_some_and(|f| f == "Local.bru")
}

/// Click the request in the sidebar and wait for its tab.
fn open_ping(h: &mut Harness, path: &Path) {
    h.click("Ping");
    h.until("the request tab", |h| {
        h.app.c.page == Page::Requests && h.app.c.tabs[h.app.c.active].path() == Some(path)
    });
}

/// The Variables button in the collection header.
fn toggle_rect(h: &Harness) -> Rect {
    h.ctx
        .data(|d| d.get_temp::<Rect>(Id::new("variables-toggle")))
        .expect("the Variables button was drawn")
}

#[test]
fn smoke_variables_sidebar_inline_edit_writes_the_environment_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/{{path}}")?;
    h.app.c.selection.environment = Some("Local.bru".into());
    h.frames(2);
    assert!(local(&h));
    open_ping(&mut h, &path);
    // The header's Variables button opens the sidebar.
    let toggle = toggle_rect(&h);
    h.click_at(toggle.center());
    assert!(h.app.vars.panel.open);
    h.wait_for("Used in request");
    h.wait_for("All variables");
    // The request uses `path`, which the environment defines.
    h.wait_for("Collection Environment");
    let value = h.wait_for("\"env-value\"");
    // A click on the value edits it in place.
    h.click_at(value.center());
    h.until("the value editor", |h| h.app.vars.panel.editing.is_some());
    h.key(Key::End, Modifiers::NONE);
    h.type_text("-2");
    h.frames(2);
    assert_eq!(
        h.app.vars.panel.editing.as_ref().map(|e| e.text.as_str()),
        Some("env-value-2")
    );
    // A click elsewhere commits it to the environment's file.
    h.click_at(pos2(650., 700.));
    let file = path
        .parent()
        .unwrap()
        .join("environments")
        .join("Local.bru");
    h.until("the environment file", |_| {
        fs::read_to_string(&file).is_ok_and(|t| t.contains("path: env-value-2"))
    });
    h.wait_for("Variable \"path\" updated");
    // The sidebar reads the new value.
    h.wait_for("\"env-value-2\"");
    // The close button hides it again.
    let title = h.wait_for("Variables");
    let close = h
        .painted
        .iter()
        .filter(|(t, _)| *t == super::smoke_tests::glyph(Icon::X))
        .map(|(_, r)| *r)
        .find(|r| (r.center().y - title.center().y).abs() < 8. && r.left() > title.right())
        .expect("the sidebar's close button");
    h.click_at(close.center());
    assert!(!h.app.vars.panel.open);
    Ok(())
}

#[test]
fn smoke_hover_card_add_to_creates_the_variable() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/{{newvar}}")?;
    open_ping(&mut h, &path);
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    let at = h.wait_for(&url);
    // Rest the pointer on `{{newvar}}` at the end of the URL.
    h.hover(pos2(at.right() - 12., at.center().y));
    h.frames(2);
    // An undefined variable's card guesses the request's scope.
    let toggle = h.wait_for("Add to  Request Variable");
    assert!(h.shows("Request"), "{:?}", h.painted_texts());
    h.click_at(toggle.center());
    // Bruno's scope list: the collection environment has none selected.
    h.wait_for("No Collection Environment selected");
    h.wait_for("Create One");
    h.click("Collection Variable");
    h.wait_for("Add to  Collection Variable");
    h.until("the card's editor", |h| {
        h.ctx.memory(|m| m.focused().is_some())
    });
    h.type_text("abc");
    h.key(Key::Enter, Modifiers::NONE);
    let file = path.parent().unwrap().join("collection.bru");
    h.until("the collection file", |_| {
        fs::read_to_string(&file).is_ok_and(|t| t.contains("newvar: abc"))
    });
    h.wait_for("Variable \"newvar\" created");
    // The request now resolves it.
    let scope = bruno_files::read_collection(path.parent().unwrap())?;
    assert_eq!(scope.vars[0].name, "newvar");
    assert!(scope.vars[0].enabled);
    Ok(())
}

#[test]
fn hover_card_jump_opens_the_definition_and_edit_saves_in_place() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/{{path}}")?;
    h.app.c.selection.environment = Some("Local.bru".into());
    h.frames(2);
    open_ping(&mut h, &path);
    // Let the editors learn the environment's variables.
    h.until("the variables", |h| {
        h.app.known.1.find("path") != crate::codeedit::Found::Missing
    });
    let url = h.app.c.tabs[h.app.c.active].request.url.clone();
    let at = h.wait_for(&url);
    h.hover(pos2(at.right() - 12., at.center().y));
    h.frames(2);
    // The value is shown; a click edits it in place, Enter saves.
    let value = h.wait_for("env-value");
    h.click_at(value.center());
    h.until("the card's editor", |h| {
        h.ctx.memory(|m| m.focused().is_some())
    });
    h.key(Key::End, Modifiers::NONE);
    h.type_text("-x");
    h.key(Key::Enter, Modifiers::NONE);
    let env = path
        .parent()
        .unwrap()
        .join("environments")
        .join("Local.bru");
    h.until("the environment file", |_| {
        fs::read_to_string(&env).is_ok_and(|t| t.contains("path: env-value-x"))
    });
    // The name opens where the variable is defined.
    h.hover(pos2(at.right() - 12., at.center().y));
    h.frames(2);
    h.until("the refreshed card", |h| h.shows("env-value-x"));
    let name = h
        .painted
        .iter()
        .filter(|(t, _)| t == "path")
        .map(|(_, r)| *r)
        .find(|r| r.top() > at.bottom())
        .expect("the card's name");
    h.click_at(name.center());
    h.until("the environments page", |h| {
        h.app.c.page == Page::Overview
            && h.app.c.collection_section == collection::Section::Environments
    });
    Ok(())
}

/// A collection whose bearer auth sends `{{token}}`, defined in the
/// `Local` environment as plain text.
fn secret_collection(h: &mut Harness, root: &Path) -> Result<()> {
    fs::write(
        root.join("collection.bru"),
        "auth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: {{token}}\n}\n",
    )?;
    fs::write(
        root.join("environments").join("Local.bru"),
        "vars {\n  path: env-value\n  token: abc\n}\n",
    )?;
    h.app.c.selection.environment = Some("Local.bru".into());
    h.frames(2);
    Ok(())
}

#[test]
fn smoke_environment_row_warns_and_mark_as_secret_moves_the_value_to_dotenv() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/{{path}}")?;
    let root = path.parent().unwrap().to_path_buf();
    secret_collection(&mut h, &root)?;
    // The environment settings, viewing Local.
    h.app.c.page = Page::Overview;
    h.app.c.collection_section = collection::Section::Environments;
    h.app.c.viewed_environment = Some("Local.bru".into());
    let triangle = super::smoke_tests::glyph(Icon::AlertTriangle);
    h.until("the row's warning", |h| {
        h.painted
            .iter()
            .any(|(t, r)| *t == triangle && r.left() > 240.)
    });
    let at = h
        .painted
        .iter()
        .find(|(t, r)| *t == triangle && r.left() > 240.)
        .map(|(_, r)| *r)
        .unwrap();
    // Only `token` warns: `path` is sent by no sensitive field.
    assert_eq!(
        h.painted
            .iter()
            .filter(|(t, r)| *t == triangle && r.left() > 240.)
            .count(),
        1
    );
    h.click_at(at.center());
    h.wait_for(crate::sensitive::USED_IN_SENSITIVE_FIELD);
    h.click("Mark as secret");
    let env = root.join("environments").join("Local.bru");
    h.until("the environment file", |_| {
        fs::read_to_string(&env).is_ok_and(|t| t.contains("token: {{process.env.token}}"))
    });
    assert_eq!(fs::read_to_string(root.join(".env"))?, "token=abc");
    assert!(fs::read_to_string(&env)?.contains("path: env-value"));
    h.wait_for("\"token\" is moved to .env");
    // A value kept in .env no longer warns.
    h.app.vars.invalidate();
    h.until("the warning to go", |h| {
        !h.painted
            .iter()
            .any(|(t, r)| *t == triangle && r.left() > 240.)
    });
    Ok(())
}

#[test]
fn save_as_secret_and_move_to_environment_write_dotenv_and_the_environment() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/x")?;
    let root = path.parent().unwrap().to_path_buf();
    h.app.c.selection.environment = Some("Local.bru".into());
    fs::write(
        root.join("collection.bru"),
        "vars:pre-request {\n  pw: hunter2\n  keep: 1\n}\n",
    )?;
    fs::write(root.join(".env"), "# notes\r\nOTHER=1\r\n")?;
    h.frames(2);
    let ctx = h.ctx.clone();
    // "Move to environment" of a collection variable.
    let id = egui::Id::new("secret-test");
    h.app.save_secret(
        &ctx,
        "pw",
        "hunter2",
        crate::varpanel::AddScope::Environment,
        Some(&(crate::codeedit::Scope::Collection, "pw".into())),
        id,
    )?;
    h.settle_vars();
    assert_eq!(
        fs::read_to_string(root.join(".env"))?,
        "# notes\r\nOTHER=1\r\npw=hunter2\r\n"
    );
    let env = fs::read_to_string(root.join("environments").join("Local.bru"))?;
    assert!(env.contains("pw: {{process.env.pw}}"), "{env}");
    let scope = bruno_files::read_collection(&root)?;
    let names: Vec<&str> = scope.vars.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, vec!["keep"]);
    assert_eq!(
        crate::secret_popover::peek_answer(&ctx, id),
        Some(Ok("pw".to_owned()))
    );
    // A second save of the same name with another value is refused: the
    // first secret's value is never overwritten (D37).
    h.app.save_secret(
        &ctx,
        "pw",
        "new",
        crate::varpanel::AddScope::Environment,
        None,
        id,
    )?;
    h.settle_vars();
    assert_eq!(
        fs::read_to_string(root.join(".env"))?,
        "# notes\r\nOTHER=1\r\npw=hunter2\r\n"
    );
    let answer = crate::secret_popover::peek_answer(&ctx, id);
    assert!(
        matches!(&answer, Some(Err(e)) if e.contains("\"pw\" already exists in .env")),
        "{answer:?}"
    );
    // The same value again is fine and writes nothing new.
    h.app.save_secret(
        &ctx,
        "pw",
        "hunter2",
        crate::varpanel::AddScope::Environment,
        None,
        id,
    )?;
    h.settle_vars();
    assert_eq!(
        crate::secret_popover::peek_answer(&ctx, id),
        Some(Ok("pw".to_owned()))
    );
    // The global scope needs an active global environment.
    assert!(h
        .app
        .save_secret(&ctx, "g", "v", crate::varpanel::AddScope::Global, None, id)
        .is_err());
    Ok(())
}

#[test]
fn environment_rows_reorder_and_save_in_the_new_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = bruno_files::paths::canonical(dir.path())?;
    fs::create_dir_all(root.join("environments"))?;
    for (file, text) in [
        ("A.bru", "vars {\n  one: 1\n  two: 2\n  three: 3\n}\n"),
        (
            "B.yml",
            "name: B\nvariables:\n  - name: one\n    value: \"1\"\n  - name: two\n    value: \"2\"\n",
        ),
    ] {
        fs::write(root.join("environments").join(file), text)?;
        let mut doc = bruno_files::EnvironmentDocument::open(&root, file)?;
        assert!(doc.move_variable(0, 1));
        assert!(!doc.move_variable(1, 1));
        assert!(!doc.move_variable(0, 9));
        doc.save()?;
        let doc = bruno_files::EnvironmentDocument::open(&root, file)?;
        let names: Vec<&str> = doc.variables().map(|f| f.name.as_str()).collect();
        assert_eq!(&names[..2], ["two", "one"], "{file}");
    }
    assert_eq!(
        fs::read_to_string(root.join("environments").join("A.bru"))?,
        "vars {\n  two: 2\n  one: 1\n  three: 3\n}\n"
    );
    Ok(())
}

#[test]
fn environment_drag_moves_comments_annotations_and_extra_keys_with_their_row() -> Result<()> {
    let field = |name: &str, value: &str| bruno_files::Field {
        name: name.into(),
        value: value.into(),
        enabled: true,
        ..Default::default()
    };
    let dir = tempfile::tempdir()?;
    let root = bruno_files::paths::canonical(dir.path())?;
    fs::create_dir_all(root.join("environments"))?;
    let bru = "vars {\r\n  # about one\r\n  one: 1\r\n  @description('two words')\r\n  two: 2\r\n  // about three\r\n  ~three: 3\r\n}\r\n";
    fs::write(root.join("environments").join("A.bru"), bru)?;
    let mut doc = bruno_files::EnvironmentDocument::open(&root, "A.bru")?;
    assert!(doc.move_variable(0, 2));
    // An edit in the same save still lands on its own row.
    for (_, field) in doc.variables_mut() {
        if field.name == "two" {
            field.value = "22".into();
        }
    }
    doc.save()?;
    assert_eq!(
        fs::read_to_string(root.join("environments").join("A.bru"))?,
        "vars {\r\n  @description('two words')\r\n  two: 22\r\n  // about three\r\n  ~three: 3\r\n  # about one\r\n  one: 1\r\n}\r\n"
    );
    let yml = "name: B\nvariables:\n  # about one\n  - name: one\n    value: \"1\" # inline\n    x-note: keep\n  - name: key\n    secret: true\n  - name: two\n    value: \"2\"\n  # about three\n  - name: three\n    value: \"3\"\n    enabled: false\ncolor: \"#CE4F3B\"\n";
    fs::write(root.join("environments").join("B.yml"), yml)?;
    let mut doc = bruno_files::EnvironmentDocument::open(&root, "B.yml")?;
    // three, then one, then two; the secret declaration keeps its place.
    assert!(doc.move_variable(2, 0));
    doc.push(field("four", "4"));
    assert!(doc.move_variable(3, 1));
    doc.save()?;
    assert_eq!(
        fs::read_to_string(root.join("environments").join("B.yml"))?,
        "name: B\nvariables:\n  # about three\n  - name: three\n    value: \"3\"\n    enabled: false\n  - name: key\n    secret: true\n  - name: four\n    value: '4'\n  # about one\n  - name: one\n    value: \"1\" # inline\n    x-note: keep\n  - name: two\n    value: \"2\"\ncolor: \"#CE4F3B\"\n"
    );
    let doc = bruno_files::EnvironmentDocument::open(&root, "B.yml")?;
    let names: Vec<&str> = doc.variables().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["three", "four", "one", "two"]);
    assert_eq!(doc.secret_names(), ["key"]);
    // Removing a moved row keeps the others' order.
    let mut doc = bruno_files::EnvironmentDocument::open(&root, "A.bru")?;
    assert!(doc.move_variable(2, 0));
    doc.push(field("n", "x"));
    assert_eq!(doc.remove(1).map(|f| f.name), Some("two".into()));
    let names: Vec<&str> = doc.variables().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["one", "three", "n"]);
    doc.save()?;
    assert_eq!(
        fs::read_to_string(root.join("environments").join("A.bru"))?,
        "vars {\r\n  # about one\r\n  one: 1\r\n  // about three\r\n  ~three: 3\r\n  n: x\r\n}\r\n"
    );
    Ok(())
}

#[test]
fn folder_and_collection_vars_keep_a_dragged_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = bruno_files::paths::canonical(dir.path())?;
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"c","type":"collection"}"#,
    )?;
    fs::write(
        root.join("collection.bru"),
        "vars:pre-request {\n  a: 1\n  b: 2\n}\n",
    )?;
    let mut doc = bruno_files::CollectionSettings::open(&root)?;
    assert!(crate::editor::move_row(&mut doc.scope_mut().vars, 0, 1));
    doc.save()?;
    let names: Vec<String> = bruno_files::read_collection(&root)?
        .vars
        .into_iter()
        .map(|f| f.name)
        .collect();
    assert_eq!(names, ["b", "a"]);
    let folder = root.join("f");
    fs::create_dir_all(&folder)?;
    fs::write(
        folder.join("folder.bru"),
        "meta {\n  name: f\n}\n\nvars:pre-request {\n  x: 1\n  y: 2\n  z: 3\n}\n",
    )?;
    let seed = crate::fsops::folder_seed(&root, &folder)?;
    let mut doc = bruno_files::FolderSettings::open(&folder, seed)?;
    assert!(crate::editor::move_row(&mut doc.scope_mut().vars, 2, 0));
    doc.save()?;
    let names: Vec<String> = bruno_files::read_scope(&folder.join("folder.bru"))?
        .vars
        .into_iter()
        .map(|f| f.name)
        .collect();
    assert_eq!(names, ["z", "x", "y"]);
    Ok(())
}

#[test]
fn secret_popover_helpers_follow_bruno() {
    use crate::secret_popover::*;
    assert_eq!(action_label("plaintext"), "Save as secret variable");
    assert_eq!(action_label("environment"), "Mark as secret");
    assert_eq!(action_label("global"), "Mark as secret");
    assert_eq!(action_label("folder"), "Move to environment");
    assert_eq!(source_label("request"), "Request Vars");
    assert_eq!(validate("", "x").0, Some("Name cannot be empty"));
    assert!(validate("a b", "x").0.is_some());
    assert_eq!(validate("a", "").1, Some("Value cannot be empty"));
    assert_eq!(validate("a.b-c_1", "v"), (None, None));
    assert_eq!(
        rename_reference("Bearer {{ old }} {{other}} {{old}}x", "old", "new"),
        "Bearer {{new}} {{other}} {{new}}x"
    );
    assert_eq!(rename_reference("{{}} {{old", "old", "n"), "{{}} {{old");
}

#[test]
fn dotenv_set_line_keeps_other_lines() {
    let set = |text: &str, name: &str, value: &str| {
        crate::dotenvrows::set_line(text, name, value).unwrap()
    };
    assert_eq!(set("", "A", "1"), "A=1");
    assert_eq!(set("B=2\n", "A", "1"), "B=2\nA=1\n");
    assert_eq!(set("B=2", "A", "1"), "B=2\nA=1");
    assert_eq!(set("A=0\nB=2\n", "A", "x y "), "A='x y '\nB=2\n");
    // The `export ` prefix, the indent, a trailing comment and a BOM stay.
    assert_eq!(
        set("export A = 0\r\nB=2\r\n", "A", "1"),
        "export A=1\r\nB=2\r\n"
    );
    assert_eq!(
        set("\u{feff}  A=0 # note\nB=2\n", "A", "1"),
        "\u{feff}  A=1 # note\nB=2\n"
    );
    // A name that only starts the same is another variable.
    assert_eq!(set("AB=0\n", "A", "1"), "AB=0\nA=1\n");
    // The last of two assignments is the one dotenv reads.
    assert_eq!(set("A=0\nA=1\n", "A", "2"), "A=0\nA=2\n");
    // A name dotenv can't read is refused.
    assert!(crate::dotenvrows::set_line("", "a b", "1").is_err());
}

#[test]
fn dotenv_add_secret_never_overwrites_another_value() {
    use crate::dotenvrows::add_secret;
    assert_eq!(add_secret("A=1\n", ".env", "A", "1"), Ok(None));
    assert_eq!(
        add_secret("A=1\n", ".env", "B", "2"),
        Ok(Some("A=1\nB=2\n".into()))
    );
    let error = add_secret("A=1\n", ".env.local", "A", "2").unwrap_err();
    assert!(
        error.contains("\"A\" already exists in .env.local"),
        "{error}"
    );
}

#[test]
fn smoke_plain_auth_value_saved_as_a_secret_variable() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/x")?;
    let root = path.parent().unwrap().to_path_buf();
    let text = fs::read_to_string(&path)?.replace("auth: none", "auth: bearer")
        + "\nauth:bearer {\n  token: abc\n}\n";
    fs::write(&path, text)?;
    h.app.c.selection.environment = Some("Local.bru".into());
    h.frames(2);
    open_ping(&mut h, &path);
    h.click("Auth");
    let triangle = super::smoke_tests::glyph(Icon::AlertTriangle);
    h.until("the field's warning", |h| {
        h.painted
            .iter()
            .any(|(t, r)| *t == triangle && r.left() > 240.)
    });
    // The auth grid settles its column widths over a few frames.
    h.frames(30);
    let at = h
        .painted
        .iter()
        .find(|(t, r)| *t == triangle && r.left() > 240.)
        .map(|(_, r)| *r)
        .unwrap();
    h.click_at(at.center());
    h.wait_for(crate::sensitive::USED_AS_PLAIN_TEXT);
    h.click("Save as secret variable");
    h.wait_for("Save as a secret variable");
    h.wait_for("Save to");
    // The name field has the keyboard.
    h.type_text("tok");
    h.click("Collection Environment (Local)");
    // A click elsewhere saves the form.
    h.click_at(pos2(700., 760.));
    h.until("the secret", |_| {
        fs::read_to_string(root.join(".env")).is_ok_and(|t| t == "tok=abc")
    });
    // The .env file is written first and the environment file after it,
    // both on the job's thread, so wait for the second write too.
    let env_file = root.join("environments").join("Local.bru");
    h.until("the environment row", |_| {
        fs::read_to_string(&env_file).is_ok_and(|t| t.contains("tok: {{process.env.tok}}"))
    });
    h.until("the field to refer to it", |h| {
        let tab = &h.app.c.tabs[h.app.c.active];
        tab.request
            .auth
            .iter()
            .any(|f| f.name == "token" && f.value == "{{tok}}")
    });
    assert!(h.app.c.tabs[h.app.c.active].dirty);
    h.wait_for("Secret \"tok\" created");
    Ok(())
}

#[test]
fn smoke_collection_headers_offer_header_names_and_mime_types() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _path, _) = opened(dir.path(), "/x")?;
    h.app.c.page = Page::Overview;
    h.app.c.collection_section = collection::Section::Headers;
    // The blank row's Name cell.
    let name = h.wait_for("Name");
    let cell = h
        .painted
        .iter()
        .filter(|(t, r)| t == "Name" && r.top() > name.bottom())
        .map(|(_, r)| *r)
        .next()
        .unwrap_or(name);
    h.click_at(cell.center());
    h.type_text("content-t");
    h.wait_for("Content-Type");
    h.key(Key::Enter, Modifiers::NONE);
    h.until("the header name", |h| {
        h.app
            .c
            .settings
            .scope()
            .is_some_and(|s| s.headers.iter().any(|f| f.name == "Content-Type"))
    });
    // Its value offers MIME types.
    let row = h.wait_for("Content-Type");
    let value = h
        .painted
        .iter()
        .filter(|(t, r)| t == "Value" && (r.center().y - row.center().y).abs() < 6.)
        .map(|(_, r)| *r)
        .next()
        .expect("the value cell");
    h.click_at(value.center());
    h.type_text("json");
    h.wait_for("application/json");
    h.wait_for("application/vnd.api+json");
    h.key(Key::Enter, Modifiers::NONE);
    h.until("the header value", |h| {
        h.app.c.settings.scope().is_some_and(|s| {
            s.headers
                .iter()
                .any(|f| f.name == "Content-Type" && f.value == "application/json")
        })
    });
    Ok(())
}

#[test]
fn smoke_system_proxy_panel_reads_and_refreshes() -> Result<()> {
    let mut h = Harness::new()?;
    h.app.open_preferences(crate::prefs::Tab::Proxy);
    h.frames(2);
    h.wait_for("PROXY SETTINGS");
    // The default mode is System, which shows Bruno's System Proxy panel.
    h.wait_for("System Proxy");
    h.wait_for("Below values are sourced from your system proxy settings.");
    h.wait_for("Proxy source:");
    for label in ["http_proxy", "https_proxy", "no_proxy", "pac_url"] {
        h.wait_for(label);
    }
    h.wait_for(
        "These values cannot be directly updated in Bruno. Please refer to your OS documentation to update these.",
    );
    h.until("the first read", |h| h.shows("Last refreshed: "));
    let first = h
        .painted_texts()
        .into_iter()
        .find(|t| t.starts_with("Last refreshed: "))
        .unwrap()
        .to_owned();
    assert!(first.ends_with(" AM") || first.ends_with(" PM"), "{first}");
    // Refresh reads again; the values and the time come back.
    h.click("Refresh");
    h.until("the refresh to finish", |h| h.shows("Last refreshed: "));
    h.wait_for("Proxy source:");
    Ok(())
}

/// A 127.0.0.1 server answering every request with `body`; counts them.
fn tiny_server(
    body: &'static str,
) -> Result<(String, std::sync::Arc<std::sync::atomic::AtomicUsize>)> {
    use std::io::{BufRead, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}", listener.local_addr()?);
    let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = count.clone();
    std::thread::spawn(move || {
        for socket in listener.incoming().flatten() {
            seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut reader = std::io::BufReader::new(&socket);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 && !line.ends_with("\r\n\r\n") {}
            let _ = (&socket).write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    Ok((url, count))
}

#[test]
fn pac_refetch_clears_every_collection_session_and_toasts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _, _) = opened(dir.path(), "/x")?;
    // A second collection, opened after the first: the first is parked.
    let other = dir.path().join("other");
    fs::create_dir_all(&other)?;
    fs::write(
        other.join("bruno.json"),
        r#"{"version":"1","name":"other","type":"collection"}"#,
    )?;
    let ctx = h.ctx.clone();
    let other = bruno_files::paths::canonical(&other)?;
    h.app.open_collection(&ctx, other.clone(), None);
    h.until("the second collection", |h| {
        h.app.c.root.as_ref() == Some(&other) && h.app.c.scan.is_none()
    });
    assert!(h.app.collections.iter().any(|open| open.parked.is_some()));
    // Each session downloads the PAC script once and keeps it.
    let (pac, downloads) =
        tiny_server("function FindProxyForURL(url, host) { return \"DIRECT\"; }")?;
    let (origin, _) = tiny_server("ok")?;
    let cached_client = |h: &Harness| -> Result<bruno_http::Client> {
        let client = bruno_http::Client::with_network(bruno_http::Network {
            proxy: bruno_http::Proxy::pac(&format!("{pac}/proxy.pac"))?,
            ..Default::default()
        })?;
        h.app.runtime.block_on(client.execute(bruno_http::Request {
            url: format!("{origin}/x"),
            timeout: std::time::Duration::from_secs(5),
            ..Default::default()
        }))?;
        assert!(client.pac_cached());
        Ok(client)
    };
    let active = cached_client(&h)?;
    let parked = cached_client(&h)?;
    assert_eq!(downloads.load(std::sync::atomic::Ordering::SeqCst), 2);
    h.app.c.engine.set_client_for_test(active);
    let i = h
        .app
        .collections
        .iter()
        .position(|open| open.parked.is_some())
        .unwrap();
    h.app
        .with_parked(i, |app| app.c.engine.set_client_for_test(parked));
    h.app.open_preferences(crate::prefs::Tab::Proxy);
    h.frames(2);
    // What the PAC "Refetch" link sets when clicked.
    h.ctx
        .data_mut(|d| d.insert_temp(Id::new(crate::network::PAC_REFETCH), true));
    h.frames(2);
    assert!(h.app.toasts.texts().contains(&"PAC cache refreshed"));
    assert!(!h.app.c.engine.pac_cached(), "the active session");
    assert!(
        !h.app.with_parked(i, |app| app.c.engine.pac_cached()),
        "the parked collection's session"
    );
    Ok(())
}

#[test]
fn javascript_sandbox_choice_that_cannot_be_saved_keeps_the_old_one() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _, _) = opened(dir.path(), "/x")?;
    let root = h.app.c.root.clone().unwrap();
    // A preferences file whose folder is a regular file: every write fails.
    let blocker = dir.path().join("not-a-folder");
    fs::write(&blocker, "x")?;
    h.app.prefs_file_for_test = Some(blocker.join("preferences.json"));
    // The writer reports a failed write on the next save.
    h.app.set_sandbox_mode(true);
    crate::workspace::Preferences::flush();
    assert!(h.app.c.selection.modules);
    h.app.set_sandbox_mode(false);
    assert!(
        h.app
            .toasts
            .texts()
            .contains(&"Failed to update sandbox mode"),
        "{:?}",
        h.app.toasts.texts()
    );
    // The old choice stays, in the app and in the stored preferences.
    assert!(h.app.c.selection.modules);
    assert!(h.app.prefs.selections[&root].modules);
    Ok(())
}

#[test]
fn smoke_javascript_sandbox_menu_keeps_the_choice_per_collection() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _, _) = opened(dir.path(), "/x")?;
    let root = h.app.c.root.clone().unwrap();
    let shield = h.wait_for(&super::smoke_tests::glyph(Icon::ShieldCheck));
    h.click_at(shield.center());
    h.wait_for("JavaScript Sandbox");
    h.click("Collection modules");
    h.until("the sandbox choice", |h| h.app.c.selection.modules);
    assert!(h.app.prefs.selections[&root].modules);
    // Kept with the collection's other local choices.
    let text = serde_json::to_string(&h.app.prefs.selections[&root])?;
    let back: crate::workspace::Selection = serde_json::from_str(&text)?;
    assert!(back.modules);
    let old: crate::workspace::Selection = serde_json::from_str("{\"environment\":null}")?;
    assert!(!old.modules);
    h.wait_for(&super::smoke_tests::glyph(Icon::ShieldOff));
    Ok(())
}

#[test]
fn smoke_overview_share_and_documentation_rows_open_their_dialogs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, _path, _) = opened(dir.path(), "/x")?;
    h.app.c.page = Page::Overview;
    h.app.c.collection_section = collection::Section::Overview;
    h.wait_for("Share");
    h.wait_for("Documentation");
    h.click("Share Collection");
    h.until("the share dialog", |h| {
        h.app.transfer.dialog_kind() == Some("share")
    });
    h.app.transfer.close_for_test();
    h.frames(2);
    // The whole row is the target, as Bruno's clickable row.
    let label = h.wait_for("Documentation");
    h.click_at(label.center());
    h.until("the docs dialog", |h| {
        h.app.transfer.dialog_kind() == Some("docs")
    });
    Ok(())
}

// ---------------------------------------------------------------------
// B20 rework: secret writes off the UI thread, roll back, Git warning
// ---------------------------------------------------------------------

#[test]
fn secret_write_runs_off_the_ui_thread_and_rolls_dotenv_back_on_failure() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/x")?;
    let root = path.parent().unwrap().to_path_buf();
    let ctx = h.ctx.clone();
    let id = egui::Id::new("rollback-test");
    // The selected environment's file is gone, so its write fails after
    // the .env write.
    h.app.c.selection.environment = Some("Missing.bru".into());
    fs::write(root.join(".env"), "# mine\nOTHER=1\n")?;
    h.app.save_secret(
        &ctx,
        "tok",
        "v",
        crate::varpanel::AddScope::Environment,
        None,
        id,
    )?;
    // Nothing waited for the disk: the job is on its way.
    assert_eq!(h.app.vars.jobs, 1);
    h.settle_vars();
    assert_eq!(fs::read_to_string(root.join(".env"))?, "# mine\nOTHER=1\n");
    assert!(
        matches!(crate::secret_popover::peek_answer(&ctx, id), Some(Err(_))),
        "the form shows the failure"
    );
    // Without a .env file before, the new one is removed again.
    fs::remove_file(root.join(".env"))?;
    h.app.save_secret(
        &ctx,
        "tok",
        "v",
        crate::varpanel::AddScope::Environment,
        None,
        id,
    )?;
    h.settle_vars();
    assert!(!root.join(".env").exists());
    Ok(())
}

#[test]
fn global_secret_without_a_workspace_is_refused() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/x")?;
    let root = path.parent().unwrap().to_path_buf();
    let ctx = h.ctx.clone();
    // A global environment of the default workspace, which has no .env
    // of its own.
    let globals = dir.path().join("globals");
    fs::create_dir_all(globals.join("environments"))?;
    fs::write(
        globals.join("environments").join("G.yml"),
        "name: G\nvariables:\n  - name: g\n    value: plain\n",
    )?;
    h.app.global.root = Some(bruno_files::paths::canonical(&globals)?);
    h.app.global.default = true;
    h.app.global.active = Some("G.yml".into());
    let error = h
        .app
        .mark_as_secret(
            &ctx,
            crate::varpanel::AddScope::Global,
            "g",
            None,
            egui::Id::new("g"),
        )
        .unwrap_err();
    assert!(format!("{error:#}").contains("workspace"), "{error:#}");
    let error = h
        .app
        .save_secret(
            &ctx,
            "g2",
            "v",
            crate::varpanel::AddScope::Global,
            None,
            egui::Id::new("g"),
        )
        .unwrap_err();
    assert!(format!("{error:#}").contains("workspace"), "{error:#}");
    h.settle_vars();
    assert!(
        !root.join(".env").exists(),
        "no collection .env was written"
    );
    Ok(())
}

#[test]
fn secret_in_a_dotenv_git_would_track_warns() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/x")?;
    let root = path.parent().unwrap().to_path_buf();
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(&root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    if !git(&["init", "-q"]) {
        // No Git here: nothing to warn about.
        return Ok(());
    }
    h.app.c.selection.environment = Some("Local.bru".into());
    let ctx = h.ctx.clone();
    let id = egui::Id::new("git-test");
    let warning = ".env is not ignored by Git";
    h.app.save_secret(
        &ctx,
        "one",
        "1",
        crate::varpanel::AddScope::Environment,
        None,
        id,
    )?;
    h.settle_vars();
    assert!(
        h.app.toasts.texts().iter().any(|t| t.starts_with(warning)),
        "{:?}",
        h.app.toasts.texts()
    );
    // Once ignored, no warning.
    fs::write(root.join(".gitignore"), ".env\n")?;
    h.app.toasts = Default::default();
    h.app.save_secret(
        &ctx,
        "two",
        "2",
        crate::varpanel::AddScope::Environment,
        None,
        id,
    )?;
    h.settle_vars();
    assert!(
        !h.app.toasts.texts().iter().any(|t| t.starts_with(warning)),
        "{:?}",
        h.app.toasts.texts()
    );
    assert!(h.app.toasts.texts().contains(&"Secret \"two\" created"));
    Ok(())
}

#[test]
fn sensitive_values_are_read_again_after_a_scan_not_on_a_timer() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut h, path, _) = opened(dir.path(), "/x")?;
    let root = path.parent().unwrap().to_path_buf();
    secret_collection(&mut h, &root)?;
    // The environment settings, whose rows warn when a sensitive field
    // sends them.
    h.app.c.page = Page::Overview;
    h.app.c.collection_section = collection::Section::Environments;
    h.app.c.viewed_environment = Some("Local.bru".into());
    h.until("the first read", |h| {
        h.app.vars.sent.is_some() && !h.app.vars.sent_pending
    });
    let reads = h.app.vars.sent_reads;
    // Idle frames read nothing more, however long they run.
    for _ in 0..40 {
        h.frames(1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(h.app.vars.sent_reads, reads);
    // A scan of the collection's files (as after a save or Refresh)
    // reads them again.
    let ctx = h.ctx.clone();
    h.app.scan(&ctx, root);
    h.until("the read after the scan", |h| h.app.vars.sent_reads > reads);
    Ok(())
}
