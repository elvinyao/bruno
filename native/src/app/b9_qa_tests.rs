//! QA B9: what Preferences change across the app: zoom bounds, the code
//! font, every theme on a full frame, the system appearance, and rebound
//! shortcuts reaching their actions (Bruno's providers/Hotkeys).
use super::*;
use crate::palettes::THEMES;
use crate::prefs::{self, keymap, Tab as PrefsTab};

fn app(ctx: &egui::Context) -> Result<App> {
    crate::theme::install(ctx);
    let mut app = App::new(ctx)?;
    app.prefs.app = prefs::AppPrefs::default();
    app.applied = Default::default();
    app.apply_preferences(ctx);
    Ok(app)
}

fn primary() -> Modifiers {
    if cfg!(target_os = "macos") {
        Modifiers::MAC_CMD | Modifiers::COMMAND
    } else {
        Modifiers::CTRL | Modifiers::COMMAND
    }
}

fn press(app: &mut App, ctx: &egui::Context, key: Key, modifiers: Modifiers) {
    let input = RawInput {
        events: vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| app.shortcuts(ctx));
}

fn bind(app: &mut App, ctx: &egui::Context, action: &str, keys: &str) {
    let mut binding = keymap::UserBinding::default();
    binding.set(keymap::Os::current(), keys.into());
    app.prefs.app.key_bindings.insert(action.into(), binding);
    app.apply_preferences(ctx);
}

fn frame(app: &mut App, ctx: &egui::Context) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240., 810.))),
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            app.strip(ui);
            app.content(ui);
            app.footer(ui);
        });
    });
}

#[test]
fn zoom_shortcuts_stay_between_50_and_150_percent() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.prefs.app.display.zoom_percentage = 140;
    for _ in 0..3 {
        press(&mut app, &ctx, Key::Equals, primary());
    }
    assert_eq!(app.prefs.app.display.zoom_percentage, 150);
    // Cmd/Ctrl + Shift + = is "+" on most layouts: Mousetrap's "=" too.
    press(&mut app, &ctx, Key::Plus, primary());
    assert_eq!(app.prefs.app.display.zoom_percentage, 150);
    for _ in 0..12 {
        press(&mut app, &ctx, Key::Minus, primary());
    }
    assert_eq!(app.prefs.app.display.zoom_percentage, 50);
    app.apply_preferences(&ctx);
    let _ = ctx.run(RawInput::default(), |_| {});
    assert_eq!(ctx.zoom_factor(), 0.5);
    press(&mut app, &ctx, Key::Num0, primary());
    assert_eq!(app.prefs.app.display.zoom_percentage, 100);
    // A stored value out of Bruno's range is applied within it, and the
    // next step starts from there (incrementZoomAndPersist clamps).
    app.prefs.app.display.zoom_percentage = u32::MAX;
    app.apply_preferences(&ctx);
    let _ = ctx.run(RawInput::default(), |_| {});
    assert_eq!(ctx.zoom_factor(), 1.5);
    press(&mut app, &ctx, Key::Minus, primary());
    assert_eq!(app.prefs.app.display.zoom_percentage, 140);
    // Keybindings off: no zoom.
    app.prefs.app.keybindings_enabled = false;
    app.apply_preferences(&ctx);
    press(&mut app, &ctx, Key::Minus, primary());
    assert_eq!(app.prefs.app.display.zoom_percentage, 140);
    Ok(())
}

#[test]
fn the_code_font_size_and_family_apply_without_panicking() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    for (family, size, expected) in [
        ("思源等宽 Nowhere 😀", 1e9_f32, 32.),
        ("default", -5., 1.),
        ("", f32::NAN, prefs::DEFAULT_CODE_FONT_SIZE),
        ("No Such Mono", 21., 21.),
    ] {
        app.prefs.app.font = prefs::Font {
            code_font: family.into(),
            code_font_size: size,
        };
        app.apply_preferences(&ctx);
        assert_eq!(
            ctx.style().text_styles[&TextStyle::Monospace].size,
            expected,
            "{family}"
        );
        frame(&mut app, &ctx);
    }
    Ok(())
}

#[test]
fn every_theme_paints_the_whole_window_and_every_preferences_tab() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    for theme in &THEMES {
        let t = &mut app.prefs.app.theme;
        match theme.mode {
            crate::palettes::Mode::Light => {
                t.mode = prefs::ThemeMode::Light;
                t.light = theme.id.into();
            }
            crate::palettes::Mode::Dark => {
                t.mode = prefs::ThemeMode::Dark;
                t.dark = theme.id.into();
            }
        }
        app.apply_preferences(&ctx);
        assert_eq!(crate::theme::palette(), theme.palette, "{}", theme.id);
        app.close_preferences();
        app.c.page = Page::Requests;
        frame(&mut app, &ctx);
        for tab in [
            PrefsTab::General,
            PrefsTab::Themes,
            PrefsTab::Display,
            PrefsTab::Keybindings,
            PrefsTab::Support,
            PrefsTab::Beta,
        ] {
            app.open_preferences(tab);
            frame(&mut app, &ctx);
        }
        assert_eq!(ctx.style().visuals.panel_fill, theme.palette.bg);
    }
    Ok(())
}

