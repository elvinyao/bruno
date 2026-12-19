//! B9: Preferences model, checks, themes and keybindings against Bruno's JS.
use super::keymap::{self, Combo, DisplayOs, KeyError, Keymap, Os, UserBinding, UserBindings};
use super::*;
use crate::palettes::{Mode, THEMES};
use eframe::egui::{self, Color32, Event, Key, Modifiers, RawInput};

#[test]
fn defaults_match_brunos_preferences_store() {
    let prefs = AppPrefs::default();
    assert_eq!(prefs.font.code_font, "default");
    assert_eq!(prefs.font.code_font_size, 13.);
    assert_eq!(prefs.font.family(), None);
    assert_eq!(prefs.layout.response_pane_orientation, "horizontal");
    assert!(!prefs.layout.stacked());
    assert!(!prefs.auto_save.enabled);
    assert_eq!(prefs.auto_save.interval, 1000);
    assert_eq!(prefs.display.zoom_percentage, 100);
    assert_eq!(prefs.response.max_preview_size_mb, 10.);
    assert_eq!(prefs.general.default_location, "");
    assert!(prefs.keybindings_enabled);
    assert!(prefs.key_bindings.is_empty());
    // Bruno's local storage defaults: bruno.theme = system, variants light/dark.
    assert_eq!(prefs.theme.mode, ThemeMode::System);
    assert_eq!(prefs.theme.light, "light");
    assert_eq!(prefs.theme.dark, "dark");
}

#[test]
fn preferences_round_trip_under_brunos_keys() {
    let mut prefs = crate::workspace::Preferences::default();
    prefs.app.font.code_font = "Fira Code".into();
    prefs.app.font.code_font_size = 15.;
    prefs.app.layout.set_stacked(true);
    prefs.app.auto_save = AutoSave {
        enabled: true,
        interval: 750,
    };
    prefs.app.display.zoom_percentage = 120;
    prefs.app.response.max_preview_size_mb = 25.5;
    prefs.app.general.default_location = "/work".into();
    prefs.app.keybindings_enabled = false;
    prefs.app.key_bindings.insert(
        "save".into(),
        UserBinding {
            name: "Save".into(),
            mac: Some("command+bind+alt+bind+s".into()),
            windows: None,
        },
    );
    prefs.app.theme = ThemePrefs {
        mode: ThemeMode::Dark,
        light: "vscode-light".into(),
        dark: "nord".into(),
    };
    let json: serde_json::Value = serde_json::to_value(&prefs).unwrap();
    assert_eq!(json["font"]["codeFont"], "Fira Code");
    assert_eq!(json["font"]["codeFontSize"], 15.);
    assert_eq!(json["layout"]["responsePaneOrientation"], "vertical");
    assert_eq!(json["autoSave"]["enabled"], true);
    assert_eq!(json["autoSave"]["interval"], 750);
    assert_eq!(json["display"]["zoomPercentage"], 120);
    assert_eq!(json["response"]["maxPreviewSizeMB"], 25.5);
    assert_eq!(json["general"]["defaultLocation"], "/work");
    assert_eq!(json["keybindingsEnabled"], false);
    assert_eq!(
        json["keyBindings"]["save"]["mac"],
        "command+bind+alt+bind+s"
    );
    assert!(json["keyBindings"]["save"].get("windows").is_none());
    assert_eq!(json["theme"]["mode"], "dark");
    let back: crate::workspace::Preferences = serde_json::from_value(json).unwrap();
    assert_eq!(back.app, prefs.app);
}

