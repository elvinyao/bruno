//! B24 QA: the Save Request modal (SaveTransientRequest) on every path that
//! saves an untitled request, names checked as Bruno's validateName /
//! writeFileUnique, the Overview's first-load count and the preview's link
//! card, driven through the real frame.
use super::save_request::SaveForm;
use super::smoke_tests::{opened, primary, Harness, LinkedDir};
use super::*;
use std::fs;

/// An untitled request with an edit in the active collection (or none).
fn untitled(h: &mut Harness, url: &str) -> u64 {
    h.app.new_tab();
    let tab = &mut h.app.c.tabs[h.app.c.active];
    tab.request.url = url.into();
    tab.dirty = true;
    let id = tab.id;
    h.frames(2);
    id
}

/// Click the last `text` painted: the topmost modal's.
fn click_last(h: &mut Harness, text: &str) {
    h.wait_for(text);
    let at = h
        .painted
        .iter()
        .rev()
        .find(|(t, _)| t == text)
        .map(|(_, r)| *r)
        .unwrap();
    h.click_at(at.center());
}

fn tab(h: &Harness, id: u64) -> Option<&Tab> {
    h.app.c.tabs.iter().find(|t| t.id == id)
}

fn form(h: &mut Harness) -> &mut SaveForm {
    h.app
        .untitled
        .as_mut()
        .and_then(|f| f.form.as_mut())
        .expect("the Save Request modal")
}

/// Wait for the Save Request modal of the next request.
fn modal(h: &mut Harness) {
    h.until("the Save Request modal", |h| {
        h.app.untitled.as_ref().is_some_and(|f| f.form.is_some())
    });
    h.wait_for("Save Request");
}

/// Save the asked request as `name` into the folder shown.
fn save_as(h: &mut Harness, name: &str) {
    modal(h);
    form(h).name = name.into();
    h.frames(1);
    click_last(h, "Save");
}

/// The request files right inside `dir`.
fn requests_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".bru") || n.ends_with(".yml"))
                .filter(|n| {
                    !matches!(
                        n.as_str(),
                        "folder.bru" | "folder.yml" | "opencollection.yml"
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// Ctrl/Cmd+W on a dirty untitled tab asks; its Save goes through the
/// modal, and the tab closes once the file is written.
#[test]
fn closing_an_untitled_tab_saves_it_through_the_modal_then_closes_it() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let id = untitled(&mut h, "https://close.test/one");
    h.key(Key::W, primary());
    h.until("the close question", |h| h.app.confirm.is_some());
    click_last(&mut h, "Save");
    save_as(&mut h, "Closed one");
    h.until("the save and close", |h| {
        h.app.untitled.is_none() && tab(h, id).is_none()
    });
    let saved = root.join("Closed one.bru");
    let text = fs::read_to_string(&saved)?;
    assert!(text.contains("https://close.test/one"), "{text}");
    assert!(text.contains("name: Closed one"), "{text}");
    assert!(h.app.toasts.contains("Request saved successfully"));
    assert!(!h.app.modal_open());
    Ok(())
}

/// D35/D51: two never-saved tabs closed with Save: the list, a row's Save
/// in the modal, then the last one's modal directly; both close at the end.
#[test]
fn closing_two_untitled_tabs_saves_each_then_closes_both() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let first = untitled(&mut h, "https://two.test/first");
    let second = untitled(&mut h, "https://two.test/second");
    let ctx = h.ctx.clone();
    h.app.save_and_close(&ctx, vec![first, second]);
    h.wait_for("Transient Requests (2)");
    let row = h
        .painted
        .iter()
        .find(|(t, _)| t == "Save")
        .map(|(_, r)| *r)
        .unwrap();
    h.click_at(row.center());
    save_as(&mut h, "First");
    // The other one is asked about on its own; nothing closed yet.
    h.until("the second modal", |h| {
        h.app
            .c
            .root
            .as_ref()
            .is_some_and(|r| r.join("First.bru").is_file())
            && h.app.untitled.as_ref().is_some_and(|f| f.form.is_some())
    });
    assert!(tab(&h, first).is_some() && tab(&h, second).is_some());
    save_as(&mut h, "Second");
    h.until("both to close", |h| {
        h.app.untitled.is_none() && tab(h, first).is_none() && tab(h, second).is_none()
    });
    assert_eq!(
        requests_in(&root),
        ["First.bru", "Second.bru", "ping.bru"].map(String::from)
    );
    Ok(())
}

/// D35: Cancel in the last modal closes none of the tabs; the one already
/// saved stays open and clean, the other keeps its edit.
#[test]
fn cancelling_the_second_modal_closes_no_tab_and_loses_nothing() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let first = untitled(&mut h, "https://three.test/first");
    let second = untitled(&mut h, "https://three.test/second");
    let ctx = h.ctx.clone();
    h.app.save_and_close(&ctx, vec![first, second]);
    h.wait_for("Transient Requests (2)");
    let row = h
        .painted
        .iter()
        .find(|(t, _)| t == "Save")
        .map(|(_, r)| *r)
        .unwrap();
    h.click_at(row.center());
    save_as(&mut h, "Kept");
    h.until("the second modal", |h| {
        h.app
            .c
            .root
            .as_ref()
            .is_some_and(|r| r.join("Kept.bru").is_file())
            && h.app.untitled.as_ref().is_some_and(|f| f.form.is_some())
    });
    modal(&mut h);
    // Esc in the modal is its Cancel.
    h.key(Key::Escape, Modifiers::NONE);
    h.until("the flow to end", |h| {
        h.app.untitled.is_none() && h.app.overlay.transient_summary.is_none()
    });
    h.frames(2);
    assert!(tab(&h, first).is_some_and(|t| !t.dirty && t.file.is_some()));
    assert!(tab(&h, second).is_some_and(|t| t.dirty
        && t.file.is_none()
        && t.request.url == "https://three.test/second"));
    assert_eq!(
        requests_in(&root),
        ["Kept.bru", "ping.bru"].map(String::from)
    );
    Ok(())
}

