//! QA B9: Preferences, themes and keybindings checked against Bruno's JS.
//! The tables at the end were generated in /tmp by running Bruno's own JS
//! (theme files, `keyMappings.js`, the Keybindings component's
//! `validateCombo`) in Node.
use super::keymap::{self, DisplayOs, KeyError, Keymap, Os, UserBinding, UserBindings};
use super::*;
use crate::palettes::{Mode, Palette, THEMES};
use eframe::egui::{self, Color32, Event, Key, Modifiers, RawInput};

fn field(p: &Palette, name: &str) -> Color32 {
    match name {
        "bg" => p.bg,
        "rail" => p.rail,
        "crust" => p.crust,
        "lift" => p.lift,
        "surface1" => p.surface1,
        "surface2" => p.surface2,
        "edge" => p.edge,
        "edge_strong" => p.edge_strong,
        "ink" => p.ink,
        "muted" => p.muted,
        "subtext" => p.subtext,
        "faint" => p.faint,
        "accent" => p.accent,
        "accent_text" => p.accent_text,
        "green" => p.green,
        "red" => p.red,
        "warning" => p.warning,
        "blue" => p.blue,
        "purple" => p.purple,
        "yellow" => p.yellow,
        "placeholder" => p.placeholder,
        "input_bg" => p.input_bg,
        "dropdown_bg" => p.dropdown_bg,
        "dropdown_hover" => p.dropdown_hover,
        "modal_bg" => p.modal_bg,
        "code_bg" => p.code_bg,
        "get" => p.get,
        "post" => p.post,
        "put" => p.put,
        "delete" => p.delete,
        "patch" => p.patch,
        "options" => p.options,
        "head" => p.head,
        "grpc" => p.grpc,
        "ws" => p.ws,
        "gql" => p.gql,
        "valid" => p.valid,
        "invalid" => p.invalid,
        "definition" => p.definition,
        "property" => p.property,
        "string" => p.string,
        "number" => p.number,
        "atom" => p.atom,
        "variable" => p.variable,
        "keyword" => p.keyword,
        "comment" => p.comment,
        "operator" => p.operator,
        "tag" => p.tag,
        "search_match" => p.search_match,
        "search_current" => p.search_current,
        "danger_bg" => p.danger_bg,
        "warning_bg" => p.warning_bg,
        "info_bg" => p.info_bg,
        "success_bg" => p.success_bg,
        other => panic!("no palette field {other}"),
    }
}

fn theme(id: &str) -> &'static crate::palettes::Theme {
    THEMES.iter().find(|t| t.id == id).unwrap()
}

fn max_channel_gap(a: Color32, b: [u8; 3]) -> u8 {
    [
        a.r().abs_diff(b[0]),
        a.g().abs_diff(b[1]),
        a.b().abs_diff(b[2]),
    ]
    .into_iter()
    .max()
    .unwrap()
}

// ---------------------------------------------------------------- themes

#[test]
fn every_palette_token_of_every_theme_matches_the_js_theme_objects() {
    assert_eq!(JS_PALETTES.len(), 22);
    let mut checked = 0;
    for (id, mode, expected) in JS_PALETTES {
        let theme = theme(id);
        assert_eq!(
            theme.mode,
            if *mode == "light" {
                Mode::Light
            } else {
                Mode::Dark
            },
            "{id}"
        );
        for (name, rgb) in PALETTE_FIELDS.iter().zip(expected) {
            let got = field(&theme.palette, name);
            assert!(got.is_opaque(), "{id}.{name}");
            // Within one level: translucent tokens depend on 8-bit
            // compositing.
            assert!(
                max_channel_gap(got, *rgb) <= 1,
                "{id}.{name}: rust {got:?} vs js {rgb:?}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 22 * PALETTE_FIELDS.len());
}

#[test]
fn cyberdream_mixed_tokens_are_floored_like_polished_mix() {
    // Opaque tokens from `mix(weight, a, b)`: polished v4 takes
    // Math.floor of each channel; palettes.rs rounded them.
    for (id, name) in [
        ("cyberdream-dark", "crust"),
        ("cyberdream-dark", "lift"),
        ("cyberdream-dark", "surface1"),
        ("cyberdream-dark", "edge"),
        ("cyberdream-dark", "faint"),
        ("cyberdream-light", "crust"),
        ("cyberdream-light", "lift"),
        ("cyberdream-light", "surface1"),
        ("cyberdream-light", "subtext"),
    ] {
        let index = PALETTE_FIELDS.iter().position(|f| *f == name).unwrap();
        let expected = JS_PALETTES.iter().find(|(i, _, _)| *i == id).unwrap().2[index];
        let got = field(&theme(id).palette, name);
        assert_eq!(
            [got.r(), got.g(), got.b()],
            expected,
            "{id}.{name} (JS mix() floors)"
        );
    }
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let lum = |c: Color32| {
        let ch = |x: u8| {
            let x = x as f32 / 255.;
            if x <= 0.03928 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[test]
fn text_stands_out_on_every_surface_of_every_theme() {
    for theme in &THEMES {
        let p = &theme.palette;
        for (name, surface) in [
            ("bg", p.bg),
            ("rail", p.rail),
            ("crust", p.crust),
            ("lift", p.lift),
            ("input_bg", p.input_bg),
            ("dropdown_bg", p.dropdown_bg),
            ("dropdown_hover", p.dropdown_hover),
            ("modal_bg", p.modal_bg),
            ("code_bg", p.code_bg),
            ("danger_bg", p.danger_bg),
        ] {
            assert!(
                contrast(p.ink, surface) >= 4.5,
                "{}: ink on {name} {}",
                theme.id,
                contrast(p.ink, surface)
            );
        }
        assert!(contrast(p.muted, p.bg) >= 2.5, "{} muted", theme.id);
        assert!(
            contrast(p.placeholder, p.input_bg) >= 1.5,
            "{} placeholder",
            theme.id
        );
        for (name, c) in [
            ("accent", p.accent),
            ("green", p.green),
            ("red", p.red),
            ("blue", p.blue),
            ("get", p.get),
            ("post", p.post),
            ("comment", p.comment),
            ("string", p.string),
        ] {
            assert!(contrast(c, p.bg) >= 1.8, "{}: {name} on bg", theme.id);
            assert_ne!(c, p.bg, "{}: {name}", theme.id);
        }
        // egui's selection is drawn from the palette too.
        let style = crate::theme::style_for(p, theme.mode, 13.);
        assert_eq!(
            style.visuals.dark_mode,
            theme.mode == Mode::Dark,
            "{}",
            theme.id
        );
        assert_ne!(style.visuals.selection.bg_fill, p.ink, "{}", theme.id);
        assert!(
            contrast(p.ink, style.visuals.selection.bg_fill) >= 3.,
            "{}",
            theme.id
        );
        for widget in [
            &style.visuals.widgets.inactive,
            &style.visuals.widgets.hovered,
            &style.visuals.widgets.active,
        ] {
            assert!(
                contrast(widget.fg_stroke.color, widget.bg_fill) >= 3.,
                "{}: widget text",
                theme.id
            );
        }
    }
}

#[test]
fn every_theme_draws_a_full_preferences_frame_headless() {
    for theme in &THEMES {
        for (tab, _, _) in page::TABS {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            crate::theme::apply(&ctx, theme, 13.);
            let mut page = Page::default();
            page.open(tab);
            let mut prefs = AppPrefs::default();
            let input = RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900., 700.),
                )),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    page.show(ui, &mut prefs);
                });
            });
            assert!(!output.shapes.is_empty(), "{} {tab:?}", theme.id);
            assert_eq!(ctx.style().visuals.panel_fill, theme.palette.bg);
        }
    }
}

#[test]
fn system_mode_follows_the_os_appearance_for_every_variant_pair() {
    for light in themes(Mode::Light) {
        for dark in themes(Mode::Dark) {
            let prefs = ThemePrefs {
                mode: ThemeMode::System,
                light: light.id.into(),
                dark: dark.id.into(),
            };
            assert_eq!(prefs.active(false).id, light.id);
            assert_eq!(prefs.active(true).id, dark.id);
        }
    }
    // Bruno's local storage values.
    for (text, mode) in [
        ("\"light\"", ThemeMode::Light),
        ("\"dark\"", ThemeMode::Dark),
        ("\"system\"", ThemeMode::System),
    ] {
        assert_eq!(serde_json::from_str::<ThemeMode>(text).unwrap(), mode);
    }
}

#[test]
fn a_variant_of_the_other_mode_is_used_like_brunos_provider() {
    let prefs = ThemePrefs {
        mode: ThemeMode::Dark,
        light: "light".into(),
        dark: "catppuccin-latte".into(),
    };
    // providers/Theme: `const selectedTheme = themes[variantName]` exists
    // and passes the schema, so it is used even in dark mode.
    assert_eq!(prefs.active(true).id, "catppuccin-latte");
}

// --------------------------------------------------------- stored prefs

fn load(json: &str) -> crate::workspace::Preferences {
    // `Preferences::load` reads the file this way.
    serde_json::from_slice(json.as_bytes())
        .ok()
        .unwrap_or_default()
}

#[test]
fn a_corrupt_or_foreign_file_loads_the_defaults_without_panicking() {
    for text in [
        "",
        "{",
        "null",
        "[]",
        "42",
        "\"preferences\"",
        "{\"font\":",
        "\u{feff}{}",
        "{\"last\":null}\u{0}",
    ] {
        let prefs = load(text);
        assert_eq!(prefs.app, AppPrefs::default(), "{text:?}");
        assert!(prefs.last.is_none());
    }
    // Keys of Bruno's own preferences.json that Native does not keep are
    // ignored, and the rest is read.
    let bruno = load(
        r#"{"last":null,"request":{"timeout":0},"proxy":{"source":"inherit"},
            "mockServer":{"mode":"isolated"},"onboarding":{"hasLaunchedBefore":true},
            "_migrations":{"codeFontSize14to13":true},
            "font":{"codeFont":"JetBrains Mono","codeFontSize":15},
            "display":{"zoomPercentage":90}}"#,
    );
    assert_eq!(bruno.app.font.code_font, "JetBrains Mono");
    assert_eq!(bruno.app.font.size(), 15.);
    assert_eq!(bruno.app.display.zoom(), 90);
}

#[test]
fn huge_and_out_of_range_numbers_are_read_back_within_brunos_limits() {
    let prefs = load(
        r#"{"last":null,"font":{"codeFontSize":1e300},"display":{"zoomPercentage":4294967295},
            "response":{"maxPreviewSizeMB":1e308},"autoSave":{"enabled":true,"interval":18446744073709551615}}"#,
    );
    assert!(prefs.app.font.size() <= 32. && prefs.app.font.size() >= 1.);
    assert_eq!(prefs.app.display.zoom(), 150);
    assert_eq!(prefs.app.response.max_preview_mb(), 500.);
    assert_eq!(prefs.app.response.max_preview_bytes(), 500 * 1024 * 1024);
    assert_eq!(step_zoom(prefs.app.display.zoom(), 10), 150);
    assert_eq!(step_zoom(0, -10), 50);
    let tiny = ResponsePrefs {
        max_preview_size_mb: f64::MIN_POSITIVE,
    };
    assert_eq!(tiny.max_preview_bytes(), 0);
    let nan = ResponsePrefs {
        max_preview_size_mb: f64::NAN,
    };
    assert_eq!(nan.max_preview_mb(), DEFAULT_MAX_PREVIEW_MB);
    assert_eq!(clamp_font_size(f32::INFINITY), DEFAULT_CODE_FONT_SIZE);
    assert_eq!(clamp_font_size(-0.), 1.);
}

#[test]
fn one_bad_preference_value_keeps_the_rest_of_the_file() {
    // Bruno's schema allows `codeFontSize: null` and `codeFont: null`;
    // lodash.merge keeps every other value whatever one key holds.
    for bad in [
        r#""font":{"codeFont":null,"codeFontSize":null}"#,
        r#""font":{"codeFontSize":"14"}"#,
        r#""display":{"zoomPercentage":100.5}"#,
        r#""display":{"zoomPercentage":-10}"#,
        r#""theme":{"mode":"auto"}"#,
        r#""keyBindings":{"save":"ctrl+bind+s"}"#,
        r#""beta":{"http2":"yes"}"#,
        r#""layout":{"responsePaneOrientation":null}"#,
    ] {
        let json =
            format!(r#"{{"last":"/work/api","autoSave":{{"enabled":true,"interval":800}},{bad}}}"#);
        let prefs = load(&json);
        assert_eq!(
            prefs.last.as_deref(),
            Some(std::path::Path::new("/work/api")),
            "{bad}: the last collection is lost"
        );
        assert!(prefs.app.auto_save.enabled, "{bad}: auto save is lost");
        assert_eq!(prefs.app.auto_save.interval, 800, "{bad}");
    }
}

#[test]
fn user_bindings_keep_the_other_os_and_round_trip() {
    let json = r#"{"save":{"name":"Save","mac":"command+bind+shift+bind+k"},
        "bogus":{"name":"x","windows":"ctrl+bind+b"},
        "closeTab":{"windows":"alt+bind+w"}}"#;
    let mut user: UserBindings = serde_json::from_str(json).unwrap();
    assert_eq!(user["closeTab"].name, "");
    // Recording on Windows keeps the macOS binding.
    user.get_mut("save")
        .unwrap()
        .set(Os::Windows, "ctrl+bind+shift+bind+k".into());
    let back: UserBindings = serde_json::from_value(serde_json::to_value(&user).unwrap()).unwrap();
    assert_eq!(back, user);
    assert_eq!(
        keymap::current("save", &back, Os::Mac),
        "command+bind+shift+bind+k"
    );
    assert_eq!(
        keymap::current("save", &back, Os::Windows),
        "ctrl+bind+shift+bind+k"
    );
    // JS merges only known actions.
    assert_eq!(keymap::current("bogus", &back, Os::Windows), "");
    assert_eq!(
        keymap::current("closeTab", &back, Os::Mac),
        "command+bind+w"
    );
    assert!(Keymap::new(true, &back, Os::Windows)
        .combo("bogus")
        .is_none());
}

// ------------------------------------------------------- General checks

#[test]
fn general_fields_accept_what_javascripts_number_accepts() {
    // isNaN / Number(): signs, decimals, exponents and padding.
    assert_eq!(check_timeout("+500"), Ok(500));
    assert_eq!(check_timeout(".5"), Ok(0));
    assert_eq!(check_timeout("1e3"), Ok(1000));
    assert_eq!(check_timeout("\t42\n"), Ok(42));
    assert_eq!(check_timeout("0"), Ok(0));
    assert_eq!(check_timeout("-0"), Ok(0));
    assert!(check_timeout("1,000").is_err());
    assert!(check_timeout("12ms").is_err());
    assert!(check_timeout("NaN").is_err());
    // A huge timeout saturates rather than wrapping.
    assert_eq!(check_timeout("1e30"), Ok(u64::MAX));
    assert_eq!(check_interval("500.0", true), Ok(500));
    assert_eq!(check_interval("1e3", false), Ok(1000));
    assert_eq!(
        check_interval("499.99", false),
        Err("Save Delay must be at least 500ms")
    );
    assert_eq!(
        check_interval("-1", true),
        Err("Save Delay must be at least 500ms")
    );
    assert_eq!(
        check_interval("  ", true),
        Err("Save Delay is required when Auto Save is enabled")
    );
    assert_eq!(check_max_preview("500.0"), Ok(Some(500.)));
    assert_eq!(check_max_preview("0.0001"), Ok(Some(0.0001)));
    assert_eq!(
        check_max_preview("500.0001").unwrap_err(),
        "Max response size must be 500 MB or less"
    );
    assert_eq!(
        check_max_preview("-2").unwrap_err(),
        "Number must be greater than 0"
    );
    assert_eq!(number_text(500.), "500");
    assert_eq!(number_text(0.25), "0.25");
    assert_eq!(number_text(1e20), "100000000000000000000");
}

#[test]
fn unicode_and_odd_font_names_never_panic() {
    for name in [
        "思源等宽 Code",
        "Fira Code 😀",
        "../../etc/passwd",
        "\u{0}",
        "   ",
        "DEFAULT",
        &"x".repeat(10_000),
    ] {
        let font = Font {
            code_font: name.into(),
            code_font_size: 13.,
        };
        let _ = font.family();
        let _ = find_font(name);
    }
    assert_eq!(
        Font {
            code_font: "DEFAULT".into(),
            code_font_size: 13.
        }
        .family(),
        None
    );
    assert_eq!(font_match("思源等宽-Regular", "思源等宽"), Some(1));
    assert_eq!(font_match("ÉcoleMono", "écolemono"), Some(2));
    assert_eq!(find_font("../../etc/passwd"), None);
}

#[test]
fn a_broken_code_font_file_does_not_crash_the_app() {
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    crate::theme::set_fonts(&ctx, Some(("code:Broken".into(), b"not a font".to_vec())));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = ctx.run(RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.monospace("let x = 1;");
            });
        });
    }));
    assert!(result.is_ok(), "egui panicked on the code font");
}

// ----------------------------------------------------------- keybindings

fn user(name: &str) -> UserBindings {
    let mut user = UserBindings::new();
    if name == "moved" {
        user.insert(
            "save".into(),
            UserBinding {
                name: "Save".into(),
                mac: Some("command+bind+shift+bind+k".into()),
                windows: Some("ctrl+bind+shift+bind+k".into()),
            },
        );
        user.insert(
            "closeTab".into(),
            UserBinding {
                name: "Close Tab".into(),
                mac: None,
                windows: Some("alt+bind+w".into()),
            },
        );
    }
    user
}

#[test]
fn recorded_combinations_get_the_same_verdict_as_validate_combo() {
    let mut failures = Vec::new();
    for (who, os, action, keys, expected, stored) in JS_VALIDATE {
        let os_ = if *os == "mac" { Os::Mac } else { Os::Windows };
        let keys: Vec<String> = keys.iter().map(|k| (*k).to_owned()).collect();
        let got = keymap::validate(action, &keys, &user(who), os_);
        if got != *expected {
            failures.push(format!(
                "{who} {os} {action} {keys:?}: rust {got:?} js {expected:?}"
            ));
        }
        assert_eq!(keymap::join(&keys), *stored, "toKeysString {keys:?}");
    }
    assert!(
        failures.is_empty(),
        "{} of {}:\n{}",
        failures.len(),
        JS_VALIDATE.len(),
        failures.join("\n")
    );
}

#[test]
fn every_binding_is_shown_like_get_key_binding_display_text_by_os() {
    for (who, os, action, expected) in JS_DISPLAY {
        let os_ = match *os {
            "mac" => DisplayOs::Mac,
            "linux" => DisplayOs::Linux,
            _ => DisplayOs::Windows,
        };
        assert_eq!(
            keymap::display_text(action, &user(who), os_),
            *expected,
            "{who} {os} {action}"
        );
    }
}

fn fires(keymap: &Keymap, action: &str, key: Key, modifiers: Modifiers) -> bool {
    let ctx = egui::Context::default();
    let mut fired = false;
    let input = RawInput {
        events: vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        fired = ctx.input_mut(|i| keymap.consume(i, action));
    });
    fired
}

#[test]
fn every_default_binding_parses_and_fires_on_both_oses() {
    for os in [Os::Mac, Os::Windows] {
        let keymap = Keymap::new(true, &UserBindings::new(), os);
        for binding in keymap::all() {
            if binding.action == "switchToTabAtPosition" {
                assert!(keymap.combo(binding.action).is_none());
                continue;
            }
            let combo = keymap
                .combo(binding.action)
                .unwrap_or_else(|| panic!("{} on {os:?}", binding.action));
            assert!(
                fires(&keymap, binding.action, combo.key, combo.modifiers),
                "{} on {os:?}",
                binding.action
            );
            // A single extra modifier is a different shortcut.
            let extra = if combo.modifiers.alt {
                Modifiers::NONE
            } else {
                Modifiers::ALT
            };
            if extra != Modifiers::NONE {
                assert!(
                    !fires(&keymap, binding.action, combo.key, combo.modifiers | extra),
                    "{} with Alt on {os:?}",
                    binding.action
                );
            }
        }
    }
}

#[test]
fn a_default_yields_only_on_the_os_where_the_user_took_its_combo() {
    // defaultComboYieldsToUserCombo: per OS, compared as sorted tokens.
    let mut user = UserBindings::new();
    user.insert(
        "prettify".into(),
        UserBinding {
            name: "Prettify".into(),
            mac: None,
            windows: Some("ctrl+bind+s".into()),
        },
    );
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    let windows = Keymap::new(true, &user, Os::Windows);
    assert!(windows.combo("save").is_none());
    assert!(fires(&windows, "prettify", Key::S, ctrl));
    let mac = Keymap::new(true, &user, Os::Mac);
    let cmd = Modifiers::MAC_CMD | Modifiers::COMMAND;
    assert!(fires(&mac, "save", Key::S, cmd));
    assert!(fires(
        &mac,
        "prettify",
        Key::F,
        Modifiers::ALT | Modifiers::SHIFT
    ));
    // Taking the combo in another order still counts as the same one.
    user.get_mut("prettify").unwrap().windows = Some("shift+bind+ctrl+bind+t".into());
    let windows = Keymap::new(true, &user, Os::Windows);
    assert!(windows.combo("reopenLastClosedTab").is_none());
    // An override of the action itself never yields.
    user.insert(
        "reopenLastClosedTab".into(),
        UserBinding {
            name: String::new(),
            mac: None,
            windows: Some("ctrl+bind+shift+bind+t".into()),
        },
    );
    let windows = Keymap::new(true, &user, Os::Windows);
    assert!(windows.combo("reopenLastClosedTab").is_some());
}

#[test]
fn zoom_keys_match_with_and_without_shift_like_mousetrap() {
    let keymap = Keymap::new(true, &UserBindings::new(), Os::Windows);
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    assert!(fires(&keymap, "zoomIn", Key::Equals, ctrl));
    assert!(fires(&keymap, "zoomIn", Key::Plus, ctrl));
    assert!(fires(&keymap, "zoomOut", Key::Minus, ctrl));
    assert!(fires(&keymap, "resetZoom", Key::Num0, ctrl));
    assert!(!fires(&keymap, "resetZoom", Key::Num0, Modifiers::NONE));
    assert!(fires(&keymap, "sendRequest", Key::Enter, ctrl));
    assert!(fires(&keymap, "newRequest", Key::N, ctrl));
    assert!(fires(&keymap, "closeTab", Key::W, ctrl));
    assert!(fires(&keymap, "save", Key::S, ctrl));
    // Each press is taken once.
    let ctx = egui::Context::default();
    let input = RawInput {
        events: vec![Event::Key {
            key: Key::S,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: ctrl,
        }],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        assert!(ctx.input_mut(|i| keymap.consume(i, "save")));
        assert!(!ctx.input_mut(|i| keymap.consume(i, "save")));
    });
}

#[test]
fn keys_display_falls_back_to_bruno_labels_for_unusual_tokens() {
    for (key, mac, windows) in [
        ("f5", "F5", "F5"),
        ("insert", "Insert", "Insert"),
        ("esc", "⎋", "Esc"),
        ("tab", "⇥", "Tab"),
        ("backspace", "⌫", "Backspace"),
        ("delete", "⌦", "Delete"),
        ("enter", "↩", "Enter"),
        ("arrowleft", "←", "←"),
        ("é", "É", "É"),
        ("", "", ""),
    ] {
        assert_eq!(keymap::key_label(key, DisplayOs::Mac), mac, "{key}");
        assert_eq!(keymap::key_label(key, DisplayOs::Windows), windows, "{key}");
    }
    // Linux shares Windows' bindings but calls Meta "Super".
    assert_eq!(
        keymap::keycaps(
            &["shift".into(), "command".into(), "ctrl".into(), "p".into()],
            DisplayOs::Linux
        ),
        ["Super", "Ctrl", "Shift", "P"]
    );
    assert_eq!(
        keymap::keycaps(
            &[
                "shift".into(),
                "command".into(),
                "ctrl".into(),
                "alt".into(),
                "p".into()
            ],
            DisplayOs::Mac
        ),
        ["⌃", "⌥", "⇧", "⌘", "P"]
    );
}

