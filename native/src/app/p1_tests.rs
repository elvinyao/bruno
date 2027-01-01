//! P0/P1 (partial pass): sidebar search tree and match count, folder
//! clicks, the sections accordion, Save all, Delete's background move,
//! Remove's new WebSocket save, the tab strip (single close question,
//! overflow chevrons, reveal), the layout toggle and divider reset,
//! Cmd/Ctrl+N and Cmd/Ctrl+S on a new request, and the quit question.
use super::smoke_tests::{find_in, glyph, in_sidebar, primary, Harness, LinkedDir};
use super::*;
use std::fs;

fn request(name: &str, seq: usize) -> String {
    format!(
        "meta {{\n  name: {name}\n  type: http\n  seq: {seq}\n}}\n\nget {{\n  url: http://example.test/{name}\n  body: none\n  auth: none\n}}\n"
    )
}

/// A BRU collection `api` with `top` and a folder `users` holding `list`
/// and `detail`.
fn tree(dir: &Path) -> Result<PathBuf> {
    let root = dir.join("api");
    fs::create_dir_all(root.join("users"))?;
    fs::write(
        root.join("bruno.json"),
        r#"{"version":"1","name":"api","type":"collection"}"#,
    )?;
    fs::write(root.join("top.bru"), request("top", 1))?;
    fs::write(
        root.join("users").join("folder.bru"),
        "meta {\n  name: users\n  seq: 2\n}\n",
    )?;
    fs::write(root.join("users").join("list.bru"), request("list", 1))?;
    fs::write(root.join("users").join("detail.bru"), request("detail", 2))?;
    Ok(bruno_files::paths::canonical(&root)?)
}

fn opened(root: &Path, shown: &str) -> Result<Harness> {
    let mut h = Harness::new()?;
    let ctx = h.ctx.clone();
    h.app.request_open(&ctx, root.to_owned());
    h.until("the collection to load", |h| {
        h.app.c.scan.is_none() && h.app.c.root.is_some()
    });
    h.wait_for(shown);
    Ok(h)
}

/// A sidebar row's name: the last painted (the search box comes first).
fn row(h: &Harness, name: &str) -> Option<Rect> {
    h.painted
        .iter()
        .rev()
        .find(|(t, r)| t == name && in_sidebar(*r) && r.top() > 100.)
        .map(|(_, r)| *r)
}

fn open_row(h: &mut Harness, name: &str, path: &Path) {
    let at = row(h, name).unwrap();
    h.click_at(at.center());
    h.until("the tab", |h| {
        h.app.c.page == Page::Requests && h.app.c.tabs[h.app.c.active].path() == Some(path)
    });
    h.frames(3);
}

// ---- search -------------------------------------------------------------

/// SH-060 / SH-058: the search keeps the tree (a match shows under its
/// folder, indented), a folder's own name shows it alone, and the count
/// is Bruno's: requests by name or URL and folders by name.
#[test]
fn search_keeps_levels_and_counts_like_the_search_index() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root, "top")?;
    h.app.shell.set_filter("list");
    h.frames(3);
    assert!(h.shows("1 match"), "{:?}", h.painted_texts());
    let folder = row(&h, "users").expect("the folder of the match");
    let list = row(&h, "list").expect("the match");
    assert!(list.left() > folder.left() + 8., "{folder:?} {list:?}");
    assert!(row(&h, "top").is_none() && row(&h, "detail").is_none());
    // A folder's name: the folder alone, counted once.
    h.app.shell.set_filter("USERS");
    h.frames(3);
    assert!(h.shows("1 match"), "{:?}", h.painted_texts());
    assert!(row(&h, "users").is_some());
    assert!(row(&h, "list").is_none() && row(&h, "detail").is_none());
    // The URL counts; the method and the file name do not.
    h.app.shell.set_filter("example.test/detail");
    h.frames(3);
    assert!(h.shows("1 match"), "{:?}", h.painted_texts());
    assert!(row(&h, "detail").is_some());
    h.app.shell.set_filter("GET");
    h.frames(3);
    assert!(h.shows("0 matches"), "{:?}", h.painted_texts());
    h.app.shell.set_filter("top.bru");
    h.frames(3);
    assert!(h.shows("0 matches"), "{:?}", h.painted_texts());
    Ok(())
}

/// SH-056: Escape in the search box keeps it (only × clears the text).
#[test]
fn escape_keeps_the_search_box() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root, "top")?;
    h.app.shell.search();
    h.frames(2);
    h.type_text("li");
    h.frames(2);
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(2);
    assert!(h.app.shell.is_searching());
    assert!(h.shows("1 match"), "{:?}", h.painted_texts());
    Ok(())
}