/// Remove Collection's Save on a transient request: the modal comes over
/// the dialog, the file is written and the dialog stays.
#[test]
fn remove_collection_save_writes_the_request_and_the_dialog_stays() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let id = untitled(&mut h, "https://remove.test/");
    h.app.request_remove(vec![root.clone()]);
    h.wait_for("Transient Request (1)");
    click_last(&mut h, "Save");
    save_as(&mut h, "Before removal");
    h.until("the save", |h| h.app.untitled.is_none());
    h.frames(3);
    assert!(
        root.join("Before removal.bru").is_file(),
        "{:?}",
        requests_in(&root)
    );
    assert!(h.app.removal.is_some(), "the Remove dialog stays");
    assert!(tab(&h, id).is_some_and(|t| !t.dirty && t.file.is_some()));
    assert!(
        h.app.c.root.as_ref() == Some(&root),
        "the collection is still open"
    );
    Ok(())
}

/// While the modal is up the app's shortcuts hold back: Ctrl/Cmd+W closes
/// no tab, a second Ctrl/Cmd+S starts no second save.
#[test]
fn shortcuts_hold_back_while_the_modal_is_up() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let id = untitled(&mut h, "https://keys.test/");
    let tabs = h.app.c.tabs.len();
    h.key(Key::S, primary());
    modal(&mut h);
    h.key(Key::W, primary());
    h.key(Key::S, primary());
    h.key(Key::T, primary());
    h.frames(2);
    assert_eq!(h.app.c.tabs.len(), tabs);
    assert!(tab(&h, id).is_some());
    assert!(h.app.confirm.is_none());
    assert!(h.app.untitled.as_ref().is_some_and(|f| f.form.is_some()));
    Ok(())
}

/// A window close while the modal is up keeps the window, the modal and
/// the edit (nothing is written behind the user's back).
#[test]
fn a_window_close_while_the_modal_is_up_loses_nothing() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let id = untitled(&mut h, "https://quit.test/");
    h.key(Key::S, primary());
    modal(&mut h);
    let commands = h.request_close();
    assert!(commands.contains(&egui::ViewportCommand::CancelClose));
    h.frames(2);
    assert!(h.app.untitled.as_ref().is_some_and(|f| f.form.is_some()));
    assert!(tab(&h, id).is_some_and(|t| t.dirty && t.file.is_none()));
    assert_eq!(requests_in(&root), ["ping.bru".to_owned()]);
    Ok(())
}

/// Names refused with Bruno's validateNameError, the modal staying up.
#[test]
fn bad_names_are_refused_like_bruno_and_the_modal_stays() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    untitled(&mut h, "https://names.test/");
    h.key(Key::S, primary());
    modal(&mut h);
    for (name, error) in [
        ("CON", "Name cannot be a reserved device name."),
        ("lpt9", "Name cannot be a reserved device name."),
        (
            "ends with a dot.",
            "Special characters aren't allowed in the name. Invalid character '.'.",
        ),
        (
            "..",
            "Special characters aren't allowed in the name. Invalid character '.'.",
        ),
        (
            "-leading",
            "Special characters aren't allowed in the name. Invalid character '-'.",
        ),
        (
            "a\tb",
            "Special characters aren't allowed in the name. Invalid character '\t'.",
        ),
        (
            "x\\y",
            "Special characters aren't allowed in the name. Invalid character '\\'.",
        ),
    ] {
        h.app.toasts = Default::default();
        form(&mut h).name = name.into();
        h.frames(1);
        click_last(&mut h, "Save");
        h.until(error, |h| h.app.toasts.contains(error));
        assert!(h.app.untitled.as_ref().is_some_and(|f| f.form.is_some()));
    }
    h.app.toasts = Default::default();
    form(&mut h).name = "x".repeat(256);
    h.frames(1);
    click_last(&mut h, "Save");
    h.until("the length error", |h| {
        h.app.toasts.contains("Name cannot exceed 255 characters.")
    });
    assert_eq!(requests_in(&root), ["ping.bru".to_owned()]);
    Ok(())
}

