//! The Preferences tab: Bruno's tab list on the left and the chosen
//! section on the right. Every change is kept at once, as Bruno saves
//! preferences while they are edited; an invalid General field holds back
//! the whole form until it is fixed.
use super::{
    check_interval, check_max_preview, check_timeout, keymap, number_text, themes, AppPrefs,
    ThemeMode, BETA_FEATURES, DEFAULT_ZOOM, SUPPORT, ZOOM_OPTIONS,
};
use crate::{
    network::{self, AppDefaults, Ca, Part, RequestPrefs},
    palettes::{Mode, Theme},
    theme::*,
    toast::Kind,
};
use eframe::egui::{self, *};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tab {
    #[default]
    General,
    Themes,
    Display,
    Proxy,
    ClientCert,
    Keybindings,
    Support,
    Beta,
}

/// Bruno's tab list, without AI (decision D2) and Cache (Bruno Native keeps
/// no file, search or TLS session cache to manage).
pub const TABS: [(Tab, &str, Option<Glyph>); 8] = [
    (Tab::General, "General", None),
    (Tab::Themes, "Themes", Some(Glyph::Palette)),
    (Tab::Display, "Display", Some(Glyph::Monitor)),
    (Tab::Proxy, "Proxy", Some(Glyph::User)),
    (
        Tab::ClientCert,
        "Client Certificates",
        Some(Glyph::Certificate),
    ),
    (Tab::Keybindings, "Keybindings", Some(Glyph::Keyboard)),
    (Tab::Support, "Support", Some(Glyph::Help)),
    (Tab::Beta, "Beta", Some(Glyph::Beta)),
];

/// What the page asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// The app preferences changed: save and apply them.
    Save,
    /// Request or network settings were saved.
    Network,
    /// Proxy > PAC "Refetch".
    RefreshPac,
    Open(&'static str),
    Toast(Kind, String),
}

#[derive(Default)]
pub struct Page {
    pub tab: Tab,
    general: Option<General>,
    defaults: Option<Result<AppDefaults, String>>,
    font: Option<(String, String)>,
    keys: Recorder,
}

/// Preferences > General as typed: Bruno's formik form.
struct General {
    request: RequestPrefs,
    ca: Ca,
    timeout: String,
    interval: String,
    max_preview: String,
    /// "Enable Auto Save" and the default location as chosen: saved with
    /// the rest only while every field is valid.
    auto_save: bool,
    location: String,
    /// Timeout, interval and max preview size: errors show once a field
    /// was left, as formik's `touched`.
    touched: [bool; 3],
    error: Option<String>,
}

impl General {
    fn load(prefs: &AppPrefs) -> Self {
        let (request, ca) = network::general();
        Self {
            timeout: request.timeout.to_string(),
            interval: prefs.auto_save.interval.to_string(),
            max_preview: number_text(prefs.response.max_preview_size_mb),
            auto_save: prefs.auto_save.enabled,
            location: prefs.general.default_location.clone(),
            request,
            ca,
            touched: [false; 3],
            error: None,
        }
    }

    fn errors(&self, auto_save: bool) -> [Option<String>; 3] {
        [
            check_timeout(&self.timeout).err().map(Into::into),
            check_interval(&self.interval, auto_save)
                .err()
                .map(Into::into),
            check_max_preview(&self.max_preview).err(),
        ]
    }
}

/// Where a row's "Reset to default" press waits for the table to finish.
const RESET: &str = "preferences-keybinding-reset";

/// Preferences > Keybindings' recorder.
#[derive(Default)]
struct Recorder {
    editing: Option<&'static str>,
    draft: Vec<String>,
    error: Option<keymap::KeyError>,
    success: Option<(&'static str, Instant)>,
}

impl Page {
    /// Opens on `tab`, reading the settings saved elsewhere afresh.
    pub fn open(&mut self, tab: Tab) {
        self.tab = tab;
        self.general = None;
        self.defaults = None;
        self.font = None;
    }

    /// Whether a key binding is being recorded, so shortcuts must wait.
    pub fn recording(&self) -> bool {
        self.keys.editing.is_some()
    }