#[test]
fn older_or_partial_preferences_take_the_defaults() {
    let old: crate::workspace::Preferences = serde_json::from_str(r#"{"last":null}"#).unwrap();
    assert_eq!(old.app, AppPrefs::default());
    let partial: crate::workspace::Preferences = serde_json::from_str(
        r#"{"last":null,"autoSave":{"enabled":true},"font":{"codeFontSize":20},"theme":{"dark":"dracula"}}"#,
    )
    .unwrap();
    assert!(partial.app.auto_save.enabled);
    assert_eq!(partial.app.auto_save.interval, 1000);
    assert_eq!(partial.app.font.code_font, "default");
    assert_eq!(partial.app.font.code_font_size, 20.);
    assert_eq!(partial.app.theme.mode, ThemeMode::System);
    assert_eq!(partial.app.theme.dark, "dracula");
}

#[test]
fn general_fields_check_like_the_yup_schema() {
    assert_eq!(check_timeout(""), Ok(0));
    assert_eq!(check_timeout(" 5000 "), Ok(5000));
    assert_eq!(
        check_timeout("abc"),
        Err("Request Timeout must be a number")
    );
    assert_eq!(
        check_timeout("-1"),
        Err("Request Timeout must be greater than or equal to 0")
    );
    assert_eq!(check_interval("", false), Ok(1000));
    assert_eq!(
        check_interval("", true),
        Err("Save Delay is required when Auto Save is enabled")
    );
    assert_eq!(
        check_interval("499", true),
        Err("Save Delay must be at least 500ms")
    );
    assert_eq!(check_interval("500", true), Ok(500));
    assert_eq!(
        check_interval("x", false),
        Err("Save Delay must be a number")
    );
    assert_eq!(check_max_preview(""), Ok(None));
    assert_eq!(check_max_preview("0.5"), Ok(Some(0.5)));
    assert_eq!(check_max_preview("500"), Ok(Some(500.)));
    assert_eq!(
        check_max_preview("501").unwrap_err(),
        "Max response size must be 500 MB or less"
    );
    assert_eq!(
        check_max_preview("0").unwrap_err(),
        "Number must be greater than 0"
    );
    assert_eq!(
        check_max_preview("big").unwrap_err(),
        "Max response size must be a number"
    );
}

#[test]
fn stored_values_are_read_back_within_brunos_limits() {
    assert_eq!(clamp_font_size(0.), 1.);
    assert_eq!(clamp_font_size(40.), 32.);
    assert_eq!(clamp_font_size(f32::NAN), 13.);
    let display = Display {
        zoom_percentage: 400,
    };
    assert_eq!(display.zoom(), 150);
    assert_eq!(step_zoom(100, 10), 110);
    assert_eq!(step_zoom(150, 10), 150);
    assert_eq!(step_zoom(50, -10), 50);
    let mut response = ResponsePrefs {
        max_preview_size_mb: -3.,
    };
    assert_eq!(response.max_preview_mb(), 10.);
    response.max_preview_size_mb = 900.;
    assert_eq!(response.max_preview_mb(), 500.);
    response.max_preview_size_mb = 1.;
    assert_eq!(response.max_preview_bytes(), 1024 * 1024);
    assert_eq!(number_text(10.), "10");
    assert_eq!(number_text(2.5), "2.5");
    assert_eq!(http_version_id("http2"), "http2");
    assert_eq!(http_version_id("h3"), "http1");
}

#[test]
fn code_font_files_match_the_family_name() {
    assert_eq!(font_match("FiraCode-Regular", "firacode"), Some(1));
    assert_eq!(font_match("JetBrainsMono", "jetbrainsmono"), Some(2));
    assert_eq!(font_match("FiraCode-Bold", "firacode"), None);
    assert_eq!(font_match("Menlo", "firacode"), None);
    let named = Font {
        code_font: " Fira Code ".into(),
        code_font_size: 13.,
    };
    assert_eq!(named.family(), Some("Fira Code"));
    assert_eq!(find_font(""), None);
}

#[test]
fn themes_match_brunos_registry() {
    let ids: Vec<_> = THEMES.iter().map(|t| t.id).collect();
    assert_eq!(
        ids,
        [
            "light",
            "light-monochrome",
            "light-pastel",
            "catppuccin-latte",
            "gruvbox-light-soft",
            "gruvbox-light-medium",
            "gruvbox-light-hard",
            "dark",
            "dark-monochrome",
            "dark-pastel",
            "catppuccin-frappe",
            "catppuccin-macchiato",
            "catppuccin-mocha",
            "gruvbox-dark-soft",
            "gruvbox-dark-medium",
            "gruvbox-dark-hard",
            "nord",
            "dracula",
            "vscode-light",
            "vscode-dark",
            "cyberdream-light",
            "cyberdream-dark",
        ]
    );
    let light: Vec<_> = themes(Mode::Light).map(|t| t.name).collect();
    assert_eq!(
        light,
        [
            "Light",
            "Light Monochrome",
            "Light Pastel",
            "Catppuccin Latte",
            "Gruvbox Light Soft",
            "Gruvbox Light Medium",
            "Gruvbox Light Hard",
            "VS Code Light",
            "Cyberdream Light",
        ]
    );
    assert_eq!(themes(Mode::Dark).count(), 13);
    assert_eq!(
        THEMES
            .iter()
            .find(|t| t.id == "catppuccin-frappe")
            .unwrap()
            .name,
        "Catppuccin Frappé"
    );
}

fn luminance(c: Color32) -> f32 {
    (0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32) / 255.
}

#[test]
fn palettes_carry_the_js_theme_tokens() {
    let light = &THEMES[0].palette;
    // light.js: background.base, sidebar.bg (mantle), text, colors.text.muted,
    // brand hsl(33, 80%, 46%), border.border1.
    assert_eq!(light.bg, Color32::WHITE);
    assert_eq!(light.rail, Color32::from_rgb(248, 248, 248));
    assert_eq!(light.ink, Color32::from_rgb(52, 52, 52));
    assert_eq!(light.muted, Color32::from_rgb(131, 131, 131));
    assert_eq!(light.accent, Color32::from_rgb(211, 127, 23));
    assert_eq!(light.edge, Color32::from_rgb(229, 229, 229));
    // request.methods: get green, post purple, put orange, delete red.
    assert_eq!(light.get, Color32::from_rgb(46, 138, 84));
    assert_eq!(light.post, Color32::from_rgb(141, 67, 177));
    assert_eq!(light.put, Color32::from_rgb(198, 122, 16));
    assert_eq!(light.delete, Color32::from_rgb(206, 79, 59));
    // codemirror.variable.valid / invalid, as B7 used for the light theme.
    assert_eq!(light.valid, Color32::from_rgb(46, 138, 84));
    assert_eq!(light.invalid, Color32::from_rgb(206, 79, 59));
    let nord = &THEMES.iter().find(|t| t.id == "nord").unwrap().palette;
    assert_eq!(nord.bg, Color32::from_rgb(0x2e, 0x34, 0x40));
    for theme in &THEMES {
        let p = &theme.palette;
        let (bg, ink) = (luminance(p.bg), luminance(p.ink));
        match theme.mode {
            Mode::Light => assert!(bg > ink, "{}", theme.id),
            Mode::Dark => assert!(ink > bg, "{}", theme.id),
        }
        assert!((bg - ink).abs() > 0.4, "{} text must stand out", theme.id);
        // Translucent JS colours are blended over the page background.
        assert!(
            p.danger_bg.is_opaque() && p.dropdown_hover.is_opaque(),
            "{}",
            theme.id
        );
    }
}

#[test]
fn the_active_theme_follows_mode_and_system() {
    let mut prefs = ThemePrefs::default();
    assert_eq!(prefs.active(false).id, "light");
    assert_eq!(prefs.active(true).id, "dark");
    prefs.light = "catppuccin-latte".into();
    prefs.dark = "dracula".into();
    assert_eq!(prefs.active(false).id, "catppuccin-latte");
    assert_eq!(prefs.active(true).id, "dracula");
    prefs.mode = ThemeMode::Light;
    assert_eq!(prefs.active(true).id, "catppuccin-latte");
    prefs.mode = ThemeMode::Dark;
    assert_eq!(prefs.active(false).id, "dracula");
    // Like Bruno's provider, a variant of the other mode is still used;
    // only an unknown one falls back.
    prefs.dark = "light".into();
    assert_eq!(prefs.active(false).id, "light");
    prefs.dark = "no-such-theme".into();
    assert_eq!(prefs.active(false).id, "dark");
}

#[test]
fn applying_a_theme_repaints_with_its_palette() {
    let ctx = egui::Context::default();
    let nord = THEMES.iter().find(|t| t.id == "nord").unwrap();
    crate::theme::apply(&ctx, nord, 15.);
    assert_eq!(crate::theme::palette(), nord.palette);
    assert_eq!(crate::theme::bg(), nord.palette.bg);
    assert_eq!(crate::theme::method_color("post"), nord.palette.post);
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        ctx.set_theme(theme);
        let style = ctx.style();
        assert!(style.visuals.dark_mode);
        assert_eq!(style.visuals.panel_fill, nord.palette.bg);
        assert_eq!(style.visuals.override_text_color, Some(nord.palette.ink));
        assert_eq!(
            style.text_styles[&egui::TextStyle::Monospace].size,
            15.,
            "code font size"
        );
    }
    crate::theme::apply(&ctx, &THEMES[0], 13.);
    assert!(!ctx.style().visuals.dark_mode);
    assert_eq!(crate::theme::palette(), THEMES[0].palette);
}