/// Names Bruno accepts: trimmed, unicode, and a taken name in another case
/// (a new file on a case-sensitive disk, numbered on macOS and Windows);
/// the existing file is never replaced.
#[test]
fn good_names_are_trimmed_unicode_kept_and_never_replace_a_file() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let ping = fs::read(root.join("ping.bru"))?;
    let first = untitled(&mut h, "https://good.test/1");
    h.key(Key::S, primary());
    save_as(&mut h, "  日本語 リクエスト  ");
    h.until("the save", |h| h.app.untitled.is_none());
    assert!(
        root.join("日本語 リクエスト.bru").is_file(),
        "{:?}",
        requests_in(&root)
    );
    assert!(tab(&h, first).is_some_and(|t| t.request.name == "日本語 リクエスト"));
    // The save's rescan shows only the spinner and holds every shortcut
    // (a user can't reach a tab then); the next tab comes after it.
    h.until("the rescan", |h| !h.app.shortcuts_held());
    let second = untitled(&mut h, "https://good.test/2");
    h.key(Key::S, primary());
    save_as(&mut h, "PING");
    h.until("the save", |h| h.app.untitled.is_none());
    assert_eq!(fs::read(root.join("ping.bru"))?, ping, "ping.bru unchanged");
    let saved = tab(&h, second)
        .and_then(|t| t.file.as_ref())
        .map(|(p, _)| p.clone())
        .expect("saved");
    assert!(fs::read_to_string(&saved)?.contains("https://good.test/2"));
    assert_eq!(requests_in(&root).len(), 3, "{:?}", requests_in(&root));
    Ok(())
}

/// validateName allows 255 characters and writeFileUnique cuts the base
/// so the name and a suffix fit: a 255-character name saves.
#[test]
fn a_255_character_name_saves_like_write_file_unique() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let id = untitled(&mut h, "https://long.test/");
    h.key(Key::S, primary());
    save_as(&mut h, &"n".repeat(255));
    h.until("the save or its error", |h| {
        tab(h, id).is_some_and(|t| t.file.is_some()) || !h.app.toasts.texts().is_empty()
    });
    let files = requests_in(&root);
    assert!(
        files
            .iter()
            .any(|f| f.starts_with("nnnn") && f.len() <= 255),
        "{files:?} {:?}",
        h.app.toasts.texts()
    );
    Ok(())
}

/// The New Folder row: an empty or illegal name is refused, a taken one
/// is numbered (mkdirUnique) and the modal goes into the new folder.
#[test]
fn new_folder_refuses_bad_names_and_numbers_a_taken_one() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    crate::fsops::create_folder(&root, &root, "Users", "Users")?;
    let ctx = h.ctx.clone();
    h.app.scan(&ctx, root.clone());
    h.until("the rescan", |h| h.app.c.scan.is_none());
    let id = untitled(&mut h, "https://folder.test/");
    h.key(Key::S, primary());
    modal(&mut h);
    click_last(&mut h, "New Folder");
    h.wait_for("New Folder name");
    let check = super::smoke_tests::glyph(Icon::Check);
    let press_check = |h: &mut Harness| click_last(h, &check);
    press_check(&mut h);
    h.until("the empty name", |h| {
        h.app.toasts.contains("Folder name is required")
    });
    form(&mut h).new_folder.as_mut().unwrap().set_name("a:b");
    h.frames(1);
    press_check(&mut h);
    h.until("the bad name", |h| {
        h.app
            .toasts
            .contains("Special characters aren't allowed in the name. Invalid character ':'.")
    });
    form(&mut h).new_folder.as_mut().unwrap().set_name("Users");
    h.frames(1);
    press_check(&mut h);
    h.until("the new folder", |h| {
        h.app
            .untitled
            .as_ref()
            .and_then(|f| f.form.as_ref())
            .is_some_and(|f| !f.crumbs.is_empty())
    });
    let numbered = root.join("Users 1");
    assert!(numbered.join("folder.bru").is_file());
    assert_eq!(form(&mut h).dir(), Some(numbered.clone()));
    // Save writes into the new folder, once the rescan the new folder
    // started is done (the modal's height changes with it).
    h.until("the rescan", |h| h.app.c.scan.is_none());
    h.frames(2);
    click_last(&mut h, "Save");
    h.until("the save", |h| h.app.untitled.is_none());
    assert!(
        numbered.join("Untitled.bru").is_file(),
        "{:?}",
        requests_in(&numbered)
    );
    assert!(tab(&h, id).is_some_and(|t| !t.dirty));
    Ok(())
}

/// Esc with the New Folder row open closes the row only; a second Esc
/// cancels the modal, writing nothing.
#[test]
fn escape_closes_the_new_folder_row_first_then_the_modal() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let id = untitled(&mut h, "https://esc.test/");
    h.key(Key::S, primary());
    modal(&mut h);
    click_last(&mut h, "New Folder");
    h.wait_for("New Folder name");
    h.frames(2);
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(2);
    assert!(form(&mut h).new_folder.is_none(), "the row closed");
    h.key(Key::Escape, Modifiers::NONE);
    h.until("the modal to close", |h| h.app.untitled.is_none());
    assert!(tab(&h, id).is_some_and(|t| t.dirty && t.file.is_none()));
    assert_eq!(requests_in(&root), ["ping.bru".to_owned()]);
    Ok(())
}