    pub fn show(&mut self, ui: &mut Ui, prefs: &mut AppPrefs) -> Vec<Action> {
        let mut actions = Vec::new();
        let before = prefs.clone();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(186.);
                ui.add_space(6.);
                for (tab, label, glyph) in TABS {
                    if tab_row(ui, label, glyph, self.tab == tab).clicked() && self.tab != tab {
                        self.open(tab);
                        self.keys = Recorder::default();
                    }
                }
            });
            ui.add_space(14.);
            ui.vertical(|ui| {
                ScrollArea::vertical()
                    .id_salt(("preferences", self.tab))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width().min(720.));
                        ui.add_space(2.);
                        match self.tab {
                            Tab::General => self.general(ui, prefs, &mut actions),
                            Tab::Themes => themes_tab(ui, prefs),
                            Tab::Display => self.display(ui, prefs),
                            Tab::Proxy => self.network(ui, Part::Proxy, &mut actions),
                            Tab::ClientCert => self.network(ui, Part::Certificates, &mut actions),
                            Tab::Keybindings => self.keybindings(ui, prefs, &mut actions),
                            Tab::Support => support(ui, &mut actions),
                            Tab::Beta => {
                                if let Some(tab) = beta(ui, &mut actions) {
                                    self.open(tab);
                                }
                            }
                        }
                        ui.add_space(24.);
                    });
            });
        });
        if *prefs != before {
            actions.insert(0, Action::Save);
        }
        actions
    }

    fn general(&mut self, ui: &mut Ui, prefs: &mut AppPrefs, actions: &mut Vec<Action>) {
        let form = self.general.get_or_insert_with(|| General::load(prefs));
        let saved_request = form.request.clone();
        let saved_ca = form.ca.clone();
        let mut auto_save = form.auto_save;
        let mut location = form.location.clone();
        let errors = form.errors(auto_save);
        let touched = form.touched;
        let shown = |i: usize| errors[i].clone().filter(|_| touched[i]);
        header(ui, "General Settings");

        group(ui, "Requests", None, true, |ui| {
            field_label(ui, "HTTP Version", true, true);
            hint(ui, "Select the HTTP version to use for sending the request");
            let options = [("auto", "Auto"), ("http1", "HTTP/1.1"), ("http2", "HTTP/2")];
            let current = super::http_version_id(&form.request.http_version).to_owned();
            let label = options
                .iter()
                .find(|(id, _)| *id == current)
                .map_or("HTTP/1.1", |(_, label)| label);
            let picker = dropdown(ui, label, 220., true);
            Popup::menu(&picker).width(220.).show(|ui| {
                for (id, label) in options {
                    if crate::editor::checked_item(ui, label, current == id).clicked() {
                        form.request.http_version = id.into();
                    }
                }
            });
            ui.add_space(6.);
            field_label(ui, "Request Timeout (ms)", true, false);
            let edit = text_box(ui, &mut form.timeout, 220., "", true);
            form.touched[0] |= edit.lost_focus();
            field_error(ui, shown(0));
        });

        group(ui, "Certificates", None, false, |ui| {
            ui.checkbox(
                &mut form.request.ssl_verification,
                "SSL/TLS Certificate Verification",
            );
            if let Some(file) = crate::picker::answer::<std::path::PathBuf>(ui.ctx(), ca_file_id())
            {
                form.ca.file_path = Some(file.to_string_lossy().into_owned());
            }
            ui.checkbox(&mut form.ca.enabled, "Use Custom CA Certificate");
            ui.indent("ca", |ui| {
                ui.add_enabled_ui(form.ca.enabled, |ui| {
                    match form.ca.file_path.clone().filter(|path| !path.is_empty()) {
                        Some(path) => {
                            ui.horizontal(|ui| {
                                let name = std::path::Path::new(&path)
                                    .file_name()
                                    .map_or(path.clone(), |n| n.to_string_lossy().into_owned());
                                ui.label(RichText::new(name).size(12.)).on_hover_text(&path);
                                if Icon::Trash
                                    .button(ui, "Remove custom CA certificate")
                                    .clicked()
                                {
                                    form.ca.file_path = None;
                                }
                            });
                        }
                        None => {
                            if icon_label_button(ui, Glyph::Upload, "Select File").clicked() {
                                let dialog = rfd::FileDialog::new();
                                crate::picker::open(ui.ctx(), ca_file_id(), move || {
                                    dialog.pick_file()
                                });
                            }
                        }
                    }
                });
                let can_keep =
                    form.ca.enabled && form.ca.file_path.as_deref().is_some_and(|p| !p.is_empty());
                ui.add_enabled_ui(can_keep, |ui| {
                    ui.checkbox(
                        &mut form.request.keep_default_ca_certificates.enabled,
                        "Keep Default CA Certificates",
                    );
                });
            });
        });

        group(ui, "Cookies & Authorization", None, false, |ui| {
            ui.checkbox(
                &mut form.request.store_cookies,
                "Store Cookies automatically",
            );
            ui.checkbox(&mut form.request.send_cookies, "Send Cookies automatically");
            ui.checkbox(
                &mut form.request.oauth2.use_system_browser,
                "Use System Browser for OAuth2 Authorization",
            );
        });

        group(ui, "Auto Save", None, false, |ui| {
            ui.checkbox(&mut auto_save, "Enable Auto Save");
            ui.add_space(2.);
            field_label(ui, "Auto Save Delay (ms)", auto_save, false);
            let edit = text_box(ui, &mut form.interval, 220., "", auto_save);
            form.touched[1] |= edit.lost_focus();
            field_error(ui, shown(1));
        });

        group(ui, "Response", None, false, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                ui.label("Max Preview Size (in MB)");
                info_tip(ui, "Higher limits may impact performance and memory usage.");
            });
            let edit = text_box(ui, &mut form.max_preview, 220., "", true);
            form.touched[2] |= edit.lost_focus();
            field_error(ui, shown(2));
        });

        group(
            ui,
            "Default Location",
            Some("Used as the default location for new workspaces and collections"),
            false,
            |ui| {
                ui.horizontal(|ui| {
                    let mut shown = location.clone();
                    let edit = ui.add(
                        TextEdit::singleline(&mut shown)
                            .hint_text("Click to browse for default location")
                            .desired_width(360.)
                            .interactive(false),
                    );
                    let clicked = ui
                        .interact(edit.rect, edit.id.with("browse"), Sense::click())
                        .clicked();
                    if clicked || ui.button("Browse").clicked() {
                        let mut dialog = rfd::FileDialog::new();
                        if !location.is_empty() {
                            dialog = dialog.set_directory(&location);
                        }
                        crate::picker::open(ui.ctx(), location_id(), move || dialog.pick_folder());
                    }
                    if let Some(dir) =
                        crate::picker::answer::<std::path::PathBuf>(ui.ctx(), location_id())
                    {
                        location = dir.to_string_lossy().into_owned();
                    }
                });
            },
        );

        if let Some(error) = &form.error {
            ui.add_space(6.);
            ui.colored_label(red(), error);
        }

        // Bruno saves nothing while any field is invalid.
        let errors = form.errors(auto_save);
        let valid = errors.iter().all(Option::is_none);
        form.auto_save = auto_save;
        form.location = location;
        if !valid {
            return;
        }
        prefs.auto_save.enabled = form.auto_save;
        prefs.general.default_location.clone_from(&form.location);
        if let Ok(interval) = check_interval(&form.interval, auto_save) {
            prefs.auto_save.interval = interval;
        }
        if let Ok(Some(size)) = check_max_preview(&form.max_preview) {
            prefs.response.max_preview_size_mb = size;
        }
        if let Ok(timeout) = check_timeout(&form.timeout) {
            form.request.timeout = timeout;
        }
        if form.request != saved_request || form.ca != saved_ca {
            match network::save_general(&form.request, &form.ca) {
                Ok(()) => {
                    form.error = None;
                    actions.push(Action::Network);
                }
                Err(error) => {
                    form.request = saved_request;
                    form.ca = saved_ca;
                    form.error = None;
                    actions.push(Action::Toast(
                        Kind::Error,
                        format!("Failed to update preferences: {error:#}"),
                    ));
                }
            }
        }
    }

    fn display(&mut self, ui: &mut Ui, prefs: &mut AppPrefs) {
        header(ui, "Display");
        let (family, size) = self.font.get_or_insert_with(|| {
            (
                prefs.font.code_font.clone(),
                number_text(prefs.font.code_font_size as f64),
            )
        });
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label("Code Editor Font");
                // Looking a family up reads the font folders: take it once
                // typing stops, rather than at each key.
                let edit = text_box(ui, family, 288., "", true);
                if edit.lost_focus() || edit.changed() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    prefs.font.code_font = family.trim().to_owned();
                }
            });
            ui.vertical(|ui| {
                ui.label("Font Size");
                if text_box(ui, size, 72., "", true).changed() {
                    if let Ok(value) = size.trim().parse::<f32>() {
                        prefs.font.code_font_size = super::clamp_font_size(value);
                    }
                }
            });
        });
        ui.add_space(22.);
        ui.label("Interface Zoom");
        ui.horizontal(|ui| {
            let zoom = prefs.display.zoom();
            let picker = dropdown(ui, &format!("{zoom}%"), 110., true);
            Popup::menu(&picker).width(110.).show(|ui| {
                for option in ZOOM_OPTIONS {
                    if crate::editor::checked_item(ui, &format!("{option}%"), option == zoom)
                        .clicked()
                    {
                        prefs.display.zoom_percentage = option;
                    }
                }
            });
            if zoom != DEFAULT_ZOOM && glyph_button(ui, Glyph::Reload, "Reset zoom").clicked() {
                prefs.display.zoom_percentage = DEFAULT_ZOOM;
            }
        });
    }

    fn network(&mut self, ui: &mut Ui, part: Part, actions: &mut Vec<Action>) {
        match part {
            Part::Proxy => header(ui, "Proxy Settings"),
            Part::Certificates => {
                header(ui, "Client Certificates");
                hint(
                    ui,
                    "Add client certificates to be used for specific domains.",
                );
                ui.add_space(6.);
            }
        }
        match self
            .defaults
            .get_or_insert_with(|| AppDefaults::load().map_err(|e| format!("{e:#}")))
        {
            Ok(defaults) => {
                if defaults.show(ui, part) {
                    actions.push(Action::Network);
                }
                if ui.data_mut(|d| d.remove_temp::<bool>(Id::new(network::PAC_REFETCH)))
                    == Some(true)
                {
                    actions.push(Action::RefreshPac);
                }
            }
            Err(error) => {
                ui.colored_label(red(), error.as_str());
            }
        }
    }

    fn keybindings(&mut self, ui: &mut Ui, prefs: &mut AppPrefs, actions: &mut Vec<Action>) {
        let os = keymap::Os::current();
        let display_os = keymap::DisplayOs::current();
        ui.horizontal(|ui| {
            header(ui, "Keybindings");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let customized = !prefs.key_bindings.is_empty();
                if ui
                    .add_enabled(customized, Button::new("Reset Default").frame(false))
                    .clicked()
                {
                    prefs.key_bindings.clear();
                    self.keys = Recorder::default();
                    actions.push(Action::Toast(
                        Kind::Success,
                        "All shortcuts have been reset to default".into(),
                    ));
                }
                ui.add_space(4.);
                let (rect, _) = ui.allocate_exact_size(vec2(1., 14.), Sense::hover());
                ui.painter()
                    .vline(rect.center().x, rect.y_range(), Stroke::new(1_f32, edge()));
                ui.add_space(4.);
                if toggle(ui, prefs.keybindings_enabled, "Enable keybindings").clicked() {
                    prefs.keybindings_enabled = !prefs.keybindings_enabled;
                    self.keys = Recorder::default();
                }
            });
        });
        ui.add_space(4.);
        let enabled = prefs.keybindings_enabled;
        if self.keys.editing.is_some() {
            self.record(ui, prefs, os);
        }
        let success = self
            .keys
            .success
            .filter(|(_, at)| at.elapsed() < Duration::from_millis(800))
            .map(|(action, _)| action);
        if success.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        let mut start = None;
        // As Bruno: rows for this OS only, without hidden ones or ones whose
        // keys were stored empty; sections left without rows are dropped.
        let sections: Vec<(&str, Vec<&'static keymap::Binding>)> = keymap::SECTIONS
            .iter()
            .map(|section| {
                let rows = section
                    .bindings
                    .iter()
                    .filter(|b| keymap::listed(b.action, &prefs.key_bindings, os))
                    .collect();
                (section.heading, rows)
            })
            .filter(|(_, rows): &(&str, Vec<_>)| !rows.is_empty())
            .collect();
        if sections.is_empty() {
            ui.add_space(8.);
            ui.label(RichText::new("No key bindings available").color(ink().gamma_multiply(0.8)));
            return;
        }
        ui.add_enabled_ui(enabled, |ui| {
            Frame::new()
                .stroke(Stroke::new(1_f32, edge()))
                .corner_radius(6)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    let width = ui.available_width();
                    table_row(
                        ui,
                        width,
                        true,
                        |ui| {
                            ui.label(RichText::new("Command").size(12.).color(muted()));
                        },
                        |ui| {
                            ui.label(RichText::new("Keybinding").size(12.).color(muted()));
                        },
                    );
                    for (heading, rows) in &sections {
                        let (rect, _) = ui.allocate_exact_size(vec2(width, 30.), Sense::hover());
                        ui.painter().rect_filled(rect, 0, rail());
                        ui.painter().text(
                            rect.left_center() + vec2(12., 0.),
                            Align2::LEFT_CENTER,
                            heading,
                            bold(12.),
                            ink(),
                        );
                        for &binding in rows {
                            let row = self
                                .binding_row(ui, width, binding, prefs, os, display_os, success);
                            if row.clicked()
                                && !binding.read_only
                                && self.keys.editing != Some(binding.action)
                            {
                                start = Some(binding.action);
                            }
                        }
                    }
                });
        });
        if let Some(action) = ui.data_mut(|d| d.remove_temp::<&'static str>(Id::new(RESET))) {
            // Bruno removes the override so the default applies again.
            prefs.key_bindings.remove(action);
        } else if let Some(action) = start {
            self.start(action, prefs, os);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn binding_row(
        &self,
        ui: &mut Ui,
        width: f32,
        binding: &'static keymap::Binding,
        prefs: &AppPrefs,
        os: keymap::Os,
        display_os: keymap::DisplayOs,
        success: Option<&'static str>,
    ) -> Response {
        let (rect, response) = ui.allocate_exact_size(vec2(width, 34.), Sense::click());
        let editing = self.keys.editing == Some(binding.action);
        let current = keymap::current(binding.action, &prefs.key_bindings, os);
        let dirty = current != binding.default_for(os);
        let hovered = response.hovered();
        if hovered || editing {
            ui.painter().rect_filled(rect, 0, lift());
        }
        ui.painter()
            .hline(rect.x_range(), rect.top(), Stroke::new(1_f32, edge()));
        ui.painter().text(
            rect.left_center() + vec2(12., 0.),
            Align2::LEFT_CENTER,
            binding.name,
            FontId::proportional(13.),
            ink(),
        );
        let keys_x = rect.left() + (width * 0.55).max(220.);
        let mut x = keys_x;
        let error = self
            .keys
            .error
            .filter(|e| editing && *e != keymap::KeyError::Empty);
        if editing {
            let text = keymap::keycaps(&self.keys.draft, display_os).join(" ");
            let field = Rect::from_min_size(pos2(keys_x - 6., rect.top() + 5.), vec2(190., 24.));
            let border = if error.is_some() { red() } else { accent() };
            ui.painter().rect(
                field,
                4,
                bg(),
                Stroke::new(1_f32, border),
                StrokeKind::Inside,
            );
            let galley = ui
                .painter()
                .layout_no_wrap(text, FontId::proportional(13.), ink());
            let caret_x = field.left() + 8. + galley.size().x + 2.;
            ui.painter().galley(
                pos2(field.left() + 8., field.center().y - galley.size().y / 2.),
                galley,
                ink(),
            );
            ui.painter().vline(
                caret_x,
                field.shrink(5.).y_range(),
                Stroke::new(1_f32, ink()),
            );
            if let Some(error) = error {
                Glyph::CircleX.paint_in(
                    ui,
                    pos2(field.right() - 12., field.center().y),
                    13.,
                    red(),
                );
                ui.painter().text(
                    pos2(field.right() + 10., field.center().y),
                    Align2::LEFT_CENTER,
                    error.message(os),
                    FontId::proportional(11.),
                    red(),
                );
            }
        } else {
            let groups: Vec<Vec<String>> = match binding.display {
                Some((mac, windows)) => {
                    let text = if os == keymap::Os::Mac { mac } else { windows };
                    text.split(" - ").map(keymap::split).collect()
                }
                None => vec![keymap::split(&current)],
            };
            for (i, keys) in groups.iter().enumerate() {
                if i > 0 {
                    x += ui
                        .painter()
                        .text(
                            pos2(x + 2., rect.center().y),
                            Align2::LEFT_CENTER,
                            "-",
                            FontId::proportional(12.),
                            muted(),
                        )
                        .width()
                        + 6.;
                }
                for cap in keymap::keycaps(keys, display_os) {
                    x += keycap(ui, pos2(x, rect.center().y), &cap) + 4.;
                }
            }
        }
        let slot = pos2(rect.right() - 20., rect.center().y);
        if !editing {
            if success == Some(binding.action) {
                Glyph::CircleCheck.paint_in(ui, slot, 14., green());
            } else if dirty {
                let reset = ui.interact(
                    Rect::from_center_size(slot, vec2(20., 20.)),
                    response.id.with("reset"),
                    Sense::click(),
                );
                Glyph::Reload.paint_in(
                    ui,
                    slot,
                    13.,
                    if reset.hovered() { ink() } else { muted() },
                );
                if reset.on_hover_text("Reset to default").clicked() {
                    ui.data_mut(|d| d.insert_temp(Id::new(RESET), binding.action));
                }
            } else if hovered && binding.read_only {
                Glyph::Lock.paint_in(ui, slot, 13., muted());
                response.clone().on_hover_text("Reserved shortcut");
            } else if hovered {
                Glyph::Pencil.paint_in(ui, slot, 13., muted());
                response.clone().on_hover_text("Customize keys");
            }
        }
        response
    }

    fn start(&mut self, action: &'static str, prefs: &mut AppPrefs, os: keymap::Os) {
        if !prefs.keybindings_enabled {
            return;
        }
        // Another row being edited is committed first; an invalid one stays.
        if self.keys.editing.is_some() && !self.commit(prefs, os) {
            return;
        }
        self.keys.editing = Some(action);
        self.keys.draft = keymap::split(&keymap::current(action, &prefs.key_bindings, os));
        self.keys.error = None;
    }

    /// Saves the draft if it is valid; true when the row may close.
    fn commit(&mut self, prefs: &mut AppPrefs, os: keymap::Os) -> bool {
        let Some(action) = self.keys.editing else {
            return true;
        };
        if self.keys.draft.is_empty() {
            self.keys = Recorder::default();
            return true;
        }
        if let Some(error) = keymap::validate(action, &self.keys.draft, &prefs.key_bindings, os) {
            self.keys.error = Some(error);
            return false;
        }
        let keys = keymap::join(&self.keys.draft);
        let changed = keys != keymap::current(action, &prefs.key_bindings, os);
        if changed {
            let entry = prefs.key_bindings.entry(action.to_owned()).or_default();
            if entry.name.is_empty() {
                entry.name = keymap::find(action).map_or(action, |b| b.name).to_owned();
            }
            entry.set(os, keys);
        }
        self.keys = Recorder {
            success: changed.then(|| (action, Instant::now())),
            ..Default::default()
        };
        true
    }

    /// Reads this frame's key presses into the row being recorded.
    fn record(&mut self, ui: &mut Ui, prefs: &mut AppPrefs, os: keymap::Os) {
        let Some(action) = self.keys.editing else {
            return;
        };
        let presses: Vec<(Key, Modifiers)> = ui.input_mut(|i| {
            let mut presses = Vec::new();
            i.events.retain(|event| match event {
                Event::Key {
                    key,
                    pressed,
                    modifiers,
                    ..
                } => {
                    if *pressed {
                        presses.push((*key, *modifiers));
                    }
                    false
                }
                Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_) => false,
                _ => true,
            });
            presses
        });
        for (key, modifiers) in presses {
            if key == Key::Escape && modifiers.is_none() {
                self.keys = Recorder::default();
                return;
            }
            if matches!(key, Key::Backspace | Key::Delete) && modifiers.is_none() {
                self.keys.draft.clear();
                self.keys.error = Some(keymap::KeyError::Empty);
                continue;
            }
            let Some(token) = keymap::token(key) else {
                continue;
            };
            let mut keys = modifier_tokens(modifiers, os);
            // Bruno records at most three keys.
            if keys.len() < 3 {
                keys.push(token);
            }
            keys.truncate(3);
            self.keys.draft = keymap::normalize(&keys);
            self.keys.error = keymap::validate(action, &self.keys.draft, &prefs.key_bindings, os);
            if self.keys.error.is_none() {
                self.commit(prefs, os);
                return;
            }
        }
        // A click away from the row ends recording, keeping a valid draft.
        let away = ui.input(|i| i.pointer.any_pressed()) && !ui.ui_contains_pointer();
        if away && !self.commit(prefs, os) {
            self.keys = Recorder::default();
        }
    }
}