#[test]
fn keybinding_sections_match_key_mappings() {
    let headings: Vec<_> = keymap::SECTIONS.iter().map(|s| s.heading).collect();
    assert_eq!(
        headings,
        [
            "Tabs",
            "Sidebar",
            "Requests",
            "Editor",
            "Collections & Environment",
            "Search",
            "View",
            "Developer Tool",
            "Others"
        ]
    );
    assert_eq!(keymap::all().count(), 41);
    assert_eq!(keymap::all().filter(|b| !b.hidden).count(), 33);
    let save = keymap::find("save").unwrap();
    assert_eq!((save.mac, save.windows), ("command+bind+s", "ctrl+bind+s"));
    let close = keymap::find("closeBruno").unwrap();
    assert_eq!(close.windows, "ctrl+bind+shift+bind+q");
    assert!(keymap::find("switchToTabAtPosition").unwrap().read_only);
}

#[test]
fn keys_show_per_os_like_bruno() {
    let none = UserBindings::new();
    assert_eq!(keymap::display_text("save", &none, DisplayOs::Mac), "⌘ + S");
    assert_eq!(
        keymap::display_text("reopenLastClosedTab", &none, DisplayOs::Windows),
        "Ctrl + Shift + T"
    );
    assert_eq!(
        keymap::display_text("switchToPreviousTab", &none, DisplayOs::Mac),
        "⇧ + ⌘ + ["
    );
    assert_eq!(
        keymap::display_text("sendRequest", &none, DisplayOs::Linux),
        "Ctrl + Enter"
    );
    assert_eq!(
        keymap::keycaps(&["command".into(), "k".into()], DisplayOs::Linux),
        ["Super", "K"]
    );
    assert_eq!(keymap::key_label("space", DisplayOs::Mac), "␣");
    assert_eq!(keymap::key_label("pageup", DisplayOs::Windows), "PageUp");
    assert_eq!(keymap::key_label("f5", DisplayOs::Windows), "F5");
}