/// With no collection open: "New collection" checks its fields as Bruno,
/// makes a BRU collection, and the first request goes in as .bru.
#[test]
fn a_bru_collection_made_in_the_modal_takes_the_request_as_bru() -> Result<()> {
    let place = LinkedDir::new()?;
    let mut h = Harness::new()?;
    h.app.prefs.app.general.default_location = String::new();
    let ctx = h.ctx.clone();
    let id = untitled(&mut h, "https://bru.test/");
    h.app.save(&ctx)?;
    h.wait_for("No Collections Yet");
    click_last(&mut h, "New collection");
    h.wait_for("Collection name");
    // Empty name, then a location left empty.
    click_last(&mut h, "Create");
    h.until("the name error", |h| {
        h.app.toasts.contains("Collection name is required")
    });
    {
        let new = form(&mut h).new_collection.as_mut().unwrap();
        new.name = "Shop: API".into();
        new.location = String::new();
    }
    click_last(&mut h, "Create");
    h.until("the name check", |h| {
        h.app
            .toasts
            .contains("Special characters aren't allowed in the name. Invalid character ':'.")
    });
    {
        let new = form(&mut h).new_collection.as_mut().unwrap();
        new.name = "Shop API".into();
    }
    click_last(&mut h, "Create");
    h.until("the location error", |h| {
        h.app.toasts.contains("Location is required")
    });
    {
        let new = form(&mut h).new_collection.as_mut().unwrap();
        new.location = place.path().to_string_lossy().into_owned();
        new.format = crate::transfer::write::FileFormat::Bru;
    }
    click_last(&mut h, "Create");
    h.until("the collection to open", |h| {
        h.app.c.root.is_some() && h.app.c.scan.is_none()
    });
    let root = h.app.c.root.clone().unwrap();
    assert!(root.join("bruno.json").is_file());
    assert!(tab(&h, id).is_some_and(|t| t.dirty && t.file.is_none()));
    let row = super::smoke_tests::find_in(&h, "Shop API", |r| {
        r.top() > 120. && !super::smoke_tests::in_sidebar(r)
    })
    .expect("the collection row");
    h.click_at(row.center());
    h.wait_for("Save Request");
    click_last(&mut h, "Save");
    h.until("the save", |h| h.app.untitled.is_none());
    assert!(
        root.join("Untitled.bru").is_file(),
        "{:?}",
        requests_in(&root)
    );
    Ok(())
}

/// No collection open, two untitled tabs closed with Save: the first is
/// saved into a collection made in the modal, which keeps both tabs; the
/// second then goes straight to that collection's folders; both close.
#[test]
fn a_collection_made_while_closing_two_untitled_tabs_keeps_and_saves_both() -> Result<()> {
    let place = LinkedDir::new()?;
    let mut h = Harness::new()?;
    h.app.prefs.app.general.default_location = place.path().to_string_lossy().into_owned();
    let first = untitled(&mut h, "https://scratch.test/first");
    let second = untitled(&mut h, "https://scratch.test/second");
    let ctx = h.ctx.clone();
    h.app.save_and_close(&ctx, vec![first, second]);
    h.wait_for("Transient Requests (2)");
    let row = h
        .painted
        .iter()
        .find(|(t, _)| t == "Save")
        .map(|(_, r)| *r)
        .unwrap();
    h.click_at(row.center());
    h.wait_for("No Collections Yet");
    click_last(&mut h, "New collection");
    h.wait_for("Collection name");
    form(&mut h).new_collection.as_mut().unwrap().name = "Scratch".into();
    click_last(&mut h, "Create");
    h.until("the collection to open", |h| {
        h.app.c.root.is_some() && h.app.c.scan.is_none()
    });
    assert!(
        tab(&h, first).is_some() && tab(&h, second).is_some(),
        "both tabs kept"
    );
    let root = h.app.c.root.clone().unwrap();
    let row = super::smoke_tests::find_in(&h, "Scratch", |r| {
        r.top() > 120. && !super::smoke_tests::in_sidebar(r)
    })
    .expect("the collection row");
    h.click_at(row.center());
    save_as(&mut h, "One");
    h.until("the second modal", |h| {
        root.join("One.yml").is_file() && h.app.untitled.as_ref().is_some_and(|f| f.form.is_some())
    });
    // Straight to the new collection's folders.
    assert!(!form(&mut h).selecting);
    save_as(&mut h, "Two");
    h.until("both to close", |h| {
        h.app.untitled.is_none() && tab(h, first).is_none() && tab(h, second).is_none()
    });
    assert_eq!(requests_in(&root), ["One.yml", "Two.yml"].map(String::from));
    let two = fs::read_to_string(root.join("Two.yml"))?;
    assert!(two.contains("https://scratch.test/second"), "{two}");
    Ok(())
}

/// Bruno shows "N requests in collection" when there is nothing to load
/// (areItemsLoading is false for an empty collection).
#[test]
fn an_empty_collection_shows_no_load_progress() -> Result<()> {
    let dir = LinkedDir::new()?;
    let mut h = Harness::new()?;
    let root = dir.path().join("empty");
    fs::create_dir_all(&root)?;
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"empty","type":"collection"}"#,
    )?;
    h.app
        .validity_hold
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root);
    h.until("the scan", |h| {
        h.app.c.scan.is_none() && h.app.c.root.is_some()
    });
    h.app.c.page = Page::Overview;
    h.frames(3);
    let shown = h.shows("0 out of 0 requests in the collection loaded");
    h.app
        .validity_hold
        .store(false, std::sync::atomic::Ordering::Relaxed);
    assert!(!shown);
    Ok(())
}