fn modifier_tokens(modifiers: Modifiers, os: keymap::Os) -> Vec<String> {
    let mut keys = Vec::new();
    if modifiers.ctrl {
        keys.push("ctrl".to_owned());
    }
    if os == keymap::Os::Mac && modifiers.mac_cmd {
        keys.push("command".into());
    }
    if modifiers.alt {
        keys.push("alt".into());
    }
    if modifiers.shift {
        keys.push("shift".into());
    }
    keys
}

fn themes_tab(ui: &mut Ui, prefs: &mut AppPrefs) {
    header(ui, "Appearance");
    theme_picker(ui, prefs);
}

/// The Light / Dark / System buttons and the theme cards of the mode
/// (also the welcome modal's Appearance step).
pub fn theme_picker(ui: &mut Ui, prefs: &mut AppPrefs) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.;
        for (mode, label, glyph) in [
            (ThemeMode::Light, "Light", Glyph::Sun),
            (ThemeMode::Dark, "Dark", Glyph::Moon),
            (ThemeMode::System, "System", Glyph::Monitor),
        ] {
            if mode_button(ui, label, glyph, prefs.theme.mode == mode).clicked() {
                prefs.theme.mode = mode;
            }
        }
    });
    ui.add_space(12.);
    divider(ui);
    let light = matches!(prefs.theme.mode, ThemeMode::Light | ThemeMode::System);
    let dark = matches!(prefs.theme.mode, ThemeMode::Dark | ThemeMode::System);
    if light {
        variants(ui, "Light Theme", Mode::Light, &mut prefs.theme.light);
    }
    if light && dark {
        divider(ui);
    }
    if dark {
        variants(ui, "Dark Theme", Mode::Dark, &mut prefs.theme.dark);
    }
}

