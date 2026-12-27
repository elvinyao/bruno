//! The collection Settings tab: Presets, Proxy and Client certificates
//! (General), HTTP and GraphQL (Protocols). Everything is saved to
//! bruno.json or opencollection.yml, as Bruno does.
use super::*;
use crate::collconfig::{
    self, Cert, Config, ConfigFile, Nav, ProxyMode, SettingsSection, HTTP_VERSIONS,
    PROXY_PROTOCOLS, REQUEST_TYPES, SETTINGS_GROUPS,
};
use std::collections::HashSet;
mod protobuf;

/// The open Add Client Certificate dialog.
struct AddCert {
    cert: Cert,
    /// Errors show after the first Add, as Formik's touched fields.
    submitted: bool,
}

#[derive(Default)]
pub(in crate::app) struct Page {
    root: Option<PathBuf>,
    file: Option<ConfigFile>,
    error: Option<String>,
    add: Option<AddCert>,
    /// Certificates whose passphrase is shown, by index.
    shown: HashSet<usize>,
    /// The Change Collection Version dialog's input.
    version: Option<String>,
    /// Whether this device overrides the collection's network settings,
    /// read once per load instead of every frame.
    local_override: Option<bool>,
}

impl Page {
    /// Whether the Add Client Certificate or Change Collection Version
    /// dialog is up.
    pub(in crate::app) fn dialog_open(&self) -> bool {
        self.add.is_some() || self.version.is_some()
    }

    pub(in crate::app) fn dirty(&self) -> bool {
        self.file.as_ref().is_some_and(ConfigFile::is_dirty)
    }

    /// Reload after a rescan unless there are unsaved changes.
    pub(in crate::app) fn scanned(&mut self, root: &Path) {
        if self.root.as_deref() != Some(root) {
            *self = Self::default();
        } else if !self.dirty() {
            self.file = None;
            self.error = None;
        }
        self.local_override = None;
    }

    fn load(&mut self, root: &Path) {
        if self.root.as_deref() != Some(root) {
            *self = Self {
                root: Some(root.to_owned()),
                ..Default::default()
            };
        }
        if self.file.is_none() && self.error.is_none() {
            match ConfigFile::open(root) {
                Ok(file) => self.file = Some(file),
                Err(error) => self.error = Some(format!("{error:#}")),
            }
        }
    }

    /// The presets' request URL of unsaved settings (Bruno's
    /// `draft.brunoConfig.presets`); `None` when nothing is unsaved.
    pub(in crate::app) fn draft_request_url(&self) -> Option<String> {
        self.file
            .as_ref()
            .filter(|file| file.is_dirty())
            .map(|file| file.config.presets.request_url.clone())
    }

    /// The current (draft) settings, for the tab indicators and Overview.
    pub(in crate::app) fn config(&mut self, root: &Path) -> Option<&Config> {
        self.load(root);
        self.file.as_ref().map(|file| &file.config)
    }

    pub(in crate::app) fn save(&mut self, toasts: &mut crate::toast::Toasts) {
        let Some(file) = &mut self.file else { return };
        match file.save() {
            Ok(()) => toasts.success("Collection Settings saved successfully"),
            Err(error) => {
                toasts.error("Failed to save collection settings!");
                self.error = Some(format!("{error:#}"));
            }
        }
    }
}

fn settings_header(ui: &mut Ui, title: &str, description: &str) {
    ui.label(RichText::new(title).font(bold(16.)));
    ui.add_space(2.);
    ui.label(RichText::new(description).color(muted()).size(12.));
    ui.add_space(16.);
}

fn field_label(ui: &mut Ui, label: &str) {
    ui.label(RichText::new(label).font(bold(12.5)));
    ui.add_space(3.);
}

fn hint(ui: &mut Ui, text: &str) {
    ui.add_space(3.);
    ui.label(RichText::new(text).color(muted()).size(11.5));
}