/// A frame of Markdown preview `text` with `events`.
fn preview(
    ctx: &egui::Context,
    text: &str,
    events: Vec<egui::Event>,
) -> (Vec<(String, Rect)>, Vec<String>) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
        events,
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |ui| crate::markdown::view(ui, text));
    });
    let copied = output
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    (super::b16_qa_tests::texts(&output), copied)
}

/// EditorLinkPopover's Copy link copies and closes the card
/// (setHoverOpen(false)); it comes back only on a new hover of the link.
#[test]
fn copy_link_closes_the_hover_card() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let doc = "See [the docs](https://docs.example.com/a) now.\n";
    let url = "https://docs.example.com/a";
    preview(&ctx, doc, vec![]);
    let (painted, _) = preview(&ctx, doc, vec![]);
    let link = painted.iter().find(|(t, _)| t == "the docs").unwrap().1;
    preview(&ctx, doc, vec![egui::Event::PointerMoved(link.center())]);
    let (painted, _) = preview(&ctx, doc, vec![]);
    let card = painted.iter().find(|(t, _)| t == url).expect("the card").1;
    // The copy button sits right of the address, past the separator.
    let copy = pos2(card.right() + 22., card.center().y);
    let press = |pressed| egui::Event::PointerButton {
        pos: copy,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    preview(&ctx, doc, vec![egui::Event::PointerMoved(copy)]);
    preview(&ctx, doc, vec![press(true)]);
    let (_, copied) = preview(&ctx, doc, vec![press(false)]);
    assert_eq!(copied, [url], "Copy link was pressed");
    let mut shown = false;
    for _ in 0..3 {
        shown = preview(&ctx, doc, vec![]).0.iter().any(|(t, _)| t == url);
    }
    assert!(!shown, "the card closed after Copy link");
}

/// A save that fails (the chosen folder was deleted meanwhile) keeps the
/// modal up with Bruno's error toast and the edit; saving elsewhere then
/// works.
#[test]
fn a_failed_save_keeps_the_modal_and_the_edit() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let gone = crate::fsops::create_folder(&root, &root, "Gone", "Gone")?;
    let ctx = h.ctx.clone();
    h.app.scan(&ctx, root.clone());
    h.until("the rescan", |h| h.app.c.scan.is_none());
    let id = untitled(&mut h, "https://fail.test/");
    h.key(Key::S, primary());
    modal(&mut h);
    let row = super::smoke_tests::find_in(&h, "Gone", |r| {
        r.top() > 150. && !super::smoke_tests::in_sidebar(r)
    })
    .expect("the folder row");
    h.click_at(row.center());
    h.until("inside Gone", |h| {
        h.app
            .untitled
            .as_ref()
            .and_then(|f| f.form.as_ref())
            .is_some_and(|f| f.dir().as_deref() == Some(gone.as_path()))
    });
    fs::remove_dir_all(&gone)?;
    h.frames(2);
    click_last(&mut h, "Save");
    h.until("the error", |h| {
        !h.app.toasts.texts().is_empty()
            && h.app
                .untitled
                .as_ref()
                .and_then(|f| f.form.as_ref())
                .is_some_and(|f| f.busy.is_none())
    });
    assert!(!h.app.toasts.contains("Request saved successfully"));
    assert!(tab(&h, id).is_some_and(|t| t.dirty && t.file.is_none()));
    assert!(!gone.exists(), "nothing was made in its place");
    form(&mut h).crumbs.clear();
    h.frames(2);
    click_last(&mut h, "Save");
    h.until("the save", |h| h.app.untitled.is_none());
    assert!(
        root.join("Untitled.bru").is_file(),
        "{:?}",
        requests_in(&root)
    );
    assert!(tab(&h, id).is_some_and(|t| !t.dirty));
    Ok(())
}

/// Move into Workspace with an untitled request: its row's Save goes
/// through the modal and writes the file; the Move dialog stays up (no
/// move happens behind the user's back) and the collection stays open.
#[test]
fn move_dialog_save_goes_through_the_modal_and_the_dialog_stays() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let id = untitled(&mut h, "https://move.test/");
    h.app.request_move(root.clone());
    assert!(h.app.workspace_ui.dialog.is_some(), "the Move dialog");
    h.wait_for("Transient Request (1)");
    assert!(h.shows("These requests need to be saved individually before moving the collection."));
    click_last(&mut h, "Save");
    save_as(&mut h, "Before move");
    h.until("the save", |h| h.app.untitled.is_none());
    h.frames(3);
    assert!(
        root.join("Before move.bru").is_file(),
        "{:?}",
        requests_in(&root)
    );
    assert!(tab(&h, id).is_some_and(|t| !t.dirty && t.file.is_some()));
    assert!(h.app.workspace_ui.dialog.is_some(), "the Move dialog stays");
    assert!(root.join("bruno.json").is_file(), "nothing moved");
    assert_eq!(h.app.c.root.as_ref(), Some(&root));
    Ok(())
}