fn variants(ui: &mut Ui, label: &str, mode: Mode, selected: &mut String) {
    ui.add_space(10.);
    ui.label(RichText::new(label).size(12.).color(muted()));
    ui.add_space(6.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12., 12.);
        for theme in themes(mode) {
            if variant_card(ui, theme, *selected == theme.id).clicked() {
                *selected = theme.id.into();
            }
        }
    });
    ui.add_space(10.);
}

/// Bruno's ThemeVariantCard: a small window drawn in the theme's colours.
fn variant_card(ui: &mut Ui, theme: &Theme, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(132., 104.), Sense::click());
    let p = theme.palette;
    let preview = Rect::from_min_size(rect.min, vec2(rect.width(), 74.));
    let line = p.bg.lerp_to_gamma(p.accent, 0.5);
    let ring = if selected {
        Stroke::new(2_f32, accent())
    } else if response.hovered() {
        Stroke::new(1_f32, palette().edge_strong)
    } else {
        Stroke::new(1_f32, edge())
    };
    let painter = ui.painter();
    painter.rect_filled(preview, 6, p.bg);
    let side = Rect::from_min_max(preview.min, pos2(preview.left() + 30., preview.bottom()));
    painter.rect_filled(
        side,
        CornerRadius {
            nw: 6,
            sw: 6,
            ne: 0,
            se: 0,
        },
        p.rail,
    );
    for (i, share) in [0.8_f32, 0.6, 0.7].iter().enumerate() {
        let left = side.right() + 10.;
        let width = (preview.right() - 10. - left) * share;
        let top = preview.top() + 16. + i as f32 * 14.;
        painter.rect_filled(
            Rect::from_min_size(pos2(left, top), vec2(width, 5.)),
            2,
            line,
        );
    }
    painter.rect_stroke(preview, 6, ring, StrokeKind::Inside);
    painter.text(
        pos2(rect.left() + 2., preview.bottom() + 15.),
        Align2::LEFT_CENTER,
        theme.name,
        FontId::proportional(12.),
        if selected { ink() } else { muted() },
    );
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, selected, theme.name));
    response
}