/// Generated from Bruno's `validateCombo` (Preferences/Keybindings) run in Node:
/// (user bindings, os, action, recorded keys, JS verdict, JS `toKeysString`).
#[rustfmt::skip]
type ValidateCase = (&'static str, &'static str, &'static str, &'static [&'static str], Option<KeyError>, &'static str);

#[rustfmt::skip]
const JS_VALIDATE: &[ValidateCase] = &[
    ("none", "mac", "saveAllTabs", &["ctrl", "alt", "-"], None, "ctrl+bind+alt+bind+-"),
    ("none", "mac", "zoomOut", &["command", "alt", "s", "q"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+s+bind+q"),
    ("none", "mac", "switchToTab6", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "switchToTab3", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "mac", "sendRequest", &["f5"], None, "f5"),
    ("none", "mac", "triggerAutocomplete", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("none", "mac", "saveAllWorkspace", &["alt", "shift", "y", "["], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+y+bind+["),
    ("none", "mac", "switchToTab5", &["-"], Some(KeyError::MissingModifier), "-"),
    ("none", "mac", "saveAllTabs", &["command", "shift", "q", "3"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+q+bind+3"),
    ("none", "mac", "saveAllWorkspace", &["ctrl", "command", "alt", "q"], None, "ctrl+bind+command+bind+alt+bind+q"),
    ("none", "mac", "zoomOut", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "mac", "moveTabRight", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("none", "mac", "switchToLastTab", &["ctrl", "alt", "f1"], None, "ctrl+bind+alt+bind+f1"),
    ("none", "mac", "switchToTabAtPosition", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "mac", "switchToTab5", &["command", "f5"], None, "command+bind+f5"),
    ("none", "mac", "importCollection", &["ctrl", "shift", "w"], None, "ctrl+bind+shift+bind+w"),
    ("none", "mac", "copyItem", &["3"], Some(KeyError::MissingModifier), "3"),
    ("none", "mac", "switchToTab7", &["ctrl", "alt", "shift", "y"], None, "ctrl+bind+alt+bind+shift+bind+y"),
    ("none", "mac", "switchToLastTab", &["command", "alt", "shift", "w"], None, "command+bind+alt+bind+shift+bind+w"),
    ("none", "mac", "sendRequest", &["command", "f"], Some(KeyError::Duplicate), "command+bind+f"),
    ("none", "mac", "closeAllTabs", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "mac", "switchToTab4", &["alt", "f", "\\"], Some(KeyError::MultipleKeys), "alt+bind+f+bind+\\"),
    ("none", "mac", "switchToTab5", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("none", "mac", "switchToTab4", &["ctrl", "command", "["], None, "ctrl+bind+command+bind+["),
    ("none", "mac", "switchToPreviousTab", &["command", "shift", "f1"], None, "command+bind+shift+bind+f1"),
    ("none", "mac", "openTerminal", &["3"], Some(KeyError::MissingModifier), "3"),
    ("none", "mac", "closeAllTabs", &["shift", "f1"], None, "shift+bind+f1"),
    ("none", "mac", "globalSearch", &["alt", "f"], None, "alt+bind+f"),
    ("none", "mac", "sidebarSearch", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "switchToPreviousTab", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("none", "mac", "sendRequest", &["alt", "y"], None, "alt+bind+y"),
    ("none", "mac", "globalSearch", &["command", "\\"], Some(KeyError::Duplicate), "command+bind+\\"),
    ("none", "mac", "prettify", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "switchToTab7", &["ctrl", "3", "space"], Some(KeyError::MultipleKeys), "ctrl+bind+3+bind+space"),
    ("none", "mac", "closeBruno", &["q"], Some(KeyError::MissingModifier), "q"),
    ("none", "mac", "save", &["ctrl", "alt", "q"], None, "ctrl+bind+alt+bind+q"),
    ("none", "mac", "collapseSidebar", &["shift", "s"], None, "shift+bind+s"),
    ("none", "mac", "openPreferences", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "triggerAutocomplete", &["alt", "space"], None, "alt+bind+space"),
    ("none", "mac", "switchToPreviousTab", &["command", "alt", "shift", "-"], None, "command+bind+alt+bind+shift+bind+-"),
    ("none", "mac", "newRequest", &["f1"], None, "f1"),
    ("none", "mac", "moveTabRight", &["q"], Some(KeyError::MissingModifier), "q"),
    ("none", "mac", "renameItem", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("none", "mac", "switchToTab7", &["ctrl", "shift", "f12"], None, "ctrl+bind+shift+bind+f12"),
    ("none", "mac", "closeAllTabs", &["ctrl", "command", "alt", "shift", "["], None, "ctrl+bind+command+bind+alt+bind+shift+bind+["),
    ("none", "mac", "cloneItem", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("none", "mac", "switchToTab1", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "switchToTab4", &["ctrl", "command", "9", "tab"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+9+bind+tab"),
    ("none", "mac", "moveTabLeft", &["shift", "-"], None, "shift+bind+-"),
    ("none", "mac", "sendRequest", &["command", "alt", "shift"], Some(KeyError::OnlyModifiers), "command+bind+alt+bind+shift"),
    ("none", "mac", "resetZoom", &["alt", "f1"], None, "alt+bind+f1"),
    ("none", "mac", "switchToTab8", &["ctrl", "command", "["], None, "ctrl+bind+command+bind+["),
    ("none", "mac", "switchToPreviousTab", &["alt", "shift", "y"], None, "alt+bind+shift+bind+y"),
    ("none", "mac", "switchToTab4", &["ctrl", "3"], None, "ctrl+bind+3"),
    ("none", "mac", "switchToTab2", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "closeBruno", &["alt", "shift", "y"], None, "alt+bind+shift+bind+y"),
    ("none", "mac", "switchToTab4", &["ctrl", "command", "y"], None, "ctrl+bind+command+bind+y"),
    ("none", "mac", "closeTab", &["ctrl", "[", "s"], Some(KeyError::MultipleKeys), "ctrl+bind+[+bind+s"),
    ("none", "mac", "moveTabRight", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "openCollection", &["alt", "shift", "9"], None, "alt+bind+shift+bind+9"),
    ("none", "mac", "switchToPreviousTab", &["command", "delete", "delete"], None, "command+bind+delete"),
    ("none", "mac", "newRequest", &["command", "alt", "shift", "\\"], None, "command+bind+alt+bind+shift+bind+\\"),
    ("none", "mac", "prettify", &["ctrl", "alt", "shift", "\\", "f5"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+shift+bind+\\+bind+f5"),
    ("none", "mac", "triggerAutocomplete", &["[", "q"], Some(KeyError::MissingModifier), "[+bind+q"),
    ("none", "mac", "saveAllWorkspace", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "mac", "switchToNextTab", &["ctrl", "shift", "f12"], None, "ctrl+bind+shift+bind+f12"),
    ("none", "mac", "copyItem", &["3", "["], Some(KeyError::MissingModifier), "3+bind+["),
    ("none", "mac", "cloneItem", &["ctrl", "shift", "delete"], None, "ctrl+bind+shift+bind+delete"),
    ("none", "mac", "renameItem", &["shift", "space"], None, "shift+bind+space"),
    ("none", "mac", "zoomOut", &["alt", "shift", "w", "9"], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+w+bind+9"),
    ("none", "mac", "openPreferences", &["command", "alt", "3"], None, "command+bind+alt+bind+3"),
    ("none", "mac", "switchToPreviousTab", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("none", "mac", "globalSearch", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("none", "mac", "saveAllWorkspace", &["command", "-"], Some(KeyError::Duplicate), "command+bind+-"),
    ("none", "mac", "openPreferences", &["command", "alt", "shift", "\\"], None, "command+bind+alt+bind+shift+bind+\\"),
    ("none", "mac", "switchToNextTab", &["alt", "delete", "f5"], Some(KeyError::MultipleKeys), "alt+bind+delete+bind+f5"),
    ("none", "mac", "cloneItem", &["ctrl", "command"], Some(KeyError::OnlyModifiers), "ctrl+bind+command"),
    ("none", "mac", "saveAllWorkspace", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "zoomIn", &["ctrl", "command", "alt", "f12"], None, "ctrl+bind+command+bind+alt+bind+f12"),
    ("none", "mac", "pasteItem", &["shift", "f"], None, "shift+bind+f"),
    ("none", "mac", "switchToTab3", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "mac", "switchToTab1", &["ctrl", "command", "alt", "space"], None, "ctrl+bind+command+bind+alt+bind+space"),
    ("none", "mac", "sidebarSearch", &["ctrl", "command"], Some(KeyError::OnlyModifiers), "ctrl+bind+command"),
    ("none", "mac", "openTerminal", &["ctrl", "alt", "w", "\\"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+w+bind+\\"),
    ("none", "mac", "switchToTab2", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("none", "mac", "moveTabLeft", &["alt", "y"], None, "alt+bind+y"),
    ("none", "mac", "switchToTab7", &["y"], Some(KeyError::MissingModifier), "y"),
    ("none", "mac", "switchToTab4", &["shift", "["], None, "shift+bind+["),
    ("none", "mac", "switchToTab6", &["alt", "f12"], None, "alt+bind+f12"),
    ("none", "mac", "saveAllTabs", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "pasteItem", &["shift", "delete", "["], Some(KeyError::MultipleKeys), "shift+bind+delete+bind+["),
    ("none", "mac", "switchToTab3", &["alt", "delete", "s"], Some(KeyError::MultipleKeys), "alt+bind+delete+bind+s"),
    ("none", "mac", "openTerminal", &["ctrl", "3"], None, "ctrl+bind+3"),
    ("none", "mac", "save", &["command", "\\", "y"], Some(KeyError::MultipleKeys), "command+bind+\\+bind+y"),
    ("none", "mac", "copyItem", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "switchToPreviousTab", &["ctrl", "command"], Some(KeyError::OnlyModifiers), "ctrl+bind+command"),
    ("none", "mac", "zoomOut", &["ctrl", "s"], None, "ctrl+bind+s"),
    ("none", "mac", "switchToTab5", &["command", "-", "f12"], Some(KeyError::MultipleKeys), "command+bind+-+bind+f12"),
    ("none", "mac", "renameItem", &["ctrl", "alt", "9"], None, "ctrl+bind+alt+bind+9"),
    ("none", "mac", "newRequest", &["ctrl", "alt", "9", "9"], None, "ctrl+bind+alt+bind+9"),
    ("none", "mac", "switchToTab3", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("none", "mac", "closeAllTabs", &["3"], Some(KeyError::MissingModifier), "3"),
    ("none", "mac", "switchToTab5", &["y"], Some(KeyError::MissingModifier), "y"),
    ("none", "mac", "resetZoom", &["ctrl", "command", "shift", "3", "3"], None, "ctrl+bind+command+bind+shift+bind+3"),
    ("none", "mac", "switchToPreviousTab", &["ctrl", "alt", "shift", "s", "y"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+shift+bind+s+bind+y"),
    ("none", "mac", "openPreferences", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "mac", "openPreferences", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("none", "mac", "sidebarSearch", &["command", "-", "delete"], Some(KeyError::MultipleKeys), "command+bind+-+bind+delete"),
    ("none", "mac", "closeTab", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "mac", "saveAllWorkspace", &["command", "shift", "delete"], None, "command+bind+shift+bind+delete"),
    ("none", "mac", "newRequest", &["shift", "\\"], None, "shift+bind+\\"),
    ("none", "mac", "closeTab", &["command", "space"], Some(KeyError::Reserved), "command+bind+space"),
    ("none", "mac", "switchToNextTab", &["command", "shift", "y"], None, "command+bind+shift+bind+y"),
    ("none", "mac", "sidebarSearch", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "mac", "saveAllTabs", &["ctrl", "command", "y"], None, "ctrl+bind+command+bind+y"),
    ("none", "mac", "switchToNextTab", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "prettify", &["ctrl", "command", "\\"], None, "ctrl+bind+command+bind+\\"),
    ("none", "mac", "globalSearch", &["ctrl", "alt", "3"], None, "ctrl+bind+alt+bind+3"),
    ("none", "mac", "closeAllTabs", &["-", "command"], Some(KeyError::Duplicate), "command+bind+-"),
    ("none", "mac", "save", &["ctrl", "[", "\\"], Some(KeyError::MultipleKeys), "ctrl+bind+[+bind+\\"),
    ("none", "mac", "switchToLastTab", &["s"], Some(KeyError::MissingModifier), "s"),
    ("none", "mac", "triggerAutocomplete", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "mac", "switchToTab5", &["f"], Some(KeyError::MissingModifier), "f"),
    ("none", "mac", "saveAllWorkspace", &["\\"], Some(KeyError::MissingModifier), "\\"),
    ("none", "mac", "collapseSidebar", &["ctrl", "alt", "shift", "f5"], None, "ctrl+bind+alt+bind+shift+bind+f5"),
    ("none", "mac", "pasteItem", &["command", "alt", "y"], None, "command+bind+alt+bind+y"),
    ("none", "mac", "save", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "mac", "switchToLastTab", &["ctrl", "q", "delete"], Some(KeyError::MultipleKeys), "ctrl+bind+q+bind+delete"),
    ("none", "mac", "sendRequest", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "mac", "pasteItem", &["9", "alt"], None, "alt+bind+9"),
    ("none", "mac", "cloneItem", &["ctrl", "command", "f12"], None, "ctrl+bind+command+bind+f12"),
    ("none", "mac", "zoomIn", &["alt", "f"], None, "alt+bind+f"),
    ("none", "mac", "sendRequest", &["alt", "-"], None, "alt+bind+-"),
    ("none", "mac", "importCollection", &["command", "-"], Some(KeyError::Duplicate), "command+bind+-"),
    ("none", "mac", "newRequest", &["command", "alt", "w"], None, "command+bind+alt+bind+w"),
    ("none", "mac", "switchToTab2", &["shift", "q"], None, "shift+bind+q"),
    ("none", "mac", "reopenLastClosedTab", &["ctrl", "alt", "w"], None, "ctrl+bind+alt+bind+w"),
    ("none", "mac", "editEnvironment", &["alt", "-"], None, "alt+bind+-"),
    ("none", "mac", "switchToTabAtPosition", &["command", "alt", "f"], None, "command+bind+alt+bind+f"),
    ("none", "mac", "zoomIn", &["command", "alt", "f1"], None, "command+bind+alt+bind+f1"),
    ("none", "mac", "sidebarSearch", &["space"], Some(KeyError::MissingModifier), "space"),
    ("none", "mac", "closeAllTabs", &["f12", "ctrl"], None, "ctrl+bind+f12"),
    ("none", "mac", "openCollection", &["f1"], None, "f1"),
    ("none", "mac", "switchToTab4", &["shift", "space"], None, "shift+bind+space"),
    ("none", "mac", "switchToNextTab", &["alt", "\\"], None, "alt+bind+\\"),
    ("none", "mac", "moveTabRight", &["q"], Some(KeyError::MissingModifier), "q"),
    ("none", "mac", "renameItem", &["q"], Some(KeyError::MissingModifier), "q"),
    ("none", "mac", "saveAllWorkspace", &["command", "-"], Some(KeyError::Duplicate), "command+bind+-"),
    ("none", "mac", "importCollection", &["alt", "f5"], None, "alt+bind+f5"),
    ("none", "mac", "pasteItem", &["w", "space"], Some(KeyError::MissingModifier), "w+bind+space"),
    ("none", "mac", "moveTabLeft", &["ctrl", "command"], Some(KeyError::OnlyModifiers), "ctrl+bind+command"),
    ("none", "mac", "openCollection", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "switchToTab2", &["ctrl", "shift", "3"], None, "ctrl+bind+shift+bind+3"),
    ("none", "mac", "switchToTab5", &["command", "f"], Some(KeyError::Duplicate), "command+bind+f"),
    ("none", "mac", "saveAllWorkspace", &["["], Some(KeyError::MissingModifier), "["),
    ("none", "mac", "zoomIn", &["ctrl", "3"], None, "ctrl+bind+3"),
    ("none", "mac", "switchToTabAtPosition", &["9"], Some(KeyError::MissingModifier), "9"),
    ("none", "mac", "openPreferences", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "mac", "switchToTab2", &["shift", "9", "y"], Some(KeyError::MultipleKeys), "shift+bind+9+bind+y"),
    ("none", "mac", "newRequest", &["-", "f5"], Some(KeyError::MultipleKeys), "-+bind+f5"),
    ("none", "mac", "zoomOut", &["ctrl", "shift", "q"], None, "ctrl+bind+shift+bind+q"),
    ("none", "mac", "closeBruno", &["w", "w"], Some(KeyError::MissingModifier), "w"),
    ("none", "mac", "switchToTab7", &["ctrl", "s"], None, "ctrl+bind+s"),
    ("none", "mac", "switchToTab4", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "mac", "zoomIn", &["command", "space"], Some(KeyError::Reserved), "command+bind+space"),
    ("none", "mac", "switchToTab7", &["command", "alt", "-"], None, "command+bind+alt+bind+-"),
    ("none", "mac", "switchToLastTab", &["ctrl", "alt", "shift", "\\", "w"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+shift+bind+\\+bind+w"),
    ("none", "mac", "collapseSidebar", &["ctrl", "alt", "shift", "f"], None, "ctrl+bind+alt+bind+shift+bind+f"),
    ("none", "mac", "saveAllTabs", &["ctrl", "w"], None, "ctrl+bind+w"),
    ("none", "mac", "collapseSidebar", &["s"], Some(KeyError::MissingModifier), "s"),
    ("none", "mac", "closeBruno", &["command", "[", "f"], Some(KeyError::MultipleKeys), "command+bind+[+bind+f"),
    ("none", "mac", "renameItem", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "mac", "switchToTab3", &["ctrl", "alt", "delete", "delete"], None, "ctrl+bind+alt+bind+delete"),
    ("none", "mac", "closeTab", &["ctrl", "y"], None, "ctrl+bind+y"),
    ("none", "mac", "reopenLastClosedTab", &["ctrl", "f1"], None, "ctrl+bind+f1"),
    ("none", "mac", "copyItem", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "mac", "switchToTab6", &["shift", "q", "f"], Some(KeyError::MultipleKeys), "shift+bind+q+bind+f"),
    ("none", "mac", "cloneItem", &["y"], Some(KeyError::MissingModifier), "y"),
    ("none", "mac", "globalSearch", &["ctrl", "f1"], None, "ctrl+bind+f1"),
    ("none", "mac", "zoomIn", &["alt", "9"], None, "alt+bind+9"),
    ("none", "mac", "reopenLastClosedTab", &["ctrl", "command", "f", "f5"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+f+bind+f5"),
    ("none", "mac", "switchToTabAtPosition", &["delete"], Some(KeyError::MissingModifier), "delete"),
    ("none", "mac", "switchToTab2", &["command", "f"], Some(KeyError::Duplicate), "command+bind+f"),
    ("none", "mac", "switchToTab1", &["f1", "["], Some(KeyError::MultipleKeys), "f1+bind+["),
    ("none", "mac", "triggerAutocomplete", &["shift", "f12"], None, "shift+bind+f12"),
    ("none", "mac", "newRequest", &["command", "alt", "f", "f12"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+f+bind+f12"),
    ("none", "mac", "newRequest", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "mac", "switchToTab6", &["shift", "q", "f12"], Some(KeyError::MultipleKeys), "shift+bind+q+bind+f12"),
    ("none", "mac", "switchToTab3", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "switchToTab6", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("none", "mac", "saveAllWorkspace", &["9", "y"], Some(KeyError::MissingModifier), "9+bind+y"),
    ("none", "mac", "triggerAutocomplete", &["command", "alt", "y"], None, "command+bind+alt+bind+y"),
    ("none", "mac", "prettify", &["command", "alt", "shift", "delete"], None, "command+bind+alt+bind+shift+bind+delete"),
    ("none", "mac", "zoomIn", &["command", "shift", "f1"], None, "command+bind+shift+bind+f1"),
    ("none", "mac", "globalSearch", &["ctrl", "f12"], None, "ctrl+bind+f12"),
    ("none", "mac", "switchToTab7", &["alt", "f"], None, "alt+bind+f"),
    ("none", "mac", "zoomIn", &["-"], Some(KeyError::MissingModifier), "-"),
    ("none", "mac", "closeTab", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "mac", "cloneItem", &["ctrl", "3", "y"], Some(KeyError::MultipleKeys), "ctrl+bind+3+bind+y"),
    ("none", "mac", "globalSearch", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "mac", "zoomIn", &["ctrl", "y", "3"], Some(KeyError::MultipleKeys), "ctrl+bind+y+bind+3"),
    ("none", "mac", "sendRequest", &["shift", "y"], None, "shift+bind+y"),
    ("none", "mac", "switchToTab1", &["ctrl", "command", "\\"], None, "ctrl+bind+command+bind+\\"),
    ("none", "mac", "saveAllTabs", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("none", "mac", "moveTabRight", &["ctrl", "shift", "["], None, "ctrl+bind+shift+bind+["),
    ("none", "mac", "globalSearch", &["alt", "f1"], None, "alt+bind+f1"),
    ("none", "mac", "openTerminal", &["shift", "f5"], None, "shift+bind+f5"),
    ("none", "mac", "sendRequest", &["ctrl", "shift", "-"], None, "ctrl+bind+shift+bind+-"),
    ("none", "mac", "closeTab", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "mac", "closeAllTabs", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("none", "mac", "switchToNextTab", &["alt", "y"], None, "alt+bind+y"),
    ("none", "mac", "renameItem", &["f1", "delete"], Some(KeyError::MultipleKeys), "f1+bind+delete"),
    ("none", "mac", "switchToTab5", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("none", "mac", "pasteItem", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "mac", "switchToPreviousTab", &["ctrl", "shift", "\\"], None, "ctrl+bind+shift+bind+\\"),
    ("none", "mac", "cloneItem", &["9"], Some(KeyError::MissingModifier), "9"),
    ("none", "mac", "importCollection", &["command", "alt", "-"], None, "command+bind+alt+bind+-"),
    ("none", "mac", "moveTabLeft", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("none", "mac", "openCollection", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "mac", "openPreferences", &["ctrl", "command", "shift", "q"], None, "ctrl+bind+command+bind+shift+bind+q"),
    ("none", "mac", "zoomIn", &["ctrl", "f", "w"], Some(KeyError::MultipleKeys), "ctrl+bind+f+bind+w"),
    ("none", "mac", "closeBruno", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("none", "mac", "sendRequest", &["ctrl", "shift", "f1", "q"], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+f1+bind+q"),
    ("none", "mac", "collapseSidebar", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "mac", "switchToTab2", &["ctrl", "["], None, "ctrl+bind+["),
    ("none", "mac", "saveAllWorkspace", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "switchToTab7", &["ctrl", "command"], Some(KeyError::OnlyModifiers), "ctrl+bind+command"),
    ("none", "mac", "switchToNextTab", &["alt", "f1", "f1"], None, "alt+bind+f1"),
    ("none", "mac", "pasteItem", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "mac", "closeTab", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("none", "mac", "switchToTab1", &["alt", "delete"], None, "alt+bind+delete"),
    ("none", "mac", "moveTabLeft", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "switchToTab6", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("none", "mac", "closeTab", &["ctrl", "f"], None, "ctrl+bind+f"),
    ("none", "mac", "resetZoom", &["alt", "shift", "space"], None, "alt+bind+shift+bind+space"),
    ("none", "mac", "switchToTab6", &["9", "delete"], Some(KeyError::MissingModifier), "9+bind+delete"),
    ("none", "mac", "moveTabLeft", &["shift", "space"], None, "shift+bind+space"),
    ("none", "mac", "importCollection", &["-", "f12"], Some(KeyError::MultipleKeys), "-+bind+f12"),
    ("none", "mac", "newRequest", &["command", "["], Some(KeyError::Duplicate), "command+bind+["),
    ("none", "mac", "importCollection", &["delete", "f1"], Some(KeyError::MultipleKeys), "delete+bind+f1"),
    ("none", "mac", "closeTab", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("none", "mac", "zoomIn", &["command", "alt", "shift", "delete"], None, "command+bind+alt+bind+shift+bind+delete"),
    ("none", "mac", "cloneItem", &["w"], Some(KeyError::MissingModifier), "w"),
    ("none", "mac", "switchToNextTab", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "moveTabLeft", &["shift", "f5", "f5"], None, "shift+bind+f5"),
    ("none", "mac", "closeBruno", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "mac", "closeAllTabs", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "mac", "switchToLastTab", &["alt", "\\", "f5"], Some(KeyError::MultipleKeys), "alt+bind+\\+bind+f5"),
    ("none", "mac", "switchToNextTab", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "mac", "importCollection", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "mac", "collapseSidebar", &["shift", "3"], None, "shift+bind+3"),
    ("none", "mac", "resetZoom", &["alt", "\\"], None, "alt+bind+\\"),
    ("none", "mac", "saveAllTabs", &["ctrl", "y", "\\"], Some(KeyError::MultipleKeys), "ctrl+bind+y+bind+\\"),
    ("none", "mac", "prettify", &["command", "s", "f5"], Some(KeyError::MultipleKeys), "command+bind+s+bind+f5"),
    ("none", "mac", "openCollection", &["alt", "["], None, "alt+bind+["),
    ("none", "mac", "switchToTab8", &["ctrl", "command", "f12", "f"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+f12+bind+f"),
    ("none", "mac", "pasteItem", &["ctrl", "s"], None, "ctrl+bind+s"),
    ("none", "mac", "sendRequest", &["ctrl", "\\"], None, "ctrl+bind+\\"),
    ("none", "mac", "copyItem", &["command", "-"], Some(KeyError::Duplicate), "command+bind+-"),
    ("none", "mac", "switchToTab8", &["ctrl", "command", "space"], None, "ctrl+bind+command+bind+space"),
    ("none", "mac", "switchToTab2", &["command", "alt", "w"], None, "command+bind+alt+bind+w"),
    ("none", "mac", "switchToTab4", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("none", "mac", "openCollection", &["ctrl", "shift", "f1"], None, "ctrl+bind+shift+bind+f1"),
    ("none", "mac", "moveTabRight", &["ctrl", "command", "3"], None, "ctrl+bind+command+bind+3"),
    ("none", "mac", "changeLayout", &["shift", "\\", "-"], Some(KeyError::MultipleKeys), "shift+bind+\\+bind+-"),
    ("none", "mac", "importCollection", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "switchToTab8", &["y"], Some(KeyError::MissingModifier), "y"),
    ("none", "mac", "changeLayout", &["alt", "w"], None, "alt+bind+w"),
    ("none", "mac", "switchToTab4", &["command", "alt", "f1"], None, "command+bind+alt+bind+f1"),
    ("none", "mac", "switchToTab8", &["command", "shift", "w"], Some(KeyError::Duplicate), "command+bind+shift+bind+w"),
    ("none", "mac", "openPreferences", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("none", "mac", "copyItem", &["command", "space", "f5"], Some(KeyError::MultipleKeys), "command+bind+space+bind+f5"),
    ("none", "mac", "copyItem", &["ctrl", "delete"], None, "ctrl+bind+delete"),
    ("none", "mac", "switchToLastTab", &["command", "shift", "-"], None, "command+bind+shift+bind+-"),
    ("none", "mac", "editEnvironment", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("none", "mac", "save", &["-", "-"], Some(KeyError::MissingModifier), "-"),
    ("none", "mac", "sidebarSearch", &["ctrl", "shift", "delete", "3"], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+delete+bind+3"),
    ("none", "mac", "newRequest", &["shift", "q"], None, "shift+bind+q"),
    ("none", "mac", "switchToTab5", &["command", "alt", "s"], None, "command+bind+alt+bind+s"),
    ("none", "mac", "switchToTab5", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "mac", "openCollection", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "mac", "editEnvironment", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "mac", "switchToTab8", &["ctrl", "command", "shift", "delete"], None, "ctrl+bind+command+bind+shift+bind+delete"),
    ("none", "mac", "openCollection", &["ctrl", "space"], None, "ctrl+bind+space"),
    ("none", "mac", "renameItem", &["ctrl", "alt", "shift", "s", "space"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+shift+bind+s+bind+space"),
    ("none", "mac", "switchToTab2", &["alt", "space"], Some(KeyError::Duplicate), "alt+bind+space"),
    ("none", "mac", "resetZoom", &["9", "f12"], Some(KeyError::MultipleKeys), "9+bind+f12"),
    ("none", "mac", "switchToTabAtPosition", &["9"], Some(KeyError::MissingModifier), "9"),
    ("none", "mac", "closeAllTabs", &["ctrl", "command"], Some(KeyError::OnlyModifiers), "ctrl+bind+command"),
    ("none", "mac", "zoomOut", &["alt", "shift", "f1"], None, "alt+bind+shift+bind+f1"),
    ("none", "mac", "moveTabRight", &["alt", "shift", "3"], None, "alt+bind+shift+bind+3"),
    ("none", "mac", "switchToTab4", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "mac", "moveTabLeft", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "save", &["command", "shift", "f", "f5"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+f+bind+f5"),
    ("none", "mac", "switchToTab4", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "mac", "closeTab", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "mac", "openCollection", &["ctrl", "s"], None, "ctrl+bind+s"),
    ("none", "mac", "openCollection", &["shift", "-"], None, "shift+bind+-"),
    ("none", "mac", "globalSearch", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("none", "mac", "switchToTab5", &["shift", "f1"], None, "shift+bind+f1"),
    ("none", "mac", "switchToPreviousTab", &["ctrl", "-", "-"], None, "ctrl+bind+-"),
    ("none", "mac", "triggerAutocomplete", &["ctrl", "command", "s"], None, "ctrl+bind+command+bind+s"),
    ("none", "mac", "importCollection", &["ctrl", "3"], None, "ctrl+bind+3"),
    ("none", "mac", "newRequest", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("none", "mac", "sendRequest", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "mac", "openCollection", &["command", "shift", "f1"], None, "command+bind+shift+bind+f1"),
    ("none", "mac", "openCollection", &["alt", "shift", "w"], None, "alt+bind+shift+bind+w"),
    ("none", "mac", "switchToNextTab", &["command", "s"], Some(KeyError::Duplicate), "command+bind+s"),
    ("none", "mac", "switchToTab4", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "mac", "switchToTab4", &["command", "s"], Some(KeyError::Duplicate), "command+bind+s"),
    ("none", "mac", "triggerAutocomplete", &["\\", "3"], Some(KeyError::MissingModifier), "\\+bind+3"),
    ("none", "mac", "importCollection", &["alt", "f", "-"], Some(KeyError::MultipleKeys), "alt+bind+f+bind+-"),
    ("none", "mac", "globalSearch", &["-", "space"], Some(KeyError::MissingModifier), "-+bind+space"),
    ("none", "mac", "switchToTab6", &["alt", "[", "f"], Some(KeyError::MultipleKeys), "alt+bind+[+bind+f"),
    ("none", "mac", "openCollection", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("none", "mac", "resetZoom", &["ctrl", "alt", "w"], None, "ctrl+bind+alt+bind+w"),
    ("none", "mac", "moveTabRight", &["ctrl", "9"], None, "ctrl+bind+9"),
    ("none", "mac", "switchToTab3", &["command", "f12"], None, "command+bind+f12"),
    ("none", "mac", "saveAllTabs", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("none", "mac", "resetZoom", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "openTerminal", &["f", "f"], Some(KeyError::MissingModifier), "f"),
    ("none", "mac", "zoomIn", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "mac", "save", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "mac", "renameItem", &["command", "9"], Some(KeyError::Duplicate), "command+bind+9"),
    ("none", "mac", "saveAllWorkspace", &["["], Some(KeyError::MissingModifier), "["),
    ("none", "mac", "sidebarSearch", &["alt", "f5", "w"], Some(KeyError::MultipleKeys), "alt+bind+f5+bind+w"),
    ("none", "mac", "triggerAutocomplete", &["command", "alt", "\\"], None, "command+bind+alt+bind+\\"),
    ("none", "mac", "prettify", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "closeTab", &["ctrl", "shift", "f5"], None, "ctrl+bind+shift+bind+f5"),
    ("none", "mac", "zoomOut", &["alt", "shift", "3"], None, "alt+bind+shift+bind+3"),
    ("none", "mac", "switchToTabAtPosition", &["\\", "\\"], Some(KeyError::MissingModifier), "\\"),
    ("none", "mac", "newRequest", &["ctrl", "command", "alt", "shift", "s"], None, "ctrl+bind+command+bind+alt+bind+shift+bind+s"),
    ("none", "mac", "reopenLastClosedTab", &["ctrl", "shift", "space"], None, "ctrl+bind+shift+bind+space"),
    ("none", "mac", "sendRequest", &[], Some(KeyError::Empty), ""),
    ("none", "mac", "openTerminal", &["w"], Some(KeyError::MissingModifier), "w"),
    ("none", "mac", "renameItem", &["shift", "delete"], None, "shift+bind+delete"),
    ("none", "mac", "switchToTab8", &["-", "9"], Some(KeyError::MissingModifier), "-+bind+9"),
    ("none", "mac", "switchToTabAtPosition", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("none", "mac", "moveTabLeft", &["ctrl", "command", "y", "w"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+y+bind+w"),
    ("none", "mac", "prettify", &["ctrl", "9", "f5"], Some(KeyError::MultipleKeys), "ctrl+bind+9+bind+f5"),
    ("none", "mac", "collapseSidebar", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "mac", "globalSearch", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "mac", "saveAllWorkspace", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "mac", "newRequest", &["shift", "-"], None, "shift+bind+-"),
    ("none", "mac", "renameItem", &["command", "alt", "shift", "w"], None, "command+bind+alt+bind+shift+bind+w"),
    ("none", "mac", "switchToTab6", &["command", "w"], Some(KeyError::Duplicate), "command+bind+w"),
    ("none", "mac", "switchToTabAtPosition", &["command", "f5"], None, "command+bind+f5"),
    ("none", "mac", "openCollection", &["f12", "w"], Some(KeyError::MultipleKeys), "f12+bind+w"),
    ("none", "mac", "resetZoom", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("none", "mac", "copyItem", &["command", "alt", "s"], None, "command+bind+alt+bind+s"),
    ("none", "mac", "zoomOut", &["command", "alt", "-"], None, "command+bind+alt+bind+-"),
    ("none", "mac", "closeTab", &["ctrl", "alt", "\\"], None, "ctrl+bind+alt+bind+\\"),
    ("none", "mac", "switchToTab8", &["ctrl", "y"], None, "ctrl+bind+y"),
    ("none", "mac", "zoomIn", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "mac", "openPreferences", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "mac", "globalSearch", &["shift", "f1"], None, "shift+bind+f1"),
    ("none", "mac", "switchToTab6", &["shift", "delete"], None, "shift+bind+delete"),
    ("none", "mac", "switchToTabAtPosition", &["ctrl", "command", "alt", "\\"], None, "ctrl+bind+command+bind+alt+bind+\\"),
    ("none", "mac", "changeLayout", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("none", "mac", "saveAllTabs", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("none", "mac", "openTerminal", &["command", "alt", "f12"], None, "command+bind+alt+bind+f12"),
    ("none", "mac", "sendRequest", &["f1"], None, "f1"),
    ("none", "mac", "switchToTab4", &["ctrl", "alt", "shift", "q", "f12"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+shift+bind+q+bind+f12"),
    ("none", "mac", "switchToTab6", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "mac", "zoomOut", &["y"], Some(KeyError::MissingModifier), "y"),
    ("none", "mac", "reopenLastClosedTab", &["command", "-"], Some(KeyError::Duplicate), "command+bind+-"),
    ("none", "mac", "switchToTab6", &["ctrl", "alt", "space", "space"], None, "ctrl+bind+alt+bind+space"),
    ("none", "mac", "save", &["shift", "q", "["], Some(KeyError::MultipleKeys), "shift+bind+q+bind+["),
    ("none", "mac", "editEnvironment", &["ctrl", "3", "["], Some(KeyError::MultipleKeys), "ctrl+bind+3+bind+["),
    ("none", "mac", "moveTabLeft", &["command", "y", "9"], Some(KeyError::MultipleKeys), "command+bind+y+bind+9"),
    ("none", "mac", "switchToTab6", &["\\", "s"], Some(KeyError::MissingModifier), "\\+bind+s"),
    ("none", "mac", "reopenLastClosedTab", &["shift", "f5"], None, "shift+bind+f5"),
    ("none", "mac", "pasteItem", &["f12"], Some(KeyError::Reserved), "f12"),
    ("none", "mac", "openPreferences", &["ctrl", "command", "alt", "f5", "f1"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+alt+bind+f5+bind+f1"),
    ("none", "mac", "moveTabLeft", &["ctrl", "command", "alt", "q"], None, "ctrl+bind+command+bind+alt+bind+q"),
    ("none", "mac", "triggerAutocomplete", &["ctrl", "y"], None, "ctrl+bind+y"),
    ("none", "mac", "switchToLastTab", &["ctrl", "["], None, "ctrl+bind+["),
    ("none", "mac", "globalSearch", &["alt", "shift", "q"], None, "alt+bind+shift+bind+q"),
    ("none", "mac", "zoomOut", &["shift", "f"], None, "shift+bind+f"),
    ("none", "mac", "switchToNextTab", &["ctrl", "\\"], None, "ctrl+bind+\\"),
    ("none", "mac", "save", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("none", "mac", "saveAllWorkspace", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "mac", "globalSearch", &["ctrl", "f1", "\\"], Some(KeyError::MultipleKeys), "ctrl+bind+f1+bind+\\"),
    ("none", "mac", "newRequest", &["ctrl", "command", "shift", "w"], None, "ctrl+bind+command+bind+shift+bind+w"),
    ("none", "mac", "openCollection", &["ctrl", "alt", "shift", "f"], None, "ctrl+bind+alt+bind+shift+bind+f"),
    ("none", "mac", "switchToTab4", &["ctrl", "command", "alt", "-"], None, "ctrl+bind+command+bind+alt+bind+-"),
    ("none", "mac", "globalSearch", &["f12"], Some(KeyError::Reserved), "f12"),
    ("none", "mac", "zoomIn", &["ctrl", "["], None, "ctrl+bind+["),
    ("none", "mac", "switchToTab3", &["ctrl", "command", "alt", "f5", "w"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+alt+bind+f5+bind+w"),
    ("none", "mac", "openCollection", &["command", "3"], Some(KeyError::Duplicate), "command+bind+3"),
    ("none", "mac", "zoomIn", &["ctrl", "command", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+alt"),
    ("none", "mac", "saveAllWorkspace", &["alt", "f1"], None, "alt+bind+f1"),
    ("none", "mac", "reopenLastClosedTab", &["ctrl", "["], None, "ctrl+bind+["),
    ("none", "mac", "newRequest", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "mac", "importCollection", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "mac", "reopenLastClosedTab", &["command", "f12", "f1"], Some(KeyError::MultipleKeys), "command+bind+f12+bind+f1"),
    ("none", "mac", "reopenLastClosedTab", &["alt", "9"], None, "alt+bind+9"),
    ("none", "mac", "moveTabRight", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "mac", "switchToNextTab", &["ctrl", "command", "space"], None, "ctrl+bind+command+bind+space"),
    ("none", "mac", "saveAllWorkspace", &["alt", "shift", "9"], None, "alt+bind+shift+bind+9"),
    ("none", "windows", "cloneItem", &["shift", "q", "9"], Some(KeyError::MultipleKeys), "shift+bind+q+bind+9"),
    ("none", "windows", "globalSearch", &["q"], Some(KeyError::MissingModifier), "q"),
    ("none", "windows", "switchToLastTab", &["alt", "3", "9"], Some(KeyError::MultipleKeys), "alt+bind+3+bind+9"),
    ("none", "windows", "switchToTab7", &["alt", "f5"], None, "alt+bind+f5"),
    ("none", "windows", "openCollection", &["9"], Some(KeyError::MissingModifier), "9"),
    ("none", "windows", "switchToTab8", &["shift", "\\"], None, "shift+bind+\\"),
    ("none", "windows", "editEnvironment", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "editEnvironment", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("none", "windows", "switchToTab4", &["-"], Some(KeyError::MissingModifier), "-"),
    ("none", "windows", "zoomOut", &["ctrl", "alt", "y"], None, "ctrl+bind+alt+bind+y"),
    ("none", "windows", "prettify", &["ctrl", "delete", "-"], Some(KeyError::MultipleKeys), "ctrl+bind+delete+bind+-"),
    ("none", "windows", "switchToTab3", &["command", "alt", "shift", "f1"], None, "command+bind+alt+bind+shift+bind+f1"),
    ("none", "windows", "zoomOut", &["ctrl", "shift", "-"], None, "ctrl+bind+shift+bind+-"),
    ("none", "windows", "moveTabRight", &["\\"], Some(KeyError::MissingModifier), "\\"),
    ("none", "windows", "zoomOut", &["ctrl", "alt", "f", "\\"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+f+bind+\\"),
    ("none", "windows", "prettify", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "windows", "switchToTab5", &["shift", "f5"], None, "shift+bind+f5"),
    ("none", "windows", "cloneItem", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "switchToLastTab", &["ctrl", "command", "alt", "shift", "y"], None, "ctrl+bind+command+bind+alt+bind+shift+bind+y"),
    ("none", "windows", "resetZoom", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "windows", "changeLayout", &["ctrl", "command", "space", "f5"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+space+bind+f5"),
    ("none", "windows", "zoomIn", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "windows", "renameItem", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "windows", "changeLayout", &["ctrl", "delete"], None, "ctrl+bind+delete"),
    ("none", "windows", "closeTab", &["ctrl", "-"], Some(KeyError::Duplicate), "ctrl+bind+-"),
    ("none", "windows", "switchToNextTab", &["alt", "f1", "q"], Some(KeyError::MultipleKeys), "alt+bind+f1+bind+q"),
    ("none", "windows", "pasteItem", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "windows", "sendRequest", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "windows", "reopenLastClosedTab", &["command", "f5"], None, "command+bind+f5"),
    ("none", "windows", "sidebarSearch", &["alt", "shift", "3"], None, "alt+bind+shift+bind+3"),
    ("none", "windows", "save", &["alt", "\\"], None, "alt+bind+\\"),
    ("none", "windows", "openPreferences", &["command", "shift", "f"], None, "command+bind+shift+bind+f"),
    ("none", "windows", "openCollection", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "changeLayout", &["ctrl", "command", "alt", "3", "space"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+alt+bind+3+bind+space"),
    ("none", "windows", "prettify", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("none", "windows", "closeAllTabs", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "windows", "saveAllWorkspace", &["alt", "shift", "-", "space"], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+-+bind+space"),
    ("none", "windows", "closeTab", &["\\", "w"], Some(KeyError::MissingModifier), "\\+bind+w"),
    ("none", "windows", "sendRequest", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("none", "windows", "switchToTab1", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("none", "windows", "globalSearch", &["-", "\\"], Some(KeyError::MissingModifier), "-+bind+\\"),
    ("none", "windows", "cloneItem", &["ctrl", "shift", "-", "9"], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+-+bind+9"),
    ("none", "windows", "switchToTab7", &["ctrl", "command"], Some(KeyError::OnlyModifiers), "ctrl+bind+command"),
    ("none", "windows", "switchToTab8", &["f5"], None, "f5"),
    ("none", "windows", "prettify", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "windows", "globalSearch", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("none", "windows", "changeLayout", &["command", "space"], Some(KeyError::MissingModifier), "command+bind+space"),
    ("none", "windows", "copyItem", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "windows", "triggerAutocomplete", &["ctrl", "-"], Some(KeyError::Duplicate), "ctrl+bind+-"),
    ("none", "windows", "renameItem", &["command", "q"], Some(KeyError::MissingModifier), "command+bind+q"),
    ("none", "windows", "saveAllWorkspace", &["ctrl", "alt", "\\"], None, "ctrl+bind+alt+bind+\\"),
    ("none", "windows", "collapseSidebar", &["ctrl", "shift", "y"], None, "ctrl+bind+shift+bind+y"),
    ("none", "windows", "closeAllTabs", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "importCollection", &["command", "3"], Some(KeyError::MissingModifier), "command+bind+3"),
    ("none", "windows", "saveAllWorkspace", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "windows", "reopenLastClosedTab", &["-"], Some(KeyError::MissingModifier), "-"),
    ("none", "windows", "closeAllTabs", &["ctrl", "alt", "shift", "space"], None, "ctrl+bind+alt+bind+shift+bind+space"),
    ("none", "windows", "prettify", &["ctrl", "alt", "f1"], None, "ctrl+bind+alt+bind+f1"),
    ("none", "windows", "closeBruno", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "windows", "switchToTab6", &["ctrl", "command", "alt", "\\"], None, "ctrl+bind+command+bind+alt+bind+\\"),
    ("none", "windows", "switchToTab7", &["3", "w"], Some(KeyError::MissingModifier), "3+bind+w"),
    ("none", "windows", "resetZoom", &["command", "shift", "w"], None, "command+bind+shift+bind+w"),
    ("none", "windows", "resetZoom", &["shift", "["], None, "shift+bind+["),
    ("none", "windows", "renameItem", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "windows", "switchToTab7", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("none", "windows", "closeAllTabs", &["command", "shift", "f12"], None, "command+bind+shift+bind+f12"),
    ("none", "windows", "sendRequest", &["alt", "delete", "f1"], Some(KeyError::MultipleKeys), "alt+bind+delete+bind+f1"),
    ("none", "windows", "changeLayout", &["command", "shift", "y", "q"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+y+bind+q"),
    ("none", "windows", "switchToNextTab", &["shift", "q"], None, "shift+bind+q"),
    ("none", "windows", "closeBruno", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "windows", "changeLayout", &["alt", "3"], None, "alt+bind+3"),
    ("none", "windows", "sendRequest", &["\\"], Some(KeyError::MissingModifier), "\\"),
    ("none", "windows", "switchToTab7", &["ctrl", "command", "f5"], None, "ctrl+bind+command+bind+f5"),
    ("none", "windows", "switchToTab3", &["shift", "space"], None, "shift+bind+space"),
    ("none", "windows", "renameItem", &["ctrl", "f12"], None, "ctrl+bind+f12"),
    ("none", "windows", "zoomOut", &["ctrl", "command", "shift", "["], None, "ctrl+bind+command+bind+shift+bind+["),
    ("none", "windows", "sendRequest", &["shift", "space"], None, "shift+bind+space"),
    ("none", "windows", "resetZoom", &["q"], Some(KeyError::MissingModifier), "q"),
    ("none", "windows", "switchToTab6", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("none", "windows", "saveAllTabs", &["ctrl", "s"], Some(KeyError::Duplicate), "ctrl+bind+s"),
    ("none", "windows", "moveTabLeft", &["command", "s"], Some(KeyError::MissingModifier), "command+bind+s"),
    ("none", "windows", "reopenLastClosedTab", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "saveAllTabs", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "windows", "newRequest", &["[", "w"], Some(KeyError::MissingModifier), "[+bind+w"),
    ("none", "windows", "closeTab", &["y"], Some(KeyError::MissingModifier), "y"),
    ("none", "windows", "switchToTab3", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "windows", "switchToTab1", &["ctrl", "alt", "shift", "f12", "9"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+shift+bind+f12+bind+9"),
    ("none", "windows", "openTerminal", &["ctrl", "command", "shift", "y"], None, "ctrl+bind+command+bind+shift+bind+y"),
    ("none", "windows", "copyItem", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "windows", "switchToLastTab", &["f5", "f12"], Some(KeyError::MultipleKeys), "f5+bind+f12"),
    ("none", "windows", "switchToTab2", &["command", "q"], Some(KeyError::MissingModifier), "command+bind+q"),
    ("none", "windows", "switchToPreviousTab", &["command", "alt", "f12", "9"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+f12+bind+9"),
    ("none", "windows", "moveTabLeft", &["ctrl", "alt", "shift", "f12"], None, "ctrl+bind+alt+bind+shift+bind+f12"),
    ("none", "windows", "triggerAutocomplete", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "windows", "switchToNextTab", &["command", "f"], Some(KeyError::MissingModifier), "command+bind+f"),
    ("none", "windows", "switchToTab3", &["f1"], Some(KeyError::Reserved), "f1"),
    ("none", "windows", "zoomOut", &["ctrl", "\\"], Some(KeyError::Duplicate), "ctrl+bind+\\"),
    ("none", "windows", "pasteItem", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "windows", "closeBruno", &["command", "space", "w"], Some(KeyError::MissingModifier), "command+bind+space+bind+w"),
    ("none", "windows", "globalSearch", &["command", "shift", "q"], None, "command+bind+shift+bind+q"),
    ("none", "windows", "renameItem", &["alt", "f5"], None, "alt+bind+f5"),
    ("none", "windows", "saveAllTabs", &["f12", "f"], Some(KeyError::MultipleKeys), "f12+bind+f"),
    ("none", "windows", "openTerminal", &["alt", "shift", "f5", "q"], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+f5+bind+q"),
    ("none", "windows", "moveTabRight", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "cloneItem", &["f5"], None, "f5"),
    ("none", "windows", "openCollection", &["alt", "shift", "space"], None, "alt+bind+shift+bind+space"),
    ("none", "windows", "closeBruno", &["ctrl", "command", "alt", "shift", "f12"], None, "ctrl+bind+command+bind+alt+bind+shift+bind+f12"),
    ("none", "windows", "renameItem", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "windows", "switchToPreviousTab", &["ctrl", "command", "f"], None, "ctrl+bind+command+bind+f"),
    ("none", "windows", "newRequest", &["ctrl", "-"], Some(KeyError::Duplicate), "ctrl+bind+-"),
    ("none", "windows", "switchToTab2", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "windows", "openCollection", &["command", "h"], Some(KeyError::MissingModifier), "command+bind+h"),
    ("none", "windows", "switchToTab4", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "windows", "zoomOut", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("none", "windows", "zoomOut", &["ctrl", "alt", "shift", "f"], None, "ctrl+bind+alt+bind+shift+bind+f"),
    ("none", "windows", "renameItem", &["command", "3"], Some(KeyError::MissingModifier), "command+bind+3"),
    ("none", "windows", "switchToPreviousTab", &["alt", "\\", "y"], Some(KeyError::MultipleKeys), "alt+bind+\\+bind+y"),
    ("none", "windows", "moveTabLeft", &["shift", "y"], None, "shift+bind+y"),
    ("none", "windows", "openCollection", &["alt", "shift", "9"], None, "alt+bind+shift+bind+9"),
    ("none", "windows", "newRequest", &["f5"], None, "f5"),
    ("none", "windows", "switchToTabAtPosition", &["shift", "y"], None, "shift+bind+y"),
    ("none", "windows", "switchToNextTab", &["shift", "y", "9"], Some(KeyError::MultipleKeys), "shift+bind+y+bind+9"),
    ("none", "windows", "switchToTab2", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("none", "windows", "cloneItem", &["w", "w"], Some(KeyError::MissingModifier), "w"),
    ("none", "windows", "switchToTab1", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "windows", "switchToTab6", &["ctrl", "9", "f5"], Some(KeyError::MultipleKeys), "ctrl+bind+9+bind+f5"),
    ("none", "windows", "prettify", &["ctrl", "alt", "shift", "f"], None, "ctrl+bind+alt+bind+shift+bind+f"),
    ("none", "windows", "pasteItem", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "windows", "newRequest", &["ctrl", "command", "alt", "shift", "f", "space"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+alt+bind+shift+bind+f+bind+space"),
    ("none", "windows", "collapseSidebar", &["shift", "y"], None, "shift+bind+y"),
    ("none", "windows", "moveTabRight", &["alt", "shift", "3"], None, "alt+bind+shift+bind+3"),
    ("none", "windows", "importCollection", &["command", "["], Some(KeyError::MissingModifier), "command+bind+["),
    ("none", "windows", "switchToLastTab", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("none", "windows", "openTerminal", &["-"], Some(KeyError::MissingModifier), "-"),
    ("none", "windows", "closeTab", &["ctrl", "alt", "\\"], None, "ctrl+bind+alt+bind+\\"),
    ("none", "windows", "sendRequest", &["command", "s"], Some(KeyError::MissingModifier), "command+bind+s"),
    ("none", "windows", "copyItem", &["command", "shift", "\\"], None, "command+bind+shift+bind+\\"),
    ("none", "windows", "moveTabLeft", &["ctrl", "f1"], None, "ctrl+bind+f1"),
    ("none", "windows", "switchToTab1", &["command", "f5"], None, "command+bind+f5"),
    ("none", "windows", "save", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "collapseSidebar", &["ctrl", "alt", "shift", "f"], None, "ctrl+bind+alt+bind+shift+bind+f"),
    ("none", "windows", "triggerAutocomplete", &["ctrl", "command", "shift", "[", "f1"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+shift+bind+[+bind+f1"),
    ("none", "windows", "newRequest", &["9", "command"], Some(KeyError::MissingModifier), "command+bind+9"),
    ("none", "windows", "switchToTab6", &["ctrl", "space", "["], Some(KeyError::MultipleKeys), "ctrl+bind+space+bind+["),
    ("none", "windows", "triggerAutocomplete", &["ctrl", "command", "alt", "q"], None, "ctrl+bind+command+bind+alt+bind+q"),
    ("none", "windows", "reopenLastClosedTab", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "windows", "openCollection", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("none", "windows", "newRequest", &["alt", "shift", "y"], None, "alt+bind+shift+bind+y"),
    ("none", "windows", "closeBruno", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "windows", "openCollection", &["shift", "q"], None, "shift+bind+q"),
    ("none", "windows", "switchToTab4", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "windows", "editEnvironment", &["ctrl", "-"], Some(KeyError::Duplicate), "ctrl+bind+-"),
    ("none", "windows", "openPreferences", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("none", "windows", "sendRequest", &["ctrl", "-", "["], Some(KeyError::MultipleKeys), "ctrl+bind+-+bind+["),
    ("none", "windows", "closeBruno", &["shift", "f5"], None, "shift+bind+f5"),
    ("none", "windows", "closeTab", &["alt", "shift", "s", "delete"], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+s+bind+delete"),
    ("none", "windows", "saveAllTabs", &["alt", "f12"], None, "alt+bind+f12"),
    ("none", "windows", "switchToTab1", &["ctrl", "alt", "f5"], None, "ctrl+bind+alt+bind+f5"),
    ("none", "windows", "reopenLastClosedTab", &["space", "f1"], Some(KeyError::MultipleKeys), "space+bind+f1"),
    ("none", "windows", "globalSearch", &["s"], Some(KeyError::MissingModifier), "s"),
    ("none", "windows", "prettify", &["ctrl", "command", "shift", "-"], None, "ctrl+bind+command+bind+shift+bind+-"),
    ("none", "windows", "prettify", &["shift", "space"], None, "shift+bind+space"),
    ("none", "windows", "moveTabLeft", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("none", "windows", "resetZoom", &["["], Some(KeyError::MissingModifier), "["),
    ("none", "windows", "closeBruno", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("none", "windows", "triggerAutocomplete", &["ctrl", "command", "alt", "3", "3"], None, "ctrl+bind+command+bind+alt+bind+3"),
    ("none", "windows", "switchToNextTab", &["command", "alt", "space"], None, "command+bind+alt+bind+space"),
    ("none", "windows", "changeLayout", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "windows", "switchToTab7", &["ctrl", "alt", "w"], None, "ctrl+bind+alt+bind+w"),
    ("none", "windows", "collapseSidebar", &["command", "f12", "3"], Some(KeyError::MultipleKeys), "command+bind+f12+bind+3"),
    ("none", "windows", "switchToTab8", &["command", "alt", "shift", "3", "q"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+shift+bind+3+bind+q"),
    ("none", "windows", "copyItem", &["ctrl", "command", "alt", "shift", "f5"], None, "ctrl+bind+command+bind+alt+bind+shift+bind+f5"),
    ("none", "windows", "importCollection", &["command", "alt", "shift"], Some(KeyError::OnlyModifiers), "command+bind+alt+bind+shift"),
    ("none", "windows", "switchToTab8", &["ctrl", "command", "shift", "s", "y"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+shift+bind+s+bind+y"),
    ("none", "windows", "switchToTab8", &["f12"], Some(KeyError::Reserved), "f12"),
    ("none", "windows", "closeTab", &["shift", "\\"], None, "shift+bind+\\"),
    ("none", "windows", "closeBruno", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("none", "windows", "resetZoom", &["command", "shift", "w"], None, "command+bind+shift+bind+w"),
    ("none", "windows", "switchToLastTab", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "zoomIn", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("none", "windows", "changeLayout", &["shift", "w"], None, "shift+bind+w"),
    ("none", "windows", "importCollection", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("none", "windows", "openTerminal", &["f5", "\\"], Some(KeyError::MultipleKeys), "f5+bind+\\"),
    ("none", "windows", "zoomIn", &["alt", "f"], None, "alt+bind+f"),
    ("none", "windows", "closeTab", &["s", "space"], Some(KeyError::MissingModifier), "s+bind+space"),
    ("none", "windows", "zoomIn", &["ctrl", "alt", "f12", "3"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+f12+bind+3"),
    ("none", "windows", "cloneItem", &["alt", "["], None, "alt+bind+["),
    ("none", "windows", "sidebarSearch", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "windows", "openTerminal", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "windows", "switchToTab2", &["ctrl", "command", "-"], None, "ctrl+bind+command+bind+-"),
    ("none", "windows", "newRequest", &["command", "alt", "shift"], Some(KeyError::OnlyModifiers), "command+bind+alt+bind+shift"),
    ("none", "windows", "cloneItem", &["w", "3"], Some(KeyError::MissingModifier), "w+bind+3"),
    ("none", "windows", "saveAllTabs", &["ctrl", "shift", "\\"], None, "ctrl+bind+shift+bind+\\"),
    ("none", "windows", "cloneItem", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "windows", "moveTabRight", &["alt", "f12", "3"], Some(KeyError::MultipleKeys), "alt+bind+f12+bind+3"),
    ("none", "windows", "switchToTab5", &["[", "9"], Some(KeyError::MissingModifier), "[+bind+9"),
    ("none", "windows", "openCollection", &["command", "\\"], Some(KeyError::MissingModifier), "command+bind+\\"),
    ("none", "windows", "cloneItem", &["y", "z"], Some(KeyError::MissingModifier), "y+bind+z"),
    ("none", "windows", "switchToTab4", &["f12"], Some(KeyError::Reserved), "f12"),
    ("none", "windows", "zoomIn", &["command", "y", "s"], Some(KeyError::MissingModifier), "command+bind+y+bind+s"),
    ("none", "windows", "switchToTab2", &["alt", "\\"], None, "alt+bind+\\"),
    ("none", "windows", "reopenLastClosedTab", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "copyItem", &["command", "shift", "3"], None, "command+bind+shift+bind+3"),
    ("none", "windows", "changeLayout", &["\\"], Some(KeyError::MissingModifier), "\\"),
    ("none", "windows", "switchToTab7", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "windows", "switchToTab2", &["command", "space"], Some(KeyError::MissingModifier), "command+bind+space"),
    ("none", "windows", "globalSearch", &["ctrl", "q"], None, "ctrl+bind+q"),
    ("none", "windows", "prettify", &["shift", "9"], None, "shift+bind+9"),
    ("none", "windows", "prettify", &["alt", "3"], None, "alt+bind+3"),
    ("none", "windows", "sendRequest", &["ctrl", "command", "shift", "space", "w"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+shift+bind+space+bind+w"),
    ("none", "windows", "closeBruno", &["ctrl", "command", "w"], None, "ctrl+bind+command+bind+w"),
    ("none", "windows", "switchToTab6", &["q"], Some(KeyError::MissingModifier), "q"),
    ("none", "windows", "reopenLastClosedTab", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "windows", "switchToTab5", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "windows", "sendRequest", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "windows", "openTerminal", &["ctrl", "alt", "delete"], Some(KeyError::Reserved), "ctrl+bind+alt+bind+delete"),
    ("none", "windows", "switchToTabAtPosition", &["command", "alt", "delete", "y"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+delete+bind+y"),
    ("none", "windows", "editEnvironment", &["command", "alt", "shift", "-"], None, "command+bind+alt+bind+shift+bind+-"),
    ("none", "windows", "switchToTab1", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "windows", "saveAllWorkspace", &["ctrl", "shift", "w", "3"], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+w+bind+3"),
    ("none", "windows", "prettify", &["3", "s"], Some(KeyError::MissingModifier), "3+bind+s"),
    ("none", "windows", "prettify", &["command", "f", "f1"], Some(KeyError::MultipleKeys), "command+bind+f+bind+f1"),
    ("none", "windows", "collapseSidebar", &["ctrl", "command", "f"], None, "ctrl+bind+command+bind+f"),
    ("none", "windows", "closeAllTabs", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "windows", "switchToTab2", &["ctrl", "command", "f"], None, "ctrl+bind+command+bind+f"),
    ("none", "windows", "collapseSidebar", &["ctrl", "shift", "f"], None, "ctrl+bind+shift+bind+f"),
    ("none", "windows", "switchToLastTab", &["command", "shift", "\\", "9"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+\\+bind+9"),
    ("none", "windows", "zoomOut", &["command", "alt", "shift", "y"], None, "command+bind+alt+bind+shift+bind+y"),
    ("none", "windows", "switchToTab4", &["command", "f5", "delete"], Some(KeyError::MultipleKeys), "command+bind+f5+bind+delete"),
    ("none", "windows", "moveTabLeft", &["ctrl", "command", "shift", "s"], None, "ctrl+bind+command+bind+shift+bind+s"),
    ("none", "windows", "changeLayout", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "windows", "openCollection", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("none", "windows", "switchToTab2", &["ctrl", "shift", "-"], None, "ctrl+bind+shift+bind+-"),
    ("none", "windows", "newRequest", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "windows", "switchToTab3", &["ctrl", "command", "[", "w"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+[+bind+w"),
    ("none", "windows", "switchToPreviousTab", &["ctrl", "-"], Some(KeyError::Duplicate), "ctrl+bind+-"),
    ("none", "windows", "switchToPreviousTab", &["command", "shift", "["], None, "command+bind+shift+bind+["),
    ("none", "windows", "importCollection", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "windows", "saveAllTabs", &["["], Some(KeyError::MissingModifier), "["),
    ("none", "windows", "openPreferences", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "windows", "save", &["alt", "f12"], None, "alt+bind+f12"),
    ("none", "windows", "switchToTab8", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("none", "windows", "newRequest", &["ctrl", "command", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+alt"),
    ("none", "windows", "copyItem", &["ctrl", "command", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+alt+bind+shift"),
    ("none", "windows", "switchToNextTab", &["ctrl", "shift", "y"], None, "ctrl+bind+shift+bind+y"),
    ("none", "windows", "closeAllTabs", &["y", "w"], Some(KeyError::MissingModifier), "y+bind+w"),
    ("none", "windows", "closeTab", &["ctrl", "q"], None, "ctrl+bind+q"),
    ("none", "windows", "closeAllTabs", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "windows", "changeLayout", &["ctrl", "alt", "s"], None, "ctrl+bind+alt+bind+s"),
    ("none", "windows", "openCollection", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("none", "windows", "triggerAutocomplete", &["ctrl", "alt", "shift", "f12", "s"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+shift+bind+f12+bind+s"),
    ("none", "windows", "closeTab", &["command", "9", "f12"], Some(KeyError::MultipleKeys), "command+bind+9+bind+f12"),
    ("none", "windows", "openCollection", &["alt", "q"], None, "alt+bind+q"),
    ("none", "windows", "copyItem", &["ctrl", "command", "y"], None, "ctrl+bind+command+bind+y"),
    ("none", "windows", "switchToTab1", &["alt", "f1", "f12"], Some(KeyError::MultipleKeys), "alt+bind+f1+bind+f12"),
    ("none", "windows", "cloneItem", &["alt", "-", "["], Some(KeyError::MultipleKeys), "alt+bind+-+bind+["),
    ("none", "windows", "switchToTabAtPosition", &["alt", "delete"], None, "alt+bind+delete"),
    ("none", "windows", "zoomIn", &["shift", "q"], None, "shift+bind+q"),
    ("none", "windows", "switchToNextTab", &["ctrl", "alt", "f5"], None, "ctrl+bind+alt+bind+f5"),
    ("none", "windows", "sidebarSearch", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("none", "windows", "editEnvironment", &["delete"], Some(KeyError::MissingModifier), "delete"),
    ("none", "windows", "renameItem", &["q"], Some(KeyError::MissingModifier), "q"),
    ("none", "windows", "sendRequest", &["command", "shift", "f"], None, "command+bind+shift+bind+f"),
    ("none", "windows", "switchToTab7", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "importCollection", &["f", "\\"], Some(KeyError::MissingModifier), "f+bind+\\"),
    ("none", "windows", "moveTabRight", &["alt", "w"], None, "alt+bind+w"),
    ("none", "windows", "moveTabLeft", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("none", "windows", "switchToNextTab", &["command", "shift", "[", "\\"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+[+bind+\\"),
    ("none", "windows", "prettify", &["command", "\\", "9"], Some(KeyError::MissingModifier), "command+bind+\\+bind+9"),
    ("none", "windows", "switchToTab5", &["alt", "shift", "[", "s"], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+[+bind+s"),
    ("none", "windows", "closeTab", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "pasteItem", &["ctrl", "command", "alt", "delete", "delete"], None, "ctrl+bind+command+bind+alt+bind+delete"),
    ("none", "windows", "zoomOut", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("none", "windows", "switchToTab4", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("none", "windows", "importCollection", &["command", "alt", "shift"], Some(KeyError::OnlyModifiers), "command+bind+alt+bind+shift"),
    ("none", "windows", "globalSearch", &["shift", "f12"], None, "shift+bind+f12"),
    ("none", "windows", "resetZoom", &["shift", "f1"], None, "shift+bind+f1"),
    ("none", "windows", "reopenLastClosedTab", &["command", "alt", "w"], None, "command+bind+alt+bind+w"),
    ("none", "windows", "zoomOut", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "windows", "saveAllWorkspace", &["shift", "space"], None, "shift+bind+space"),
    ("none", "windows", "reopenLastClosedTab", &["ctrl", "alt", "-", "f12"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+-+bind+f12"),
    ("none", "windows", "changeLayout", &["alt", "3"], None, "alt+bind+3"),
    ("none", "windows", "changeLayout", &["ctrl", "alt", "f5"], None, "ctrl+bind+alt+bind+f5"),
    ("none", "windows", "collapseSidebar", &["ctrl", "shift", "-", "f1"], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+-+bind+f1"),
    ("none", "windows", "switchToTab1", &["q"], Some(KeyError::MissingModifier), "q"),
    ("none", "windows", "switchToLastTab", &["ctrl", "alt", "shift", "f5"], None, "ctrl+bind+alt+bind+shift+bind+f5"),
    ("none", "windows", "sidebarSearch", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "windows", "switchToPreviousTab", &["command", "alt", "q", "\\"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+q+bind+\\"),
    ("none", "windows", "importCollection", &["ctrl", "space"], Some(KeyError::Duplicate), "ctrl+bind+space"),
    ("none", "windows", "cloneItem", &["s"], Some(KeyError::MissingModifier), "s"),
    ("none", "windows", "reopenLastClosedTab", &["command", "alt", "["], None, "command+bind+alt+bind+["),
    ("none", "windows", "moveTabLeft", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "windows", "switchToPreviousTab", &["ctrl", "f", "["], Some(KeyError::MultipleKeys), "ctrl+bind+f+bind+["),
    ("none", "windows", "copyItem", &["ctrl", "command", "alt", "f5"], None, "ctrl+bind+command+bind+alt+bind+f5"),
    ("none", "windows", "globalSearch", &["f5"], None, "f5"),
    ("none", "windows", "openTerminal", &["shift", "f12", "3"], Some(KeyError::MultipleKeys), "shift+bind+f12+bind+3"),
    ("none", "windows", "prettify", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("none", "windows", "zoomOut", &["shift", "q"], None, "shift+bind+q"),
    ("none", "windows", "switchToPreviousTab", &["alt", "shift", "space", "f"], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+space+bind+f"),
    ("none", "windows", "switchToPreviousTab", &["ctrl", "command", "shift", "["], None, "ctrl+bind+command+bind+shift+bind+["),
    ("none", "windows", "triggerAutocomplete", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "switchToTab4", &["command", "y"], Some(KeyError::MissingModifier), "command+bind+y"),
    ("none", "windows", "collapseSidebar", &["command", "f12"], None, "command+bind+f12"),
    ("none", "windows", "editEnvironment", &["ctrl", "alt", "3"], None, "ctrl+bind+alt+bind+3"),
    ("none", "windows", "switchToTab4", &["command", "alt", "shift"], Some(KeyError::OnlyModifiers), "command+bind+alt+bind+shift"),
    ("none", "windows", "importCollection", &["["], Some(KeyError::MissingModifier), "["),
    ("none", "windows", "switchToTab5", &["f12"], Some(KeyError::Reserved), "f12"),
    ("none", "windows", "openCollection", &["alt", "shift", "y"], None, "alt+bind+shift+bind+y"),
    ("none", "windows", "triggerAutocomplete", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("none", "windows", "closeAllTabs", &["ctrl", "["], Some(KeyError::Duplicate), "ctrl+bind+["),
    ("none", "windows", "switchToTab2", &["ctrl", "\\", "w"], Some(KeyError::MultipleKeys), "ctrl+bind+\\+bind+w"),
    ("none", "windows", "renameItem", &["ctrl", "command"], Some(KeyError::OnlyModifiers), "ctrl+bind+command"),
    ("none", "windows", "resetZoom", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "sendRequest", &["ctrl", "command", "shift", "\\"], None, "ctrl+bind+command+bind+shift+bind+\\"),
    ("none", "windows", "resetZoom", &["alt", "f5", "f"], Some(KeyError::MultipleKeys), "alt+bind+f5+bind+f"),
    ("none", "windows", "zoomIn", &["command", "alt", "shift"], Some(KeyError::OnlyModifiers), "command+bind+alt+bind+shift"),
    ("none", "windows", "closeBruno", &["alt", "shift", "delete"], None, "alt+bind+shift+bind+delete"),
    ("none", "windows", "globalSearch", &["command", "shift", "f1"], None, "command+bind+shift+bind+f1"),
    ("none", "windows", "importCollection", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "changeLayout", &["f1"], Some(KeyError::Reserved), "f1"),
    ("none", "windows", "editEnvironment", &["ctrl", "alt", "f12"], None, "ctrl+bind+alt+bind+f12"),
    ("none", "windows", "resetZoom", &["\\", "f5"], Some(KeyError::MultipleKeys), "\\+bind+f5"),
    ("none", "windows", "switchToTabAtPosition", &["ctrl", "space"], Some(KeyError::Duplicate), "ctrl+bind+space"),
    ("none", "windows", "saveAllTabs", &["ctrl", "shift", "f"], None, "ctrl+bind+shift+bind+f"),
    ("none", "windows", "switchToTab4", &["ctrl", "space"], Some(KeyError::Duplicate), "ctrl+bind+space"),
    ("none", "windows", "switchToTab1", &["ctrl", "f12", "q"], Some(KeyError::MultipleKeys), "ctrl+bind+f12+bind+q"),
    ("none", "windows", "triggerAutocomplete", &["ctrl", "shift", "w"], Some(KeyError::Duplicate), "ctrl+bind+shift+bind+w"),
    ("none", "windows", "copyItem", &["ctrl", "command", "alt", "shift", "["], None, "ctrl+bind+command+bind+alt+bind+shift+bind+["),
    ("none", "windows", "editEnvironment", &["command", "shift", "9"], None, "command+bind+shift+bind+9"),
    ("none", "windows", "switchToTab3", &["f"], Some(KeyError::MissingModifier), "f"),
    ("none", "windows", "sidebarSearch", &["ctrl", "y"], Some(KeyError::Reserved), "ctrl+bind+y"),
    ("none", "windows", "newRequest", &["command", "alt", "shift", "w"], None, "command+bind+alt+bind+shift+bind+w"),
    ("none", "windows", "openPreferences", &["f1"], Some(KeyError::Reserved), "f1"),
    ("none", "windows", "resetZoom", &["command", "3"], Some(KeyError::MissingModifier), "command+bind+3"),
    ("none", "windows", "switchToTab7", &["shift", "w"], None, "shift+bind+w"),
    ("none", "windows", "sidebarSearch", &["\\"], Some(KeyError::MissingModifier), "\\"),
    ("none", "windows", "saveAllWorkspace", &["command", "s"], Some(KeyError::MissingModifier), "command+bind+s"),
    ("none", "windows", "changeLayout", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("none", "windows", "switchToPreviousTab", &["alt", "3", "3"], None, "alt+bind+3"),
    ("none", "windows", "cloneItem", &["3"], Some(KeyError::MissingModifier), "3"),
    ("none", "windows", "switchToPreviousTab", &["ctrl", "shift", "f12", "delete"], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+f12+bind+delete"),
    ("none", "windows", "sidebarSearch", &["ctrl", "space"], Some(KeyError::Duplicate), "ctrl+bind+space"),
    ("none", "windows", "moveTabLeft", &["space", "9"], Some(KeyError::MissingModifier), "space+bind+9"),
    ("none", "windows", "closeTab", &["["], Some(KeyError::MissingModifier), "["),
    ("none", "windows", "save", &["f", "9"], Some(KeyError::MissingModifier), "f+bind+9"),
    ("none", "windows", "changeLayout", &["ctrl", "w", "f5"], Some(KeyError::MultipleKeys), "ctrl+bind+w+bind+f5"),
    ("none", "windows", "openTerminal", &["ctrl", "3"], Some(KeyError::Duplicate), "ctrl+bind+3"),
    ("none", "windows", "resetZoom", &["ctrl", "command", "delete"], None, "ctrl+bind+command+bind+delete"),
    ("none", "windows", "saveAllWorkspace", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "openCollection", &["ctrl", "alt", "space"], None, "ctrl+bind+alt+bind+space"),
    ("none", "windows", "collapseSidebar", &["shift", "delete"], None, "shift+bind+delete"),
    ("none", "windows", "sendRequest", &["ctrl", "command", "shift", "\\"], None, "ctrl+bind+command+bind+shift+bind+\\"),
    ("none", "windows", "sidebarSearch", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "changeLayout", &["command", "9"], Some(KeyError::MissingModifier), "command+bind+9"),
    ("none", "windows", "reopenLastClosedTab", &["command", "alt", "\\", "-"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+\\+bind+-"),
    ("none", "windows", "globalSearch", &["alt", "f1"], None, "alt+bind+f1"),
    ("none", "windows", "switchToTab4", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "windows", "cloneItem", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "switchToTab3", &["alt", "shift", "y"], None, "alt+bind+shift+bind+y"),
    ("none", "windows", "prettify", &["ctrl", "alt", "y", "f12"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+y+bind+f12"),
    ("none", "windows", "closeAllTabs", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("none", "windows", "editEnvironment", &["alt", "3"], None, "alt+bind+3"),
    ("none", "windows", "copyItem", &["f5"], None, "f5"),
    ("none", "windows", "switchToLastTab", &["ctrl", "f", "y"], Some(KeyError::MultipleKeys), "ctrl+bind+f+bind+y"),
    ("none", "windows", "changeLayout", &["ctrl", "alt", "w"], None, "ctrl+bind+alt+bind+w"),
    ("none", "windows", "closeBruno", &["3"], Some(KeyError::MissingModifier), "3"),
    ("none", "windows", "collapseSidebar", &["f1"], Some(KeyError::Reserved), "f1"),
    ("none", "windows", "switchToTab1", &["space", "space"], Some(KeyError::MissingModifier), "space"),
    ("none", "windows", "switchToNextTab", &["ctrl", "command", "shift", "["], None, "ctrl+bind+command+bind+shift+bind+["),
    ("none", "windows", "pasteItem", &["s"], Some(KeyError::MissingModifier), "s"),
    ("none", "windows", "pasteItem", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("none", "windows", "switchToTab8", &["command", "f1"], None, "command+bind+f1"),
    ("none", "windows", "switchToTab6", &["space"], Some(KeyError::MissingModifier), "space"),
    ("none", "windows", "moveTabRight", &["command", "alt", "shift"], Some(KeyError::OnlyModifiers), "command+bind+alt+bind+shift"),
    ("none", "windows", "globalSearch", &["command", "9"], Some(KeyError::MissingModifier), "command+bind+9"),
    ("none", "windows", "switchToTab7", &["9", "-"], Some(KeyError::MissingModifier), "9+bind+-"),
    ("none", "windows", "switchToTab6", &["ctrl", "f1", "-"], Some(KeyError::MultipleKeys), "ctrl+bind+f1+bind+-"),
    ("none", "windows", "switchToTab6", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("none", "windows", "renameItem", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("none", "windows", "save", &["alt", "space", "f"], Some(KeyError::MultipleKeys), "alt+bind+space+bind+f"),
    ("none", "windows", "switchToTabAtPosition", &["command", "shift", "-", "f12"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+-+bind+f12"),
    ("none", "windows", "changeLayout", &["alt", "shift", "q"], None, "alt+bind+shift+bind+q"),
    ("none", "windows", "sidebarSearch", &["ctrl", "3"], Some(KeyError::Duplicate), "ctrl+bind+3"),
    ("none", "windows", "copyItem", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("none", "windows", "saveAllTabs", &["f5"], None, "f5"),
    ("none", "windows", "renameItem", &["ctrl", "command", "shift", "w", "w"], None, "ctrl+bind+command+bind+shift+bind+w"),
    ("none", "windows", "switchToTab6", &["ctrl", "command", "f12"], None, "ctrl+bind+command+bind+f12"),
    ("none", "windows", "switchToLastTab", &["shift", "["], None, "shift+bind+["),
    ("none", "windows", "importCollection", &["command", "shift", "delete"], None, "command+bind+shift+bind+delete"),
    ("none", "windows", "globalSearch", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("none", "windows", "sidebarSearch", &["ctrl", "alt", "-"], None, "ctrl+bind+alt+bind+-"),
    ("none", "windows", "switchToTab8", &["command", "alt", "9"], None, "command+bind+alt+bind+9"),
    ("none", "windows", "sendRequest", &["command", "f12"], None, "command+bind+f12"),
    ("none", "windows", "switchToTab4", &["alt", "shift", "3", "9"], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+3+bind+9"),
    ("none", "windows", "switchToTab6", &[], Some(KeyError::Empty), ""),
    ("none", "windows", "openTerminal", &["command", "["], Some(KeyError::MissingModifier), "command+bind+["),
    ("none", "windows", "pasteItem", &["alt", "q", "y"], Some(KeyError::MultipleKeys), "alt+bind+q+bind+y"),
    ("none", "windows", "pasteItem", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("none", "windows", "switchToTab2", &["command", "delete"], Some(KeyError::MissingModifier), "command+bind+delete"),
    ("none", "windows", "globalSearch", &["alt", "space"], Some(KeyError::Reserved), "alt+bind+space"),
    ("moved", "mac", "switchToTab7", &["ctrl", "f", "y"], Some(KeyError::MultipleKeys), "ctrl+bind+f+bind+y"),
    ("moved", "mac", "editEnvironment", &["alt", "f1"], None, "alt+bind+f1"),
    ("moved", "mac", "cloneItem", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("moved", "mac", "closeTab", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "mac", "switchToTab8", &["3"], Some(KeyError::MissingModifier), "3"),
    ("moved", "mac", "sidebarSearch", &["ctrl", "f12"], None, "ctrl+bind+f12"),
    ("moved", "mac", "switchToTab5", &["shift", "w"], None, "shift+bind+w"),
    ("moved", "mac", "switchToPreviousTab", &["f12"], Some(KeyError::Reserved), "f12"),
    ("moved", "mac", "zoomOut", &["ctrl", "alt", "s"], None, "ctrl+bind+alt+bind+s"),
    ("moved", "mac", "openTerminal", &["ctrl", "alt", "delete"], None, "ctrl+bind+alt+bind+delete"),
    ("moved", "mac", "cloneItem", &["ctrl", "f5", "["], Some(KeyError::MultipleKeys), "ctrl+bind+f5+bind+["),
    ("moved", "mac", "switchToTabAtPosition", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("moved", "mac", "moveTabLeft", &["command", "f"], Some(KeyError::Duplicate), "command+bind+f"),
    ("moved", "mac", "changeLayout", &["shift", "w", "3"], Some(KeyError::MultipleKeys), "shift+bind+w+bind+3"),
    ("moved", "mac", "switchToTabAtPosition", &["ctrl", "y"], None, "ctrl+bind+y"),
    ("moved", "mac", "switchToTab5", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "mac", "switchToTab2", &["command", "f12"], None, "command+bind+f12"),
    ("moved", "mac", "switchToTab7", &["ctrl", "command", "f1"], None, "ctrl+bind+command+bind+f1"),
    ("moved", "mac", "switchToTab5", &["alt", "s"], None, "alt+bind+s"),
    ("moved", "mac", "cloneItem", &["alt", "shift", "["], None, "alt+bind+shift+bind+["),
    ("moved", "mac", "cloneItem", &["shift", "3", "-"], Some(KeyError::MultipleKeys), "shift+bind+3+bind+-"),
    ("moved", "mac", "save", &["shift", "f12", "space"], Some(KeyError::MultipleKeys), "shift+bind+f12+bind+space"),
    ("moved", "mac", "renameItem", &["command", "shift", "3"], Some(KeyError::Reserved), "command+bind+shift+bind+3"),
    ("moved", "mac", "switchToTabAtPosition", &["space"], Some(KeyError::MissingModifier), "space"),
    ("moved", "mac", "switchToTab4", &["shift", "delete", "f"], Some(KeyError::MultipleKeys), "shift+bind+delete+bind+f"),
    ("moved", "mac", "editEnvironment", &["alt", "f"], None, "alt+bind+f"),
    ("moved", "mac", "sendRequest", &["shift", "f12"], None, "shift+bind+f12"),
    ("moved", "mac", "resetZoom", &["shift", "9"], None, "shift+bind+9"),
    ("moved", "mac", "saveAllTabs", &["command", "alt", "space"], None, "command+bind+alt+bind+space"),
    ("moved", "mac", "saveAllTabs", &["f5", "f12"], Some(KeyError::MultipleKeys), "f5+bind+f12"),
    ("moved", "mac", "newRequest", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("moved", "mac", "switchToTab4", &["9"], Some(KeyError::MissingModifier), "9"),
    ("moved", "mac", "moveTabRight", &["command", "alt", "shift", "f12"], None, "command+bind+alt+bind+shift+bind+f12"),
    ("moved", "mac", "reopenLastClosedTab", &["command", "f12", "y"], Some(KeyError::MultipleKeys), "command+bind+f12+bind+y"),
    ("moved", "mac", "editEnvironment", &["ctrl", "command", "9"], None, "ctrl+bind+command+bind+9"),
    ("moved", "mac", "openPreferences", &["alt", "f"], None, "alt+bind+f"),
    ("moved", "mac", "saveAllTabs", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "mac", "save", &["3"], Some(KeyError::MissingModifier), "3"),
    ("moved", "mac", "switchToNextTab", &["f12", "["], Some(KeyError::MultipleKeys), "f12+bind+["),
    ("moved", "mac", "switchToLastTab", &["-", "q"], Some(KeyError::MissingModifier), "-+bind+q"),
    ("moved", "mac", "renameItem", &["alt", "shift", "space"], None, "alt+bind+shift+bind+space"),
    ("moved", "mac", "switchToTabAtPosition", &["command", "9"], Some(KeyError::Duplicate), "command+bind+9"),
    ("moved", "mac", "save", &["alt", "shift", "\\"], None, "alt+bind+shift+bind+\\"),
    ("moved", "mac", "editEnvironment", &["ctrl", "shift", "\\"], None, "ctrl+bind+shift+bind+\\"),
    ("moved", "mac", "switchToTab8", &["command", "alt", "y", "delete"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+y+bind+delete"),
    ("moved", "mac", "switchToLastTab", &["command", "alt", "f5"], None, "command+bind+alt+bind+f5"),
    ("moved", "mac", "moveTabRight", &["alt", "shift", "["], None, "alt+bind+shift+bind+["),
    ("moved", "mac", "pasteItem", &["alt", "y"], None, "alt+bind+y"),
    ("moved", "mac", "switchToTab7", &["ctrl", "alt", "w"], None, "ctrl+bind+alt+bind+w"),
    ("moved", "mac", "switchToTab3", &["alt", "delete"], None, "alt+bind+delete"),
    ("moved", "mac", "closeAllTabs", &["alt", "9"], None, "alt+bind+9"),
    ("moved", "mac", "closeTab", &["\\"], Some(KeyError::MissingModifier), "\\"),
    ("moved", "mac", "triggerAutocomplete", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "pasteItem", &["ctrl", "[", "3"], Some(KeyError::MultipleKeys), "ctrl+bind+[+bind+3"),
    ("moved", "mac", "collapseSidebar", &["command", "alt", "shift", "3"], None, "command+bind+alt+bind+shift+bind+3"),
    ("moved", "mac", "switchToLastTab", &["f1", "-"], Some(KeyError::MultipleKeys), "f1+bind+-"),
    ("moved", "mac", "switchToTab3", &["shift", "-"], None, "shift+bind+-"),
    ("moved", "mac", "saveAllTabs", &["shift", "3"], None, "shift+bind+3"),
    ("moved", "mac", "resetZoom", &["ctrl", "alt", "f5"], None, "ctrl+bind+alt+bind+f5"),
    ("moved", "mac", "cloneItem", &["alt", "-"], None, "alt+bind+-"),
    ("moved", "mac", "cloneItem", &["command", "\\"], Some(KeyError::Duplicate), "command+bind+\\"),
    ("moved", "mac", "newRequest", &["command", "-", "s"], Some(KeyError::MultipleKeys), "command+bind+-+bind+s"),
    ("moved", "mac", "switchToPreviousTab", &["ctrl", "command", "alt", "q", "space"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+alt+bind+q+bind+space"),
    ("moved", "mac", "resetZoom", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "switchToTab8", &["w"], Some(KeyError::MissingModifier), "w"),
    ("moved", "mac", "triggerAutocomplete", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "mac", "closeAllTabs", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "mac", "openPreferences", &["shift", "-"], None, "shift+bind+-"),
    ("moved", "mac", "switchToTab1", &["ctrl", "alt", "delete", "space"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+delete+bind+space"),
    ("moved", "mac", "switchToTab4", &["delete"], Some(KeyError::MissingModifier), "delete"),
    ("moved", "mac", "renameItem", &["command", "alt", "f5"], None, "command+bind+alt+bind+f5"),
    ("moved", "mac", "sendRequest", &["command", "alt", "9"], None, "command+bind+alt+bind+9"),
    ("moved", "mac", "switchToTab7", &["shift", "w", "w"], None, "shift+bind+w"),
    ("moved", "mac", "closeBruno", &["alt", "space"], Some(KeyError::Duplicate), "alt+bind+space"),
    ("moved", "mac", "switchToTab8", &["ctrl", "command", "delete"], None, "ctrl+bind+command+bind+delete"),
    ("moved", "mac", "switchToPreviousTab", &["ctrl", "command", "shift", "-"], None, "ctrl+bind+command+bind+shift+bind+-"),
    ("moved", "mac", "saveAllWorkspace", &["command", "q"], Some(KeyError::Duplicate), "command+bind+q"),
    ("moved", "mac", "prettify", &["command", "space", "9"], Some(KeyError::MultipleKeys), "command+bind+space+bind+9"),
    ("moved", "mac", "collapseSidebar", &["ctrl", "command", "f1"], None, "ctrl+bind+command+bind+f1"),
    ("moved", "mac", "newRequest", &["space"], Some(KeyError::MissingModifier), "space"),
    ("moved", "mac", "switchToLastTab", &["ctrl", "f12"], None, "ctrl+bind+f12"),
    ("moved", "mac", "moveTabRight", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("moved", "mac", "importCollection", &["command", "alt", "f"], None, "command+bind+alt+bind+f"),
    ("moved", "mac", "moveTabLeft", &["command", "shift", "delete"], None, "command+bind+shift+bind+delete"),
    ("moved", "mac", "pasteItem", &["ctrl", "f", "f1"], Some(KeyError::MultipleKeys), "ctrl+bind+f+bind+f1"),
    ("moved", "mac", "openTerminal", &["command", "alt", "delete"], None, "command+bind+alt+bind+delete"),
    ("moved", "mac", "saveAllWorkspace", &["ctrl", "command"], Some(KeyError::OnlyModifiers), "ctrl+bind+command"),
    ("moved", "mac", "globalSearch", &["command", "alt", "y"], None, "command+bind+alt+bind+y"),
    ("moved", "mac", "switchToTab2", &["f"], Some(KeyError::MissingModifier), "f"),
    ("moved", "mac", "collapseSidebar", &["command", "shift", "\\", "y"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+\\+bind+y"),
    ("moved", "mac", "switchToPreviousTab", &["space", "w"], Some(KeyError::MissingModifier), "space+bind+w"),
    ("moved", "mac", "changeLayout", &["alt", "\\"], None, "alt+bind+\\"),
    ("moved", "mac", "saveAllWorkspace", &["ctrl", "shift", "q"], None, "ctrl+bind+shift+bind+q"),
    ("moved", "mac", "zoomIn", &["alt", "q"], None, "alt+bind+q"),
    ("moved", "mac", "sendRequest", &["ctrl", "command", "alt", "\\", "space"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+alt+bind+\\+bind+space"),
    ("moved", "mac", "cloneItem", &["command", "alt", "f"], None, "command+bind+alt+bind+f"),
    ("moved", "mac", "switchToTab6", &["space"], Some(KeyError::MissingModifier), "space"),
    ("moved", "mac", "cloneItem", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("moved", "mac", "copyItem", &["3"], Some(KeyError::MissingModifier), "3"),
    ("moved", "mac", "triggerAutocomplete", &["command", "shift", "3"], Some(KeyError::Reserved), "command+bind+shift+bind+3"),
    ("moved", "mac", "closeBruno", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "switchToLastTab", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("moved", "mac", "switchToTab1", &["command", "shift", "3", "w"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+3+bind+w"),
    ("moved", "mac", "switchToTab1", &["command", "space"], Some(KeyError::Reserved), "command+bind+space"),
    ("moved", "mac", "switchToPreviousTab", &["command", "alt", "9", "delete"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+9+bind+delete"),
    ("moved", "mac", "switchToPreviousTab", &["command", "f1"], None, "command+bind+f1"),
    ("moved", "mac", "triggerAutocomplete", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "mac", "cloneItem", &["command", "f5", "q"], Some(KeyError::MultipleKeys), "command+bind+f5+bind+q"),
    ("moved", "mac", "cloneItem", &["alt", "-", "f1"], Some(KeyError::MultipleKeys), "alt+bind+-+bind+f1"),
    ("moved", "mac", "closeBruno", &["ctrl", "alt", "f1"], None, "ctrl+bind+alt+bind+f1"),
    ("moved", "mac", "moveTabRight", &["w"], Some(KeyError::MissingModifier), "w"),
    ("moved", "mac", "openPreferences", &["ctrl", "f12"], None, "ctrl+bind+f12"),
    ("moved", "mac", "save", &["f1"], None, "f1"),
    ("moved", "mac", "prettify", &["ctrl", "delete", "delete"], None, "ctrl+bind+delete"),
    ("moved", "mac", "openCollection", &["command", "shift", "f", "9"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+f+bind+9"),
    ("moved", "mac", "closeBruno", &["shift", "f", "w"], Some(KeyError::MultipleKeys), "shift+bind+f+bind+w"),
    ("moved", "mac", "switchToTab4", &["shift", "f5"], None, "shift+bind+f5"),
    ("moved", "mac", "renameItem", &["shift", "y", "f1"], Some(KeyError::MultipleKeys), "shift+bind+y+bind+f1"),
    ("moved", "mac", "zoomIn", &["ctrl", "shift", "9"], None, "ctrl+bind+shift+bind+9"),
    ("moved", "mac", "closeBruno", &["command", "f5"], None, "command+bind+f5"),
    ("moved", "mac", "switchToNextTab", &["y"], Some(KeyError::MissingModifier), "y"),
    ("moved", "mac", "openTerminal", &["command", "shift", "f5"], None, "command+bind+shift+bind+f5"),
    ("moved", "mac", "globalSearch", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "mac", "closeAllTabs", &["ctrl", "shift", "-"], None, "ctrl+bind+shift+bind+-"),
    ("moved", "mac", "switchToTab6", &["command", "9", "-"], Some(KeyError::MultipleKeys), "command+bind+9+bind+-"),
    ("moved", "mac", "switchToTab1", &["command", "shift", "f5", "w"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+f5+bind+w"),
    ("moved", "mac", "switchToTab7", &["command", "f"], Some(KeyError::Duplicate), "command+bind+f"),
    ("moved", "mac", "openTerminal", &["\\"], Some(KeyError::MissingModifier), "\\"),
    ("moved", "mac", "switchToTab1", &["ctrl", "9"], None, "ctrl+bind+9"),
    ("moved", "mac", "switchToTab3", &["ctrl", "command", "shift", "9"], None, "ctrl+bind+command+bind+shift+bind+9"),
    ("moved", "mac", "prettify", &["ctrl", "command", "alt", "f1"], None, "ctrl+bind+command+bind+alt+bind+f1"),
    ("moved", "mac", "switchToTab3", &["ctrl", "alt", "3", "\\"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+3+bind+\\"),
    ("moved", "mac", "closeTab", &["ctrl", "alt", "["], None, "ctrl+bind+alt+bind+["),
    ("moved", "mac", "editEnvironment", &["ctrl", "shift", "q"], None, "ctrl+bind+shift+bind+q"),
    ("moved", "mac", "copyItem", &["ctrl", "y"], None, "ctrl+bind+y"),
    ("moved", "mac", "zoomIn", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("moved", "mac", "zoomOut", &["command", "alt", "shift"], Some(KeyError::OnlyModifiers), "command+bind+alt+bind+shift"),
    ("moved", "mac", "importCollection", &["9", "alt", "ctrl"], None, "ctrl+bind+alt+bind+9"),
    ("moved", "mac", "newRequest", &["alt", "\\"], None, "alt+bind+\\"),
    ("moved", "mac", "newRequest", &["alt", "9"], None, "alt+bind+9"),
    ("moved", "mac", "openCollection", &["q", "3"], Some(KeyError::MissingModifier), "q+bind+3"),
    ("moved", "mac", "switchToTab3", &["ctrl", "w"], None, "ctrl+bind+w"),
    ("moved", "mac", "switchToTab8", &["command", "shift", "f1", "\\"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+f1+bind+\\"),
    ("moved", "mac", "copyItem", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "mac", "editEnvironment", &["ctrl", "command", "space"], None, "ctrl+bind+command+bind+space"),
    ("moved", "mac", "saveAllTabs", &["command", "f12"], None, "command+bind+f12"),
    ("moved", "mac", "renameItem", &["command", "shift", "-"], None, "command+bind+shift+bind+-"),
    ("moved", "mac", "switchToTab7", &["q"], Some(KeyError::MissingModifier), "q"),
    ("moved", "mac", "switchToTab3", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("moved", "mac", "moveTabLeft", &["ctrl", "command", "9"], None, "ctrl+bind+command+bind+9"),
    ("moved", "mac", "copyItem", &["ctrl", "command", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+alt+bind+shift"),
    ("moved", "mac", "cloneItem", &["alt", "s"], None, "alt+bind+s"),
    ("moved", "mac", "openTerminal", &["command", "shift", "f"], None, "command+bind+shift+bind+f"),
    ("moved", "mac", "closeTab", &["shift", "f12", "f5"], Some(KeyError::MultipleKeys), "shift+bind+f12+bind+f5"),
    ("moved", "mac", "switchToTab7", &["command", "shift", "w"], Some(KeyError::Duplicate), "command+bind+shift+bind+w"),
    ("moved", "mac", "saveAllWorkspace", &["ctrl", "alt", "q"], None, "ctrl+bind+alt+bind+q"),
    ("moved", "mac", "saveAllTabs", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "globalSearch", &["ctrl", "delete"], None, "ctrl+bind+delete"),
    ("moved", "mac", "switchToTab6", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "mac", "saveAllWorkspace", &["ctrl", "command", "3"], None, "ctrl+bind+command+bind+3"),
    ("moved", "mac", "switchToPreviousTab", &["command", "f12", "w"], Some(KeyError::MultipleKeys), "command+bind+f12+bind+w"),
    ("moved", "mac", "switchToPreviousTab", &["ctrl", "shift", "3"], None, "ctrl+bind+shift+bind+3"),
    ("moved", "mac", "newRequest", &["command", "["], Some(KeyError::Duplicate), "command+bind+["),
    ("moved", "mac", "copyItem", &["f5"], None, "f5"),
    ("moved", "mac", "switchToTab4", &["command", "w"], Some(KeyError::Duplicate), "command+bind+w"),
    ("moved", "mac", "switchToTab2", &["command", "-"], Some(KeyError::Duplicate), "command+bind+-"),
    ("moved", "mac", "moveTabRight", &["shift", "space", "\\"], Some(KeyError::MultipleKeys), "shift+bind+space+bind+\\"),
    ("moved", "mac", "cloneItem", &["ctrl", "command", "alt", "s", "f5"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+alt+bind+s+bind+f5"),
    ("moved", "mac", "switchToTab7", &["ctrl", "f5"], None, "ctrl+bind+f5"),
    ("moved", "mac", "copyItem", &["ctrl", "command", "f5", "f"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+f5+bind+f"),
    ("moved", "mac", "editEnvironment", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "mac", "saveAllTabs", &["ctrl", "command", "f"], Some(KeyError::Reserved), "ctrl+bind+command+bind+f"),
    ("moved", "mac", "prettify", &["shift", "alt", "ctrl"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("moved", "mac", "switchToNextTab", &["space", "f"], Some(KeyError::MissingModifier), "space+bind+f"),
    ("moved", "mac", "switchToTab6", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "mac", "globalSearch", &["command", "-"], Some(KeyError::Duplicate), "command+bind+-"),
    ("moved", "mac", "importCollection", &["shift", "w"], None, "shift+bind+w"),
    ("moved", "mac", "switchToTab7", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("moved", "mac", "cloneItem", &["alt", "f1", "s"], Some(KeyError::MultipleKeys), "alt+bind+f1+bind+s"),
    ("moved", "mac", "resetZoom", &["ctrl", "command", "shift", "space"], None, "ctrl+bind+command+bind+shift+bind+space"),
    ("moved", "mac", "save", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "mac", "openTerminal", &["f1"], None, "f1"),
    ("moved", "mac", "switchToTab6", &["command", "alt", "3"], None, "command+bind+alt+bind+3"),
    ("moved", "mac", "cloneItem", &["alt", "shift", "f12", "s"], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+f12+bind+s"),
    ("moved", "mac", "switchToTab8", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "mac", "openTerminal", &["command", "alt", "space", "["], Some(KeyError::MultipleKeys), "command+bind+alt+bind+space+bind+["),
    ("moved", "mac", "save", &["ctrl", "w", "s"], Some(KeyError::MultipleKeys), "ctrl+bind+w+bind+s"),
    ("moved", "mac", "moveTabLeft", &["alt", "q"], None, "alt+bind+q"),
    ("moved", "mac", "cloneItem", &["alt", "shift", "space"], None, "alt+bind+shift+bind+space"),
    ("moved", "mac", "saveAllTabs", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "reopenLastClosedTab", &["command", "shift", "\\"], None, "command+bind+shift+bind+\\"),
    ("moved", "mac", "switchToNextTab", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "mac", "switchToTab2", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "moveTabLeft", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "mac", "globalSearch", &["command", "alt", "f"], None, "command+bind+alt+bind+f"),
    ("moved", "mac", "prettify", &["ctrl", "command", "shift", "f"], None, "ctrl+bind+command+bind+shift+bind+f"),
    ("moved", "mac", "triggerAutocomplete", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("moved", "mac", "openCollection", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "switchToPreviousTab", &["shift", "["], None, "shift+bind+["),
    ("moved", "mac", "switchToTab8", &["ctrl", "alt", "y"], None, "ctrl+bind+alt+bind+y"),
    ("moved", "mac", "changeLayout", &["w"], Some(KeyError::MissingModifier), "w"),
    ("moved", "mac", "sendRequest", &["delete"], Some(KeyError::MissingModifier), "delete"),
    ("moved", "mac", "closeBruno", &["command", "-"], Some(KeyError::Duplicate), "command+bind+-"),
    ("moved", "mac", "switchToTab8", &["alt", "f12"], None, "alt+bind+f12"),
    ("moved", "mac", "moveTabRight", &["ctrl", "alt", "w"], None, "ctrl+bind+alt+bind+w"),
    ("moved", "mac", "moveTabRight", &["ctrl", "shift", "y"], None, "ctrl+bind+shift+bind+y"),
    ("moved", "mac", "importCollection", &["ctrl", "shift", "\\"], None, "ctrl+bind+shift+bind+\\"),
    ("moved", "mac", "importCollection", &["ctrl", "\\", "["], Some(KeyError::MultipleKeys), "ctrl+bind+\\+bind+["),
    ("moved", "mac", "newRequest", &["w"], Some(KeyError::MissingModifier), "w"),
    ("moved", "mac", "pasteItem", &["command", "delete"], None, "command+bind+delete"),
    ("moved", "mac", "reopenLastClosedTab", &["ctrl", "alt", "f"], None, "ctrl+bind+alt+bind+f"),
    ("moved", "mac", "sidebarSearch", &["alt", "shift", "[", "w"], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+[+bind+w"),
    ("moved", "mac", "copyItem", &["alt", "shift", "w"], None, "alt+bind+shift+bind+w"),
    ("moved", "mac", "saveAllWorkspace", &["w"], Some(KeyError::MissingModifier), "w"),
    ("moved", "mac", "globalSearch", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("moved", "mac", "zoomIn", &["command", "y"], None, "command+bind+y"),
    ("moved", "mac", "closeBruno", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("moved", "mac", "collapseSidebar", &["shift", "s"], None, "shift+bind+s"),
    ("moved", "mac", "switchToTab7", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "mac", "openTerminal", &["alt", "space", "3"], Some(KeyError::MultipleKeys), "alt+bind+space+bind+3"),
    ("moved", "mac", "renameItem", &["alt", "f12"], None, "alt+bind+f12"),
    ("moved", "mac", "switchToTab4", &["command", "y"], None, "command+bind+y"),
    ("moved", "mac", "saveAllWorkspace", &["shift", "f5"], None, "shift+bind+f5"),
    ("moved", "mac", "openTerminal", &["ctrl", "command", "shift", "y"], None, "ctrl+bind+command+bind+shift+bind+y"),
    ("moved", "mac", "save", &["w"], Some(KeyError::MissingModifier), "w"),
    ("moved", "mac", "switchToTab5", &["alt", "q", "-"], Some(KeyError::MultipleKeys), "alt+bind+q+bind+-"),
    ("moved", "mac", "saveAllTabs", &["alt", "f"], None, "alt+bind+f"),
    ("moved", "mac", "save", &["command", "shift", "s", "f5"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+s+bind+f5"),
    ("moved", "mac", "closeTab", &["ctrl", "command", "f12", "s"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+f12+bind+s"),
    ("moved", "mac", "switchToTab2", &["shift", "3"], None, "shift+bind+3"),
    ("moved", "mac", "reopenLastClosedTab", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "closeBruno", &["space"], Some(KeyError::MissingModifier), "space"),
    ("moved", "mac", "closeAllTabs", &["ctrl", "command", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+alt+bind+shift"),
    ("moved", "mac", "switchToTab5", &["f"], Some(KeyError::MissingModifier), "f"),
    ("moved", "mac", "switchToPreviousTab", &["shift", "f5"], None, "shift+bind+f5"),
    ("moved", "mac", "switchToTabAtPosition", &["-"], Some(KeyError::MissingModifier), "-"),
    ("moved", "mac", "switchToTab2", &["command", "shift", "-"], None, "command+bind+shift+bind+-"),
    ("moved", "mac", "switchToTabAtPosition", &["ctrl", "shift", "-"], None, "ctrl+bind+shift+bind+-"),
    ("moved", "mac", "closeBruno", &["alt", "shift", "f"], Some(KeyError::Duplicate), "alt+bind+shift+bind+f"),
    ("moved", "mac", "switchToTab5", &["command", "9"], Some(KeyError::Duplicate), "command+bind+9"),
    ("moved", "mac", "pasteItem", &["ctrl", "command", "f12"], None, "ctrl+bind+command+bind+f12"),
    ("moved", "mac", "switchToTab4", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "mac", "zoomOut", &["alt", "shift", "y", "-"], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+y+bind+-"),
    ("moved", "mac", "switchToTab4", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "triggerAutocomplete", &["ctrl", "shift", "space"], None, "ctrl+bind+shift+bind+space"),
    ("moved", "mac", "switchToTab8", &["command", "f1", "f12"], Some(KeyError::MultipleKeys), "command+bind+f1+bind+f12"),
    ("moved", "mac", "changeLayout", &["ctrl", "y", "\\"], Some(KeyError::MultipleKeys), "ctrl+bind+y+bind+\\"),
    ("moved", "mac", "globalSearch", &["command", "q"], Some(KeyError::Duplicate), "command+bind+q"),
    ("moved", "mac", "moveTabRight", &["y", "q"], Some(KeyError::MissingModifier), "y+bind+q"),
    ("moved", "mac", "prettify", &["ctrl", "shift", "f12"], None, "ctrl+bind+shift+bind+f12"),
    ("moved", "mac", "newRequest", &["command", "shift", "delete"], None, "command+bind+shift+bind+delete"),
    ("moved", "mac", "openPreferences", &["ctrl", "shift", "f1"], None, "ctrl+bind+shift+bind+f1"),
    ("moved", "mac", "cloneItem", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("moved", "mac", "renameItem", &["w"], Some(KeyError::MissingModifier), "w"),
    ("moved", "mac", "saveAllWorkspace", &["alt", "f5"], None, "alt+bind+f5"),
    ("moved", "mac", "sidebarSearch", &["alt", "f12"], None, "alt+bind+f12"),
    ("moved", "mac", "prettify", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "mac", "importCollection", &["ctrl", "command", "alt", "shift", "delete", "["], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+alt+bind+shift+bind+delete+bind+["),
    ("moved", "mac", "renameItem", &["q"], Some(KeyError::MissingModifier), "q"),
    ("moved", "mac", "zoomOut", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "switchToTabAtPosition", &["command", "3"], Some(KeyError::Duplicate), "command+bind+3"),
    ("moved", "mac", "moveTabLeft", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "save", &["9"], Some(KeyError::MissingModifier), "9"),
    ("moved", "mac", "collapseSidebar", &["alt", "-"], None, "alt+bind+-"),
    ("moved", "mac", "resetZoom", &["command", "alt", "shift", "w"], None, "command+bind+alt+bind+shift+bind+w"),
    ("moved", "mac", "importCollection", &["\\", "["], Some(KeyError::MissingModifier), "\\+bind+["),
    ("moved", "mac", "closeTab", &["ctrl", "shift", "s"], None, "ctrl+bind+shift+bind+s"),
    ("moved", "mac", "switchToTab3", &["command", "alt", "shift", "f"], None, "command+bind+alt+bind+shift+bind+f"),
    ("moved", "mac", "switchToTab5", &["ctrl", "command", "f12", "y"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+f12+bind+y"),
    ("moved", "mac", "switchToTab7", &["alt", "shift", "3"], None, "alt+bind+shift+bind+3"),
    ("moved", "mac", "sendRequest", &["ctrl", "command", "3"], None, "ctrl+bind+command+bind+3"),
    ("moved", "mac", "resetZoom", &["ctrl", "command", "shift", "9", "["], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+shift+bind+9+bind+["),
    ("moved", "mac", "switchToTab7", &["\\"], Some(KeyError::MissingModifier), "\\"),
    ("moved", "mac", "switchToPreviousTab", &["command", "q", "f12"], Some(KeyError::MultipleKeys), "command+bind+q+bind+f12"),
    ("moved", "mac", "importCollection", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "mac", "switchToTab2", &["command", "alt", "w"], None, "command+bind+alt+bind+w"),
    ("moved", "mac", "closeAllTabs", &["shift", "space", "s"], Some(KeyError::MultipleKeys), "shift+bind+space+bind+s"),
    ("moved", "mac", "cloneItem", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "moveTabRight", &["ctrl", "command"], Some(KeyError::OnlyModifiers), "ctrl+bind+command"),
    ("moved", "mac", "switchToTab7", &["ctrl", "q"], None, "ctrl+bind+q"),
    ("moved", "mac", "save", &["ctrl", "command", "f1", "space"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+f1+bind+space"),
    ("moved", "mac", "switchToTab1", &["alt", "shift", "space"], None, "alt+bind+shift+bind+space"),
    ("moved", "mac", "zoomOut", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "mac", "copyItem", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("moved", "mac", "editEnvironment", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("moved", "mac", "zoomOut", &["alt", "-"], None, "alt+bind+-"),
    ("moved", "mac", "switchToLastTab", &["alt", "w"], None, "alt+bind+w"),
    ("moved", "mac", "zoomOut", &["w"], Some(KeyError::MissingModifier), "w"),
    ("moved", "mac", "sendRequest", &["ctrl", "alt", "-", "y"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+-+bind+y"),
    ("moved", "mac", "switchToNextTab", &["y"], Some(KeyError::MissingModifier), "y"),
    ("moved", "mac", "pasteItem", &["command", "alt", "f"], None, "command+bind+alt+bind+f"),
    ("moved", "mac", "copyItem", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("moved", "mac", "copyItem", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "openTerminal", &["9"], Some(KeyError::MissingModifier), "9"),
    ("moved", "mac", "collapseSidebar", &["shift", "space", "f"], Some(KeyError::MultipleKeys), "shift+bind+space+bind+f"),
    ("moved", "mac", "closeBruno", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "mac", "importCollection", &["ctrl", "command", "alt", "shift", "y"], None, "ctrl+bind+command+bind+alt+bind+shift+bind+y"),
    ("moved", "mac", "closeTab", &["f1"], None, "f1"),
    ("moved", "mac", "closeBruno", &["shift", "w"], None, "shift+bind+w"),
    ("moved", "mac", "closeAllTabs", &["alt", "3"], None, "alt+bind+3"),
    ("moved", "mac", "save", &["ctrl", "command", "alt", "q"], None, "ctrl+bind+command+bind+alt+bind+q"),
    ("moved", "mac", "switchToTab1", &["shift", "s"], None, "shift+bind+s"),
    ("moved", "mac", "switchToTab1", &["alt", "f1", "["], Some(KeyError::MultipleKeys), "alt+bind+f1+bind+["),
    ("moved", "mac", "closeBruno", &["ctrl", "3"], None, "ctrl+bind+3"),
    ("moved", "mac", "switchToTab8", &["ctrl", "command", "y"], None, "ctrl+bind+command+bind+y"),
    ("moved", "mac", "pasteItem", &["alt", "shift", "9"], None, "alt+bind+shift+bind+9"),
    ("moved", "mac", "switchToTabAtPosition", &["delete"], Some(KeyError::MissingModifier), "delete"),
    ("moved", "mac", "importCollection", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "switchToTab7", &["y"], Some(KeyError::MissingModifier), "y"),
    ("moved", "mac", "pasteItem", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "mac", "closeTab", &["command", "f5"], None, "command+bind+f5"),
    ("moved", "mac", "closeBruno", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("moved", "mac", "zoomIn", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("moved", "mac", "importCollection", &["ctrl", "shift", "w", "\\"], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+w+bind+\\"),
    ("moved", "mac", "openPreferences", &["ctrl", "alt", "f"], None, "ctrl+bind+alt+bind+f"),
    ("moved", "mac", "moveTabRight", &["ctrl", "alt", "shift", "q"], None, "ctrl+bind+alt+bind+shift+bind+q"),
    ("moved", "mac", "switchToTab7", &["alt", "shift", "\\"], None, "alt+bind+shift+bind+\\"),
    ("moved", "mac", "importCollection", &["\\"], Some(KeyError::MissingModifier), "\\"),
    ("moved", "mac", "reopenLastClosedTab", &["command", "alt", "space"], None, "command+bind+alt+bind+space"),
    ("moved", "mac", "reopenLastClosedTab", &["command", "w"], Some(KeyError::Duplicate), "command+bind+w"),
    ("moved", "mac", "openTerminal", &["shift", "f12"], None, "shift+bind+f12"),
    ("moved", "mac", "moveTabRight", &["command", "shift", "f", "f5"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+f+bind+f5"),
    ("moved", "mac", "switchToTab5", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("moved", "mac", "switchToTab5", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "mac", "triggerAutocomplete", &["ctrl", "command", "alt", "delete"], None, "ctrl+bind+command+bind+alt+bind+delete"),
    ("moved", "mac", "zoomIn", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "renameItem", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "switchToTab1", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("moved", "mac", "switchToTab2", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "mac", "moveTabRight", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "mac", "switchToTab6", &["ctrl", "command", "alt", "w"], None, "ctrl+bind+command+bind+alt+bind+w"),
    ("moved", "mac", "newRequest", &["ctrl", "shift", "f1", "f"], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+f1+bind+f"),
    ("moved", "mac", "switchToPreviousTab", &["ctrl", "alt", "s"], None, "ctrl+bind+alt+bind+s"),
    ("moved", "mac", "closeAllTabs", &["\\"], Some(KeyError::MissingModifier), "\\"),
    ("moved", "mac", "resetZoom", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "mac", "importCollection", &["alt", "f1", "space"], Some(KeyError::MultipleKeys), "alt+bind+f1+bind+space"),
    ("moved", "mac", "prettify", &["ctrl", "alt", "-"], None, "ctrl+bind+alt+bind+-"),
    ("moved", "mac", "changeLayout", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("moved", "mac", "pasteItem", &["command", "alt", "delete", "y"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+delete+bind+y"),
    ("moved", "mac", "switchToTab6", &["ctrl", "shift", "f"], None, "ctrl+bind+shift+bind+f"),
    ("moved", "mac", "closeBruno", &["space"], Some(KeyError::MissingModifier), "space"),
    ("moved", "mac", "moveTabLeft", &["command", "alt", "f12", "3"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+f12+bind+3"),
    ("moved", "mac", "zoomIn", &["ctrl", "shift", "f12", "q"], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+f12+bind+q"),
    ("moved", "mac", "sendRequest", &["alt", "f"], None, "alt+bind+f"),
    ("moved", "mac", "newRequest", &["command", "alt", "3"], None, "command+bind+alt+bind+3"),
    ("moved", "mac", "reopenLastClosedTab", &["\\"], Some(KeyError::MissingModifier), "\\"),
    ("moved", "mac", "openTerminal", &["ctrl", "command", "w", "f1"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+w+bind+f1"),
    ("moved", "mac", "openTerminal", &["shift", "w"], None, "shift+bind+w"),
    ("moved", "mac", "closeBruno", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "mac", "importCollection", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "mac", "closeAllTabs", &["command", "s"], None, "command+bind+s"),
    ("moved", "mac", "moveTabRight", &["ctrl", "command", "space"], None, "ctrl+bind+command+bind+space"),
    ("moved", "mac", "switchToTab3", &["shift", "w"], None, "shift+bind+w"),
    ("moved", "mac", "changeLayout", &["3"], Some(KeyError::MissingModifier), "3"),
    ("moved", "mac", "newRequest", &["alt", "f", "["], Some(KeyError::MultipleKeys), "alt+bind+f+bind+["),
    ("moved", "mac", "closeAllTabs", &["delete"], Some(KeyError::MissingModifier), "delete"),
    ("moved", "mac", "switchToTab3", &["ctrl", "alt", "f1"], None, "ctrl+bind+alt+bind+f1"),
    ("moved", "mac", "switchToPreviousTab", &["ctrl", "3"], None, "ctrl+bind+3"),
    ("moved", "mac", "closeTab", &["ctrl", "shift", "f", "\\"], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+f+bind+\\"),
    ("moved", "mac", "switchToNextTab", &["ctrl", "-"], None, "ctrl+bind+-"),
    ("moved", "mac", "sidebarSearch", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "sidebarSearch", &["ctrl", "["], None, "ctrl+bind+["),
    ("moved", "mac", "importCollection", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "collapseSidebar", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("moved", "mac", "triggerAutocomplete", &["shift", "delete", "f1"], Some(KeyError::MultipleKeys), "shift+bind+delete+bind+f1"),
    ("moved", "mac", "zoomIn", &["ctrl", "command", "alt", "9", "w"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+alt+bind+9+bind+w"),
    ("moved", "mac", "switchToTab7", &["alt", "shift", "\\"], None, "alt+bind+shift+bind+\\"),
    ("moved", "mac", "closeTab", &["ctrl", "f5", "["], Some(KeyError::MultipleKeys), "ctrl+bind+f5+bind+["),
    ("moved", "mac", "switchToTab3", &["alt", "f"], None, "alt+bind+f"),
    ("moved", "mac", "switchToTab8", &["f1"], None, "f1"),
    ("moved", "mac", "saveAllTabs", &["i"], Some(KeyError::MissingModifier), "i"),
    ("moved", "mac", "importCollection", &["shift", "\\", "y"], Some(KeyError::MultipleKeys), "shift+bind+\\+bind+y"),
    ("moved", "mac", "resetZoom", &["command", "9", "\\"], Some(KeyError::MultipleKeys), "command+bind+9+bind+\\"),
    ("moved", "mac", "sendRequest", &["command", "shift", "f"], None, "command+bind+shift+bind+f"),
    ("moved", "mac", "zoomOut", &["shift", "s"], None, "shift+bind+s"),
    ("moved", "mac", "collapseSidebar", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "mac", "switchToTab4", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "mac", "zoomOut", &["ctrl", "-"], None, "ctrl+bind+-"),
    ("moved", "mac", "zoomOut", &["["], Some(KeyError::MissingModifier), "["),
    ("moved", "mac", "switchToTab5", &["ctrl", "shift", "delete"], None, "ctrl+bind+shift+bind+delete"),
    ("moved", "mac", "pasteItem", &["ctrl", "command", "shift", "3"], None, "ctrl+bind+command+bind+shift+bind+3"),
    ("moved", "mac", "prettify", &["ctrl", "3"], None, "ctrl+bind+3"),
    ("moved", "mac", "resetZoom", &["q"], Some(KeyError::MissingModifier), "q"),
    ("moved", "mac", "moveTabLeft", &["alt", "3"], None, "alt+bind+3"),
    ("moved", "mac", "editEnvironment", &["command", "f"], Some(KeyError::Duplicate), "command+bind+f"),
    ("moved", "mac", "switchToTab2", &["command", "alt", "f12", "f12"], None, "command+bind+alt+bind+f12"),
    ("moved", "mac", "switchToLastTab", &["command", "space"], Some(KeyError::Reserved), "command+bind+space"),
    ("moved", "mac", "switchToTab3", &["delete"], Some(KeyError::MissingModifier), "delete"),
    ("moved", "mac", "sidebarSearch", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "mac", "reopenLastClosedTab", &[], Some(KeyError::Empty), ""),
    ("moved", "mac", "switchToTab6", &["ctrl", "delete"], None, "ctrl+bind+delete"),
    ("moved", "mac", "switchToTabAtPosition", &["command", "s"], None, "command+bind+s"),
    ("moved", "mac", "openPreferences", &["alt", "q"], None, "alt+bind+q"),
    ("moved", "mac", "switchToTab3", &["ctrl", "q"], None, "ctrl+bind+q"),
    ("moved", "mac", "moveTabLeft", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "mac", "switchToTab7", &["alt", "s", "delete"], Some(KeyError::MultipleKeys), "alt+bind+s+bind+delete"),
    ("moved", "mac", "save", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "mac", "saveAllWorkspace", &["ctrl", "shift", "f1"], None, "ctrl+bind+shift+bind+f1"),
    ("moved", "mac", "openPreferences", &["alt", "y", "q"], Some(KeyError::MultipleKeys), "alt+bind+y+bind+q"),
    ("moved", "mac", "sidebarSearch", &["ctrl", "shift", "f12"], None, "ctrl+bind+shift+bind+f12"),
    ("moved", "windows", "switchToNextTab", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("moved", "windows", "saveAllTabs", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "windows", "triggerAutocomplete", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "windows", "switchToTab7", &["command", "alt", "y"], None, "command+bind+alt+bind+y"),
    ("moved", "windows", "save", &["s"], Some(KeyError::MissingModifier), "s"),
    ("moved", "windows", "saveAllTabs", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "windows", "zoomOut", &["alt", "q"], None, "alt+bind+q"),
    ("moved", "windows", "zoomOut", &["command", "space"], Some(KeyError::MissingModifier), "command+bind+space"),
    ("moved", "windows", "importCollection", &["ctrl", "shift", "y"], None, "ctrl+bind+shift+bind+y"),
    ("moved", "windows", "openPreferences", &["command", "shift", "delete"], None, "command+bind+shift+bind+delete"),
    ("moved", "windows", "renameItem", &["ctrl", "alt", "f5"], None, "ctrl+bind+alt+bind+f5"),
    ("moved", "windows", "switchToTab5", &["ctrl", "command", "shift", "\\", "["], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+shift+bind+\\+bind+["),
    ("moved", "windows", "triggerAutocomplete", &["command", "f5"], None, "command+bind+f5"),
    ("moved", "windows", "save", &["ctrl", "f12"], None, "ctrl+bind+f12"),
    ("moved", "windows", "collapseSidebar", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("moved", "windows", "globalSearch", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("moved", "windows", "prettify", &["command", "alt", "3"], None, "command+bind+alt+bind+3"),
    ("moved", "windows", "switchToTabAtPosition", &["ctrl", "f5"], None, "ctrl+bind+f5"),
    ("moved", "windows", "resetZoom", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("moved", "windows", "saveAllTabs", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "windows", "switchToTab6", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("moved", "windows", "zoomIn", &["command", "shift", "f5", "\\"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+f5+bind+\\"),
    ("moved", "windows", "switchToTab1", &["ctrl", "command", "alt", "["], None, "ctrl+bind+command+bind+alt+bind+["),
    ("moved", "windows", "save", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "windows", "sidebarSearch", &["alt", "-", "q"], Some(KeyError::MultipleKeys), "alt+bind+-+bind+q"),
    ("moved", "windows", "switchToPreviousTab", &["ctrl", "alt", "shift", "y"], None, "ctrl+bind+alt+bind+shift+bind+y"),
    ("moved", "windows", "saveAllWorkspace", &["shift", "f"], None, "shift+bind+f"),
    ("moved", "windows", "moveTabLeft", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "switchToTab7", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "triggerAutocomplete", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("moved", "windows", "switchToTab1", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("moved", "windows", "closeBruno", &["command", "alt", "\\"], None, "command+bind+alt+bind+\\"),
    ("moved", "windows", "zoomIn", &["ctrl", "command", "shift", "w"], None, "ctrl+bind+command+bind+shift+bind+w"),
    ("moved", "windows", "saveAllWorkspace", &["command", "y"], Some(KeyError::MissingModifier), "command+bind+y"),
    ("moved", "windows", "zoomOut", &["ctrl", "9", "y"], Some(KeyError::MultipleKeys), "ctrl+bind+9+bind+y"),
    ("moved", "windows", "reopenLastClosedTab", &["ctrl", "command", "delete"], None, "ctrl+bind+command+bind+delete"),
    ("moved", "windows", "switchToTab2", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("moved", "windows", "newRequest", &["ctrl", "f1"], None, "ctrl+bind+f1"),
    ("moved", "windows", "switchToTab7", &["shift", "w"], None, "shift+bind+w"),
    ("moved", "windows", "triggerAutocomplete", &["alt", "shift", "f12"], None, "alt+bind+shift+bind+f12"),
    ("moved", "windows", "closeBruno", &["command", "f"], Some(KeyError::MissingModifier), "command+bind+f"),
    ("moved", "windows", "collapseSidebar", &["ctrl", "shift", "w"], Some(KeyError::Duplicate), "ctrl+bind+shift+bind+w"),
    ("moved", "windows", "changeLayout", &["alt", "f1"], None, "alt+bind+f1"),
    ("moved", "windows", "triggerAutocomplete", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "windows", "save", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("moved", "windows", "copyItem", &["alt", "delete"], None, "alt+bind+delete"),
    ("moved", "windows", "switchToPreviousTab", &["ctrl", "shift", "\\", "delete"], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+\\+bind+delete"),
    ("moved", "windows", "reopenLastClosedTab", &["w"], Some(KeyError::MissingModifier), "w"),
    ("moved", "windows", "openPreferences", &["alt", "s", "s"], None, "alt+bind+s"),
    ("moved", "windows", "switchToLastTab", &["ctrl", "command", "shift", "f12"], None, "ctrl+bind+command+bind+shift+bind+f12"),
    ("moved", "windows", "importCollection", &["ctrl", "space", "f12"], Some(KeyError::MultipleKeys), "ctrl+bind+space+bind+f12"),
    ("moved", "windows", "openTerminal", &["shift", "9", "["], Some(KeyError::MultipleKeys), "shift+bind+9+bind+["),
    ("moved", "windows", "pasteItem", &["ctrl", "command", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+alt+bind+shift"),
    ("moved", "windows", "triggerAutocomplete", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("moved", "windows", "switchToPreviousTab", &["command", "f12"], None, "command+bind+f12"),
    ("moved", "windows", "globalSearch", &["command", "alt", "f", "f1"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+f+bind+f1"),
    ("moved", "windows", "sidebarSearch", &["\\"], Some(KeyError::MissingModifier), "\\"),
    ("moved", "windows", "cloneItem", &["ctrl", "y"], Some(KeyError::Reserved), "ctrl+bind+y"),
    ("moved", "windows", "switchToLastTab", &["command", "shift", "3", "w"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+3+bind+w"),
    ("moved", "windows", "collapseSidebar", &["ctrl", "3"], Some(KeyError::Duplicate), "ctrl+bind+3"),
    ("moved", "windows", "switchToTab8", &["alt", "q"], None, "alt+bind+q"),
    ("moved", "windows", "switchToTabAtPosition", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "windows", "closeAllTabs", &["space"], Some(KeyError::MissingModifier), "space"),
    ("moved", "windows", "renameItem", &["alt", "shift", "delete"], None, "alt+bind+shift+bind+delete"),
    ("moved", "windows", "zoomOut", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "windows", "resetZoom", &["ctrl", "command", "alt", "shift", "y", "9"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+alt+bind+shift+bind+y+bind+9"),
    ("moved", "windows", "triggerAutocomplete", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("moved", "windows", "switchToTab3", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "windows", "sendRequest", &["command", "alt", "shift", "f5"], None, "command+bind+alt+bind+shift+bind+f5"),
    ("moved", "windows", "closeBruno", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("moved", "windows", "sidebarSearch", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "zoomIn", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "windows", "closeBruno", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "sendRequest", &["command", "alt", "shift", "f1"], None, "command+bind+alt+bind+shift+bind+f1"),
    ("moved", "windows", "saveAllTabs", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "switchToTab8", &["ctrl", "alt", "y", "y"], None, "ctrl+bind+alt+bind+y"),
    ("moved", "windows", "openTerminal", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("moved", "windows", "switchToTab1", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("moved", "windows", "openCollection", &["ctrl", "alt", "y", "3"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+y+bind+3"),
    ("moved", "windows", "switchToPreviousTab", &["9", "f1"], Some(KeyError::MultipleKeys), "9+bind+f1"),
    ("moved", "windows", "renameItem", &["shift", "f12"], None, "shift+bind+f12"),
    ("moved", "windows", "switchToTab7", &["alt", "9", "f1"], Some(KeyError::MultipleKeys), "alt+bind+9+bind+f1"),
    ("moved", "windows", "reopenLastClosedTab", &["alt", "f"], None, "alt+bind+f"),
    ("moved", "windows", "moveTabLeft", &["ctrl", "command", "alt", "f"], None, "ctrl+bind+command+bind+alt+bind+f"),
    ("moved", "windows", "collapseSidebar", &["ctrl", "alt", "shift", "3"], None, "ctrl+bind+alt+bind+shift+bind+3"),
    ("moved", "windows", "save", &["-", "3"], Some(KeyError::MissingModifier), "-+bind+3"),
    ("moved", "windows", "sidebarSearch", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("moved", "windows", "zoomOut", &["command", "alt", "y"], None, "command+bind+alt+bind+y"),
    ("moved", "windows", "saveAllTabs", &["alt", "shift", "space", "f"], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+space+bind+f"),
    ("moved", "windows", "switchToLastTab", &["command", "alt", "y"], None, "command+bind+alt+bind+y"),
    ("moved", "windows", "switchToPreviousTab", &["shift", "f"], None, "shift+bind+f"),
    ("moved", "windows", "switchToTab3", &["\\", "space"], Some(KeyError::MissingModifier), "\\+bind+space"),
    ("moved", "windows", "changeLayout", &["ctrl", "-", "-"], Some(KeyError::Duplicate), "ctrl+bind+-"),
    ("moved", "windows", "saveAllWorkspace", &["alt", "3", "-"], Some(KeyError::MultipleKeys), "alt+bind+3+bind+-"),
    ("moved", "windows", "switchToTab3", &["ctrl", "enter"], Some(KeyError::Duplicate), "ctrl+bind+enter"),
    ("moved", "windows", "collapseSidebar", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("moved", "windows", "switchToTab2", &["ctrl", "command", "delete"], None, "ctrl+bind+command+bind+delete"),
    ("moved", "windows", "saveAllTabs", &["ctrl", "alt", "shift", "y"], None, "ctrl+bind+alt+bind+shift+bind+y"),
    ("moved", "windows", "switchToTab7", &["s", "f5"], Some(KeyError::MultipleKeys), "s+bind+f5"),
    ("moved", "windows", "switchToTab1", &["command", "alt", "w", "q"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+w+bind+q"),
    ("moved", "windows", "globalSearch", &["command", "delete"], Some(KeyError::MissingModifier), "command+bind+delete"),
    ("moved", "windows", "copyItem", &["command", "alt", "shift"], Some(KeyError::OnlyModifiers), "command+bind+alt+bind+shift"),
    ("moved", "windows", "newRequest", &["alt", "w"], Some(KeyError::Duplicate), "alt+bind+w"),
    ("moved", "windows", "switchToTabAtPosition", &["command", "9"], Some(KeyError::MissingModifier), "command+bind+9"),
    ("moved", "windows", "moveTabRight", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "windows", "renameItem", &["ctrl", "q"], None, "ctrl+bind+q"),
    ("moved", "windows", "closeAllTabs", &["ctrl", "\\"], Some(KeyError::Duplicate), "ctrl+bind+\\"),
    ("moved", "windows", "switchToTabAtPosition", &["command", "shift", "delete"], None, "command+bind+shift+bind+delete"),
    ("moved", "windows", "switchToNextTab", &["alt", "3", "-"], Some(KeyError::MultipleKeys), "alt+bind+3+bind+-"),
    ("moved", "windows", "prettify", &["ctrl", "command", "s"], None, "ctrl+bind+command+bind+s"),
    ("moved", "windows", "saveAllWorkspace", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("moved", "windows", "switchToNextTab", &["ctrl", "command", "alt", "["], None, "ctrl+bind+command+bind+alt+bind+["),
    ("moved", "windows", "moveTabLeft", &["s"], Some(KeyError::MissingModifier), "s"),
    ("moved", "windows", "newRequest", &["ctrl", "alt", "shift", "3"], None, "ctrl+bind+alt+bind+shift+bind+3"),
    ("moved", "windows", "editEnvironment", &["alt", "f5", "-"], Some(KeyError::MultipleKeys), "alt+bind+f5+bind+-"),
    ("moved", "windows", "editEnvironment", &["f1"], Some(KeyError::Reserved), "f1"),
    ("moved", "windows", "switchToTab8", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "windows", "openTerminal", &["ctrl", "-"], Some(KeyError::Duplicate), "ctrl+bind+-"),
    ("moved", "windows", "triggerAutocomplete", &["q"], Some(KeyError::MissingModifier), "q"),
    ("moved", "windows", "closeTab", &["ctrl", "command", "s"], None, "ctrl+bind+command+bind+s"),
    ("moved", "windows", "zoomOut", &["ctrl", "y", "w"], Some(KeyError::MultipleKeys), "ctrl+bind+y+bind+w"),
    ("moved", "windows", "moveTabRight", &["ctrl", "command", "shift", "["], None, "ctrl+bind+command+bind+shift+bind+["),
    ("moved", "windows", "renameItem", &["f12"], Some(KeyError::Reserved), "f12"),
    ("moved", "windows", "cloneItem", &["command", "alt", "3"], None, "command+bind+alt+bind+3"),
    ("moved", "windows", "switchToTab7", &["shift", "f12"], None, "shift+bind+f12"),
    ("moved", "windows", "resetZoom", &["3"], Some(KeyError::MissingModifier), "3"),
    ("moved", "windows", "globalSearch", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("moved", "windows", "openPreferences", &["shift", "f", "w"], Some(KeyError::MultipleKeys), "shift+bind+f+bind+w"),
    ("moved", "windows", "prettify", &["ctrl", "command", "alt", "s"], None, "ctrl+bind+command+bind+alt+bind+s"),
    ("moved", "windows", "switchToTab4", &["shift", "y"], None, "shift+bind+y"),
    ("moved", "windows", "editEnvironment", &["shift", "y"], None, "shift+bind+y"),
    ("moved", "windows", "saveAllWorkspace", &["command", "delete"], Some(KeyError::MissingModifier), "command+bind+delete"),
    ("moved", "windows", "switchToTab8", &["w"], Some(KeyError::MissingModifier), "w"),
    ("moved", "windows", "collapseSidebar", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("moved", "windows", "changeLayout", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "windows", "cloneItem", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "windows", "switchToTab4", &["shift", "-", "3"], Some(KeyError::MultipleKeys), "shift+bind+-+bind+3"),
    ("moved", "windows", "zoomOut", &["ctrl", "alt", "shift", "f"], None, "ctrl+bind+alt+bind+shift+bind+f"),
    ("moved", "windows", "switchToTab7", &["alt", "\\", "delete"], Some(KeyError::MultipleKeys), "alt+bind+\\+bind+delete"),
    ("moved", "windows", "switchToTab1", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "windows", "renameItem", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "windows", "collapseSidebar", &["ctrl", "alt", "shift", "f5"], None, "ctrl+bind+alt+bind+shift+bind+f5"),
    ("moved", "windows", "resetZoom", &["ctrl", "command", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+alt+bind+shift"),
    ("moved", "windows", "switchToTab2", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "windows", "switchToTabAtPosition", &["ctrl", "command", "y", "f12"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+y+bind+f12"),
    ("moved", "windows", "switchToTab8", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "switchToTab4", &["command", "f12"], None, "command+bind+f12"),
    ("moved", "windows", "switchToNextTab", &["ctrl", "command", "9"], None, "ctrl+bind+command+bind+9"),
    ("moved", "windows", "switchToTab2", &["ctrl", "alt", "[", "\\"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+[+bind+\\"),
    ("moved", "windows", "collapseSidebar", &["["], Some(KeyError::MissingModifier), "["),
    ("moved", "windows", "switchToTab2", &["ctrl", "command", "shift", "-"], None, "ctrl+bind+command+bind+shift+bind+-"),
    ("moved", "windows", "saveAllTabs", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "switchToTab8", &["shift", "f"], None, "shift+bind+f"),
    ("moved", "windows", "copyItem", &["ctrl", "delete", "f1"], Some(KeyError::MultipleKeys), "ctrl+bind+delete+bind+f1"),
    ("moved", "windows", "changeLayout", &["command", "alt", "3"], None, "command+bind+alt+bind+3"),
    ("moved", "windows", "sendRequest", &["command", "shift", "w"], None, "command+bind+shift+bind+w"),
    ("moved", "windows", "save", &["f", "3"], Some(KeyError::MissingModifier), "f+bind+3"),
    ("moved", "windows", "cloneItem", &["ctrl", "command", "shift", "space"], None, "ctrl+bind+command+bind+shift+bind+space"),
    ("moved", "windows", "editEnvironment", &["delete", "s"], Some(KeyError::MissingModifier), "delete+bind+s"),
    ("moved", "windows", "switchToTab8", &["f5"], None, "f5"),
    ("moved", "windows", "switchToTab1", &["f1", "s"], Some(KeyError::MultipleKeys), "f1+bind+s"),
    ("moved", "windows", "save", &["ctrl", "\\"], Some(KeyError::Duplicate), "ctrl+bind+\\"),
    ("moved", "windows", "moveTabRight", &["f"], Some(KeyError::MissingModifier), "f"),
    ("moved", "windows", "save", &["command", "alt", "3", "\\"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+3+bind+\\"),
    ("moved", "windows", "resetZoom", &["ctrl", "-"], Some(KeyError::Duplicate), "ctrl+bind+-"),
    ("moved", "windows", "globalSearch", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "windows", "switchToPreviousTab", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "moveTabRight", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("moved", "windows", "switchToTab1", &["command", "space"], Some(KeyError::MissingModifier), "command+bind+space"),
    ("moved", "windows", "closeAllTabs", &["alt", "f5", "f"], Some(KeyError::MultipleKeys), "alt+bind+f5+bind+f"),
    ("moved", "windows", "changeLayout", &["ctrl", "f"], Some(KeyError::Duplicate), "ctrl+bind+f"),
    ("moved", "windows", "switchToTab3", &["command", "f5"], None, "command+bind+f5"),
    ("moved", "windows", "switchToTab8", &["s"], Some(KeyError::MissingModifier), "s"),
    ("moved", "windows", "switchToTab5", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("moved", "windows", "openPreferences", &["command", "alt", "shift"], Some(KeyError::OnlyModifiers), "command+bind+alt+bind+shift"),
    ("moved", "windows", "switchToPreviousTab", &["ctrl", "delete"], None, "ctrl+bind+delete"),
    ("moved", "windows", "openCollection", &["alt", "space"], Some(KeyError::Reserved), "alt+bind+space"),
    ("moved", "windows", "switchToLastTab", &["space"], Some(KeyError::MissingModifier), "space"),
    ("moved", "windows", "switchToNextTab", &["ctrl", "command", "-"], None, "ctrl+bind+command+bind+-"),
    ("moved", "windows", "saveAllWorkspace", &["ctrl", "command", "q"], None, "ctrl+bind+command+bind+q"),
    ("moved", "windows", "switchToTab2", &["command", "y"], Some(KeyError::MissingModifier), "command+bind+y"),
    ("moved", "windows", "pasteItem", &["f5"], None, "f5"),
    ("moved", "windows", "reopenLastClosedTab", &["alt", "shift", "[", "\\"], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+[+bind+\\"),
    ("moved", "windows", "moveTabLeft", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("moved", "windows", "closeBruno", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "switchToLastTab", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "windows", "switchToTab4", &["shift", "delete"], None, "shift+bind+delete"),
    ("moved", "windows", "saveAllWorkspace", &["ctrl", "shift", "y"], None, "ctrl+bind+shift+bind+y"),
    ("moved", "windows", "switchToLastTab", &["ctrl", "shift", "3"], None, "ctrl+bind+shift+bind+3"),
    ("moved", "windows", "switchToTab6", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "windows", "switchToTab6", &["ctrl", "shift", "-", "f1"], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+-+bind+f1"),
    ("moved", "windows", "zoomIn", &["alt", "s", "3"], Some(KeyError::MultipleKeys), "alt+bind+s+bind+3"),
    ("moved", "windows", "zoomOut", &["s"], Some(KeyError::MissingModifier), "s"),
    ("moved", "windows", "openCollection", &["alt", "3"], None, "alt+bind+3"),
    ("moved", "windows", "closeTab", &["ctrl", "command", "9"], None, "ctrl+bind+command+bind+9"),
    ("moved", "windows", "closeTab", &["ctrl", "w"], None, "ctrl+bind+w"),
    ("moved", "windows", "saveAllTabs", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "changeLayout", &["ctrl", "alt", "shift", "y"], None, "ctrl+bind+alt+bind+shift+bind+y"),
    ("moved", "windows", "prettify", &["f12"], Some(KeyError::Reserved), "f12"),
    ("moved", "windows", "moveTabLeft", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "openPreferences", &["command", "alt", "shift"], Some(KeyError::OnlyModifiers), "command+bind+alt+bind+shift"),
    ("moved", "windows", "changeLayout", &["alt", "q"], None, "alt+bind+q"),
    ("moved", "windows", "sidebarSearch", &["ctrl", "command", "f5", "["], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+f5+bind+["),
    ("moved", "windows", "switchToTab5", &["command", "\\"], Some(KeyError::MissingModifier), "command+bind+\\"),
    ("moved", "windows", "moveTabRight", &["command", "alt", "shift"], Some(KeyError::OnlyModifiers), "command+bind+alt+bind+shift"),
    ("moved", "windows", "switchToTab5", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "windows", "changeLayout", &["ctrl", "command", "space", "f1"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+space+bind+f1"),
    ("moved", "windows", "editEnvironment", &["ctrl", "alt", "shift", "f5", "\\"], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+shift+bind+f5+bind+\\"),
    ("moved", "windows", "pasteItem", &["ctrl", "w"], None, "ctrl+bind+w"),
    ("moved", "windows", "switchToTab3", &["alt", "shift", "delete"], None, "alt+bind+shift+bind+delete"),
    ("moved", "windows", "newRequest", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "windows", "closeAllTabs", &["ctrl", "command", "\\"], None, "ctrl+bind+command+bind+\\"),
    ("moved", "windows", "saveAllTabs", &["shift", "f12", "q"], Some(KeyError::MultipleKeys), "shift+bind+f12+bind+q"),
    ("moved", "windows", "openPreferences", &["command", "alt", "3", "f1"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+3+bind+f1"),
    ("moved", "windows", "switchToTab4", &["y", "\\"], Some(KeyError::MissingModifier), "y+bind+\\"),
    ("moved", "windows", "reopenLastClosedTab", &["ctrl", "shift", "-", "f12"], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+-+bind+f12"),
    ("moved", "windows", "reopenLastClosedTab", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "windows", "switchToTab8", &["\\"], Some(KeyError::MissingModifier), "\\"),
    ("moved", "windows", "cloneItem", &["shift", "f", "delete"], Some(KeyError::MultipleKeys), "shift+bind+f+bind+delete"),
    ("moved", "windows", "renameItem", &["shift", "9"], None, "shift+bind+9"),
    ("moved", "windows", "pasteItem", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("moved", "windows", "switchToTab1", &["ctrl", "command", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+shift"),
    ("moved", "windows", "triggerAutocomplete", &["command", "f"], Some(KeyError::MissingModifier), "command+bind+f"),
    ("moved", "windows", "openCollection", &["shift", "f12"], None, "shift+bind+f12"),
    ("moved", "windows", "editEnvironment", &["alt", "shift", "\\", "y"], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+\\+bind+y"),
    ("moved", "windows", "zoomIn", &["ctrl", "command"], Some(KeyError::OnlyModifiers), "ctrl+bind+command"),
    ("moved", "windows", "triggerAutocomplete", &["ctrl", "s", "f12"], Some(KeyError::MultipleKeys), "ctrl+bind+s+bind+f12"),
    ("moved", "windows", "openCollection", &["ctrl", "alt", "\\", "["], Some(KeyError::MultipleKeys), "ctrl+bind+alt+bind+\\+bind+["),
    ("moved", "windows", "switchToPreviousTab", &["ctrl", "command", "alt", "delete"], None, "ctrl+bind+command+bind+alt+bind+delete"),
    ("moved", "windows", "switchToPreviousTab", &["w"], Some(KeyError::MissingModifier), "w"),
    ("moved", "windows", "newRequest", &["ctrl", "command", "shift", "space", "f1"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+shift+bind+space+bind+f1"),
    ("moved", "windows", "switchToTab8", &["command", "alt", "delete"], None, "command+bind+alt+bind+delete"),
    ("moved", "windows", "switchToTab7", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "openPreferences", &["ctrl", "q"], None, "ctrl+bind+q"),
    ("moved", "windows", "saveAllWorkspace", &["ctrl", "delete", "f"], Some(KeyError::MultipleKeys), "ctrl+bind+delete+bind+f"),
    ("moved", "windows", "collapseSidebar", &["ctrl", "alt", "q"], None, "ctrl+bind+alt+bind+q"),
    ("moved", "windows", "switchToTab4", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "windows", "newRequest", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("moved", "windows", "copyItem", &["command", "delete"], Some(KeyError::MissingModifier), "command+bind+delete"),
    ("moved", "windows", "prettify", &["command", "y"], Some(KeyError::MissingModifier), "command+bind+y"),
    ("moved", "windows", "switchToNextTab", &["ctrl", "command", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+alt+bind+shift"),
    ("moved", "windows", "switchToTab5", &["alt", "9"], None, "alt+bind+9"),
    ("moved", "windows", "closeBruno", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "windows", "switchToPreviousTab", &["9"], Some(KeyError::MissingModifier), "9"),
    ("moved", "windows", "editEnvironment", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "switchToTab5", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "windows", "switchToTab7", &["alt", "shift", "f12"], None, "alt+bind+shift+bind+f12"),
    ("moved", "windows", "sidebarSearch", &["command", "shift", "f5"], None, "command+bind+shift+bind+f5"),
    ("moved", "windows", "switchToPreviousTab", &["ctrl", "alt", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt+bind+shift"),
    ("moved", "windows", "cloneItem", &["ctrl", "shift", "f", "["], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+f+bind+["),
    ("moved", "windows", "switchToTab1", &["ctrl", "command", "alt", "s", "\\"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+alt+bind+s+bind+\\"),
    ("moved", "windows", "zoomOut", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "windows", "prettify", &["ctrl", "-", "s"], Some(KeyError::MultipleKeys), "ctrl+bind+-+bind+s"),
    ("moved", "windows", "zoomOut", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
    ("moved", "windows", "resetZoom", &["command", "shift", "f"], None, "command+bind+shift+bind+f"),
    ("moved", "windows", "moveTabRight", &["ctrl", "alt", "shift", "["], None, "ctrl+bind+alt+bind+shift+bind+["),
    ("moved", "windows", "openPreferences", &["f1", "y"], Some(KeyError::MultipleKeys), "f1+bind+y"),
    ("moved", "windows", "switchToTab4", &["alt", "\\"], None, "alt+bind+\\"),
    ("moved", "windows", "importCollection", &["shift", "9"], None, "shift+bind+9"),
    ("moved", "windows", "switchToTabAtPosition", &["alt", "y"], None, "alt+bind+y"),
    ("moved", "windows", "resetZoom", &["alt", "y"], None, "alt+bind+y"),
    ("moved", "windows", "switchToTab5", &["9", "f12"], Some(KeyError::MultipleKeys), "9+bind+f12"),
    ("moved", "windows", "saveAllTabs", &["alt", "9"], None, "alt+bind+9"),
    ("moved", "windows", "importCollection", &["ctrl", "command", "f1"], None, "ctrl+bind+command+bind+f1"),
    ("moved", "windows", "prettify", &["ctrl", "shift", "space"], None, "ctrl+bind+shift+bind+space"),
    ("moved", "windows", "globalSearch", &["ctrl", "command"], Some(KeyError::OnlyModifiers), "ctrl+bind+command"),
    ("moved", "windows", "switchToTab8", &["command", "y"], Some(KeyError::MissingModifier), "command+bind+y"),
    ("moved", "windows", "triggerAutocomplete", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "windows", "switchToTab8", &["ctrl", "alt", "shift", "f"], None, "ctrl+bind+alt+bind+shift+bind+f"),
    ("moved", "windows", "closeTab", &["ctrl", "alt", "space"], None, "ctrl+bind+alt+bind+space"),
    ("moved", "windows", "closeAllTabs", &["s", "f5"], Some(KeyError::MultipleKeys), "s+bind+f5"),
    ("moved", "windows", "switchToTab2", &["f1"], Some(KeyError::Reserved), "f1"),
    ("moved", "windows", "switchToTab1", &["command", "9"], Some(KeyError::MissingModifier), "command+bind+9"),
    ("moved", "windows", "editEnvironment", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("moved", "windows", "sidebarSearch", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "resetZoom", &["shift", "space"], None, "shift+bind+space"),
    ("moved", "windows", "sidebarSearch", &["ctrl", "y"], Some(KeyError::Reserved), "ctrl+bind+y"),
    ("moved", "windows", "zoomOut", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "switchToTab6", &["command", "shift", "\\"], None, "command+bind+shift+bind+\\"),
    ("moved", "windows", "switchToNextTab", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "windows", "globalSearch", &["f1"], Some(KeyError::Reserved), "f1"),
    ("moved", "windows", "openCollection", &["space"], Some(KeyError::MissingModifier), "space"),
    ("moved", "windows", "closeBruno", &["9"], Some(KeyError::MissingModifier), "9"),
    ("moved", "windows", "switchToTab2", &["command", "shift", "[", "y"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+[+bind+y"),
    ("moved", "windows", "closeAllTabs", &["alt", "shift", "space", "["], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+space+bind+["),
    ("moved", "windows", "importCollection", &["ctrl", "shift", "\\", "f5"], Some(KeyError::MultipleKeys), "ctrl+bind+shift+bind+\\+bind+f5"),
    ("moved", "windows", "switchToTab3", &["ctrl", "w"], None, "ctrl+bind+w"),
    ("moved", "windows", "editEnvironment", &["command", "alt", "shift", "space"], None, "command+bind+alt+bind+shift+bind+space"),
    ("moved", "windows", "renameItem", &["shift", "f"], None, "shift+bind+f"),
    ("moved", "windows", "pasteItem", &["f5"], None, "f5"),
    ("moved", "windows", "cloneItem", &["f5"], None, "f5"),
    ("moved", "windows", "zoomIn", &["command", "shift", "s"], None, "command+bind+shift+bind+s"),
    ("moved", "windows", "saveAllTabs", &["-", "w"], Some(KeyError::MissingModifier), "-+bind+w"),
    ("moved", "windows", "saveAllTabs", &["command", "["], Some(KeyError::MissingModifier), "command+bind+["),
    ("moved", "windows", "newRequest", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "windows", "saveAllTabs", &["alt", "shift", "space"], None, "alt+bind+shift+bind+space"),
    ("moved", "windows", "moveTabRight", &["command", "alt", "shift", "-"], None, "command+bind+alt+bind+shift+bind+-"),
    ("moved", "windows", "sendRequest", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "windows", "importCollection", &["ctrl", "shift", "f1"], None, "ctrl+bind+shift+bind+f1"),
    ("moved", "windows", "switchToTab2", &["ctrl", "command", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+command+bind+alt"),
    ("moved", "windows", "globalSearch", &["command", "alt", "s", "delete"], Some(KeyError::MultipleKeys), "command+bind+alt+bind+s+bind+delete"),
    ("moved", "windows", "switchToPreviousTab", &["command", "s"], Some(KeyError::MissingModifier), "command+bind+s"),
    ("moved", "windows", "switchToTab1", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "windows", "collapseSidebar", &["ctrl", "command", "alt", "shift", "q", "-"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+alt+bind+shift+bind+q+bind+-"),
    ("moved", "windows", "openPreferences", &["shift", "3", "s"], Some(KeyError::MultipleKeys), "shift+bind+3+bind+s"),
    ("moved", "windows", "switchToTab7", &["command", "alt", "y"], None, "command+bind+alt+bind+y"),
    ("moved", "windows", "resetZoom", &["shift", "s", "s"], None, "shift+bind+s"),
    ("moved", "windows", "openTerminal", &["ctrl", "-", "f5"], Some(KeyError::MultipleKeys), "ctrl+bind+-+bind+f5"),
    ("moved", "windows", "save", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "windows", "switchToTab7", &["ctrl", "command", "["], None, "ctrl+bind+command+bind+["),
    ("moved", "windows", "openCollection", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "windows", "saveAllWorkspace", &["command", "shift", "["], None, "command+bind+shift+bind+["),
    ("moved", "windows", "collapseSidebar", &["ctrl", "alt", "shift", "y"], None, "ctrl+bind+alt+bind+shift+bind+y"),
    ("moved", "windows", "cloneItem", &["command", "shift", "f"], None, "command+bind+shift+bind+f"),
    ("moved", "windows", "switchToPreviousTab", &["f1"], Some(KeyError::Reserved), "f1"),
    ("moved", "windows", "sidebarSearch", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("moved", "windows", "resetZoom", &["command", "3"], Some(KeyError::MissingModifier), "command+bind+3"),
    ("moved", "windows", "switchToLastTab", &["f", "f12"], Some(KeyError::MultipleKeys), "f+bind+f12"),
    ("moved", "windows", "saveAllWorkspace", &["alt", "f5", "\\"], Some(KeyError::MultipleKeys), "alt+bind+f5+bind+\\"),
    ("moved", "windows", "triggerAutocomplete", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "windows", "switchToTab4", &["ctrl", "command", "alt", "shift", "w", "delete"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+alt+bind+shift+bind+w+bind+delete"),
    ("moved", "windows", "resetZoom", &["ctrl", "1"], Some(KeyError::Duplicate), "ctrl+bind+1"),
    ("moved", "windows", "closeTab", &["space"], Some(KeyError::MissingModifier), "space"),
    ("moved", "windows", "switchToTab2", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "windows", "sidebarSearch", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "windows", "switchToTab5", &["shift", "f5"], None, "shift+bind+f5"),
    ("moved", "windows", "importCollection", &["ctrl", "q"], None, "ctrl+bind+q"),
    ("moved", "windows", "zoomOut", &["f5", "9"], Some(KeyError::MultipleKeys), "f5+bind+9"),
    ("moved", "windows", "newRequest", &["ctrl", "alt", "3"], None, "ctrl+bind+alt+bind+3"),
    ("moved", "windows", "switchToTab1", &["space", "q", "shift", "command"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+space+bind+q"),
    ("moved", "windows", "openCollection", &["\\"], Some(KeyError::MissingModifier), "\\"),
    ("moved", "windows", "renameItem", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "windows", "saveAllWorkspace", &["command", "f5"], None, "command+bind+f5"),
    ("moved", "windows", "globalSearch", &["command", "alt", "-"], None, "command+bind+alt+bind+-"),
    ("moved", "windows", "openTerminal", &["f"], Some(KeyError::MissingModifier), "f"),
    ("moved", "windows", "closeBruno", &["command"], Some(KeyError::OnlyModifiers), "command"),
    ("moved", "windows", "openTerminal", &["ctrl", "command", "f5"], None, "ctrl+bind+command+bind+f5"),
    ("moved", "windows", "saveAllTabs", &["alt", "shift", "s"], Some(KeyError::Duplicate), "alt+bind+shift+bind+s"),
    ("moved", "windows", "openCollection", &["command", "shift", "3"], None, "command+bind+shift+bind+3"),
    ("moved", "windows", "openCollection", &["command", "["], Some(KeyError::MissingModifier), "command+bind+["),
    ("moved", "windows", "closeBruno", &["shift", "space"], None, "shift+bind+space"),
    ("moved", "windows", "switchToNextTab", &["3"], Some(KeyError::MissingModifier), "3"),
    ("moved", "windows", "closeTab", &["alt", "shift", "-", "f5"], Some(KeyError::MultipleKeys), "alt+bind+shift+bind+-+bind+f5"),
    ("moved", "windows", "openCollection", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "windows", "switchToTabAtPosition", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "renameItem", &["command", "alt", "q"], None, "command+bind+alt+bind+q"),
    ("moved", "windows", "switchToTab5", &["ctrl", "command", "alt", "shift", "3"], None, "ctrl+bind+command+bind+alt+bind+shift+bind+3"),
    ("moved", "windows", "saveAllWorkspace", &["alt", "3"], None, "alt+bind+3"),
    ("moved", "windows", "copyItem", &["ctrl", "command", "shift", "3"], None, "ctrl+bind+command+bind+shift+bind+3"),
    ("moved", "windows", "switchToLastTab", &["command", "shift"], Some(KeyError::OnlyModifiers), "command+bind+shift"),
    ("moved", "windows", "switchToLastTab", &["command", "w"], Some(KeyError::MissingModifier), "command+bind+w"),
    ("moved", "windows", "pasteItem", &["command", "shift", "delete", "f1"], Some(KeyError::MultipleKeys), "command+bind+shift+bind+delete+bind+f1"),
    ("moved", "windows", "triggerAutocomplete", &["ctrl", "alt", "shift", "q"], None, "ctrl+bind+alt+bind+shift+bind+q"),
    ("moved", "windows", "prettify", &["f5", "\\"], Some(KeyError::MultipleKeys), "f5+bind+\\"),
    ("moved", "windows", "sidebarSearch", &["alt", "shift"], Some(KeyError::OnlyModifiers), "alt+bind+shift"),
    ("moved", "windows", "openPreferences", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "windows", "switchToNextTab", &["alt"], Some(KeyError::OnlyModifiers), "alt"),
    ("moved", "windows", "resetZoom", &["ctrl", "command", "shift", "9"], None, "ctrl+bind+command+bind+shift+bind+9"),
    ("moved", "windows", "openTerminal", &["alt", "shift", "space"], None, "alt+bind+shift+bind+space"),
    ("moved", "windows", "zoomOut", &["alt", "q", "q"], None, "alt+bind+q"),
    ("moved", "windows", "switchToTab7", &["3", "delete"], Some(KeyError::MissingModifier), "3+bind+delete"),
    ("moved", "windows", "switchToNextTab", &["ctrl", "3", "q"], Some(KeyError::MultipleKeys), "ctrl+bind+3+bind+q"),
    ("moved", "windows", "sidebarSearch", &["ctrl", "command", "alt", "f"], None, "ctrl+bind+command+bind+alt+bind+f"),
    ("moved", "windows", "switchToTab1", &["alt", "shift", "f"], Some(KeyError::Duplicate), "alt+bind+shift+bind+f"),
    ("moved", "windows", "saveAllWorkspace", &["command", "f5"], None, "command+bind+f5"),
    ("moved", "windows", "openPreferences", &["alt", "space"], Some(KeyError::Reserved), "alt+bind+space"),
    ("moved", "windows", "closeBruno", &["command", "shift", "delete"], None, "command+bind+shift+bind+delete"),
    ("moved", "windows", "reopenLastClosedTab", &["ctrl", "command", "f5", "y"], Some(KeyError::MultipleKeys), "ctrl+bind+command+bind+f5+bind+y"),
    ("moved", "windows", "switchToTab5", &["command", "shift", "\\"], None, "command+bind+shift+bind+\\"),
    ("moved", "windows", "zoomOut", &["3"], Some(KeyError::MissingModifier), "3"),
    ("moved", "windows", "triggerAutocomplete", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "windows", "moveTabLeft", &["ctrl", "command"], Some(KeyError::OnlyModifiers), "ctrl+bind+command"),
    ("moved", "windows", "closeAllTabs", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "switchToTab6", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("moved", "windows", "cloneItem", &["alt", "\\"], None, "alt+bind+\\"),
    ("moved", "windows", "openTerminal", &["ctrl", "alt"], Some(KeyError::OnlyModifiers), "ctrl+bind+alt"),
    ("moved", "windows", "resetZoom", &["shift"], Some(KeyError::OnlyModifiers), "shift"),
    ("moved", "windows", "sidebarSearch", &["ctrl", "f12"], None, "ctrl+bind+f12"),
    ("moved", "windows", "switchToTab8", &["command", "alt", "shift"], Some(KeyError::OnlyModifiers), "command+bind+alt+bind+shift"),
    ("moved", "windows", "openTerminal", &["command", "alt", "delete"], None, "command+bind+alt+bind+delete"),
    ("moved", "windows", "resetZoom", &["command", "alt"], Some(KeyError::OnlyModifiers), "command+bind+alt"),
    ("moved", "windows", "moveTabRight", &["ctrl", "3", "f5"], Some(KeyError::MultipleKeys), "ctrl+bind+3+bind+f5"),
    ("moved", "windows", "editEnvironment", &["ctrl", "alt", "shift", "delete"], None, "ctrl+bind+alt+bind+shift+bind+delete"),
    ("moved", "windows", "switchToTab5", &["command", "delete"], Some(KeyError::MissingModifier), "command+bind+delete"),
    ("moved", "windows", "save", &["ctrl"], Some(KeyError::OnlyModifiers), "ctrl"),
    ("moved", "windows", "switchToTab4", &["command", "alt", "s", "["], Some(KeyError::MultipleKeys), "command+bind+alt+bind+s+bind+["),
    ("moved", "windows", "closeTab", &["shift", "s"], None, "shift+bind+s"),
    ("moved", "windows", "reopenLastClosedTab", &["alt", "y"], None, "alt+bind+y"),
    ("moved", "windows", "openTerminal", &["delete"], Some(KeyError::MissingModifier), "delete"),
    ("moved", "windows", "reopenLastClosedTab", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "openPreferences", &["command", "f"], Some(KeyError::MissingModifier), "command+bind+f"),
    ("moved", "windows", "save", &["command", "shift", "\\"], None, "command+bind+shift+bind+\\"),
    ("moved", "windows", "switchToTab1", &["alt", "shift", "\\"], None, "alt+bind+shift+bind+\\"),
    ("moved", "windows", "globalSearch", &["ctrl", "alt", "shift", "f"], None, "ctrl+bind+alt+bind+shift+bind+f"),
    ("moved", "windows", "pasteItem", &["space"], Some(KeyError::MissingModifier), "space"),
    ("moved", "windows", "openTerminal", &["alt", "s"], None, "alt+bind+s"),
    ("moved", "windows", "openPreferences", &["ctrl", "shift", "3"], None, "ctrl+bind+shift+bind+3"),
    ("moved", "windows", "zoomIn", &["ctrl", "f", "f11"], Some(KeyError::MultipleKeys), "ctrl+bind+f+bind+f11"),
    ("moved", "windows", "openPreferences", &[], Some(KeyError::Empty), ""),
    ("moved", "windows", "moveTabLeft", &["ctrl", "shift"], Some(KeyError::OnlyModifiers), "ctrl+bind+shift"),
];

/// Generated from `getKeyBindingDisplayTextByOS` (keyMappings.js) in Node.
#[rustfmt::skip]
const JS_DISPLAY: &[(&str, &str, &str, &str)] = &[
    ("none", "mac", "closeTab", "⌘ + W"),
    ("none", "mac", "closeAllTabs", "⇧ + ⌘ + W"),
    ("none", "mac", "save", "⌘ + S"),
    ("none", "mac", "saveAllTabs", "⇧ + ⌘ + S"),
    ("none", "mac", "saveAllWorkspace", "⌥ + ⇧ + S"),
    ("none", "mac", "reopenLastClosedTab", "⇧ + ⌘ + T"),
    ("none", "mac", "switchToTabAtPosition", "⌘ + ⌘ + 1 + 8"),
    ("none", "mac", "switchToLastTab", "⌘ + 9"),
    ("none", "mac", "switchToPreviousTab", "⇧ + ⌘ + ["),
    ("none", "mac", "switchToNextTab", "⇧ + ⌘ + ]"),
    ("none", "mac", "moveTabLeft", "⌘ + ["),
    ("none", "mac", "moveTabRight", "⌘ + ]"),
    ("none", "mac", "switchToTab1", "⌘ + 1"),
    ("none", "mac", "switchToTab2", "⌘ + 2"),
    ("none", "mac", "switchToTab3", "⌘ + 3"),
    ("none", "mac", "switchToTab4", "⌘ + 4"),
    ("none", "mac", "switchToTab5", "⌘ + 5"),
    ("none", "mac", "switchToTab6", "⌘ + 6"),
    ("none", "mac", "switchToTab7", "⌘ + 7"),
    ("none", "mac", "switchToTab8", "⌘ + 8"),
    ("none", "mac", "sidebarSearch", "⌘ + F"),
    ("none", "mac", "copyItem", "⌘ + C"),
    ("none", "mac", "pasteItem", "⌘ + V"),
    ("none", "mac", "cloneItem", "⌘ + D"),
    ("none", "mac", "renameItem", "⌘ + R"),
    ("none", "mac", "collapseSidebar", "⌘ + \\"),
    ("none", "mac", "sendRequest", "⌘ + ↩"),
    ("none", "mac", "changeLayout", "⌘ + J"),
    ("none", "mac", "prettify", "⌥ + ⇧ + F"),
    ("none", "mac", "triggerAutocomplete", "⌥ + ␣"),
    ("none", "mac", "importCollection", "⌘ + O"),
    ("none", "mac", "openCollection", "⇧ + ⌘ + O"),
    ("none", "mac", "editEnvironment", "⌘ + E"),
    ("none", "mac", "newRequest", "⌘ + N"),
    ("none", "mac", "globalSearch", "⌘ + K"),
    ("none", "mac", "zoomIn", "⌘ + ="),
    ("none", "mac", "zoomOut", "⌘ + -"),
    ("none", "mac", "resetZoom", "⌘ + 0"),
    ("none", "mac", "openTerminal", "⌘ + T"),
    ("none", "mac", "openPreferences", "⌘ + ,"),
    ("none", "mac", "closeBruno", "⌘ + Q"),
    ("none", "windows", "closeTab", "Ctrl + W"),
    ("none", "windows", "closeAllTabs", "Ctrl + Shift + W"),
    ("none", "windows", "save", "Ctrl + S"),
    ("none", "windows", "saveAllTabs", "Ctrl + Shift + S"),
    ("none", "windows", "saveAllWorkspace", "Alt + Shift + S"),
    ("none", "windows", "reopenLastClosedTab", "Ctrl + Shift + T"),
    ("none", "windows", "switchToTabAtPosition", "Ctrl + Ctrl + 1 + 8"),
    ("none", "windows", "switchToLastTab", "Ctrl + 9"),
    ("none", "windows", "switchToPreviousTab", "Ctrl + Shift + ["),
    ("none", "windows", "switchToNextTab", "Ctrl + Shift + ]"),
    ("none", "windows", "moveTabLeft", "Ctrl + ["),
    ("none", "windows", "moveTabRight", "Ctrl + ]"),
    ("none", "windows", "switchToTab1", "Ctrl + 1"),
    ("none", "windows", "switchToTab2", "Ctrl + 2"),
    ("none", "windows", "switchToTab3", "Ctrl + 3"),
    ("none", "windows", "switchToTab4", "Ctrl + 4"),
    ("none", "windows", "switchToTab5", "Ctrl + 5"),
    ("none", "windows", "switchToTab6", "Ctrl + 6"),
    ("none", "windows", "switchToTab7", "Ctrl + 7"),
    ("none", "windows", "switchToTab8", "Ctrl + 8"),
    ("none", "windows", "sidebarSearch", "Ctrl + F"),
    ("none", "windows", "copyItem", "Ctrl + C"),
    ("none", "windows", "pasteItem", "Ctrl + V"),
    ("none", "windows", "cloneItem", "Ctrl + D"),
    ("none", "windows", "renameItem", "Ctrl + R"),
    ("none", "windows", "collapseSidebar", "Ctrl + \\"),
    ("none", "windows", "sendRequest", "Ctrl + Enter"),
    ("none", "windows", "changeLayout", "Ctrl + J"),
    ("none", "windows", "prettify", "Alt + Shift + F"),
    ("none", "windows", "triggerAutocomplete", "Ctrl + Space"),
    ("none", "windows", "importCollection", "Ctrl + O"),
    ("none", "windows", "openCollection", "Ctrl + Shift + O"),
    ("none", "windows", "editEnvironment", "Ctrl + E"),
    ("none", "windows", "newRequest", "Ctrl + N"),
    ("none", "windows", "globalSearch", "Ctrl + K"),
    ("none", "windows", "zoomIn", "Ctrl + ="),
    ("none", "windows", "zoomOut", "Ctrl + -"),
    ("none", "windows", "resetZoom", "Ctrl + 0"),
    ("none", "windows", "openTerminal", "Ctrl + T"),
    ("none", "windows", "openPreferences", "Ctrl + ,"),
    ("none", "windows", "closeBruno", "Ctrl + Shift + Q"),
    ("none", "linux", "closeTab", "Ctrl + W"),
    ("none", "linux", "closeAllTabs", "Ctrl + Shift + W"),
    ("none", "linux", "save", "Ctrl + S"),
    ("none", "linux", "saveAllTabs", "Ctrl + Shift + S"),
    ("none", "linux", "saveAllWorkspace", "Alt + Shift + S"),
    ("none", "linux", "reopenLastClosedTab", "Ctrl + Shift + T"),
    ("none", "linux", "switchToTabAtPosition", "Ctrl + Ctrl + 1 + 8"),
    ("none", "linux", "switchToLastTab", "Ctrl + 9"),
    ("none", "linux", "switchToPreviousTab", "Ctrl + Shift + ["),
    ("none", "linux", "switchToNextTab", "Ctrl + Shift + ]"),
    ("none", "linux", "moveTabLeft", "Ctrl + ["),
    ("none", "linux", "moveTabRight", "Ctrl + ]"),
    ("none", "linux", "switchToTab1", "Ctrl + 1"),
    ("none", "linux", "switchToTab2", "Ctrl + 2"),
    ("none", "linux", "switchToTab3", "Ctrl + 3"),
    ("none", "linux", "switchToTab4", "Ctrl + 4"),
    ("none", "linux", "switchToTab5", "Ctrl + 5"),
    ("none", "linux", "switchToTab6", "Ctrl + 6"),
    ("none", "linux", "switchToTab7", "Ctrl + 7"),
    ("none", "linux", "switchToTab8", "Ctrl + 8"),
    ("none", "linux", "sidebarSearch", "Ctrl + F"),
    ("none", "linux", "copyItem", "Ctrl + C"),
    ("none", "linux", "pasteItem", "Ctrl + V"),
    ("none", "linux", "cloneItem", "Ctrl + D"),
    ("none", "linux", "renameItem", "Ctrl + R"),
    ("none", "linux", "collapseSidebar", "Ctrl + \\"),
    ("none", "linux", "sendRequest", "Ctrl + Enter"),
    ("none", "linux", "changeLayout", "Ctrl + J"),
    ("none", "linux", "prettify", "Alt + Shift + F"),
    ("none", "linux", "triggerAutocomplete", "Ctrl + Space"),
    ("none", "linux", "importCollection", "Ctrl + O"),
    ("none", "linux", "openCollection", "Ctrl + Shift + O"),
    ("none", "linux", "editEnvironment", "Ctrl + E"),
    ("none", "linux", "newRequest", "Ctrl + N"),
    ("none", "linux", "globalSearch", "Ctrl + K"),
    ("none", "linux", "zoomIn", "Ctrl + ="),
    ("none", "linux", "zoomOut", "Ctrl + -"),
    ("none", "linux", "resetZoom", "Ctrl + 0"),
    ("none", "linux", "openTerminal", "Ctrl + T"),
    ("none", "linux", "openPreferences", "Ctrl + ,"),
    ("none", "linux", "closeBruno", "Ctrl + Shift + Q"),
    ("moved", "mac", "closeTab", "⌘ + W"),
    ("moved", "mac", "closeAllTabs", "⇧ + ⌘ + W"),
    ("moved", "mac", "save", "⇧ + ⌘ + K"),
    ("moved", "mac", "saveAllTabs", "⇧ + ⌘ + S"),
    ("moved", "mac", "saveAllWorkspace", "⌥ + ⇧ + S"),
    ("moved", "mac", "reopenLastClosedTab", "⇧ + ⌘ + T"),
    ("moved", "mac", "switchToTabAtPosition", "⌘ + ⌘ + 1 + 8"),
    ("moved", "mac", "switchToLastTab", "⌘ + 9"),
    ("moved", "mac", "switchToPreviousTab", "⇧ + ⌘ + ["),
    ("moved", "mac", "switchToNextTab", "⇧ + ⌘ + ]"),
    ("moved", "mac", "moveTabLeft", "⌘ + ["),
    ("moved", "mac", "moveTabRight", "⌘ + ]"),
    ("moved", "mac", "switchToTab1", "⌘ + 1"),
    ("moved", "mac", "switchToTab2", "⌘ + 2"),
    ("moved", "mac", "switchToTab3", "⌘ + 3"),
    ("moved", "mac", "switchToTab4", "⌘ + 4"),
    ("moved", "mac", "switchToTab5", "⌘ + 5"),
    ("moved", "mac", "switchToTab6", "⌘ + 6"),
    ("moved", "mac", "switchToTab7", "⌘ + 7"),
    ("moved", "mac", "switchToTab8", "⌘ + 8"),
    ("moved", "mac", "sidebarSearch", "⌘ + F"),
    ("moved", "mac", "copyItem", "⌘ + C"),
    ("moved", "mac", "pasteItem", "⌘ + V"),
    ("moved", "mac", "cloneItem", "⌘ + D"),
    ("moved", "mac", "renameItem", "⌘ + R"),
    ("moved", "mac", "collapseSidebar", "⌘ + \\"),
    ("moved", "mac", "sendRequest", "⌘ + ↩"),
    ("moved", "mac", "changeLayout", "⌘ + J"),
    ("moved", "mac", "prettify", "⌥ + ⇧ + F"),
    ("moved", "mac", "triggerAutocomplete", "⌥ + ␣"),
    ("moved", "mac", "importCollection", "⌘ + O"),
    ("moved", "mac", "openCollection", "⇧ + ⌘ + O"),
    ("moved", "mac", "editEnvironment", "⌘ + E"),
    ("moved", "mac", "newRequest", "⌘ + N"),
    ("moved", "mac", "globalSearch", "⌘ + K"),
    ("moved", "mac", "zoomIn", "⌘ + ="),
    ("moved", "mac", "zoomOut", "⌘ + -"),
    ("moved", "mac", "resetZoom", "⌘ + 0"),
    ("moved", "mac", "openTerminal", "⌘ + T"),
    ("moved", "mac", "openPreferences", "⌘ + ,"),
    ("moved", "mac", "closeBruno", "⌘ + Q"),
    ("moved", "windows", "closeTab", "Alt + W"),
    ("moved", "windows", "closeAllTabs", "Ctrl + Shift + W"),
    ("moved", "windows", "save", "Ctrl + Shift + K"),
    ("moved", "windows", "saveAllTabs", "Ctrl + Shift + S"),
    ("moved", "windows", "saveAllWorkspace", "Alt + Shift + S"),
    ("moved", "windows", "reopenLastClosedTab", "Ctrl + Shift + T"),
    ("moved", "windows", "switchToTabAtPosition", "Ctrl + Ctrl + 1 + 8"),
    ("moved", "windows", "switchToLastTab", "Ctrl + 9"),
    ("moved", "windows", "switchToPreviousTab", "Ctrl + Shift + ["),
    ("moved", "windows", "switchToNextTab", "Ctrl + Shift + ]"),
    ("moved", "windows", "moveTabLeft", "Ctrl + ["),
    ("moved", "windows", "moveTabRight", "Ctrl + ]"),
    ("moved", "windows", "switchToTab1", "Ctrl + 1"),
    ("moved", "windows", "switchToTab2", "Ctrl + 2"),
    ("moved", "windows", "switchToTab3", "Ctrl + 3"),
    ("moved", "windows", "switchToTab4", "Ctrl + 4"),
    ("moved", "windows", "switchToTab5", "Ctrl + 5"),
    ("moved", "windows", "switchToTab6", "Ctrl + 6"),
    ("moved", "windows", "switchToTab7", "Ctrl + 7"),
    ("moved", "windows", "switchToTab8", "Ctrl + 8"),
    ("moved", "windows", "sidebarSearch", "Ctrl + F"),
    ("moved", "windows", "copyItem", "Ctrl + C"),
    ("moved", "windows", "pasteItem", "Ctrl + V"),
    ("moved", "windows", "cloneItem", "Ctrl + D"),
    ("moved", "windows", "renameItem", "Ctrl + R"),
    ("moved", "windows", "collapseSidebar", "Ctrl + \\"),
    ("moved", "windows", "sendRequest", "Ctrl + Enter"),
    ("moved", "windows", "changeLayout", "Ctrl + J"),
    ("moved", "windows", "prettify", "Alt + Shift + F"),
    ("moved", "windows", "triggerAutocomplete", "Ctrl + Space"),
    ("moved", "windows", "importCollection", "Ctrl + O"),
    ("moved", "windows", "openCollection", "Ctrl + Shift + O"),
    ("moved", "windows", "editEnvironment", "Ctrl + E"),
    ("moved", "windows", "newRequest", "Ctrl + N"),
    ("moved", "windows", "globalSearch", "Ctrl + K"),
    ("moved", "windows", "zoomIn", "Ctrl + ="),
    ("moved", "windows", "zoomOut", "Ctrl + -"),
    ("moved", "windows", "resetZoom", "Ctrl + 0"),
    ("moved", "windows", "openTerminal", "Ctrl + T"),
    ("moved", "windows", "openPreferences", "Ctrl + ,"),
    ("moved", "windows", "closeBruno", "Ctrl + Shift + Q"),
    ("moved", "linux", "closeTab", "Alt + W"),
    ("moved", "linux", "closeAllTabs", "Ctrl + Shift + W"),
    ("moved", "linux", "save", "Ctrl + Shift + K"),
    ("moved", "linux", "saveAllTabs", "Ctrl + Shift + S"),
    ("moved", "linux", "saveAllWorkspace", "Alt + Shift + S"),
    ("moved", "linux", "reopenLastClosedTab", "Ctrl + Shift + T"),
    ("moved", "linux", "switchToTabAtPosition", "Ctrl + Ctrl + 1 + 8"),
    ("moved", "linux", "switchToLastTab", "Ctrl + 9"),
    ("moved", "linux", "switchToPreviousTab", "Ctrl + Shift + ["),
    ("moved", "linux", "switchToNextTab", "Ctrl + Shift + ]"),
    ("moved", "linux", "moveTabLeft", "Ctrl + ["),
    ("moved", "linux", "moveTabRight", "Ctrl + ]"),
    ("moved", "linux", "switchToTab1", "Ctrl + 1"),
    ("moved", "linux", "switchToTab2", "Ctrl + 2"),
    ("moved", "linux", "switchToTab3", "Ctrl + 3"),
    ("moved", "linux", "switchToTab4", "Ctrl + 4"),
    ("moved", "linux", "switchToTab5", "Ctrl + 5"),
    ("moved", "linux", "switchToTab6", "Ctrl + 6"),
    ("moved", "linux", "switchToTab7", "Ctrl + 7"),
    ("moved", "linux", "switchToTab8", "Ctrl + 8"),
    ("moved", "linux", "sidebarSearch", "Ctrl + F"),
    ("moved", "linux", "copyItem", "Ctrl + C"),
    ("moved", "linux", "pasteItem", "Ctrl + V"),
    ("moved", "linux", "cloneItem", "Ctrl + D"),
    ("moved", "linux", "renameItem", "Ctrl + R"),
    ("moved", "linux", "collapseSidebar", "Ctrl + \\"),
    ("moved", "linux", "sendRequest", "Ctrl + Enter"),
    ("moved", "linux", "changeLayout", "Ctrl + J"),
    ("moved", "linux", "prettify", "Alt + Shift + F"),
    ("moved", "linux", "triggerAutocomplete", "Ctrl + Space"),
    ("moved", "linux", "importCollection", "Ctrl + O"),
    ("moved", "linux", "openCollection", "Ctrl + Shift + O"),
    ("moved", "linux", "editEnvironment", "Ctrl + E"),
    ("moved", "linux", "newRequest", "Ctrl + N"),
    ("moved", "linux", "globalSearch", "Ctrl + K"),
    ("moved", "linux", "zoomIn", "Ctrl + ="),
    ("moved", "linux", "zoomOut", "Ctrl + -"),
    ("moved", "linux", "resetZoom", "Ctrl + 0"),
    ("moved", "linux", "openTerminal", "Ctrl + T"),
    ("moved", "linux", "openPreferences", "Ctrl + ,"),
    ("moved", "linux", "closeBruno", "Ctrl + Shift + Q"),
];

/// Palette fields in the order of `JS_PALETTES` rows, with their JS token paths.
#[rustfmt::skip]
const PALETTE_FIELDS: [&str; 54] = ["bg", "rail", "crust", "lift", "surface1", "surface2", "edge", "edge_strong", "ink", "muted", "subtext", "faint", "accent", "accent_text", "green", "red", "warning", "blue", "purple", "yellow", "placeholder", "input_bg", "dropdown_bg", "dropdown_hover", "modal_bg", "code_bg", "get", "post", "put", "delete", "patch", "options", "head", "grpc", "ws", "gql", "valid", "invalid", "definition", "property", "string", "number", "atom", "variable", "keyword", "comment", "operator", "tag", "search_match", "search_current", "danger_bg", "warning_bg", "info_bg", "success_bg"];

/// Generated by evaluating every theme file (themes/light|dark/*.js) in Node with a
/// polished-v4-faithful `rgba`/`mix`/`darken`/`lighten`, parsing the CSS strings as a
/// browser does and blending translucent colours over `background.base`.
#[rustfmt::skip]
const JS_PALETTES: &[(&str, &str, [[u8; 3]; 54])] = &[
    ("light", "light", [[255, 255, 255], [248, 248, 248], [246, 246, 246], [241, 241, 241], [234, 234, 234], [229, 229, 229], [229, 229, 229], [204, 204, 204], [52, 52, 52], [131, 131, 131], [102, 102, 102], [155, 155, 155], [211, 127, 23], [192, 122, 38], [46, 138, 84], [206, 79, 59], [198, 122, 16], [52, 106, 178], [141, 67, 177], [187, 147, 27], [176, 176, 176], [255, 255, 255], [255, 255, 255], [246, 246, 246], [255, 255, 255], [255, 255, 255], [46, 138, 84], [141, 67, 177], [198, 122, 16], [206, 79, 59], [141, 67, 177], [46, 138, 135], [48, 137, 166], [63, 72, 166], [198, 122, 16], [184, 61, 126], [46, 138, 84], [206, 79, 59], [52, 106, 178], [52, 106, 178], [150, 93, 44], [184, 61, 126], [185, 70, 85], [184, 61, 126], [185, 70, 85], [155, 155, 155], [131, 131, 131], [185, 70, 85], [184, 134, 11], [218, 165, 32], [248, 229, 226], [246, 235, 219], [225, 233, 243], [224, 237, 229]]),
    ("light-monochrome", "light", [[255, 255, 255], [248, 248, 248], [243, 243, 243], [234, 234, 234], [229, 229, 229], [203, 203, 203], [229, 229, 229], [203, 203, 203], [52, 52, 52], [131, 131, 131], [102, 102, 102], [155, 155, 155], [82, 82, 82], [82, 82, 82], [82, 82, 82], [82, 82, 82], [82, 82, 82], [64, 64, 64], [82, 82, 82], [82, 82, 82], [162, 162, 162], [255, 255, 255], [255, 255, 255], [233, 236, 239], [255, 255, 255], [255, 255, 255], [82, 82, 82], [82, 82, 82], [115, 115, 115], [64, 64, 64], [115, 115, 115], [138, 138, 138], [107, 107, 107], [82, 82, 82], [115, 115, 115], [64, 64, 64], [82, 82, 82], [64, 64, 64], [82, 82, 82], [102, 102, 102], [115, 115, 115], [82, 82, 82], [102, 102, 102], [82, 82, 82], [64, 64, 64], [163, 163, 163], [115, 115, 115], [64, 64, 64], [115, 115, 115], [82, 82, 82], [226, 226, 226], [232, 232, 232], [234, 234, 234], [229, 229, 229]]),
    ("light-pastel", "light", [[253, 250, 247], [247, 244, 239], [240, 235, 228], [226, 219, 209], [211, 202, 188], [184, 176, 163], [226, 219, 209], [211, 202, 188], [43, 47, 58], [110, 115, 128], [111, 103, 91], [141, 133, 119], [209, 108, 108], [209, 108, 108], [60, 157, 124], [199, 91, 99], [221, 138, 82], [63, 124, 172], [122, 112, 181], [210, 161, 63], [141, 133, 119], [255, 255, 255], [247, 244, 239], [240, 235, 228], [255, 255, 255], [253, 250, 247], [60, 157, 124], [122, 112, 181], [221, 138, 82], [199, 91, 99], [58, 143, 152], [45, 143, 161], [58, 124, 196], [122, 112, 181], [197, 122, 146], [122, 112, 181], [60, 157, 124], [199, 91, 99], [60, 157, 124], [58, 124, 196], [199, 91, 99], [45, 143, 161], [122, 112, 181], [63, 124, 172], [197, 122, 146], [154, 148, 136], [124, 122, 115], [58, 124, 196], [229, 194, 122], [215, 179, 95], [245, 226, 225], [248, 233, 222], [224, 231, 239], [224, 236, 229]]),
    ("catppuccin-latte", "light", [[239, 241, 245], [230, 233, 239], [220, 224, 232], [204, 208, 218], [188, 192, 204], [172, 176, 190], [188, 192, 204], [172, 176, 190], [76, 79, 105], [108, 111, 133], [76, 79, 105], [108, 111, 133], [136, 57, 239], [136, 57, 239], [64, 160, 43], [210, 15, 57], [254, 100, 11], [30, 102, 245], [136, 57, 239], [223, 142, 29], [156, 160, 176], [232, 234, 240], [239, 241, 245], [222, 225, 232], [239, 241, 245], [239, 241, 245], [64, 160, 43], [30, 102, 245], [223, 142, 29], [210, 15, 57], [254, 100, 11], [23, 146, 153], [32, 159, 181], [4, 165, 229], [136, 57, 239], [234, 118, 203], [64, 160, 43], [210, 15, 57], [64, 160, 43], [30, 102, 245], [223, 142, 29], [254, 100, 11], [234, 118, 203], [32, 159, 181], [210, 15, 57], [108, 111, 133], [23, 146, 153], [30, 102, 245], [223, 142, 29], [254, 100, 11], [235, 207, 217], [241, 220, 210], [208, 220, 245], [213, 229, 215]]),
    ("gruvbox-light-soft", "light", [[242, 229, 188], [242, 229, 188], [235, 219, 178], [235, 219, 178], [213, 196, 161], [189, 174, 147], [213, 196, 161], [189, 174, 147], [60, 56, 54], [102, 92, 84], [80, 73, 69], [124, 111, 100], [215, 153, 33], [181, 118, 20], [121, 116, 14], [157, 0, 6], [175, 58, 3], [7, 102, 120], [143, 63, 113], [181, 118, 20], [102, 92, 84], [242, 229, 188], [242, 229, 188], [235, 219, 178], [242, 229, 188], [242, 229, 188], [121, 116, 14], [7, 102, 120], [175, 58, 3], [157, 0, 6], [181, 118, 20], [104, 157, 106], [66, 123, 88], [104, 157, 106], [175, 58, 3], [143, 63, 113], [152, 151, 26], [157, 0, 6], [181, 118, 20], [7, 102, 120], [121, 116, 14], [143, 63, 113], [143, 63, 113], [60, 56, 54], [157, 0, 6], [146, 131, 116], [175, 58, 3], [157, 0, 6], [181, 118, 20], [175, 58, 3], [234, 206, 170], [235, 212, 170], [219, 216, 181], [230, 218, 171]]),
    ("gruvbox-light-medium", "light", [[251, 241, 199], [251, 241, 199], [242, 229, 188], [235, 219, 178], [213, 196, 161], [189, 174, 147], [213, 196, 161], [189, 174, 147], [60, 56, 54], [102, 92, 84], [80, 73, 69], [124, 111, 100], [215, 153, 33], [181, 118, 20], [121, 116, 14], [157, 0, 6], [175, 58, 3], [7, 102, 120], [143, 63, 113], [181, 118, 20], [102, 92, 84], [251, 241, 199], [251, 241, 199], [235, 219, 178], [251, 241, 199], [251, 241, 199], [121, 116, 14], [7, 102, 120], [175, 58, 3], [157, 0, 6], [181, 118, 20], [104, 157, 106], [66, 123, 88], [104, 157, 106], [175, 58, 3], [143, 63, 113], [152, 151, 26], [157, 0, 6], [181, 118, 20], [7, 102, 120], [121, 116, 14], [143, 63, 113], [143, 63, 113], [60, 56, 54], [157, 0, 6], [146, 131, 116], [175, 58, 3], [157, 0, 6], [181, 118, 20], [175, 58, 3], [242, 217, 180], [243, 223, 179], [227, 227, 191], [238, 229, 181]]),
    ("gruvbox-light-hard", "light", [[249, 245, 215], [249, 245, 215], [251, 241, 199], [235, 219, 178], [213, 196, 161], [189, 174, 147], [213, 196, 161], [189, 174, 147], [60, 56, 54], [102, 92, 84], [80, 73, 69], [124, 111, 100], [215, 153, 33], [181, 118, 20], [121, 116, 14], [157, 0, 6], [175, 58, 3], [7, 102, 120], [143, 63, 113], [181, 118, 20], [102, 92, 84], [249, 245, 215], [249, 245, 215], [235, 219, 178], [249, 245, 215], [249, 245, 215], [121, 116, 14], [7, 102, 120], [175, 58, 3], [157, 0, 6], [181, 118, 20], [104, 157, 106], [66, 123, 88], [104, 157, 106], [175, 58, 3], [143, 63, 113], [152, 151, 26], [157, 0, 6], [181, 118, 20], [7, 102, 120], [121, 116, 14], [143, 63, 113], [143, 63, 113], [60, 56, 54], [157, 0, 6], [146, 131, 116], [175, 58, 3], [157, 0, 6], [181, 118, 20], [175, 58, 3], [240, 221, 194], [242, 226, 194], [225, 231, 206], [236, 232, 195]]),
    ("dark", "dark", [[26, 26, 26], [26, 26, 26], [51, 51, 51], [38, 41, 43], [68, 68, 68], [102, 102, 102], [51, 51, 51], [68, 68, 68], [204, 204, 204], [170, 170, 170], [187, 187, 187], [153, 153, 153], [228, 174, 73], [231, 184, 95], [115, 232, 154], [218, 70, 47], [246, 171, 121], [139, 194, 249], [214, 145, 237], [250, 208, 117], [170, 170, 170], [26, 26, 26], [34, 34, 36], [38, 41, 43], [34, 34, 36], [26, 26, 26], [115, 232, 154], [121, 200, 246], [246, 171, 121], [224, 101, 82], [246, 171, 121], [82, 224, 201], [125, 223, 242], [82, 224, 201], [246, 171, 121], [228, 150, 221], [11, 213, 146], [218, 70, 47], [139, 194, 249], [139, 194, 249], [230, 191, 137], [228, 150, 221], [243, 129, 114], [228, 150, 221], [243, 129, 114], [153, 153, 153], [170, 170, 170], [243, 129, 114], [255, 215, 0], [255, 255, 0], [54, 32, 29], [59, 47, 40], [43, 51, 59], [39, 56, 45]]),
    ("dark-monochrome", "dark", [[30, 30, 30], [37, 37, 38], [51, 51, 51], [61, 61, 61], [68, 68, 68], [102, 102, 102], [68, 68, 68], [102, 102, 102], [212, 212, 212], [133, 133, 133], [203, 203, 203], [102, 102, 102], [163, 163, 163], [163, 163, 163], [163, 163, 163], [176, 176, 176], [163, 163, 163], [176, 176, 176], [163, 163, 163], [163, 163, 163], [133, 133, 133], [30, 30, 30], [48, 48, 49], [42, 42, 42], [48, 48, 49], [30, 30, 30], [163, 163, 163], [176, 176, 176], [154, 154, 154], [192, 192, 192], [154, 154, 154], [138, 138, 138], [157, 165, 180], [163, 163, 163], [176, 176, 176], [154, 154, 154], [163, 163, 163], [176, 176, 176], [176, 176, 176], [163, 163, 163], [192, 192, 192], [176, 176, 176], [163, 163, 163], [176, 176, 176], [212, 212, 212], [106, 106, 106], [212, 212, 212], [212, 212, 212], [163, 163, 163], [212, 212, 212], [54, 54, 54], [52, 52, 52], [46, 46, 46], [50, 50, 50]]),
    ("dark-pastel", "dark", [[26, 22, 37], [29, 25, 40], [42, 36, 64], [53, 46, 77], [69, 61, 92], [92, 84, 120], [69, 61, 92], [92, 84, 120], [232, 224, 240], [168, 159, 196], [184, 176, 204], [122, 114, 148], [240, 166, 202], [240, 166, 202], [125, 211, 168], [240, 136, 125], [240, 184, 125], [168, 197, 240], [196, 166, 240], [240, 215, 125], [168, 159, 196], [26, 22, 37], [42, 36, 64], [53, 46, 77], [42, 36, 64], [26, 22, 37], [125, 211, 168], [196, 166, 240], [240, 184, 125], [240, 136, 125], [240, 215, 125], [125, 211, 201], [125, 184, 240], [158, 143, 217], [224, 159, 217], [240, 166, 202], [125, 211, 168], [240, 136, 125], [125, 211, 168], [125, 184, 240], [240, 166, 202], [125, 211, 201], [196, 166, 240], [168, 197, 240], [224, 159, 217], [122, 114, 148], [184, 176, 204], [125, 184, 240], [240, 215, 125], [240, 184, 125], [58, 39, 50], [58, 46, 50], [41, 46, 67], [41, 50, 57]]),
    ("catppuccin-frappe", "dark", [[48, 52, 70], [48, 52, 70], [35, 38, 52], [65, 69, 89], [81, 87, 109], [98, 104, 128], [81, 87, 109], [98, 104, 128], [198, 208, 245], [165, 173, 206], [198, 208, 245], [165, 173, 206], [202, 158, 230], [202, 158, 230], [166, 209, 137], [231, 130, 132], [239, 159, 118], [140, 170, 238], [202, 158, 230], [229, 200, 144], [115, 121, 148], [48, 52, 70], [65, 69, 89], [59, 63, 82], [48, 52, 70], [48, 52, 70], [166, 209, 137], [140, 170, 238], [229, 200, 144], [231, 130, 132], [239, 159, 118], [129, 200, 190], [133, 193, 220], [153, 209, 219], [202, 158, 230], [244, 184, 228], [166, 209, 137], [231, 130, 132], [166, 209, 137], [140, 170, 238], [229, 200, 144], [239, 159, 118], [244, 184, 228], [133, 193, 220], [231, 130, 132], [115, 121, 148], [129, 200, 190], [140, 170, 238], [229, 200, 144], [239, 159, 118], [75, 64, 79], [77, 68, 77], [62, 70, 95], [66, 76, 80]]),
    ("catppuccin-macchiato", "dark", [[36, 39, 58], [36, 39, 58], [24, 25, 38], [54, 58, 79], [73, 77, 100], [91, 96, 120], [73, 77, 100], [91, 96, 120], [202, 211, 245], [165, 173, 203], [202, 211, 245], [165, 173, 203], [198, 160, 246], [198, 160, 246], [166, 218, 149], [237, 135, 150], [245, 169, 127], [138, 173, 244], [198, 160, 246], [238, 212, 159], [110, 115, 141], [36, 39, 58], [54, 58, 79], [48, 51, 71], [36, 39, 58], [36, 39, 58], [166, 218, 149], [138, 173, 244], [238, 212, 159], [237, 135, 150], [245, 169, 127], [139, 213, 202], [125, 196, 228], [145, 215, 227], [198, 160, 246], [245, 189, 230], [166, 218, 149], [237, 135, 150], [166, 218, 149], [138, 173, 244], [238, 212, 159], [245, 169, 127], [245, 189, 230], [125, 196, 228], [237, 135, 150], [110, 115, 141], [139, 213, 202], [138, 173, 244], [238, 212, 159], [245, 169, 127], [66, 53, 72], [67, 59, 68], [51, 59, 86], [56, 66, 72]]),
    ("catppuccin-mocha", "dark", [[30, 30, 46], [30, 30, 46], [17, 17, 27], [49, 50, 68], [69, 71, 90], [88, 91, 112], [69, 71, 90], [88, 91, 112], [205, 214, 244], [166, 173, 200], [205, 214, 244], [166, 173, 200], [203, 166, 247], [203, 166, 247], [166, 227, 161], [243, 139, 168], [250, 179, 135], [137, 180, 250], [203, 166, 247], [249, 226, 175], [108, 112, 134], [30, 30, 46], [36, 36, 55], [42, 43, 60], [30, 30, 46], [30, 30, 46], [166, 227, 161], [137, 180, 250], [249, 226, 175], [243, 139, 168], [250, 179, 135], [148, 226, 213], [116, 199, 236], [137, 220, 235], [203, 166, 247], [245, 194, 231], [166, 227, 161], [243, 139, 168], [166, 227, 161], [137, 180, 250], [249, 226, 175], [250, 179, 135], [245, 194, 231], [116, 199, 236], [243, 139, 168], [108, 112, 134], [148, 226, 213], [137, 180, 250], [249, 226, 175], [250, 179, 135], [62, 46, 64], [63, 52, 59], [46, 53, 77], [50, 60, 63]]),
    ("gruvbox-dark-soft", "dark", [[50, 48, 47], [50, 48, 47], [50, 48, 47], [60, 56, 54], [80, 73, 69], [102, 92, 84], [60, 56, 54], [80, 73, 69], [235, 219, 178], [189, 174, 147], [213, 196, 161], [168, 153, 132], [215, 153, 33], [250, 189, 47], [184, 187, 38], [251, 73, 52], [254, 128, 25], [131, 165, 152], [211, 134, 155], [250, 189, 47], [189, 174, 147], [50, 48, 47], [50, 48, 47], [60, 56, 54], [50, 48, 47], [50, 48, 47], [184, 187, 38], [131, 165, 152], [254, 128, 25], [251, 73, 52], [250, 189, 47], [142, 192, 124], [104, 157, 106], [142, 192, 124], [254, 128, 25], [211, 134, 155], [152, 151, 26], [251, 73, 52], [250, 189, 47], [131, 165, 152], [184, 187, 38], [211, 134, 155], [211, 134, 155], [235, 219, 178], [251, 73, 52], [146, 131, 116], [254, 128, 25], [251, 73, 52], [250, 189, 47], [254, 128, 25], [80, 52, 48], [81, 60, 44], [62, 66, 63], [70, 69, 46]]),
    ("gruvbox-dark-medium", "dark", [[40, 40, 40], [40, 40, 40], [40, 40, 40], [50, 48, 47], [60, 56, 54], [80, 73, 69], [60, 56, 54], [80, 73, 69], [235, 219, 178], [189, 174, 147], [213, 196, 161], [168, 153, 132], [215, 153, 33], [250, 189, 47], [184, 187, 38], [251, 73, 52], [254, 128, 25], [131, 165, 152], [211, 134, 155], [250, 189, 47], [189, 174, 147], [40, 40, 40], [40, 40, 40], [50, 48, 47], [40, 40, 40], [40, 40, 40], [184, 187, 38], [131, 165, 152], [254, 128, 25], [251, 73, 52], [250, 189, 47], [142, 192, 124], [104, 157, 106], [142, 192, 124], [254, 128, 25], [211, 134, 155], [152, 151, 26], [251, 73, 52], [250, 189, 47], [131, 165, 152], [184, 187, 38], [211, 134, 155], [211, 134, 155], [235, 219, 178], [251, 73, 52], [146, 131, 116], [254, 128, 25], [251, 73, 52], [250, 189, 47], [254, 128, 25], [72, 45, 42], [72, 53, 38], [54, 59, 57], [62, 62, 40]]),
    ("gruvbox-dark-hard", "dark", [[29, 32, 33], [29, 32, 33], [29, 32, 33], [40, 40, 40], [60, 56, 54], [80, 73, 69], [60, 56, 54], [80, 73, 69], [235, 219, 178], [189, 174, 147], [213, 196, 161], [168, 153, 132], [215, 153, 33], [250, 189, 47], [184, 187, 38], [251, 73, 52], [254, 128, 25], [131, 165, 152], [211, 134, 155], [250, 189, 47], [189, 174, 147], [29, 32, 33], [29, 32, 33], [40, 40, 40], [29, 32, 33], [29, 32, 33], [184, 187, 38], [131, 165, 152], [254, 128, 25], [251, 73, 52], [250, 189, 47], [142, 192, 124], [104, 157, 106], [142, 192, 124], [254, 128, 25], [211, 134, 155], [152, 151, 26], [251, 73, 52], [250, 189, 47], [131, 165, 152], [184, 187, 38], [211, 134, 155], [211, 134, 155], [235, 219, 178], [251, 73, 52], [146, 131, 116], [254, 128, 25], [251, 73, 52], [250, 189, 47], [254, 128, 25], [62, 38, 36], [63, 46, 32], [44, 52, 51], [52, 55, 34]]),
    ("nord", "dark", [[46, 52, 64], [46, 52, 64], [67, 76, 94], [67, 76, 94], [76, 86, 106], [93, 107, 131], [67, 76, 94], [76, 86, 106], [216, 222, 233], [123, 136, 161], [216, 222, 233], [97, 110, 136], [136, 192, 208], [136, 192, 208], [163, 190, 140], [191, 97, 106], [208, 135, 112], [136, 192, 208], [180, 142, 173], [235, 203, 139], [123, 136, 161], [46, 52, 64], [59, 66, 82], [67, 76, 94], [59, 66, 82], [46, 52, 64], [163, 190, 140], [180, 142, 173], [235, 203, 139], [191, 97, 106], [208, 135, 112], [143, 188, 187], [129, 161, 193], [136, 192, 208], [235, 203, 139], [180, 142, 173], [163, 190, 140], [191, 97, 106], [163, 190, 140], [136, 192, 208], [163, 190, 140], [180, 142, 173], [129, 161, 193], [216, 222, 233], [129, 161, 193], [97, 110, 136], [129, 161, 193], [129, 161, 193], [235, 203, 139], [208, 135, 112], [68, 59, 70], [70, 64, 71], [53, 64, 80], [64, 73, 75]]),
    ("dracula", "dark", [[40, 42, 54], [33, 34, 44], [25, 26, 33], [52, 55, 70], [68, 71, 90], [98, 114, 164], [52, 55, 70], [68, 71, 90], [248, 248, 242], [98, 114, 164], [248, 248, 242], [98, 114, 164], [189, 147, 249], [189, 147, 249], [80, 250, 123], [255, 85, 85], [255, 184, 108], [139, 233, 253], [189, 147, 249], [241, 250, 140], [98, 114, 164], [40, 42, 54], [33, 34, 44], [52, 55, 70], [33, 34, 44], [40, 42, 54], [80, 250, 123], [255, 121, 198], [241, 250, 140], [255, 85, 85], [255, 184, 108], [139, 233, 253], [189, 147, 249], [139, 233, 253], [241, 250, 140], [255, 121, 198], [80, 250, 123], [255, 85, 85], [80, 250, 123], [139, 233, 253], [241, 250, 140], [189, 147, 249], [189, 147, 249], [248, 248, 242], [255, 121, 198], [98, 114, 164], [255, 121, 198], [255, 121, 198], [241, 250, 140], [255, 184, 108], [72, 48, 59], [72, 63, 62], [55, 71, 84], [46, 73, 64]]),
    ("vscode-light", "light", [[255, 255, 255], [243, 243, 243], [232, 232, 232], [221, 221, 221], [212, 212, 212], [198, 198, 198], [229, 229, 229], [212, 212, 212], [0, 0, 0], [110, 118, 129], [31, 31, 31], [122, 122, 122], [0, 122, 204], [0, 106, 177], [9, 134, 88], [205, 49, 49], [191, 136, 3], [0, 106, 177], [175, 0, 219], [121, 94, 38], [110, 118, 129], [255, 255, 255], [255, 255, 255], [232, 232, 232], [255, 255, 255], [255, 255, 255], [9, 134, 88], [121, 94, 38], [209, 134, 22], [205, 49, 49], [209, 134, 22], [122, 122, 122], [0, 0, 255], [0, 128, 128], [121, 94, 38], [175, 0, 219], [9, 134, 88], [205, 49, 49], [38, 127, 153], [4, 81, 165], [163, 21, 21], [9, 134, 88], [0, 0, 255], [0, 16, 128], [175, 0, 219], [0, 128, 0], [0, 0, 0], [128, 0, 0], [168, 172, 148], [248, 232, 166], [248, 224, 224], [235, 231, 222], [217, 217, 255], [218, 237, 230]]),
    ("vscode-dark", "dark", [[30, 30, 30], [37, 37, 38], [45, 45, 45], [60, 60, 60], [71, 71, 71], [90, 90, 90], [69, 69, 69], [90, 90, 90], [212, 212, 212], [128, 128, 128], [160, 160, 160], [110, 110, 110], [0, 122, 204], [77, 171, 252], [78, 201, 176], [241, 76, 76], [206, 145, 120], [55, 148, 255], [197, 134, 192], [220, 220, 170], [128, 128, 128], [30, 30, 30], [37, 37, 38], [60, 60, 60], [45, 45, 45], [30, 30, 30], [78, 201, 176], [220, 220, 170], [206, 145, 120], [241, 76, 76], [206, 145, 120], [133, 133, 133], [86, 156, 214], [79, 193, 255], [220, 220, 170], [197, 134, 192], [78, 201, 176], [241, 76, 76], [156, 220, 254], [156, 220, 254], [206, 145, 120], [181, 206, 168], [86, 156, 214], [156, 220, 254], [197, 134, 192], [106, 153, 85], [212, 212, 212], [86, 156, 214], [81, 92, 106], [97, 50, 20], [62, 37, 37], [56, 47, 44], [38, 49, 58], [37, 56, 52]]),
    ("cyberdream-light", "light", [[255, 255, 255], [255, 255, 255], [226, 226, 226], [218, 218, 218], [196, 196, 196], [172, 172, 172], [203, 203, 203], [172, 172, 172], [22, 24, 26], [95, 104, 120], [40, 44, 49], [151, 156, 167], [0, 140, 153], [0, 140, 153], [0, 139, 12], [209, 21, 0], [209, 124, 0], [0, 87, 209], [160, 24, 255], [153, 123, 0], [95, 104, 120], [255, 255, 255], [255, 255, 255], [234, 234, 234], [234, 234, 234], [255, 255, 255], [0, 139, 12], [160, 24, 255], [153, 123, 0], [209, 21, 0], [209, 124, 0], [0, 140, 153], [0, 87, 209], [0, 140, 153], [153, 123, 0], [209, 0, 191], [0, 139, 12], [209, 21, 0], [0, 139, 12], [0, 140, 153], [0, 139, 12], [160, 24, 255], [0, 87, 209], [22, 24, 26], [209, 0, 191], [95, 104, 120], [244, 0, 100], [0, 87, 209], [153, 123, 0], [209, 124, 0], [249, 227, 224], [249, 239, 224], [224, 235, 249], [224, 241, 226]]),
    ("cyberdream-dark", "dark", [[22, 24, 26], [22, 24, 26], [33, 36, 40], [37, 40, 45], [48, 51, 57], [60, 64, 72], [45, 48, 54], [60, 64, 72], [255, 255, 255], [123, 132, 150], [222, 224, 228], [87, 94, 106], [94, 241, 255], [94, 241, 255], [94, 255, 108], [255, 110, 94], [255, 189, 94], [94, 161, 255], [189, 94, 255], [241, 255, 94], [123, 132, 150], [22, 24, 26], [30, 33, 36], [37, 40, 45], [30, 33, 36], [22, 24, 26], [94, 255, 108], [189, 94, 255], [241, 255, 94], [255, 110, 94], [255, 189, 94], [94, 241, 255], [94, 161, 255], [94, 241, 255], [241, 255, 94], [255, 94, 241], [94, 255, 108], [255, 110, 94], [94, 255, 108], [94, 241, 255], [94, 255, 108], [189, 94, 255], [94, 161, 255], [255, 255, 255], [255, 94, 241], [123, 132, 150], [255, 94, 160], [94, 161, 255], [241, 255, 94], [255, 189, 94], [57, 37, 36], [57, 49, 36], [33, 45, 60], [33, 59, 38]]),
];