// ---- folder rows --------------------------------------------------------

/// SH-089 / SH-091: a click on a folder's name opens Folder Settings and
/// expands it (never collapses); its chevron folds and unfolds it only.
#[test]
fn folder_click_opens_its_settings_and_the_chevron_folds() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let users = root.join("users");
    let mut h = opened(&root, "users")?;
    // Folders start folded; the chevron (left of the folder icon) opens
    // and folds without opening anything.
    assert!(h.app.c.sidebar.is_closed(&users));
    let folder = row(&h, "users").unwrap();
    let chevron = pos2(folder.left() - 25., folder.center().y);
    h.click_at(chevron);
    h.frames(2);
    assert!(!h.app.c.sidebar.is_closed(&users));
    h.wait_for("list");
    h.click_at(chevron);
    h.frames(2);
    assert!(h.app.c.sidebar.is_closed(&users));
    assert!(h.app.c.page != Page::Folder, "the chevron only folds");
    assert!(row(&h, "list").is_none());
    // The name: Folder Settings, and the folder opens again.
    let folder = row(&h, "users").unwrap();
    h.click_at(folder.center());
    h.until("the folder settings", |h| h.app.c.page == Page::Folder);
    assert_eq!(
        h.app.c.folder.as_ref().map(|f| f.dir.clone()),
        Some(users.clone())
    );
    assert!(!h.app.c.sidebar.is_closed(&users));
    h.wait_for("list");
    // A second click on the name keeps it open.
    let folder = row(&h, "users").unwrap();
    h.click_at(folder.center());
    h.frames(2);
    assert!(!h.app.c.sidebar.is_closed(&users));
    assert!(h.app.c.page == Page::Folder);
    Ok(())
}

// ---- sections -----------------------------------------------------------

#[test]
fn sections_share_the_height_among_the_open_ones() {
    use crate::sidebar::{section_heights, SECTION_HEADERS};
    let [c, s, m] = SECTION_HEADERS;
    // Only Collections open (Bruno's default): it takes the rest.
    assert_eq!(
        section_heights(600., [true, false, false]),
        [600. - s - m, s, m]
    );
    // Two open: an equal share each.
    let share = (600. - s) / 2.;
    assert_eq!(
        section_heights(600., [true, false, true]),
        [share, s, share]
    );
    // None open: the headers stack at the top.
    assert_eq!(section_heights(600., [false, false, false]), [c, s, m]);
}

/// SH-044: Collections folds from its header; API Specs and Mock Servers
/// start folded and open from their headers.
#[test]
fn collections_section_folds_and_the_others_start_folded() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root, "top")?;
    assert!(h.app.api_specs.collapsed && h.app.mocks.collapsed);
    assert!(!h.shows("No mock servers yet."));
    let header = find_in(&h, "Collections", in_sidebar).unwrap();
    h.click_at(header.center());
    h.frames(2);
    assert!(h.app.shell.section_collapsed);
    assert!(row(&h, "top").is_none(), "{:?}", h.painted_texts());
    // The search button opens it again.
    h.app.shell.search();
    h.frames(3);
    assert!(!h.app.shell.section_collapsed);
    h.wait_for("top");
    // Mock Servers opens from its header.
    let mocks = h.wait_for("Mock Servers");
    h.click_at(mocks.center());
    h.wait_for("No mock servers yet.");
    assert!(!h.app.mocks.collapsed);
    Ok(())
}

// ---- Save all -------------------------------------------------------------

/// SH-053 / SH-206: Save All in Workspace writes request tabs and a
/// WebSocket request with a file, says so, and leaves nothing unsaved.
#[test]
fn save_all_writes_every_kind_of_draft() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let chat = root.join("chat.bru");
    crate::ws::create_request_file(&chat, "chat", "ws://127.0.0.1:9/a")?;
    let mut h = opened(&root, "top")?;
    let top = root.join("top.bru");
    open_row(&mut h, "top", &top);
    let active = h.app.c.active;
    h.app.c.tabs[active].request.url = "http://example.test/edited".into();
    h.app.c.tabs[active].dirty = true;
    let ctx = h.ctx.clone();
    h.app.open(&ctx, &chat);
    h.until("the page", |h| {
        h.app.c.ws.doc.path.as_deref() == Some(chat.as_path())
    });
    h.app.c.ws.doc.edit_url("ws://127.0.0.1:9/edited");
    h.frames(2);
    assert!(h.app.shell.has_drafts);
    let alt_shift = Modifiers {
        alt: true,
        shift: true,
        ..Default::default()
    };
    h.key(Key::S, alt_shift);
    h.until("the saves", |h| {
        h.app.c.scan.is_none() && !h.app.has_collection_drafts()
    });
    assert!(fs::read_to_string(&top)?.contains("example.test/edited"));
    assert!(fs::read_to_string(&chat)?.contains("ws://127.0.0.1:9/edited"));
    assert!(h.app.toasts.texts().contains(&"Changes saved successfully"));
    h.frames(2);
    assert!(!h.app.shell.has_drafts);
    Ok(())
}