fn mode_button(ui: &mut Ui, label: &str, glyph: Glyph, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(112., 36.), Sense::click());
    let (fill, stroke) = if selected {
        (tint(accent(), 0.08), Stroke::new(1_f32, accent()))
    } else if response.hovered() {
        (lift(), Stroke::new(1_f32, palette().edge_strong))
    } else {
        (bg(), Stroke::new(1_f32, edge()))
    };
    ui.painter().rect(rect, 6, fill, stroke, StrokeKind::Inside);
    let color = if selected { ink() } else { muted() };
    glyph.paint_in(ui, rect.left_center() + vec2(20., 0.), 15., color);
    ui.painter().text(
        rect.left_center() + vec2(34., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        color,
    );
    response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, selected, label));
    response
}

fn support(ui: &mut Ui, actions: &mut Vec<Action>) {
    header(ui, "Support");
    for (group, links) in SUPPORT {
        ui.add_space(4.);
        ui.label(RichText::new(group).size(13.).font(bold(13.)));
        ui.add_space(6.);
        Frame::new()
            .stroke(Stroke::new(1_f32, edge()))
            .corner_radius(8)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let width = ui.available_width();
                for (i, (label, description, url)) in links.iter().enumerate() {
                    let (rect, response) = ui.allocate_exact_size(vec2(width, 54.), Sense::click());
                    if response.hovered() {
                        ui.painter().rect_filled(rect, 8, lift());
                    }
                    if i > 0 {
                        ui.painter()
                            .hline(rect.x_range(), rect.top(), Stroke::new(1_f32, edge()));
                    }
                    let tile =
                        Rect::from_center_size(rect.left_center() + vec2(28., 0.), vec2(30., 30.));
                    ui.painter().rect_filled(tile, 6, lift());
                    match *label {
                        "Documentation" => Glyph::Book.paint_in(ui, tile.center(), 15., ink()),
                        "Report Issues" => Glyph::Speaker.paint_in(ui, tile.center(), 15., ink()),
                        other => {
                            let mark = match other {
                                "LinkedIn" => "in",
                                "Twitter" => "X",
                                _ => &other[..1],
                            };
                            ui.painter().text(
                                tile.center(),
                                Align2::CENTER_CENTER,
                                mark,
                                bold(12.),
                                ink(),
                            );
                        }
                    }
                    let text_x = tile.right() + 12.;
                    ui.painter().text(
                        pos2(text_x, rect.center().y - 8.),
                        Align2::LEFT_CENTER,
                        *label,
                        FontId::proportional(13.),
                        ink(),
                    );
                    ui.painter().text(
                        pos2(text_x, rect.center().y + 9.),
                        Align2::LEFT_CENTER,
                        *description,
                        FontId::proportional(12.),
                        muted(),
                    );
                    Glyph::External.paint_in(
                        ui,
                        rect.right_center() - vec2(22., 0.),
                        14.,
                        if response.hovered() { ink() } else { muted() },
                    );
                    response.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, *label));
                    if response.on_hover_text(*url).clicked() {
                        actions.push(Action::Open(url));
                    }
                }
            });
        ui.add_space(14.);
    }
}