/// Cancel resets the form (Bruno's resetForm): the next Ctrl/Cmd+S asks
/// again with the tab's own name, and nothing was written meanwhile.
#[test]
fn cancel_then_save_again_asks_with_the_tab_name() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let id = untitled(&mut h, "https://again.test/");
    let name = tab(&h, id).unwrap().request.name.clone();
    h.key(Key::S, primary());
    modal(&mut h);
    form(&mut h).name = "Typed then cancelled".into();
    form(&mut h).search = "zzz".into();
    h.frames(1);
    click_last(&mut h, "Cancel");
    h.until("the modal to close", |h| h.app.untitled.is_none());
    assert!(tab(&h, id).is_some_and(|t| t.dirty && t.file.is_none()));
    assert_eq!(requests_in(&root), ["ping.bru".to_owned()]);
    h.key(Key::S, primary());
    modal(&mut h);
    assert_eq!(form(&mut h).name, name);
    assert!(form(&mut h).search.is_empty());
    assert!(form(&mut h).crumbs.is_empty());
    Ok(())
}

/// The ✕ in the modal's title is Cancel too.
#[test]
fn the_title_close_button_cancels() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let id = untitled(&mut h, "https://x.test/");
    h.key(Key::S, primary());
    modal(&mut h);
    click_last(&mut h, &super::smoke_tests::glyph(Icon::X));
    h.until("the modal to close", |h| h.app.untitled.is_none());
    assert!(tab(&h, id).is_some_and(|t| t.dirty && t.file.is_none()));
    assert_eq!(requests_in(&root), ["ping.bru".to_owned()]);
    Ok(())
}

/// No collection open: Esc in the New collection form closes only the
/// form (Bruno stops the key there); Cancel then closes the modal, and
/// nothing is created or written.
#[test]
fn scratch_new_collection_escape_then_cancel_writes_nothing() -> Result<()> {
    let place = LinkedDir::new()?;
    let mut h = Harness::new()?;
    h.app.prefs.app.general.default_location = place.path().to_string_lossy().into_owned();
    let ctx = h.ctx.clone();
    let id = untitled(&mut h, "https://scratch-cancel.test/");
    h.app.save(&ctx)?;
    h.wait_for("Select Collection");
    assert!(h.shows("Select a collection to save to"));
    assert!(h.shows("Collections"));
    assert!(!h.shows("Save"), "no Save while a collection is chosen");
    click_last(&mut h, "New collection");
    h.wait_for("Collection name");
    form(&mut h).new_collection.as_mut().unwrap().name = "Never made".into();
    h.frames(2);
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(2);
    assert!(
        form(&mut h).new_collection.is_none(),
        "only the form closed"
    );
    h.wait_for("No Collections Yet");
    click_last(&mut h, "Cancel");
    h.until("the modal to close", |h| h.app.untitled.is_none());
    assert!(tab(&h, id).is_some_and(|t| t.dirty && t.file.is_none()));
    assert_eq!(fs::read_dir(place.path())?.count(), 0, "nothing created");
    assert!(h.app.c.root.is_none());
    Ok(())
}

/// Bruno filters folders with the search text as typed (only an empty or
/// blank search shows them all): " users" with its space finds "my users"
/// and not "users".
#[test]
fn folder_search_keeps_its_spaces_like_bruno() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    crate::fsops::create_folder(&root, &root, "users", "users")?;
    crate::fsops::create_folder(&root, &root, "my users", "my users")?;
    let ctx = h.ctx.clone();
    h.app.scan(&ctx, root.clone());
    h.until("the rescan", |h| h.app.c.scan.is_none());
    untitled(&mut h, "https://search.test/");
    h.key(Key::S, primary());
    modal(&mut h);
    form(&mut h).search = " users".into();
    h.frames(3);
    let in_modal = |h: &Harness, t: &str| {
        super::smoke_tests::find_in(h, t, |r| {
            !super::smoke_tests::in_sidebar(r) && r.top() > 150.
        })
        .is_some()
    };
    assert!(in_modal(&h, "my users"));
    assert!(!in_modal(&h, "users"));
    Ok(())
}

/// The footer's "New Folder" shows only with folders listed and no search
/// (showNewFolderFooterButton); the empty list has its own.
#[test]
fn new_folder_footer_hides_while_searching() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    crate::fsops::create_folder(&root, &root, "Users", "Users")?;
    let ctx = h.ctx.clone();
    h.app.scan(&ctx, root.clone());
    h.until("the rescan", |h| h.app.c.scan.is_none());
    untitled(&mut h, "https://footer.test/");
    h.key(Key::S, primary());
    modal(&mut h);
    let count = |h: &Harness, t: &str| h.painted.iter().filter(|(p, _)| p == t).count();
    h.frames(2);
    assert_eq!(count(&h, "New Folder"), 1, "the footer's");
    form(&mut h).search = "us".into();
    h.frames(2);
    assert_eq!(count(&h, "New Folder"), 0, "hidden while searching");
    assert!(h.shows("Users"), "case-insensitive match");
    form(&mut h).search = "nothing".into();
    h.frames(2);
    assert!(h.shows("No folders found"));
    assert_eq!(count(&h, "New Folder"), 1, "the empty state's");
    form(&mut h).search = "   ".into();
    h.frames(2);
    assert_eq!(count(&h, "New Folder"), 1, "a blank search shows all");
    assert!(!h.shows("No folders found"));
    Ok(())
}