// ---- Delete, Remove -----------------------------------------------------

/// SH-138: Delete Collection moves the folder to the trash off the UI
/// thread and closes once that is done.
#[test]
fn delete_collection_runs_in_the_background() -> Result<()> {
    if cfg!(windows) {
        return Ok(()); // No trash there (D22): the entry is disabled.
    }
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root, "top")?;
    // A trash of the test's own, on the collection's disk.
    let trash = dir.path().join("Trash");
    fs::create_dir_all(&trash)?;
    crate::wsops::TEST_TRASH.with(|t| *t.borrow_mut() = Some(trash.clone()));
    h.app.workspace_ui.dialog = Some(super::workspace_ui::WsDialog::DeleteCollection {
        root: root.clone(),
        name: "api".into(),
        typed: "delete".into(),
    });
    h.frames(2);
    h.click("Delete");
    h.until("the delete", |h| {
        h.app.workspace_ui.dialog.is_none() && h.app.workspace_ui.deleting.is_none()
    });
    let toasts = h.app.toasts.texts().join("\n");
    crate::wsops::TEST_TRASH.with(|t| *t.borrow_mut() = None);
    assert!(toasts.contains("Deleted \"api\" collection"), "{toasts}");
    assert!(!root.exists());
    assert!(h.app.collection_index(&root).is_none());
    assert!(fs::read_dir(trash.join("files"))?.count() == 1);
    Ok(())
}

/// SH-087 / SH-137: Remove lists a new WebSocket request among the
/// transient ones, and its Save writes it from its page.
#[test]
fn remove_saves_a_new_websocket_request() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root, "top")?;
    let target = root.join("socket.bru");
    let answer = target.clone();
    crate::picker::fake_save_files(&h.ctx, move || Some(answer.clone()));
    let mut doc = crate::ws::Document::default();
    doc.edit_url("ws://127.0.0.1:9/new");
    h.app.c.ws.doc = doc;
    h.app.request_remove(vec![root.clone()]);
    h.wait_for("Transient Request (1)");
    let saves: Vec<Rect> = h
        .painted
        .iter()
        .filter(|(t, _)| t == "Save")
        .map(|(_, r)| *r)
        .collect();
    h.click_at(saves.last().unwrap().center());
    h.until("the new request's file", |h| {
        target.is_file() && !h.app.c.ws.is_dirty()
    });
    assert!(fs::read_to_string(&target)?.contains("ws://127.0.0.1:9/new"));
    // Nothing is left unsaved: Save and Remove can go ahead.
    assert!(h.app.drafts().unsaveable.is_empty());
    Ok(())
}

// ---- tabs -------------------------------------------------------------

/// RQ-005: one tab's own close asks with Bruno's ConfirmRequestClose.
#[test]
fn closing_one_tab_asks_about_that_request() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root, "top")?;
    open_row(&mut h, "top", &top);
    let active = h.app.c.active;
    h.app.c.tabs[active].dirty = true;
    h.frames(2);
    h.key(Key::W, primary());
    h.wait_for("You have unsaved changes in request ");
    assert!(h.shows("Unsaved changes") && h.shows("Hold on.."));
    assert!(!h.shows("Do you want to save the changes"));
    h.click("Cancel");
    h.frames(2);
    assert!(h.app.c.tabs.iter().any(|t| t.path() == Some(top.as_path())));
    h.key(Key::W, primary());
    h.click("Don't Save");
    h.frames(2);
    assert!(!h.app.c.tabs.iter().any(|t| t.path() == Some(top.as_path())));
    assert_eq!(fs::read_to_string(&top)?, request("top", 1));
    Ok(())
}