/// Bruno's segmented control.
fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, items: &[(T, &str)]) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(rail())
        .stroke(Stroke::new(1_f32, edge()))
        .corner_radius(7)
        .inner_margin(3.)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                for (item, label) in items {
                    let selected = *value == *item;
                    let text = RichText::new(*label).size(12.5).color(if selected {
                        ink()
                    } else {
                        muted()
                    });
                    let response = ui.add(
                        Button::new(text)
                            .fill(if selected { bg() } else { Color32::TRANSPARENT })
                            .stroke(if selected {
                                Stroke::new(1_f32, edge())
                            } else {
                                Stroke::NONE
                            })
                            .corner_radius(5)
                            .min_size(vec2(64., 26.)),
                    );
                    if response.clicked() && !selected {
                        *value = *item;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// A small on/off switch (Bruno's ToggleSwitch).
fn toggle(ui: &mut Ui, on: &mut bool, tip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(26., 15.), Sense::click());
    let t = ui.ctx().animate_bool(response.id, *on);
    let fill = palette().edge_strong.lerp_to_gamma(accent(), t);
    ui.painter().rect_filled(rect, 8, fill);
    let x = egui::lerp(rect.left() + 7.5..=rect.right() - 7.5, t);
    ui.painter()
        .circle_filled(pos2(x, rect.center().y), 5.5, bg());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *on, tip));
    if response.on_hover_text(tip).clicked() {
        *on = !*on;
        return true;
    }
    false
}

/// The Beta badge beside HTTP Version.
fn beta(ui: &mut Ui) {
    Frame::new()
        .fill(blue().gamma_multiply(0.1))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(RichText::new("Beta").size(10.).color(blue()));
        });
}

fn save_button(ui: &mut Ui) -> bool {
    ui.add_space(14.);
    primary(ui, "Save").clicked()
}

/// A text input that applies Bruno's on-change check: an invalid edit is
/// refused with a toast.
fn checked_text(
    ui: &mut Ui,
    value: &mut String,
    width: f32,
    toasts: &mut crate::toast::Toasts,
    check: impl Fn(&str) -> Option<String>,
) -> bool {
    let before = value.clone();
    let response = ui.add(TextEdit::singleline(value).desired_width(width));
    if !response.changed() {
        return false;
    }
    if let Some(error) = check(value) {
        toasts.error(error);
        *value = before;
        return false;
    }
    true
}

impl App {
    /// The Settings tab's dot: presets, proxy, certificates or an HTTP version.
    pub(super) fn settings_indicators(&mut self, root: &Path) -> collconfig::Indicators {
        self.c
            .config_page
            .config(root)
            .map(Config::indicators)
            .unwrap_or_default()
    }

    pub(super) fn settings_tab(&mut self, ui: &mut Ui, root: &Path) {
        let flags = self.settings_indicators(root);
        let page = &mut self.c.config_page;
        if let Some(error) = &page.error {
            ui.colored_label(red(), error);
            if ui.link("Reload").clicked() {
                page.file = None;
                page.error = None;
                page.local_override = None;
            }
            ui.add_space(8.);
        }
        if page.file.is_none() {
            return;
        }
        ui.horizontal_top(|ui| {
            // The section sidebar.
            ui.vertical(|ui| {
                ui.set_width(190.);
                self.settings_sidebar(ui, root, flags);
            });
            let rect = ui.available_rect_before_wrap();
            ui.painter().vline(
                rect.left() - 4.,
                rect.top()..=rect.top() + ui.available_height().max(300.),
                Stroke::new(1_f32, edge()),
            );
            ui.add_space(20.);
            ui.vertical(|ui| {
                ui.set_max_width(560.);
                ScrollArea::vertical()
                    .id_salt(("collection-settings", self.c.settings_section))
                    .show(ui, |ui| match self.c.settings_section {
                        SettingsSection::Presets => self.presets_page(ui),
                        SettingsSection::Proxy => self.proxy_page(ui, root),
                        SettingsSection::ClientCert => self.certs_page(ui, root),
                        SettingsSection::Http => self.version_page(ui, false),
                        SettingsSection::Graphql => self.version_page(ui, true),
                    });
            });
        });
        self.add_cert_dialog(ui.ctx(), root);
    }