#[test]
fn system_mode_follows_the_window_appearance() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.prefs.app.theme = prefs::ThemePrefs {
        mode: prefs::ThemeMode::System,
        light: "vscode-light".into(),
        dark: "nord".into(),
    };
    for (system, id) in [
        (egui::Theme::Dark, "nord"),
        (egui::Theme::Light, "vscode-light"),
        (egui::Theme::Dark, "nord"),
    ] {
        let _ = ctx.run(
            RawInput {
                system_theme: Some(system),
                ..Default::default()
            },
            |_| {},
        );
        app.apply_preferences(&ctx);
        let want = THEMES.iter().find(|t| t.id == id).unwrap();
        assert_eq!(crate::theme::palette(), want.palette, "{system:?}");
    }
    Ok(())
}

#[test]
fn rebound_shortcuts_reach_new_request_close_tab_and_save() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    app.c.page = Page::Requests;
    let alt_shift = Modifiers::ALT | Modifiers::SHIFT;
    // New Request moved: the new combination opens a tab, the old one no
    // longer does (getMergedKeyBindings replaces the default).
    bind(&mut app, &ctx, "newRequest", "alt+bind+shift+bind+n");
    let before = app.c.tabs.len();
    press(&mut app, &ctx, Key::N, alt_shift);
    assert_eq!(app.c.tabs.len(), before + 1);
    press(&mut app, &ctx, Key::N, primary());
    assert_eq!(app.c.tabs.len(), before + 1);
    // Close Tab moved.
    bind(&mut app, &ctx, "closeTab", "alt+bind+shift+bind+x");
    app.c.page = Page::Requests;
    press(&mut app, &ctx, Key::W, primary());
    assert_eq!(app.c.tabs.len(), before + 1, "the default no longer closes");
    press(&mut app, &ctx, Key::X, alt_shift);
    assert_eq!(app.c.tabs.len(), before);
    // Save moved: a dirty request with a file is written.
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("a.bru");
    std::fs::write(
        &path,
        "meta {\n  name: a\n  seq: 1\n}\n\nget {\n  url: https://example.com\n}\n",
    )?;
    let doc = Document::open(&path)?;
    app.open_document_as(path.clone(), doc, false);
    app.c.page = Page::Requests;
    app.c.tabs[app.c.active].request.url = "https://example.com/rebound".into();
    app.c.tabs[app.c.active].dirty = true;
    bind(&mut app, &ctx, "save", "alt+bind+shift+bind+y");
    press(&mut app, &ctx, Key::S, primary());
    assert!(
        app.c.tabs[app.c.active].dirty,
        "the default no longer saves"
    );
    press(&mut app, &ctx, Key::Y, alt_shift);
    // The write runs on a worker; wait for its reply.
    let deadline =
        std::time::Instant::now() + crate::test_time::scaled(std::time::Duration::from_secs(10));
    while !app.files_idle() || app.c.tabs[app.c.active].dirty {
        anyhow::ensure!(std::time::Instant::now() < deadline, "the save did not end");
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.receive(&ctx);
    }
    assert!(std::fs::read_to_string(&path)?.contains("https://example.com/rebound"));
    // Reset to default: the original combination works again.
    app.prefs.app.key_bindings.clear();
    app.apply_preferences(&ctx);
    let before = app.c.tabs.len();
    press(&mut app, &ctx, Key::N, primary());
    assert_eq!(app.c.tabs.len(), before + 1);
    // Switched off: nothing fires.
    app.prefs.app.keybindings_enabled = false;
    app.apply_preferences(&ctx);
    press(&mut app, &ctx, Key::N, primary());
    assert_eq!(app.c.tabs.len(), before + 1);
    Ok(())
}

#[test]
fn shortcut_hints_follow_the_users_bindings() -> Result<()> {
    let ctx = egui::Context::default();
    let mut app = app(&ctx)?;
    let default = keymap::shortcut_text("sendRequest");
    assert!(default.contains(if cfg!(target_os = "macos") {
        "↩"
    } else {
        "Enter"
    }));
    bind(&mut app, &ctx, "sendRequest", "alt+bind+shift+bind+r");
    let text = keymap::shortcut_text("sendRequest");
    assert!(text.ends_with('R') && text != default, "{text}");
    Ok(())
}