/// RQ-009 / RQ-006: overflowing tabs get the scroll chevrons; a click on
/// the active tab reveals its request in the sidebar.
#[test]
fn tab_strip_overflow_and_reveal() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    for i in 0..14 {
        fs::write(
            root.join(format!("r{i:02}.bru")),
            request(&format!("req {i:02}"), 10 + i),
        )?;
    }
    let mut h = opened(&root, "top")?;
    let ctx = h.ctx.clone();
    for i in 0..14 {
        let path = root.join(format!("r{i:02}.bru"));
        h.app.pin_tab(&ctx, &path);
        h.until("the tab", |h| {
            h.app.files_idle()
                && h.app
                    .c
                    .tabs
                    .iter()
                    .any(|t| t.path() == Some(path.as_path()))
        });
    }
    // The first tab active: the strip is near its left end, with room
    // to slide right.
    h.app.c.active = 0;
    h.frames(20);
    assert!(h.app.strip.overflow);
    let before = h.app.strip.offset;
    let chevron = |h: &Harness, icon| {
        h.painted
            .iter()
            .rev()
            .find(|(t, r)| *t == glyph(icon) && !in_sidebar(*r) && r.top() < 120.)
            .map(|(_, r)| *r)
    };
    // Bruno's rightSlide / leftSlide: scrollBy 120 px.
    let right = chevron(&h, Icon::ChevronRight).expect("the right chevron");
    h.click_at(right.center());
    h.frames(20);
    let moved = h.app.strip.offset - before;
    assert!((moved - 120.).abs() < 2., "the right chevron moved {moved}");
    let left = chevron(&h, Icon::ChevronLeft).expect("the left chevron");
    h.click_at(left.center());
    h.frames(20);
    let back = h.app.strip.offset - before;
    assert!(back.abs() < 2., "the left chevron left {back}");
    // Reveal: the folder above the request opens.
    let list = root.join("users").join("list.bru");
    h.app.pin_tab(&ctx, &list);
    h.until("the list tab", |h| {
        h.app.files_idle() && h.app.c.tabs[h.app.c.active].path() == Some(list.as_path())
    });
    h.frames(3);
    h.app.c.sidebar.collapse_all();
    h.frames(2);
    assert!(h.app.c.sidebar.is_closed(&root.join("users")));
    // The new active tab scrolled into view (the strip slides there).
    let tab = |h: &Harness| find_in(h, "list", |r| !in_sidebar(r) && r.top() < 120.);
    h.until("the active tab in view", |h| {
        tab(h).is_some_and(|r| r.right() <= 1300.)
    });
    h.frames(10);
    let chip = tab(&h).expect("its tab");
    assert!(chip.right() <= 1300., "{chip:?}");
    h.click_at(chip.center());

    h.frames(3);
    assert!(!h.app.c.sidebar.is_closed(&root.join("users")));
    Ok(())
}

// ---- layout -------------------------------------------------------------

/// SH-027 / RQ-037: one toggle flips the orientation and the preference
/// keeps it.
#[test]
fn one_layout_toggle_flips_and_is_kept() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root, "top")?;
    let was = h.app.stacked;
    let icon = if was {
        Icon::LayoutColumns
    } else {
        Icon::LayoutRows
    };
    let at = find_in(&h, &glyph(icon), |r| r.top() < 36.).expect("the toggle");
    h.click_at(at.center());
    h.frames(3);
    assert_eq!(h.app.stacked, !was);
    assert_eq!(h.app.prefs.app.layout.stacked(), !was);
    // The other icon now, and only one of the two.
    let other = if was {
        Icon::LayoutRows
    } else {
        Icon::LayoutColumns
    };
    assert!(find_in(&h, &glyph(other), |r| r.top() < 36.).is_some());
    assert!(find_in(&h, &glyph(icon), |r| r.top() < 36.).is_none());
    Ok(())
}

/// RQ-036: a double click on the request/response divider puts the panes
/// back to their default sizes.
#[test]
fn double_click_on_the_divider_resets_it() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root, "top")?;
    open_row(&mut h, "top", &top);
    h.app.stacked = false;
    h.frames(3);
    let id = egui::Id::new("response-side");
    let default = egui::containers::panel::PanelState::load(&h.ctx, id)
        .expect("the response panel")
        .rect;
    // Dragged narrower.
    let y = default.center().y;
    h.drag(pos2(default.left(), y), pos2(default.left() + 90., y));
    h.frames(2);
    let dragged = egui::containers::panel::PanelState::load(&h.ctx, id)
        .unwrap()
        .rect;
    assert!(
        (dragged.width() - default.width()).abs() > 40.,
        "{default:?} {dragged:?}"
    );
    // Double click on it.
    let at = pos2(dragged.left(), y);
    h.click_at(at);
    h.click_at(at);
    h.frames(3);
    let reset = egui::containers::panel::PanelState::load(&h.ctx, id)
        .unwrap()
        .rect;
    assert!(
        (reset.width() - default.width()).abs() < 2.,
        "{default:?} {reset:?}"
    );
    Ok(())
}