    fn settings_sidebar(&mut self, ui: &mut Ui, root: &Path, flags: collconfig::Indicators) {
        let mut focus_to = None;
        for (group, items) in SETTINGS_GROUPS {
            ui.add_space(4.);
            ui.label(RichText::new(group).color(muted()).size(11.).strong());
            ui.add_space(4.);
            for &(section, label) in items {
                let active = self.c.settings_section == section;
                let id = Id::new(("settings-section", root, section));
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
                let response = ui.interact(rect, id, Sense::click()).union(response);
                if active || response.hovered() || response.has_focus() {
                    ui.painter()
                        .rect_filled(rect, 6, if active { lift() } else { rail() });
                }
                if response.has_focus() {
                    ui.painter().rect_stroke(
                        rect,
                        6,
                        Stroke::new(1_f32, accent().gamma_multiply(0.6)),
                        StrokeKind::Inside,
                    );
                }
                let icon = match section {
                    SettingsSection::Presets => Icon::Settings,
                    SettingsSection::Proxy => Icon::World,
                    SettingsSection::ClientCert => Icon::ShieldCheck,
                    SettingsSection::Http => Icon::Send,
                    SettingsSection::Graphql => Icon::Box,
                };
                let color = if active { ink() } else { muted() };
                icon.paint(ui, rect.left_center() + vec2(16., 0.), 15., color);
                let text = ui.painter().text(
                    rect.left_center() + vec2(32., 0.),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(13.),
                    color,
                );
                if section.set(flags) {
                    ui.painter().circle_filled(
                        pos2(text.right() + 7., rect.center().y - 3.),
                        2.4,
                        accent(),
                    );
                }
                response.widget_info(|| {
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, active, label)
                });
                if response.clicked() {
                    self.c.settings_section = section;
                    response.request_focus();
                }
                if response.has_focus() {
                    let nav = ui.input(|i| {
                        [
                            (Key::ArrowDown, Nav::Down),
                            (Key::ArrowUp, Nav::Up),
                            (Key::Home, Nav::Home),
                            (Key::End, Nav::End),
                        ]
                        .into_iter()
                        .find(|(key, _)| i.key_pressed(*key))
                        .map(|(_, nav)| nav)
                    });
                    if let Some(nav) = nav {
                        focus_to = Some(section.step(nav));
                    }
                    if ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)) {
                        self.c.settings_section = section;
                    }
                }
            }
            ui.add_space(10.);
        }
        if let Some(section) = focus_to {
            let id = Id::new(("settings-section", root, section));
            ui.memory_mut(|m| m.request_focus(id));
        }
    }

    fn presets_page(&mut self, ui: &mut Ui) {
        let environments: Vec<String> = self
            .c
            .sidebar
            .tree
            .environments
            .iter()
            .filter_map(|file| {
                Path::new(file)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
            })
            .collect();
        let page = &mut self.c.config_page;
        let Some(file) = &mut page.file else { return };
        let presets = &mut file.config.presets;
        settings_header(
            ui,
            "Presets",
            "Set defaults for new requests and the environment this collection opens with.",
        );
        field_label(ui, "Default Request Type");
        let mut kind = if presets.request_type.is_empty() {
            "http"
        } else {
            presets.request_type.as_str()
        };
        if segmented(ui, &mut kind, &REQUEST_TYPES) {
            presets.request_type = kind.into();
        }
        hint(ui, "Selected by default for new requests.");
        ui.add_space(16.);
        field_label(ui, "Default Base URL");
        ui.add(
            TextEdit::singleline(&mut presets.request_url)
                .hint_text("Request URL")
                .desired_width(420.),
        );
        hint(ui, "Pre-fills the URL field for new requests.");
        ui.add_space(16.);
        field_label(ui, "Default Environment");
        let current = if presets.default_environment.is_empty() {
            "None".to_owned()
        } else {
            presets.default_environment.clone()
        };
        let picker = dropdown(ui, &current, 240., true);
        Popup::menu(&picker).width(240.).show(|ui| {
            if editor::checked_item(ui, "None", presets.default_environment.is_empty()).clicked() {
                presets.default_environment.clear();
            }
            for name in &environments {
                if editor::checked_item(ui, name, presets.default_environment == *name).clicked() {
                    presets.default_environment.clone_from(name);
                }
            }
        });
        hint(
            ui,
            "Selected when this collection is shared and first opened.",
        );
        if save_button(ui) {
            page.save(&mut self.toasts);
        }
    }

    fn proxy_page(&mut self, ui: &mut Ui, root: &Path) {
        let page = &mut self.c.config_page;
        let local = *page
            .local_override
            .get_or_insert_with(|| crate::network::has_local_override(root));
        let toasts = &mut self.toasts;
        let Some(file) = &mut page.file else { return };
        let proxy = &mut file.config.proxy;
        settings_header(
            ui,
            "Proxy Settings",
            "Configure proxy settings for this collection.",
        );
        ui.horizontal(|ui| {
            ui.label(RichText::new("Proxy mode").font(bold(12.5)));
            info_tip(
                ui,
                "Inherit — Inherit from global preferences\nCustom — Use collection-specific proxy config\nOff — Disable proxy for this collection",
            );
        });
        ui.add_space(3.);
        segmented(
            ui,
            &mut proxy.mode,
            &[
                (ProxyMode::Inherit, "Inherit"),
                (ProxyMode::Custom, "Custom"),
                (ProxyMode::Off, "Off"),
            ],
        );
        if proxy.mode == ProxyMode::Inherit {
            hint(ui, "Uses the proxy configured in app preferences.");
        }
        if local {
            ui.add_space(6.);
            ui.colored_label(
                accent(),
                "A local network override on this device takes precedence over these settings.",
            );
        }
        if proxy.mode == ProxyMode::Custom {
            ui.add_space(16.);
            field_label(ui, "Protocol");
            let label = PROXY_PROTOCOLS
                .iter()
                .find(|(id, _)| *id == proxy.protocol)
                .map_or(proxy.protocol.as_str(), |(_, label)| label)
                .to_owned();
            let picker = dropdown(ui, &label, 200., true);
            Popup::menu(&picker).width(200.).show(|ui| {
                for (id, name) in PROXY_PROTOCOLS {
                    if editor::checked_item(ui, name, proxy.protocol == id).clicked() {
                        proxy.protocol = id.into();
                    }
                }
            });
            ui.add_space(12.);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    field_label(ui, "Hostname");
                    checked_text(ui, &mut proxy.hostname, 300., toasts, |v| {
                        collconfig::proxy_length_error("Hostname", v)
                    });
                });
                ui.add_space(10.);
                ui.vertical(|ui| {
                    field_label(ui, "Port");
                    checked_text(ui, &mut proxy.port, 96., toasts, |v| {
                        collconfig::proxy_port_error(v).map(str::to_owned)
                    });
                });
            });
            ui.add_space(14.);
            ui.checkbox(&mut proxy.auth_enabled, "Proxy authentication");
            ui.add_space(8.);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    field_label(ui, "Username");
                    checked_text(ui, &mut proxy.username, 200., toasts, |v| {
                        collconfig::proxy_length_error("Username", v)
                    });
                });
                ui.add_space(10.);
                ui.vertical(|ui| {
                    field_label(ui, "Password");
                    let before = proxy.password.clone();
                    // Like the network settings, a literal password is never
                    // shown again; only a dotenv reference can be revealed.
                    let revealable = proxy.password.is_empty()
                        || crate::network::is_dotenv_reference(&proxy.password);
                    if secret_edit_with(
                        ui,
                        "proxy-password",
                        &mut proxy.password,
                        "",
                        200.,
                        revealable,
                    )
                    .changed()
                    {
                        if let Some(error) =
                            collconfig::proxy_length_error("Password", &proxy.password)
                        {
                            toasts.error(error);
                            proxy.password = before;
                        }
                    }
                });
            });
            dotenv_warning(ui, &proxy.password);
            ui.add_space(14.);
            field_label(ui, "Proxy bypass");
            checked_text(ui, &mut proxy.bypass, 420., toasts, |v| {
                collconfig::proxy_length_error("Bypass proxy", v)
            });
            hint(ui, "Separate hosts with commas. Wildcards are supported.");
        }
        if save_button(ui) {
            page.save(toasts);
        }
    }

    fn certs_page(&mut self, ui: &mut Ui, root: &Path) {
        let page = &mut self.c.config_page;
        let Some(file) = &mut page.file else { return };
        settings_header(
            ui,
            "Client Certificates",
            "Add client certificates to be used for specific domains.",
        );
        let certs = &mut file.config.certs;
        let mut remove = None;
        if certs.is_empty() {
            Frame::new()
                .stroke(Stroke::new(1_f32, edge()))
                .corner_radius(8)
                .inner_margin(Margin::same(22))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        let rect = ui.allocate_space(vec2(26., 26.)).1;
                        Icon::ShieldCheck.paint(ui, rect.center(), 22., muted());
                        ui.label(RichText::new("No client certificates").font(bold(13.)));
                        ui.label(
                            RichText::new("Certificates added here are sent automatically with requests to their matching domains.")
                                .color(muted())
                                .size(12.),
                        );
                    });
                });
        }
        for (index, cert) in certs.iter_mut().enumerate() {
            Frame::new()
                .stroke(Stroke::new(1_f32, edge()))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(12, 10))
                .fill(if cert.enabled { bg() } else { rail() })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_top(|ui| {
                        let rect = ui.allocate_space(vec2(24., 24.)).1;
                        Icon::ShieldCheck.paint(
                            ui,
                            rect.center(),
                            19.,
                            if cert.enabled { ink() } else { muted() },
                        );
                        ui.add_space(6.);
                        ui.vertical(|ui| {
                            ui.set_width((ui.available_width() - 70.).max(160.));
                            cert_field(ui, "Host", &cert.domain, &cert.domain);
                            if cert.pfx {
                                let full = root.join(&cert.pfx_file);
                                cert_field(
                                    ui,
                                    "PFX File",
                                    collconfig::base_name(&cert.pfx_file),
                                    &full.display().to_string(),
                                );
                            } else {
                                for (label, path) in
                                    [("Cert File", &cert.cert_file), ("Key File", &cert.key_file)]
                                {
                                    let full = root.join(path);
                                    cert_field(
                                        ui,
                                        label,
                                        collconfig::base_name(path),
                                        &full.display().to_string(),
                                    );
                                }
                            }
                            if cert.enabled {
                                let files = if cert.pfx {
                                    vec![&cert.pfx_file]
                                } else {
                                    vec![&cert.cert_file, &cert.key_file]
                                };
                                if let Some(path) = files.into_iter().find(|p| outside(ui, root, p))
                                {
                                    outside_warning(ui, root, path);
                                }
                            }
                            if !cert.passphrase.is_empty() {
                                // A literal passphrase is never echoed; only a
                                // dotenv reference can be shown.
                                let revealable =
                                    crate::network::is_dotenv_reference(&cert.passphrase);
                                let shown = revealable && page.shown.contains(&index);
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        [86., 18.],
                                        Label::new(
                                            RichText::new("Passphrase").color(muted()).size(12.),
                                        ),
                                    );
                                    ui.label(if shown {
                                        cert.passphrase.clone()
                                    } else {
                                        "••••••••".into()
                                    });
                                    if !revealable {
                                        return;
                                    }
                                    let (rect, eye) =
                                        ui.allocate_exact_size(vec2(20., 18.), Sense::click());
                                    paint_eye(
                                        ui,
                                        rect.center(),
                                        14.,
                                        if eye.hovered() { ink() } else { muted() },
                                        shown,
                                    );
                                    let tip = if shown {
                                        "Hide passphrase"
                                    } else {
                                        "Show passphrase"
                                    };
                                    if eye.on_hover_text(tip).clicked() {
                                        if shown {
                                            page.shown.remove(&index);
                                        } else {
                                            page.shown.insert(index);
                                        }
                                    }
                                });
                                dotenv_warning(ui, &cert.passphrase);
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                            if Icon::Trash.button(ui, "Remove certificate").clicked() {
                                remove = Some(index);
                            }
                            ui.add_space(4.);
                            let tip = if cert.enabled {
                                "Disable certificate"
                            } else {
                                "Enable certificate"
                            };
                            ui.add_space(3.);
                            toggle(ui, &mut cert.enabled, tip);
                        });
                    });
                });
            ui.add_space(8.);
        }
        if let Some(index) = remove {
            certs.remove(index);
            // Shown passphrases follow their certificates down one place.
            page.shown = page
                .shown
                .iter()
                .filter(|&&i| i != index)
                .map(|&i| if i > index { i - 1 } else { i })
                .collect();
        }
        ui.add_space(6.);
        ui.horizontal(|ui| {
            if ui
                .add(Button::new("+  Add Certificate").min_size(vec2(0., 30.)))
                .clicked()
            {
                page.add = Some(AddCert {
                    cert: Cert::default(),
                    submitted: false,
                });
            }
        });
        if save_button(ui) {
            page.save(&mut self.toasts);
        }
    }

    fn add_cert_dialog(&mut self, ctx: &egui::Context, root: &Path) {
        let page = &mut self.c.config_page;
        let Some(add) = &mut page.add else { return };
        let mut close = false;
        let mut confirm = false;
        let errors = collconfig::cert_errors(&add.cert);
        let error = |field: &str| {
            add.submitted
                .then(|| errors.iter().find(|(f, _)| *f == field).map(|(_, m)| *m))
                .flatten()
        };
        let (domain_error, cert_error, key_error, pfx_error) = (
            error("domain"),
            error("certFilePath"),
            error("keyFilePath"),
            error("pfxFilePath"),
        );
        let modal = Modal::new(Id::new("add-client-cert")).show(ctx, |ui| {
            ui.set_width(480.);
            ui.label(RichText::new("Add Client Certificate").font(bold(15.)));
            ui.add_space(4.);
            ui.label(
                RichText::new(
                    "The certificate and key files are stored as paths relative to the collection.",
                )
                .color(muted())
                .size(12.),
            );
            ui.add_space(12.);
            let cert = &mut add.cert;
            Grid::new("add-cert")
                .num_columns(2)
                .spacing([14., 10.])
                .show(ui, |ui| {
                    ui.label("Domain");
                    ui.vertical(|ui| {
                        // Bruno cycles the scheme hint through the protocols it applies to.
                        let schemes = ["https://", "grpcs://", "wss://"];
                        let time = ui.input(|i| i.time);
                        let scheme = schemes[(time / 2.) as usize % schemes.len()];
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(500));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.;
                            ui.add_sized(
                                [56., 22.],
                                Label::new(RichText::new(scheme).color(muted())),
                            );
                            ui.add(
                                TextEdit::singleline(&mut cert.domain)
                                    .hint_text("example.org")
                                    .desired_width(240.),
                            );
                        });
                        if let Some(message) = domain_error {
                            ui.colored_label(red(), message);
                        }
                    });
                    ui.end_row();
                    ui.label("Type");
                    let mut pfx = cert.pfx;
                    if segmented(ui, &mut pfx, &[(false, "Cert & Key"), (true, "PFX")]) {
                        cert.pfx = pfx;
                        if pfx {
                            cert.cert_file.clear();
                            cert.key_file.clear();
                        } else {
                            cert.pfx_file.clear();
                        }
                    }
                    ui.end_row();
                    let files: Vec<(&str, &mut String, Option<&str>)> = if cert.pfx {
                        vec![("PFX file", &mut cert.pfx_file, pfx_error)]
                    } else {
                        vec![
                            ("Cert file", &mut cert.cert_file, cert_error),
                            ("Key file", &mut cert.key_file, key_error),
                        ]
                    };
                    for (label, path, error) in files {
                        ui.label(label);
                        ui.vertical(|ui| {
                            file_input(ui, root, label, path);
                            if let Some(message) = error {
                                ui.colored_label(red(), message);
                            }
                        });
                        ui.end_row();
                    }
                    ui.label("Passphrase");
                    ui.vertical(|ui| {
                        let revealable = cert.passphrase.is_empty()
                            || crate::network::is_dotenv_reference(&cert.passphrase);
                        secret_edit_with(
                            ui,
                            "add-passphrase",
                            &mut cert.passphrase,
                            "",
                            300.,
                            revealable,
                        );
                        dotenv_warning(ui, &cert.passphrase);
                    });
                    ui.end_row();
                });
            ui.add_space(14.);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary(ui, "Add").clicked() {
                        confirm = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                confirm = true;
            }
        });
        if confirm {
            add.submitted = true;
            if errors.is_empty() {
                let mut cert = add.cert.clone();
                cert.domain = cert.domain.trim().to_owned();
                if let Some(file) = &mut page.file {
                    file.config.certs.push(cert);
                }
                close = true;
            }
        }
        if close || modal.should_close() {
            page.add = None;
        }
    }

    fn version_page(&mut self, ui: &mut Ui, graphql: bool) {
        let page = &mut self.c.config_page;
        let Some(file) = &mut page.file else { return };
        let (title, description, about) = if graphql {
            (
                "GraphQL Settings",
                "Configure GraphQL options for this collection.",
                "Choose the HTTP version for GraphQL requests in this collection. Select Inherit to use the app default.",
            )
        } else {
            (
                "HTTP Settings",
                "Configure HTTP options for this collection.",
                "Choose the HTTP version for HTTP requests in this collection. Select Inherit to use the app default.",
            )
        };
        settings_header(ui, title, description);
        ui.horizontal(|ui| {
            ui.label(RichText::new("HTTP Version").font(bold(12.5)));
            beta(ui);
        });
        hint(ui, about);
        ui.add_space(6.);
        let version = if graphql {
            &mut file.config.graphql_version
        } else {
            &mut file.config.http_version
        };
        // Inherit takes Preferences > General's HTTP version.
        let inherit = inherit_label();
        let label = HTTP_VERSIONS
            .iter()
            .find(|(id, _)| *id == version.as_str())
            .map_or(inherit.as_str(), |(_, label)| label)
            .to_owned();
        let picker = dropdown(ui, &label, 240., true);
        Popup::menu(&picker).width(240.).show(|ui| {
            let inherited = version.is_empty() || version == "inherit";
            if editor::checked_item(ui, &inherit, inherited).clicked() {
                version.clear();
            }
            for (id, name) in HTTP_VERSIONS {
                if editor::checked_item(ui, name, version == id).clicked() {
                    *version = id.into();
                }
            }
        });
        if save_button(ui) {
            page.save(&mut self.toasts);
        }
    }

    /// The Overview's Change Collection Version dialog.
    pub(super) fn version_dialog(&mut self, ctx: &egui::Context, root: &Path, name: &str) {
        let page = &mut self.c.config_page;
        let Some(input) = &mut page.version else {
            return;
        };
        let Some(file) = &mut page.file else {
            page.version = None;
            return;
        };
        let current = file.config.version.clone();
        let trimmed = input.trim().to_owned();
        let can_submit = !trimmed.is_empty() && trimmed != current && !file.is_dirty();
        let mut close = false;
        let mut update = false;
        let modal = Modal::new(Id::new(("change-version", root))).show(ctx, |ui| {
            ui.set_width(520.);
            ui.label(RichText::new("Change Collection Version").font(bold(15.)));
            ui.add_space(4.);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Collection:").color(muted()));
                ui.label(RichText::new(name).strong());
            });
            ui.add_space(10.);
            Frame::new()
                .stroke(Stroke::new(1_f32, edge()))
                .corner_radius(8)
                .inner_margin(12.)
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(200.);
                            ui.label(RichText::new("Current Version").color(muted()).size(12.));
                            if current.is_empty() {
                                ui.label(RichText::new("Not Set").italics().color(muted()));
                            } else {
                                ui.label(&current);
                            }
                        });
                        let rect = ui.allocate_space(vec2(30., 34.)).1;
                        Icon::ChevronsRight.paint(ui, rect.center(), 16., muted());
                        ui.vertical(|ui| {
                            ui.label(RichText::new("New Version").color(muted()).size(12.));
                            let edit = ui.add(
                                TextEdit::singleline(input)
                                    .hint_text("e.g. v1.0.0")
                                    .char_limit(50)
                                    .desired_width(200.),
                            );
                            if !edit.has_focus() && input.is_empty() {
                                edit.request_focus();
                            }
                        });
                    });
                    ui.add_space(8.);
                    let old = if current.is_empty() {
                        "(Not Set)"
                    } else {
                        current.as_str()
                    };
                    let new = if trimmed.is_empty() {
                        "…"
                    } else {
                        trimmed.as_str()
                    };
                    ui.label(
                        RichText::new(format!(
                            "Updates {} in {} from {old} → {new}",
                            file.version_key(),
                            file.file_name()
                        ))
                        .color(muted())
                        .size(12.),
                    );
                });
            ui.add_space(12.);
            // Why Update Version is off.
            let reason = if file.is_dirty() {
                Some("Save or discard the unsaved collection settings first.")
            } else if trimmed.is_empty() {
                Some("Enter a version.")
            } else if trimmed == current {
                Some("The new version matches the current one.")
            } else {
                None
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = ui
                    .add_enabled_ui(can_submit, |ui| primary(ui, "Update Version"))
                    .inner;
                if let Some(reason) = reason {
                    button.on_disabled_hover_text(reason);
                } else if button.clicked() {
                    update = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
                if let Some(reason) = reason.filter(|_| file.is_dirty()) {
                    ui.label(RichText::new(reason).color(muted()).size(11.5));
                }
            });
            if can_submit && ui.input(|i| i.key_pressed(Key::Enter)) {
                update = true;
            }
        });
        if update {
            file.config.version = trimmed;
            match file.save() {
                Ok(()) => {
                    self.toasts.success("Collection version updated");
                    close = true;
                }
                Err(error) => {
                    file.discard();
                    self.toasts.error("Failed to update collection version");
                    page.error = Some(format!("{error:#}"));
                }
            }
        }
        if close || modal.should_close() {
            page.version = None;
        }
    }

    pub(super) fn open_version_dialog(&mut self) {
        self.c.config_page.version = Some(String::new());
    }
}

