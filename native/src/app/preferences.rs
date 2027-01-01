//! The Preferences tab and what its settings change across the app: the
//! theme, the code font, the interface zoom, the response pane's layout,
//! the large-response limit, the keybindings and auto save.
use super::*;
use crate::prefs::{self, keymap, Tab as PrefsTab};
use std::time::{Duration, Instant};

/// What was last applied, so settings take effect once when they change.
#[derive(Default)]
pub(super) struct Applied {
    theme: Option<(&'static str, u32)>,
    zoom: Option<u32>,
    font: Option<String>,
    /// The code font being looked up off the UI thread.
    font_job: Option<(String, std::sync::mpsc::Receiver<Option<Vec<u8>>>)>,
    keymap: Option<(bool, keymap::UserBindings)>,
    stacked: Option<bool>,
}

impl App {
    pub(super) fn open_preferences(&mut self, tab: PrefsTab) {
        self.preferences.open(tab);
        self.prefs_tab = true;
        self.c.page = Page::Preferences;
    }

    /// Opens the tab a link elsewhere asked for (see `prefs::request_open`).
    pub(super) fn open_requested_preferences(&mut self, ctx: &egui::Context) {
        if let Some(tab) = prefs::take_open_request(ctx) {
            self.open_preferences(tab);
        }
    }

    pub(super) fn close_preferences(&mut self) {
        self.prefs_tab = false;
        if self.c.page == Page::Preferences {
            self.c.page = if self.c.tabs[self.c.active].empty() && self.c.root.is_some() {
                Page::Overview
            } else {
                Page::Requests
            };
        }
    }

    pub(super) fn preferences_page(&mut self, ui: &mut Ui) {
        for action in self.preferences.show(ui, &mut self.prefs.app) {
            match action {
                prefs::Action::Save => self.save_preferences(),
                prefs::Action::Network => {}
                prefs::Action::RefreshPac => {
                    // Bruno: toast.success / toast.error of refreshPacCache.
                    // Every open collection keeps its own network session.
                    let mut ok = self.c.engine.refresh_pac();
                    for open in &self.collections {
                        if let Some(parked) = &open.parked {
                            ok &= parked.engine.refresh_pac();
                        }
                    }
                    if ok {
                        self.toasts
                            .push(crate::toast::Kind::Success, "PAC cache refreshed");
                    } else {
                        self.toasts
                            .push(crate::toast::Kind::Error, "Failed to refresh PAC cache");
                    }
                }
                prefs::Action::Open(url) => {
                    if let Err(error) = webbrowser::open(url) {
                        self.toasts.push(
                            crate::toast::Kind::Error,
                            format!("Could not open {url}: {error}"),
                        );
                    }
                }
                prefs::Action::Toast(kind, text) => self.toasts.push(kind, text),
            }
        }
    }

    /// Bruno's `saveCollectionSecurityConfig`: the JavaScript Sandbox
    /// choice is kept at once for this collection; when it cannot be
    /// saved the old choice stays, with Bruno's error toast.
    pub(super) fn set_sandbox_mode(&mut self, modules: bool) {
        if !self.save_sandbox_mode(modules) {
            self.toasts
                .push(crate::toast::Kind::Error, "Failed to update sandbox mode");
        }
    }

    /// Keep the sandbox choice; false (the old choice kept) when it could
    /// not be saved.
    pub(super) fn save_sandbox_mode(&mut self, modules: bool) -> bool {
        let Some(root) = self.c.root.clone() else {
            return false;
        };
        if modules == self.c.selection.modules {
            return true;
        }
        let previous = self.prefs.selections.get(&root).cloned();
        let mut selection = self.c.selection.clone();
        selection.modules = modules;
        self.prefs.selections.insert(root.clone(), selection);
        let saved = match self.prefs_file() {
            Some(path) => self.prefs.save_in(path),
            None => Err(anyhow::anyhow!("No configuration folder")),
        };
        match saved {
            Ok(()) => {
                self.c.selection.modules = modules;
                true
            }
            Err(error) => {
                eprintln!("{error:#}");
                match previous {
                    Some(previous) => self.prefs.selections.insert(root, previous),
                    None => self.prefs.selections.remove(&root),
                };
                false
            }
        }
    }