// ---- shortcuts ----------------------------------------------------------

/// SH-221 / RQ-034: Cmd/Ctrl+N opens the New Request dialog in the active
/// request's folder.
#[test]
fn new_request_shortcut_opens_the_dialog_beside_the_active_request() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let list = root.join("users").join("list.bru");
    let mut h = opened(&root, "users")?;
    h.app.c.sidebar.expand(&root.join("users"));
    h.wait_for("list");
    open_row(&mut h, "list", &list);
    // The editor's URL box must not have the keys.
    h.ctx.memory_mut(|m| m.stop_text_input());
    h.frames(1);
    h.key(Key::N, primary());
    h.wait_for("Request Name");
    assert!(matches!(
        &h.app.dialog,
        Some(super::items::Dialog::NewRequest { dir, .. }) if *dir == root.join("users")
    ));
    Ok(())
}

/// RQ-027: Cmd/Ctrl+S on a new request without edits asks where to save
/// it (Bruno's isItemTransientRequest).
#[test]
fn save_shortcut_saves_a_new_request_without_edits() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root, "top")?;
    h.app.new_tab();
    h.frames(2);
    assert!(!h.app.c.tabs[h.app.c.active].dirty);
    h.key(Key::S, primary());
    h.frames(2);
    assert!(h.app.untitled.is_some(), "the Save Request modal");
    Ok(())
}

// ---- quit -------------------------------------------------------------

/// SH-030: the quit question lists what is unsaved, Inspect goes there,
/// and Save writes it and quits.
#[test]
fn quit_lists_the_drafts_and_save_quits() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let top = root.join("top.bru");
    let mut h = opened(&root, "top")?;
    open_row(&mut h, "top", &top);
    let active = h.app.c.active;
    h.app.c.tabs[active].request.url = "http://example.test/quit".into();
    h.app.c.tabs[active].dirty = true;
    h.app.c.page = Page::Overview;
    h.frames(2);
    let commands = h.request_close();
    assert!(commands.contains(&egui::ViewportCommand::CancelClose));
    h.wait_for("Hold on..");
    assert!(h.shows("Request: top"), "{:?}", h.painted_texts());
    assert!(h.shows(" item?"));
    // Inspect goes to the tab and closes the question.
    let inspect = h
        .painted
        .iter()
        .rev()
        .find(|(t, _)| *t == glyph(Icon::ChevronsRight))
        .map(|(_, r)| *r)
        .unwrap();
    h.click_at(inspect.center());
    h.frames(2);
    assert!(h.app.confirm.is_none());
    assert!(h.app.c.page == Page::Requests);
    // Asked again, Save writes it and the window closes.
    h.request_close();
    h.wait_for("Hold on..");
    h.click("Save");
    h.until("the quit", |h| h.app.quitting);
    assert!(fs::read_to_string(&top)?.contains("example.test/quit"));
    Ok(())
}

// ---- small pieces ---------------------------------------------------------

/// Filled rectangles among `shapes`, nested ones included.
fn filled_rects(shapes: &[egui::epaint::ClippedShape]) -> usize {
    fn count(shape: &egui::epaint::Shape) -> usize {
        match shape {
            egui::epaint::Shape::Rect(r) if r.fill != Color32::TRANSPARENT => 1,
            egui::epaint::Shape::Vec(v) => v.iter().map(count).sum(),
            _ => 0,
        }
    }
    shapes.iter().map(|s| count(&s.shape)).sum()
}

/// SH-025: the sidebar toggle is Bruno's IconSidebarToggle: its left
/// panel is filled while the sidebar shows and only outlined when it is
/// collapsed.
#[test]
fn sidebar_toggle_fills_its_panel_only_while_the_sidebar_shows() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut fills = vec![];
    for collapsed in [false, true] {
        let mut out = None;
        for _ in 0..2 {
            out = Some(ctx.run(egui::RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    super::chrome::sidebar_toggle(ui, "Hide sidebar", collapsed);
                });
            }));
        }
        fills.push(filled_rects(&out.unwrap().shapes));
    }
    assert_eq!(fills[0], fills[1] + 1, "{fills:?}");
}