/// The window's close question with an untitled edit and no modal up
/// asks first; the edit is kept until the user discards it.
#[test]
fn quitting_with_an_untitled_edit_asks_first() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let id = untitled(&mut h, "https://quit-ask.test/");
    let commands = h.request_close();
    assert!(commands.contains(&egui::ViewportCommand::CancelClose));
    h.wait_for("Hold on..");
    click_last(&mut h, "Cancel");
    h.frames(2);
    assert!(tab(&h, id).is_some_and(|t| t.dirty && t.file.is_none()));
    assert_eq!(requests_in(&root), ["ping.bru".to_owned()]);
    Ok(())
}

const SHOP_SPEC: &str = "openapi: 3.0.0\ninfo:\n  title: Shop\n  version: 1.0.0\npaths:\n  /items:\n    get:\n      summary: List items\n      responses:\n        '200':\n          description: ok\n          content:\n            application/json:\n              example: {v: 1}\n";

/// A spec mock server in a fresh workspace, made through Create.
fn spec_server(h: &mut Harness, dir: &Path) -> Result<(PathBuf, String)> {
    h.app.mocks.servers.ephemeral = true;
    // The sidebar's API Specs and Mock Servers sections start folded.
    h.app.api_specs.collapsed = false;
    h.app.mocks.collapsed = false;
    let ws = crate::workspaces::canonical(dir).join("ws");
    fs::create_dir_all(&ws)?;
    crate::workspaces::write(&ws, &crate::workspaces::Config::new("Specs"))?;
    h.app.workspace = ws.clone();
    let location = crate::apispec::default_location(&ws, false, "")?;
    let spec = crate::apispec::create(&ws, "shop.yaml", &location, SHOP_SPEC)?;
    let ctx = h.ctx.clone();
    h.app.api_specs.refresh(&ctx, &ws);
    h.until("the list", |h| h.app.api_specs.jobs == 0);
    let row = h.wait_for("Shop");
    h.click_with(row.center(), egui::PointerButton::Secondary);
    h.click("Create Mock Server");
    h.wait_for("Sync mock responses with API spec");
    if let Some(crate::mock::ui::Dialog::Server(form)) = &mut h.app.mocks.dialog {
        form.name = "Shop mock".into();
    }
    h.frames(2);
    click_last(h, "Create");
    h.until("the mock server", |h| {
        h.app.mocks.dialog.is_none() && !h.app.mocks.instances.is_empty()
    });
    Ok((spec, h.app.mocks.instances[0].uid.clone()))
}

/// Sync with Spec's Cancel changes nothing, even after the spec changed.
#[test]
fn sync_with_spec_cancel_changes_nothing() -> Result<()> {
    let dir = LinkedDir::new()?;
    let mut h = Harness::new()?;
    let (spec, uid) = spec_server(&mut h, dir.path())?;
    let before = h.app.mocks.routes_of(&uid).to_vec();
    fs::write(
        &spec,
        SHOP_SPEC.replace("v: 1", "v: 2")
            + "  /new:\n    get:\n      responses:\n        '200': {description: up}\n",
    )?;
    h.click("Sync with Spec");
    h.wait_for("Sync with API Spec");
    assert!(h.shows("Custom mock responses without a matching endpoint will be kept."));
    click_last(&mut h, "Cancel");
    h.until("the dialog to close", |h| h.app.mocks.dialog.is_none());
    h.frames(3);
    let after = h.app.mocks.routes_of(&uid).to_vec();
    assert_eq!(format!("{before:?}"), format!("{after:?}"));
    assert!(!h.app.toasts.texts().iter().any(|t| t.contains("Synced")));
    Ok(())
}

/// Sync with a spec that no longer parses shows the error, keeps the
/// dialog for another try and leaves the responses as they were.
#[test]
fn sync_with_a_broken_spec_keeps_the_responses() -> Result<()> {
    let dir = LinkedDir::new()?;
    let mut h = Harness::new()?;
    let (spec, uid) = spec_server(&mut h, dir.path())?;
    let before = h.app.mocks.routes_of(&uid).to_vec();
    fs::write(&spec, "openapi: 3.0.0\ninfo: {title: Shop}\npaths: {}\n")?;
    h.click("Sync with Spec");
    h.wait_for("Sync with API Spec");
    click_last(&mut h, "Sync");
    h.until("the error", |h| {
        h.app
            .toasts
            .texts()
            .iter()
            .any(|t| t.contains("API spec does not define any paths."))
    });
    h.frames(3);
    let after = h.app.mocks.routes_of(&uid).to_vec();
    assert_eq!(format!("{before:?}"), format!("{after:?}"));
    Ok(())
}

/// PostmanPackageReport's switch for a collection that is not open any
/// more: Bruno's error toast, and no setting is written for it.
#[test]
fn developer_mode_switch_for_a_closed_collection_shows_bruno_error() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let gone = dir.path().join("closed-collection");
    fs::create_dir_all(&gone)?;
    let report = serde_json::json!({"needsInstall": ["left-pad"]});
    let mut dialog = super::install_packages::PackageDialog::for_import(&report, &gone).unwrap();
    dialog.result = Some(crate::npminstall::Outcome {
        success: true,
        installed: vec!["left-pad".into()],
        ..Default::default()
    });
    h.app.package_report = Some(dialog);
    h.wait_for("External modules require Developer Mode");
    click_last(&mut h, "Switch to Developer Mode");
    h.until("the error", |h| {
        h.app
            .toasts
            .contains("Could not locate the imported collection to switch modes.")
    });
    assert!(!h.app.prefs.selections.contains_key(&gone));
    assert!(
        !h.app.c.selection.modules,
        "the open collection is untouched"
    );
    Ok(())
}