#[test]
fn recorded_keys_are_stored_in_brunos_order() {
    let keys = ["s".into(), "shift".into(), "command".into(), "shift".into()];
    assert_eq!(keymap::join(&keys), "command+bind+shift+bind+s");
    assert_eq!(
        keymap::split("ctrl+bind+\\"),
        ["ctrl".to_owned(), "\\".to_owned()]
    );
}

#[test]
fn recorded_keys_are_checked_like_validate_combo() {
    let user = UserBindings::new();
    let keys = |list: &[&str]| list.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>();
    let check = |list: &[&str], os| keymap::validate("prettify", &keys(list), &user, os);
    assert_eq!(check(&[], Os::Mac), Some(KeyError::Empty));
    assert_eq!(
        check(&["shift", "alt"], Os::Mac),
        Some(KeyError::OnlyModifiers)
    );
    assert_eq!(check(&["k"], Os::Mac), Some(KeyError::MissingModifier));
    assert_eq!(
        check(&["command", "k"], Os::Windows),
        Some(KeyError::MissingModifier)
    );
    assert_eq!(
        check(&["ctrl", "k", "j"], Os::Windows),
        Some(KeyError::MultipleKeys)
    );
    assert_eq!(check(&["command", "z"], Os::Mac), Some(KeyError::Reserved));
    assert_eq!(check(&["alt", "f4"], Os::Windows), Some(KeyError::Reserved));
    assert_eq!(check(&["command", "s"], Os::Mac), Some(KeyError::Duplicate));
    assert_eq!(check(&["f6"], Os::Windows), None);
    assert_eq!(check(&["command", "shift", "k"], Os::Mac), None);
    // A row may keep its own binding.
    assert_eq!(
        keymap::validate("save", &keys(&["ctrl", "s"]), &user, Os::Windows),
        None
    );
    assert_eq!(
        KeyError::Empty.message(Os::Mac),
        "Shortcut can\u{2019}t be empty."
    );
    assert_eq!(
        KeyError::MissingModifier.message(Os::Windows),
        "Windows shortcuts must include at least one modifier (ctrl/alt/shift)."
    );
}