    /// Where the preferences are saved: the configuration folder (a
    /// folder of the test process in tests), or a test's own file.
    pub(super) fn prefs_file(&self) -> Option<PathBuf> {
        #[cfg(test)]
        if let Some(path) = &self.prefs_file_for_test {
            return Some(path.clone());
        }
        crate::workspace::Preferences::path()
    }

    pub(super) fn save_preferences(&mut self) {
        // Tests run against the user's real configuration folder.
        if cfg!(test) {
            return;
        }
        if let Err(error) = self.prefs.save() {
            self.toasts.push(
                crate::toast::Kind::Error,
                format!("Failed to update preferences: {error}"),
            );
        }
    }

    /// Applies the preferences that changed since the last frame.
    pub(super) fn apply_preferences(&mut self, ctx: &egui::Context) {
        let app = &self.prefs.app;
        let system_dark = ctx.system_theme() == Some(egui::Theme::Dark);
        let theme = app.theme.active(system_dark);
        let code_size = app.font.size();
        let key = (theme.id, code_size.to_bits());
        if self.applied.theme != Some(key) {
            crate::theme::apply(ctx, theme, code_size);
            self.applied.theme = Some(key);
        }
        let zoom = app.display.zoom();
        if self.applied.zoom != Some(zoom) {
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
            ctx.set_zoom_factor(zoom as f32 / 100.);
            self.applied.zoom = Some(zoom);
        }
        let family = app.font.family().unwrap_or_default().to_owned();
        // The bundled fonts are installed at start-up.
        if self.applied.font.is_none() && family.is_empty() {
            self.applied.font = Some(family.clone());
        }
        if self.applied.font.as_ref() != Some(&family) {
            self.applied.font_job = None;
            if family.is_empty() {
                crate::theme::set_fonts(ctx, None);
            } else {
                // Finding the file reads the font folders: do it off the
                // UI thread and install the font when it is read.
                let (sender, receiver) = std::sync::mpsc::channel();
                let (name, repaint) = (family.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let _ = sender.send(prefs::load_font(&name));
                    repaint.request_repaint();
                });
                self.applied.font_job = Some((family.clone(), receiver));
            }
            self.applied.font = Some(family);
        }
        if let Some((family, receiver)) = &self.applied.font_job {
            match receiver.try_recv() {
                Ok(data) => {
                    let code = data.map(|data| (format!("code:{family}"), data));
                    crate::theme::set_fonts(ctx, code);
                    self.applied.font_job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.applied.font_job = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        let keymap_changed = self.applied.keymap.as_ref().is_none_or(|(enabled, user)| {
            *enabled != app.keybindings_enabled || *user != app.key_bindings
        });
        if keymap_changed {
            let keys = (app.keybindings_enabled, app.key_bindings.clone());
            keymap::set_active(keymap::Keymap::new(keys.0, &keys.1, keymap::Os::current()));
            self.applied.keymap = Some(keys);
        }
        crate::response::set_max_preview_bytes(app.response.max_preview_bytes());
        // The response pane's orientation is a preference too.
        match self.applied.stacked {
            None => self.stacked = app.layout.stacked(),
            Some(stacked) if stacked != self.stacked => {
                self.prefs.app.layout.set_stacked(self.stacked);
                self.save_preferences();
            }
            _ => {}
        }
        self.applied.stacked = Some(self.stacked);
    }

    /// Bruno's zoom shortcuts, kept in Preferences > Display.
    pub(super) fn zoom(&mut self, step: Option<i32>) {
        let display = &mut self.prefs.app.display;
        display.zoom_percentage = match step {
            Some(step) => prefs::step_zoom(display.zoom(), step),
            None => prefs::DEFAULT_ZOOM,
        };
        self.save_preferences();
    }

    /// Preferences > General > Auto Save: saves request tabs with a file
    /// once they have been left alone for the delay.
    pub(super) fn auto_save(&mut self, ctx: &egui::Context) {
        let settings = &self.prefs.app.auto_save;
        if !settings.enabled || self.file_pending || self.saves > 0 {
            for tab in &mut self.c.tabs {
                tab.edited_at = None;
            }
            return;
        }
        let delay = Duration::from_millis(settings.interval.max(500));
        // Typing and clicks belong to the active collection: they never
        // hold back a parked collection's auto-save.
        let typing = !self.background
            && ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Text(_) | egui::Event::Key { .. } | egui::Event::Paste(_)
                    )
                }) || i.pointer.any_released()
            });
        let now = Instant::now();
        let active = self.c.active;
        let mut due = Vec::new();
        for (index, tab) in self.c.tabs.iter_mut().enumerate() {
            // File Mode text is saved with Save only (D42).
            if !tab.dirty || tab.file.is_none() || tab.raw.is_some() {
                tab.edited_at = None;
                continue;
            }
            if tab.edited_at.is_none() || typing && index == active && self.c.page == Page::Requests
            {
                tab.edited_at = Some(now);
            }
            match tab.edited_at {
                Some(at) if now.duration_since(at) >= delay => due.push(tab.id),
                Some(at) => ctx.request_repaint_after(delay - now.duration_since(at)),
                None => {}
            }
        }
        for id in due {
            match self.save_now(id) {
                Ok(_) => {}
                Err(error) => {
                    self.toasts.push(
                        crate::toast::Kind::Error,
                        format!("Auto-save failed: {error:#}"),
                    );
                }
            }
            if let Some(tab) = self.c.tabs.iter_mut().find(|tab| tab.id == id) {
                tab.edited_at = None;
            }
        }
    }
}