/// SH-042: the collapsed handle's tooltip shows the collapseSidebar
/// shortcut as keycaps, one box (one painted label) per key.
#[test]
fn collapsed_handle_shows_the_shortcut_as_keycaps() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root, "top")?;
    let y = 420.;
    h.drag(pos2(250., y), pos2(100., y));
    assert!(h.app.hide_sidebar);
    h.ctx.style_mut(|s| {
        s.interaction.tooltip_delay = 0.;
        s.interaction.show_tooltips_only_when_still = false;
    });
    for _ in 0..4 {
        h.hover(pos2(1., y));
    }
    assert!(h.shows("Show sidebar"), "{:?}", h.painted_texts());
    let keys = crate::prefs::keymap::shortcut_keys("collapseSidebar");
    assert!(keys.len() >= 2, "{keys:?}");
    for key in &keys {
        assert!(
            h.painted.iter().any(|(t, _)| t == key),
            "{key:?} in {:?}",
            h.painted_texts()
        );
    }
    let joined = keys.join(" + ");
    assert!(!h.shows(&joined), "not as one text");
    Ok(())
}

/// SH-068: a collection row's tooltip is the collection's name.
#[test]
fn collection_row_tooltip_is_its_name() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root, "top")?;
    h.ctx.style_mut(|s| {
        s.interaction.tooltip_delay = 0.;
        s.interaction.show_tooltips_only_when_still = false;
    });
    let count = |h: &Harness| h.painted.iter().filter(|(t, _)| t == "api").count();
    let path = root.display().to_string();
    let paths = |h: &Harness| h.painted.iter().filter(|(t, _)| t.contains(&path)).count();
    let (before, paths_before) = (count(&h), paths(&h));
    let at = find_in(&h, "api", in_sidebar).expect("the collection row");
    for _ in 0..4 {
        h.hover(at.center());
    }
    assert_eq!(count(&h), before + 1, "{:?}", h.painted_texts());
    assert_eq!(paths(&h), paths_before, "not the path");
    Ok(())
}

/// SH-118: the drag preview carries Bruno's icon and the item's name, and
/// a selection shows the "N folders and M requests" summary.
#[test]
fn drag_preview_has_the_icon_and_the_summary() -> Result<()> {
    let dir = LinkedDir::new()?;
    let root = tree(dir.path())?;
    let mut h = opened(&root, "users")?;
    let press = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let near = |h: &Harness, text: &str, pointer: Pos2| {
        h.painted.iter().any(|(t, r)| {
            t == text && r.left() > pointer.x && (r.center().y - pointer.y).abs() < 40.
        })
    };
    // One folder: IconFolder and its name beside the pointer.
    let users = row(&h, "users").unwrap().center();
    let to = users + vec2(120., 40.);
    h.hover(users);
    h.step(vec![press(users, true)]);
    for i in 1..=8 {
        let t = i as f32 / 8.;
        h.step(vec![egui::Event::PointerMoved(users + (to - users) * t)]);
    }
    assert!(near(&h, "users", to), "{:?}", h.painted_texts());
    assert!(
        near(&h, &glyph(Icon::Folder), to),
        "{:?}",
        h.painted_texts()
    );
    // Let go away from the sidebar: nothing moves.
    let away = pos2(900., 500.);
    h.step(vec![egui::Event::PointerMoved(away)]);
    h.step(vec![press(away, false)]);
    h.frames(3);
    // A folder and a request: the summary, with no icon.
    let top = row(&h, "top").unwrap().center();
    let users = row(&h, "users").unwrap().center();
    h.click_held(top, primary());
    h.click_held(users, primary());
    let to = top + vec2(120., 60.);
    h.hover(top);
    h.step(vec![press(top, true)]);
    for i in 1..=8 {
        let t = i as f32 / 8.;
        h.step(vec![egui::Event::PointerMoved(top + (to - top) * t)]);
    }
    assert!(
        near(&h, "1 folder and 1 request", to),
        "{:?}",
        h.painted_texts()
    );
    assert!(!near(&h, &glyph(Icon::File), to));
    assert!(!near(&h, &glyph(Icon::Folder), to));
    h.step(vec![egui::Event::PointerMoved(away)]);
    h.step(vec![press(away, false)]);
    h.frames(3);
    assert_eq!(h.app.side_state.jobs, 0, "nothing was dropped");
    assert!(root.join("top.bru").is_file() && root.join("users").is_dir());
    Ok(())
}