/// Returns the tab a "Go to … settings" link opens.
fn beta(ui: &mut Ui, actions: &mut Vec<Action>) -> Option<Tab> {
    header(ui, "Beta Features");
    ui.label(
        RichText::new(
            "Beta features are experimental previews that may change before full release. Try them and share feedback.",
        )
        .color(muted()),
    );
    ui.add_space(14.);
    let mut go = None;
    if BETA_FEATURES.is_empty() {
        ui.label(RichText::new("No beta features are currently available").color(muted()));
        return None;
    }
    for feature in &BETA_FEATURES {
        ui.push_id(feature.id, |ui| beta_card(ui, feature, &mut go, actions));
        ui.add_space(10.);
    }
    go
}

fn beta_card(
    ui: &mut Ui,
    feature: &super::BetaFeature,
    go: &mut Option<Tab>,
    actions: &mut Vec<Action>,
) {
    {
        Frame::new()
            .stroke(Stroke::new(1_f32, edge()))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(feature.label).font(bold(13.)));
                ui.label(RichText::new(feature.description).size(12.).color(muted()));
                if feature.action.is_some() || feature.docs.is_some() {
                    ui.add_space(4.);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.;
                        if let Some((label, tab)) = feature.action {
                            if ui
                                .link(
                                    RichText::new(format!("{label}  \u{2192}"))
                                        .size(12.)
                                        .color(accent()),
                                )
                                .clicked()
                            {
                                *go = Some(tab);
                            }
                        }
                        if let Some(url) = feature.docs {
                            if ui
                                .link(
                                    RichText::new("View docs  \u{2197}")
                                        .size(12.)
                                        .color(accent()),
                                )
                                .on_hover_text(url)
                                .clicked()
                            {
                                actions.push(Action::Open(url));
                            }
                        }
                    });
                }
            });
    }
}

fn tab_row(ui: &mut Ui, label: &str, glyph: Option<Glyph>, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
    if selected {
        ui.painter().rect_filled(rect, 4, palette().surface1);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 4, lift());
    }
    let color = if selected { ink() } else { muted() };
    match glyph {
        Some(glyph) => glyph.paint_in(ui, rect.left_center() + vec2(18., 0.), 15., color),
        None => Icon::Settings.paint(ui, rect.left_center() + vec2(18., 0.), 15., color),
    }
    ui.painter().text(
        rect.left_center() + vec2(34., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        color,
    );
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, label));
    response
}

/// Bruno's `.section-header`: small muted capitals.
fn header(ui: &mut Ui, text: &str) {
    ui.add_space(4.);
    ui.label(
        RichText::new(text.to_uppercase())
            .size(12.)
            .color(muted())
            .extra_letter_spacing(0.5),
    );
    ui.add_space(8.);
}

/// Bruno's SettingsGroup: a bold title over its fields, ruled off from the
/// group above.
fn group(
    ui: &mut Ui,
    title: &str,
    description: Option<&str>,
    first: bool,
    body: impl FnOnce(&mut Ui),
) {
    if !first {
        ui.add_space(14.);
        divider(ui);
        ui.add_space(14.);
    }
    ui.label(RichText::new(title).font(bold(13.)));
    if let Some(description) = description {
        hint(ui, description);
    }
    ui.add_space(8.);
    ui.spacing_mut().item_spacing.y = 6.;
    body(ui);
}

fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, Stroke::new(1_f32, edge()));
}

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(11.).color(muted()));
}

fn field_label(ui: &mut Ui, text: &str, enabled: bool, beta: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        ui.label(RichText::new(text).color(if enabled { ink() } else { muted() }));
        if beta {
            badge(ui, "Beta");
        }
    });
}

/// Bruno's StatusBadge (info, extra small).
fn badge(ui: &mut Ui, text: &str) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), FontId::proportional(10.), blue());
    let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(10., 4.), Sense::hover());
    ui.painter().rect_filled(rect, 4, palette().info_bg);
    ui.painter()
        .galley(rect.center() - galley.size() / 2., galley, blue());
}