/// A failed install offers no Developer Mode switch (Bruno shows it only
/// when the install succeeded).
#[test]
fn a_failed_install_offers_no_developer_mode_switch() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let root = h.app.c.root.clone().unwrap();
    let report = serde_json::json!({"needsInstall": ["left-pad"]});
    let mut dialog = super::install_packages::PackageDialog::for_import(&report, &root).unwrap();
    dialog.result = Some(crate::npminstall::Outcome {
        success: false,
        ..Default::default()
    });
    h.app.package_report = Some(dialog);
    h.frames(4);
    assert!(!h.shows("Switch to Developer Mode"));
    assert!(!h.shows("External modules require Developer Mode"));
    Ok(())
}

/// The preview's links: a `javascript:` link is plain text with no card;
/// a mailto link has the card but its address does not open (isHttpUrl);
/// an http link's address opens in a new tab.
#[test]
fn link_cards_open_only_http_addresses() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let open_urls = |out: &egui::FullOutput| -> Vec<String> {
        out.platform_output
            .commands
            .iter()
            .filter_map(|c| match c {
                egui::OutputCommand::OpenUrl(o) => Some(o.url.clone()),
                _ => None,
            })
            .collect()
    };
    let run = |text: &str, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| crate::markdown::view(ui, text));
        })
    };
    let click = |text: &str, at: Pos2| -> Vec<String> {
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        run(text, vec![egui::Event::PointerMoved(at)]);
        let mut urls = open_urls(&run(text, vec![press(true)]));
        urls.extend(open_urls(&run(text, vec![press(false)])));
        urls
    };
    let card_of = |text: &str, label: &str, url: &str| -> Option<Rect> {
        run(text, vec![]);
        let painted = super::b16_qa_tests::texts(&run(text, vec![]));
        // A galley's rect starts at the row's left: aim at its end.
        let link = painted.iter().find(|(t, _)| t == label)?.1;
        let at = pos2(link.right() - 4., link.center().y);
        run(text, vec![egui::Event::PointerMoved(at)]);
        let painted = super::b16_qa_tests::texts(&run(text, vec![]));
        painted.iter().find(|(t, _)| t == url).map(|(_, r)| *r)
    };
    // javascript: no card, no open.
    let js = "Run [evil](javascript:alert(1)) now.\n";
    assert!(card_of(js, "evil", "javascript:alert(1)").is_none());
    let painted = super::b16_qa_tests::texts(&run(js, vec![]));
    let evil = painted.iter().find(|(t, _)| t == "evil").map(|(_, r)| *r);
    if let Some(evil) = evil {
        let at = pos2(evil.right() - 4., evil.center().y);
        assert!(click(js, at).is_empty(), "javascript: never opens");
    }
    // mailto: the card shows, its address does not open.
    let mail = "Write [us](mailto:team@example.com) today.\n";
    let card = card_of(mail, "us", "mailto:team@example.com").expect("the mailto card");
    let at = pos2(card.right() - 4., card.center().y);
    assert!(click(mail, at).is_empty(), "mailto from the card");
    // http: the card's address opens.
    let web = "See [site](https://example.com/x) here.\n";
    let card = card_of(web, "site", "https://example.com/x").expect("the http card");
    let at = pos2(card.right() - 4., card.center().y);
    assert_eq!(click(web, at), ["https://example.com/x"]);
}

/// Remove Collection for two collections, the untitled request in the one
/// that is not active: its row's Save asks with that collection's folders
/// and writes there, not into the active one.
#[test]
fn remove_two_collections_saves_into_the_inactive_ones_folder() -> Result<()> {
    let dir = LinkedDir::new()?;
    let (mut h, _, _) = opened(dir.path(), "/ping")?;
    let first = h.app.c.root.clone().unwrap();
    let id = untitled(&mut h, "https://inactive.test/");
    let other = dir.path().join("other");
    fs::create_dir_all(&other)?;
    fs::write(
        other.join("bruno.json"),
        r#"{"version":"1","name":"other","type":"collection"}"#,
    )?;
    let other = bruno_files::paths::canonical(&other)?;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, other.clone());
    h.until("the second collection", |h| {
        h.app.c.root.as_ref() == Some(&other) && h.app.c.scan.is_none()
    });
    h.app.request_remove(vec![first.clone(), other.clone()]);
    h.wait_for("Transient Request (1)");
    click_last(&mut h, "Save");
    modal(&mut h);
    assert_eq!(form(&mut h).target.as_ref(), Some(&first));
    save_as(&mut h, "From the first");
    h.until("the save", |h| h.app.untitled.is_none());
    h.frames(3);
    assert!(
        first.join("From the first.bru").is_file(),
        "{:?}",
        requests_in(&first)
    );
    assert!(requests_in(&other).is_empty(), "{:?}", requests_in(&other));
    assert!(h.app.removal.is_some(), "the Remove dialog stays");
    let i = h.app.collection_index(&first).unwrap();
    h.app.activate(i);
    h.frames(2);
    assert!(tab(&h, id).is_some_and(|t| !t.dirty && t.file.is_some()));
    Ok(())
}