fn press(key: Key, modifiers: Modifiers) -> RawInput {
    RawInput {
        events: vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }],
        ..Default::default()
    }
}

fn fires(keymap: &Keymap, action: &str, key: Key, modifiers: Modifiers) -> bool {
    let ctx = egui::Context::default();
    let mut fired = false;
    let _ = ctx.run(press(key, modifiers), |ctx| {
        fired = ctx.input_mut(|i| keymap.consume(i, action));
    });
    fired
}

#[test]
fn the_keymap_fires_on_exact_combinations() {
    let none = UserBindings::new();
    let keymap = Keymap::new(true, &none, Os::Windows);
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    assert!(fires(&keymap, "save", Key::S, ctrl));
    assert!(!fires(&keymap, "save", Key::S, ctrl | Modifiers::SHIFT));
    assert!(fires(
        &keymap,
        "saveAllTabs",
        Key::S,
        ctrl | Modifiers::SHIFT
    ));
    assert!(fires(&keymap, "zoomIn", Key::Plus, ctrl));
    assert!(fires(&keymap, "switchToTab3", Key::Num3, ctrl));
    assert!(fires(&keymap, "collapseSidebar", Key::Backslash, ctrl));
    // Disabled keybindings fire nothing.
    let off = Keymap::new(false, &none, Os::Windows);
    assert!(!fires(&off, "save", Key::S, ctrl));
    let mac = Keymap::new(true, &none, Os::Mac);
    assert!(fires(
        &mac,
        "save",
        Key::S,
        Modifiers::MAC_CMD | Modifiers::COMMAND
    ));
    assert!(!fires(&mac, "save", Key::S, Modifiers::CTRL));
}

#[test]
fn user_bindings_replace_defaults_and_take_their_combo() {
    let mut user = UserBindings::new();
    user.insert(
        "closeAllTabs".into(),
        UserBinding {
            name: "Close All Tabs".into(),
            windows: Some("ctrl+bind+w".into()),
            mac: None,
        },
    );
    let keymap = Keymap::new(true, &user, Os::Windows);
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    assert!(fires(&keymap, "closeAllTabs", Key::W, ctrl));
    // closeTab's default yields to the user's combination.
    assert!(!fires(&keymap, "closeTab", Key::W, ctrl));
    assert_eq!(
        keymap::current("closeAllTabs", &user, Os::Mac),
        "command+bind+shift+bind+w"
    );
    assert_eq!(
        Combo::parse("ctrl+bind+shift+bind+t", Os::Windows),
        Some(Combo {
            modifiers: Modifiers::CTRL | Modifiers::COMMAND | Modifiers::SHIFT,
            key: Key::T
        })
    );
    assert_eq!(Combo::parse("command+bind+k", Os::Windows), None);
    // The active keymap is what app shortcuts read.
    keymap::set_active(Keymap::new(true, &user, Os::Windows));
    let ctx = egui::Context::default();
    let mut fired = false;
    let _ = ctx.run(press(Key::W, ctrl), |ctx| {
        fired = ctx.input_mut(|i| keymap::consume(i, "closeAllTabs"));
    });
    assert!(fired);
}

#[test]
fn key_tokens_round_trip_through_egui_keys() {
    for token in [
        "a", "1", "enter", "[", "]", "\\", ",", "=", "-", "space", "f12", "arrowup",
    ] {
        let key = keymap::egui_key(token).unwrap();
        assert_eq!(keymap::token(key).as_deref(), Some(token), "{token}");
    }
}