/// A read-only certificate field: its file name, with the full path on hover.
fn cert_field(ui: &mut Ui, label: &str, value: &str, title: &str) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [86., 18.],
            Label::new(RichText::new(label).color(muted()).size(12.)),
        );
        ui.add(Label::new(value).truncate()).on_hover_text(title);
    });
}

/// Bruno's certificate file input: Choose file, or the chosen file's name
/// with a Remove file button. The path is stored relative to the collection.
fn file_input(ui: &mut Ui, root: &Path, label: &str, path: &mut String) {
    let id = Id::new(("cert-file-input", label));
    if let Some(file) = crate::picker::answer::<PathBuf>(ui.ctx(), id) {
        *path = collconfig::relative_path(root, &file);
    }
    if path.is_empty() {
        if ui.button("⬆  Choose file").on_hover_text(label).clicked() {
            let dialog = rfd::FileDialog::new().set_directory(root);
            crate::picker::open(ui.ctx(), id, move || dialog.pick_file());
        }
        return;
    }
    Frame::new()
        .fill(rail())
        .stroke(Stroke::new(1_f32, edge()))
        .corner_radius(5)
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(Label::new(collconfig::base_name(path)).truncate())
                    .on_hover_text(path.as_str());
                if Icon::X.button(ui, "Remove file").clicked() {
                    path.clear();
                }
            });
        });
    outside_warning(ui, root, path);
}