fn field_error(ui: &mut Ui, error: Option<String>) {
    if let Some(error) = error {
        ui.label(RichText::new(error).size(11.).color(red()));
    }
}

fn text_box(ui: &mut Ui, text: &mut String, width: f32, hint: &str, enabled: bool) -> Response {
    ui.add_enabled(
        enabled,
        TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(width)
            .margin(Margin::symmetric(8, 5)),
    )
}

fn icon_label_button(ui: &mut Ui, glyph: Glyph, label: &str) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::proportional(12.), ink());
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 36., 28.), Sense::click());
    let enabled = ui.is_enabled();
    let color = if enabled { ink() } else { muted() };
    let fill = if response.hovered() && enabled {
        lift()
    } else {
        bg()
    };
    ui.painter().rect(
        rect,
        5,
        fill,
        Stroke::new(1_f32, edge()),
        StrokeKind::Inside,
    );
    glyph.paint_in(ui, rect.left_center() + vec2(15., 0.), 13., color);
    ui.painter().galley(
        pos2(rect.left() + 27., rect.center().y - galley.size().y / 2.),
        galley,
        color,
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    response
}

/// Bruno's ToggleSwitch at its smallest size.
fn toggle(ui: &mut Ui, on: bool, tip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(26., 15.), Sense::click());
    let t = ui.ctx().animate_bool(response.id, on);
    let fill = palette().edge_strong.lerp_to_gamma(accent(), t);
    ui.painter().rect_filled(rect, 8, fill);
    let x = egui::lerp(rect.left() + 7.5..=rect.right() - 7.5, t);
    ui.painter()
        .circle_filled(pos2(x, rect.center().y), 5.5, on_accent());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, tip));
    response.on_hover_text(tip)
}

/// One keycap; returns its width.
fn keycap(ui: &Ui, left_center: Pos2, label: &str) -> f32 {
    let galley = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::proportional(12.), ink());
    let size = vec2((galley.size().x + 12.).max(22.), 22.);
    let rect = Rect::from_min_size(left_center - vec2(0., size.y / 2.), size);
    ui.painter().rect(
        rect,
        4,
        rail(),
        Stroke::new(1_f32, edge()),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2., galley, ink());
    size.x
}

fn table_row(
    ui: &mut Ui,
    width: f32,
    _header: bool,
    left: impl FnOnce(&mut Ui),
    right: impl FnOnce(&mut Ui),
) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 30.), Sense::hover());
    let split = rect.left() + (width * 0.55).max(220.) - 6.;
    let mut l = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(
        rect.min + vec2(12., 6.),
        pos2(split, rect.bottom()),
    )));
    left(&mut l);
    let mut r = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(
        pos2(split + 6., rect.top() + 6.),
        rect.max,
    )));
    right(&mut r);
}

/// Where the custom CA certificate's file dialog answers.
fn ca_file_id() -> Id {
    Id::new("prefs-ca-file")
}