#[test]
fn support_and_beta_entries_match_bruno() {
    let labels: Vec<_> = SUPPORT
        .iter()
        .flat_map(|(_, links)| links.iter().map(|(label, _, _)| *label))
        .collect();
    assert_eq!(
        labels,
        [
            "Documentation",
            "Report Issues",
            "GitHub",
            "Discord",
            "Twitter",
            "LinkedIn"
        ]
    );
    assert_eq!(SUPPORT[0].0, "Help");
    assert_eq!(SUPPORT[1].0, "Community");
    assert!(SUPPORT
        .iter()
        .flat_map(|(_, links)| links.iter())
        .all(|(_, _, url)| url.starts_with("https://")));
    assert_eq!(
        BETA_FEATURES[1].action,
        Some(("Go to General settings", Tab::General))
    );
}

fn draw(page: &mut Page, prefs: &mut AppPrefs) -> Vec<Action> {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let input = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1100., 800.),
        )),
        ..Default::default()
    };
    let mut actions = Vec::new();
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| actions = page.show(ui, prefs));
    });
    actions
}

#[test]
fn every_tab_draws_headless_without_changing_anything() {
    for (tab, _, _) in page::TABS {
        let mut page = Page::default();
        page.open(tab);
        let mut prefs = AppPrefs::default();
        let actions = draw(&mut page, &mut prefs);
        assert!(actions.is_empty(), "{tab:?}: {actions:?}");
        assert_eq!(prefs, AppPrefs::default(), "{tab:?}");
        assert!(!page.recording());
    }
    // Every theme draws the pages too.
    for theme in &THEMES {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        crate::theme::apply(&ctx, theme, 13.);
        let mut page = Page::default();
        page.open(Tab::Themes);
        let _ = ctx.run(RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                page.show(ui, &mut AppPrefs::default());
            });
        });
    }
}

#[test]
fn tabs_follow_brunos_order_without_ai_and_cache() {
    let labels: Vec<_> = page::TABS.iter().map(|(_, label, _)| *label).collect();
    assert_eq!(
        labels,
        [
            "General",
            "Themes",
            "Display",
            "Proxy",
            "Client Certificates",
            "Keybindings",
            "Support",
            "Beta"
        ]
    );
}

#[test]
fn a_bad_value_anywhere_costs_only_that_value() {
    let prefs: crate::workspace::Preferences = serde_json::from_str(
        r#"{"last":"/work/api",
            "selections":{"/work/api":{"environment":"Local","dotenv":null},"/bad":42},
            "global_environments":{"/work":"Global","/bad":[]},
            "tabs":{"/bad":"not a snapshot"},
            "font":{"codeFont":"Fira Code","codeFontSize":"14"},
            "keyBindings":{"save":"ctrl+bind+s","closeTab":{"name":"Close Tab","windows":"alt+bind+w"}},
            "beta":{"http2":true,"nope":"yes"},
            "theme":{"mode":"auto","dark":"dracula"}}"#,
    )
    .unwrap();
    assert_eq!(
        prefs.last.as_deref(),
        Some(std::path::Path::new("/work/api"))
    );
    assert_eq!(prefs.selections.len(), 1);
    assert_eq!(
        prefs.selections[std::path::Path::new("/work/api")]
            .environment
            .as_deref(),
        Some("Local")
    );
    assert_eq!(prefs.global_environments.len(), 1);
    assert!(prefs.tabs.is_empty());
    let app = &prefs.app;
    assert_eq!(app.font.code_font, "Fira Code");
    assert_eq!(app.font.code_font_size, DEFAULT_CODE_FONT_SIZE);
    assert!(!app.key_bindings.contains_key("save"));
    assert_eq!(
        app.key_bindings["closeTab"].windows.as_deref(),
        Some("alt+bind+w")
    );
    assert_eq!(app.beta.len(), 1);
    assert_eq!(app.theme.mode, ThemeMode::System);
    assert_eq!(app.theme.dark, "dracula");
    // A file that is not an object at all still reads as the defaults.
    assert!(serde_json::from_str::<crate::workspace::Preferences>("[]").is_err());
}