/// collconfig::outside_collection, remembered per path so the page does
/// not resolve paths on disk every frame.
fn outside(ui: &Ui, root: &Path, path: &str) -> bool {
    let id = Id::new(("cert-outside-collection", root, path));
    if let Some(known) = ui.data(|d| d.get_temp::<bool>(id)) {
        return known;
    }
    let known = collconfig::outside_collection(root, path);
    ui.data_mut(|d| d.insert_temp(id, known));
    known
}

/// Bruno stores a file outside the collection as a `../` path too, but
/// Bruno Native's request engine does not read keys outside the collection.
fn outside_warning(ui: &mut Ui, root: &Path, path: &str) {
    if !outside(ui, root, path) {
        return;
    }
    ui.add_space(4.);
    ui.horizontal(|ui| {
        Icon::AlertTriangle.paint(ui, ui.cursor().min + vec2(7., 8.), 13., accent());
        ui.add_space(16.);
        ui.label(
            RichText::new(
                "Outside the collection. Requests use it only from a local network override.",
            )
            .color(accent())
            .size(11.5),
        );
    });
}

/// Bruno Native sends proxy passwords and certificate passphrases only from
/// the selected .env, so a literal value is flagged where it is typed.
fn dotenv_warning(ui: &mut Ui, value: &str) {
    if value.is_empty() || crate::network::is_dotenv_reference(value) {
        return;
    }
    ui.add_space(4.);
    ui.horizontal(|ui| {
        Icon::AlertTriangle.paint(ui, ui.cursor().min + vec2(7., 8.), 13., accent());
        ui.add_space(16.);
        ui.label(
            RichText::new("Requests use this only as {{process.env.NAME}} from the selected .env.")
                .color(accent())
                .size(11.5),
        );
    });
}

/// "Inherit (…)" with the app's HTTP version from Preferences > General.
fn inherit_label() -> String {
    let app = crate::network::general().0;
    let name = HTTP_VERSIONS
        .iter()
        .find(|(id, _)| *id == crate::prefs::http_version_id(&app.http_version))
        .map_or("HTTP/1.1", |(_, name)| name);
    format!("Inherit ({name})")
}