/// Where the default location's folder dialog answers.
fn location_id() -> Id {
    Id::new("prefs-default-location")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(page: &mut Page, prefs: &mut AppPrefs, events: Vec<Event>) -> Vec<Action> {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 800.))),
            events,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| actions = page.show(ui, prefs));
        });
        actions
    }

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn primary() -> Modifiers {
        match keymap::Os::current() {
            keymap::Os::Mac => Modifiers::MAC_CMD | Modifiers::COMMAND,
            keymap::Os::Windows => Modifiers::CTRL | Modifiers::COMMAND,
        }
    }

    fn recording(action: &'static str) -> (Page, AppPrefs) {
        let mut page = Page::default();
        page.open(Tab::Keybindings);
        let mut prefs = AppPrefs::default();
        page.start(action, &mut prefs, keymap::Os::current());
        assert!(page.recording());
        (page, prefs)
    }

    #[test]
    fn a_valid_combination_is_saved_at_once_with_a_flash() {
        let (mut page, mut prefs) = recording("prettify");
        let actions = frame(
            &mut page,
            &mut prefs,
            vec![key(Key::K, primary() | Modifiers::SHIFT)],
        );
        assert!(!page.recording());
        assert_eq!(actions, [Action::Save]);
        let os = keymap::Os::current();
        let first = if os == keymap::Os::Mac {
            "command"
        } else {
            "ctrl"
        };
        assert_eq!(
            keymap::current("prettify", &prefs.key_bindings, os),
            format!("{first}+bind+shift+bind+k")
        );
        assert_eq!(prefs.key_bindings["prettify"].name, "Prettify");
        assert_eq!(page.keys.success.map(|(a, _)| a), Some("prettify"));
    }

    #[test]
    fn a_combination_in_use_keeps_the_row_open_with_its_error() {
        let (mut page, mut prefs) = recording("prettify");
        let actions = frame(&mut page, &mut prefs, vec![key(Key::S, primary())]);
        assert!(actions.is_empty());
        assert!(page.recording());
        assert_eq!(page.keys.error, Some(keymap::KeyError::Duplicate));
        assert!(prefs.key_bindings.is_empty());
        // Backspace clears the draft; Escape leaves the saved keys alone.
        frame(
            &mut page,
            &mut prefs,
            vec![key(Key::Backspace, Modifiers::NONE)],
        );
        assert!(page.keys.draft.is_empty());
        assert_eq!(page.keys.error, Some(keymap::KeyError::Empty));
        frame(
            &mut page,
            &mut prefs,
            vec![key(Key::Escape, Modifiers::NONE)],
        );
        assert!(!page.recording());
        assert!(prefs.key_bindings.is_empty());
    }

    #[test]
    fn starting_another_row_commits_or_keeps_the_first() {
        let os = keymap::Os::current();
        let (mut page, mut prefs) = recording("prettify");
        // An unchanged draft commits without saving anything.
        page.start("globalSearch", &mut prefs, os);
        assert_eq!(page.keys.editing, Some("globalSearch"));
        assert!(prefs.key_bindings.is_empty());
        // An invalid draft keeps its row.
        page.keys.draft = vec!["shift".into()];
        page.start("newRequest", &mut prefs, os);
        assert_eq!(page.keys.editing, Some("globalSearch"));
        assert_eq!(page.keys.error, Some(keymap::KeyError::OnlyModifiers));
    }

    #[test]
    fn reset_to_default_removes_the_override() {
        let os = keymap::Os::current();
        let mut prefs = AppPrefs::default();
        let mut binding = keymap::UserBinding::default();
        binding.set(os, "alt+bind+shift+bind+k".into());
        prefs.key_bindings.insert("prettify".into(), binding);
        let mut page = Page::default();
        page.open(Tab::Keybindings);
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        ctx.data_mut(|d| d.insert_temp(Id::new(RESET), "prettify"));
        let mut actions = Vec::new();
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| actions = page.show(ui, &mut prefs));
        });
        assert_eq!(actions, [Action::Save]);
        assert!(prefs.key_bindings.is_empty());
    }

    #[test]
    fn keybindings_switched_off_record_nothing() {
        let mut prefs = AppPrefs {
            keybindings_enabled: false,
            ..Default::default()
        };
        let mut page = Page::default();
        page.start("prettify", &mut prefs, keymap::Os::current());
        assert!(!page.recording());
    }

    /// A General form over the saved request settings, so drawing it
    /// never writes the user's network settings.
    fn general(interval: &str, max: &str) -> General {
        let (request, ca) = network::general();
        General {
            timeout: request.timeout.to_string(),
            request,
            ca,
            interval: interval.into(),
            max_preview: max.into(),
            auto_save: false,
            location: String::new(),
            touched: [true; 3],
            error: None,
        }
    }

    #[test]
    fn auto_save_and_the_default_location_wait_for_a_valid_form() {
        let mut page = Page::default();
        let mut prefs = AppPrefs::default();
        let mut form = general("12", "");
        form.auto_save = true;
        form.location = "/work".into();
        page.general = Some(form);
        // "Save Delay must be at least 500ms": nothing is saved, and the
        // form keeps what was chosen.
        assert!(frame(&mut page, &mut prefs, Vec::new()).is_empty());
        assert!(!prefs.auto_save.enabled);
        assert_eq!(prefs.general.default_location, "");
        let form = page.general.as_mut().unwrap();
        assert!(form.auto_save);
        assert_eq!(form.location, "/work");
        form.interval = "700".into();
        assert_eq!(frame(&mut page, &mut prefs, Vec::new()), [Action::Save]);
        assert!(prefs.auto_save.enabled);
        assert_eq!(prefs.auto_save.interval, 700);
        assert_eq!(prefs.general.default_location, "/work");
    }

    #[test]
    fn an_invalid_general_field_holds_back_every_change() {
        let mut page = Page::default();
        let mut prefs = AppPrefs::default();
        prefs.auto_save.enabled = true;
        page.general = Some(general("100", "20"));
        let actions = frame(&mut page, &mut prefs, Vec::new());
        assert!(actions.is_empty());
        assert_eq!(prefs.auto_save.interval, 1000);
        assert_eq!(prefs.response.max_preview_size_mb, 10.);
        assert_eq!(
            page.general.as_ref().unwrap().errors(true)[1].as_deref(),
            Some("Save Delay must be at least 500ms")
        );
        // Fixed, the form saves the app preferences it holds.
        page.general.as_mut().unwrap().interval = "800".into();
        let actions = frame(&mut page, &mut prefs, Vec::new());
        assert_eq!(actions, [Action::Save]);
        assert_eq!(prefs.auto_save.interval, 800);
        assert_eq!(prefs.response.max_preview_size_mb, 20.);
    }

    #[test]
    fn a_blank_max_preview_size_keeps_the_saved_one() {
        let mut page = Page::default();
        let mut prefs = AppPrefs::default();
        prefs.response.max_preview_size_mb = 42.;
        page.general = Some(general("1000", ""));
        let actions = frame(&mut page, &mut prefs, Vec::new());
        assert!(actions.is_empty());
        assert_eq!(prefs.response.max_preview_size_mb, 42.);
    }

    #[test]
    fn the_large_response_link_and_beta_links_open_general() {
        let mut page = Page::default();
        page.open(Tab::Beta);
        page.general = Some(general("", ""));
        // Opening a tab reads the saved settings afresh.
        page.open(Tab::General);
        assert!(page.general.is_none());
        assert_eq!(page.tab, Tab::General);
    }

    fn drawn_texts(page: &mut Page, prefs: &mut AppPrefs) -> Vec<String> {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 3000.))),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| page.show(ui, prefs));
        });
        fn walk(shape: &Shape, out: &mut Vec<String>) {
            match shape {
                Shape::Text(t) => out.push(t.galley.text().to_owned()),
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for clipped in &out.shapes {
            walk(&clipped.shape, &mut texts);
        }
        texts
    }

    #[test]
    fn keybindings_show_brunos_empty_state_when_no_row_is_left() {
        let os = keymap::Os::current();
        let mut page = Page::default();
        page.open(Tab::Keybindings);
        let mut prefs = AppPrefs::default();
        let texts = drawn_texts(&mut page, &mut prefs);
        assert!(texts.iter().any(|t| t == "Close Tab"));
        assert!(!texts.iter().any(|t| t == "No key bindings available"));
        // A row whose keys for this OS are stored empty is left out.
        let empty = |name: &str| {
            let mut binding = keymap::UserBinding {
                name: name.into(),
                ..Default::default()
            };
            match os {
                keymap::Os::Mac => binding.mac = Some(String::new()),
                keymap::Os::Windows => binding.windows = Some(String::new()),
            }
            binding
        };
        prefs
            .key_bindings
            .insert("closeTab".into(), empty("Close Tab"));
        let texts = drawn_texts(&mut page, &mut prefs);
        assert!(!texts.iter().any(|t| t == "Close Tab"));
        for binding in keymap::all() {
            prefs
                .key_bindings
                .insert(binding.action.into(), empty(binding.name));
        }
        let texts = drawn_texts(&mut page, &mut prefs);
        assert!(texts.iter().any(|t| t == "No key bindings available"));
        assert!(!texts.iter().any(|t| t == "Command"));
    }
}