impl App {
    /// The status bar's palette button: Bruno's ThemeDropdown, with the
    /// appearance modes and the theme lists of the current mode.
    pub(super) fn theme_dropdown(&mut self, ui: &mut Ui) {
        let button = glyph_button(ui, Glyph::Palette, "Change Theme");
        let before = self.prefs.app.theme.clone();
        let system_dark = ui.ctx().system_theme() == Some(egui::Theme::Dark);
        let theme = &mut self.prefs.app.theme;
        let two = theme.mode == prefs::ThemeMode::System;
        Popup::menu(&button)
            .width(if two { 380. } else { 200. })
            .show(|ui| {
                ui.label(RichText::new("Appearance").size(11.).color(muted()));
                ui.horizontal(|ui| {
                    for (mode, glyph, title) in [
                        (prefs::ThemeMode::Light, Glyph::Sun, "Light"),
                        (prefs::ThemeMode::Dark, Glyph::Moon, "Dark"),
                        (prefs::ThemeMode::System, Glyph::Monitor, "System"),
                    ] {
                        let selected = theme.mode == mode;
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(30., 26.), Sense::click());
                        if selected || response.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                4,
                                if selected { palette().surface1 } else { lift() },
                            );
                        }
                        glyph.paint_in(
                            ui,
                            rect.center(),
                            14.,
                            if selected { ink() } else { muted() },
                        );
                        response.widget_info(|| {
                            WidgetInfo::selected(WidgetType::RadioButton, true, selected, title)
                        });
                        if response.on_hover_text(title).clicked() {
                            theme.mode = mode;
                        }
                    }
                });
                ui.separator();
                let list = |ui: &mut Ui,
                            label: &str,
                            mode: crate::palettes::Mode,
                            selected: &mut String,
                            active: bool| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(label).size(11.).color(muted()));
                            if active {
                                ui.label(RichText::new("Active").size(10.).color(accent()));
                            }
                        });
                        for theme in prefs::themes(mode) {
                            if crate::editor::checked_item(ui, theme.name, *selected == theme.id)
                                .clicked()
                            {
                                *selected = theme.id.into();
                            }
                        }
                    });
                };
                ui.horizontal_top(|ui| match theme.mode {
                    prefs::ThemeMode::Light => list(
                        ui,
                        "Light Theme",
                        crate::palettes::Mode::Light,
                        &mut theme.light,
                        false,
                    ),
                    prefs::ThemeMode::Dark => list(
                        ui,
                        "Dark Theme",
                        crate::palettes::Mode::Dark,
                        &mut theme.dark,
                        false,
                    ),
                    prefs::ThemeMode::System => {
                        list(
                            ui,
                            "Light Theme",
                            crate::palettes::Mode::Light,
                            &mut theme.light,
                            !system_dark,
                        );
                        list(
                            ui,
                            "Dark Theme",
                            crate::palettes::Mode::Dark,
                            &mut theme.dark,
                            system_dark,
                        );
                    }
                });
            });
        if self.prefs.app.theme != before {
            self.save_preferences();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palettes::THEMES;

    fn press(key: Key, modifiers: Modifiers) -> RawInput {
        RawInput {
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        }
    }

    fn primary() -> Modifiers {
        if cfg!(target_os = "macos") {
            Modifiers::MAC_CMD | Modifiers::COMMAND
        } else {
            Modifiers::CTRL | Modifiers::COMMAND
        }
    }

    fn app(ctx: &egui::Context) -> Result<App> {
        crate::theme::install(ctx);
        let mut app = App::new(ctx)?;
        // Start from Bruno's defaults whatever this machine saved.
        app.prefs.app = prefs::AppPrefs::default();
        app.applied = Applied::default();
        Ok(app)
    }

    #[test]
    fn preferences_apply_theme_zoom_limit_and_keys() -> Result<()> {
        let ctx = egui::Context::default();
        let mut app = app(&ctx)?;
        app.prefs.app.theme.mode = prefs::ThemeMode::Dark;
        app.prefs.app.theme.dark = "dracula".into();
        app.prefs.app.font.code_font_size = 16.;
        app.prefs.app.display.zoom_percentage = 120;
        app.prefs.app.response.max_preview_size_mb = 2.;
        app.prefs.app.key_bindings.insert("save".into(), {
            let mut binding = keymap::UserBinding::default();
            binding.set(keymap::Os::current(), "alt+bind+shift+bind+s".into());
            binding
        });
        app.apply_preferences(&ctx);
        let dracula = THEMES.iter().find(|t| t.id == "dracula").unwrap();
        assert_eq!(crate::theme::palette(), dracula.palette);
        assert_eq!(ctx.style().visuals.panel_fill, dracula.palette.bg);
        assert_eq!(ctx.style().text_styles[&TextStyle::Monospace].size, 16.);
        let _ = ctx.run(RawInput::default(), |_| {});
        assert_eq!(ctx.zoom_factor(), 1.2);
        assert!(!ctx.options(|o| o.zoom_with_keyboard));
        assert_eq!(crate::response::max_preview_bytes(), 2 * 1024 * 1024);
        assert!(keymap::shortcut_text("save").contains('S'));
        assert!(
            keymap::shortcut_text("save").contains(if cfg!(target_os = "macos") {
                "⌥"
            } else {
                "Alt"
            })
        );
        // Light mode on a dark system still follows the chosen mode.
        app.prefs.app.theme.mode = prefs::ThemeMode::Light;
        app.apply_preferences(&ctx);
        assert_eq!(crate::theme::palette(), THEMES[0].palette);
        Ok(())
    }

    #[test]
    fn the_response_layout_is_kept_as_a_preference() -> Result<()> {
        let ctx = egui::Context::default();
        let mut app = app(&ctx)?;
        app.prefs.app.layout.set_stacked(true);
        app.apply_preferences(&ctx);
        assert!(app.stacked);
        // Cmd/Ctrl + J, the toolbar or the response menu change it.
        app.stacked = false;
        app.apply_preferences(&ctx);
        assert_eq!(app.prefs.app.layout.response_pane_orientation, "horizontal");
        Ok(())
    }

    #[test]
    fn keybindings_open_preferences_and_zoom() -> Result<()> {
        let ctx = egui::Context::default();
        let mut app = app(&ctx)?;
        app.apply_preferences(&ctx);
        let _ = ctx.run(press(Key::Comma, primary()), |ctx| app.shortcuts(ctx));
        assert!(app.c.page == Page::Preferences && app.prefs_tab);
        let _ = ctx.run(press(Key::Equals, primary()), |ctx| app.shortcuts(ctx));
        assert_eq!(app.prefs.app.display.zoom_percentage, 110);
        let _ = ctx.run(press(Key::Num0, primary()), |ctx| app.shortcuts(ctx));
        assert_eq!(app.prefs.app.display.zoom_percentage, 100);
        // Close Tab closes the Preferences tab.
        let _ = ctx.run(press(Key::W, primary()), |ctx| app.shortcuts(ctx));
        assert!(app.c.page != Page::Preferences && !app.prefs_tab);
        // With keybindings switched off nothing fires.
        app.prefs.app.keybindings_enabled = false;
        app.apply_preferences(&ctx);
        let _ = ctx.run(press(Key::Comma, primary()), |ctx| app.shortcuts(ctx));
        assert!(!app.prefs_tab);
        Ok(())
    }

    #[test]
    fn the_large_response_link_opens_general() -> Result<()> {
        let ctx = egui::Context::default();
        let mut app = app(&ctx)?;
        app.reply_action(&ctx, crate::response::Action::OpenPreferences);
        assert!(app.c.page == Page::Preferences);
        assert_eq!(app.preferences.tab, PrefsTab::General);
        Ok(())
    }

    #[test]
    fn tab_keys_switch_cycle_and_move_tabs() -> Result<()> {
        let ctx = egui::Context::default();
        let mut app = app(&ctx)?;
        app.apply_preferences(&ctx);
        for name in ["a", "b", "c"] {
            app.new_tab();
            let id = app.c.tabs[app.c.active].id;
            app.c.tabs[app.c.active].request.name = name.into();
            app.c.tabs[app.c.active].dirty = id > 0;
        }
        let names = |app: &App| {
            app.c
                .tabs
                .iter()
                .map(|t| t.request.name.clone())
                .collect::<Vec<_>>()
        };
        let start = app.c.tabs.len();
        let _ = ctx.run(press(Key::Num1, primary()), |ctx| app.shortcuts(ctx));
        assert_eq!(app.c.active, 0);
        let _ = ctx.run(press(Key::Num9, primary()), |ctx| app.shortcuts(ctx));
        assert_eq!(app.c.active, start - 1);
        let _ = ctx.run(
            press(Key::CloseBracket, primary() | Modifiers::SHIFT),
            |ctx| app.shortcuts(ctx),
        );
        assert_eq!(app.c.active, 0, "Next Tab wraps around");
        app.c.active = start - 1;
        app.c.page = Page::Requests;
        let before = names(&app);
        let _ = ctx.run(press(Key::OpenBracket, primary()), |ctx| app.shortcuts(ctx));
        assert_eq!(app.c.active, start - 2);
        let mut moved = before.clone();
        moved.swap(start - 1, start - 2);
        assert_eq!(names(&app), moved);
        Ok(())
    }

    #[test]
    fn auto_save_writes_a_request_once_the_delay_passes() -> Result<()> {
        let ctx = egui::Context::default();
        let mut app = app(&ctx)?;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a.bru");
        std::fs::write(
            &path,
            "meta {\n  name: a\n  seq: 1\n}\n\nget {\n  url: https://example.com\n}\n",
        )?;
        let doc = Document::open(&path)?;
        app.open_document_as(path.clone(), doc, false);
        app.c.tabs[app.c.active].request.url = "https://example.com/changed".into();
        app.c.tabs[app.c.active].dirty = true;
        // Off: nothing is saved.
        app.auto_save(&ctx);
        assert!(app.c.tabs[app.c.active].dirty);
        app.prefs.app.auto_save = prefs::AutoSave {
            enabled: true,
            interval: 500,
        };
        app.auto_save(&ctx);
        assert!(app.c.tabs[app.c.active].dirty, "waits for the delay");
        app.c.tabs[app.c.active].edited_at = Some(Instant::now() - Duration::from_millis(600));
        app.auto_save(&ctx);
        assert!(!app.c.tabs[app.c.active].dirty);
        assert!(std::fs::read_to_string(&path)?.contains("https://example.com/changed"));
        Ok(())
    }

    #[test]
    fn the_preferences_tab_draws_in_the_app() -> Result<()> {
        let ctx = egui::Context::default();
        let mut app = app(&ctx)?;
        app.open_preferences(PrefsTab::Themes);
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
        assert!(app.c.page == Page::Preferences);
        Ok(())
    }

    #[test]
    fn a_link_elsewhere_can_open_a_preferences_tab() -> Result<()> {
        let ctx = egui::Context::default();
        let mut app = app(&ctx)?;
        app.open_requested_preferences(&ctx);
        assert!(app.c.page != Page::Preferences);
        prefs::request_open(&ctx, PrefsTab::General);
        app.open_requested_preferences(&ctx);
        assert!(app.c.page == Page::Preferences && app.prefs_tab);
        assert_eq!(app.preferences.tab, PrefsTab::General);
        Ok(())
    }
}