#[test]
fn a_file_egui_cannot_read_never_becomes_the_code_font() {
    assert!(crate::theme::valid_font(include_bytes!(
        "../../assets/Inter-400.ttf"
    )));
    for bad in [&b""[..], b"not a font", &[0, 1, 0, 0, 0, 9][..]] {
        assert!(!crate::theme::valid_font(bad));
        let fonts = crate::theme::fonts(Some(("code:Bad".into(), bad.to_vec())));
        assert!(!fonts.font_data.contains_key("code:Bad"));
        assert!(!fonts.families[&egui::FontFamily::Monospace].contains(&"code:Bad".to_owned()));
    }
    // A readable one is put first.
    let good = include_bytes!("../../assets/Inter-400.ttf").to_vec();
    let fonts = crate::theme::fonts(Some(("code:Good".into(), good)));
    assert_eq!(fonts.families[&egui::FontFamily::Monospace][0], "code:Good");
    // An unknown family is looked up once and remembered.
    assert_eq!(load_font("No Such Mono B9"), None);
    assert_eq!(load_font("No Such Mono B9"), None);
}

#[test]
fn primary_button_text_is_each_themes_button_text_and_reads_on_the_accent() {
    let on = |id: &str| {
        THEMES
            .iter()
            .find(|t| t.id == id)
            .unwrap()
            .palette
            .on_accent
    };
    // `button2.color.primary.text` of Bruno's themes.
    assert_eq!(on("light"), Color32::WHITE);
    assert_eq!(on("dark"), Color32::BLACK);
    assert_eq!(on("catppuccin-latte"), Color32::from_rgb(239, 241, 245));
    assert_eq!(on("catppuccin-mocha"), Color32::from_rgb(17, 17, 27));
    assert_eq!(on("dracula"), Color32::from_rgb(40, 42, 54));
    for theme in &THEMES {
        assert_ne!(
            theme.palette.on_accent, theme.palette.accent,
            "{}",
            theme.id
        );
    }
    // The Git panel starts with the Light theme's colours, as the app does.
    assert_eq!(
        crate::theme::git_colors(&THEMES[0].palette),
        bruno_git::Colors::LIGHT
    );
    crate::theme::set_palette(THEMES.iter().find(|t| t.id == "nord").unwrap().palette);
    assert_eq!(crate::theme::on_accent(), on("nord"));
    crate::theme::set_palette(THEMES[0].palette);
}

#[test]
fn text_editing_keys_are_kept_from_user_bindings() {
    let none = UserBindings::new();
    let keys = |k: &[&str]| k.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>();
    for (os, primary) in [(Os::Mac, "command"), (Os::Windows, "ctrl")] {
        for combo in [
            vec![primary, "a"],
            vec!["shift", "arrowleft"],
            vec![primary, "arrowup"],
            vec!["alt", "shift", "arrowright"],
            vec![primary, "shift", "home"],
            vec!["shift", "end"],
            vec![primary, "pagedown"],
            vec!["alt", "backspace"],
        ] {
            assert_eq!(
                keymap::validate("closeTab", &keys(&combo), &none, os),
                Some(KeyError::TextEditing),
                "{os:?} {combo:?}"
            );
        }
        // Copy and paste keep Bruno's Copy Item and Paste Item; other
        // letters with the primary key and Delete are free as in Bruno.
        assert_eq!(
            keymap::validate("copyItem", &keys(&[primary, "c"]), &none, os),
            None
        );
        assert_eq!(
            keymap::validate("closeTab", &keys(&[primary, "shift", "a"]), &none, os),
            None
        );
        assert_eq!(
            keymap::validate("closeTab", &keys(&["alt", "delete"]), &none, os),
            None
        );
    }
    assert_eq!(
        KeyError::TextEditing.message(Os::Mac),
        "This shortcut is reserved for text editing."
    );
}

#[test]
fn a_palette_change_is_a_new_layout_key() {
    let start = crate::theme::palette_generation();
    crate::theme::set_palette(THEMES[0].palette);
    let same = crate::theme::palette_generation();
    let mut tag_only = THEMES[0].palette;
    tag_only.tag = Color32::from_rgb(1, 2, 3);
    crate::theme::set_palette(tag_only);
    assert_ne!(crate::theme::palette_generation(), same);
    crate::theme::set_palette(THEMES[0].palette);
    assert!(crate::theme::palette_generation() >= start);
}
