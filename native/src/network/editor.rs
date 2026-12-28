use super::{settings_path, Certificate, Certificates, Collection, ProxySettings, Settings};
use crate::theme::{primary, red, section, tab};
use anyhow::Result;
use eframe::egui::{self, Button, ComboBox, Id, Modal, ScrollArea, TextEdit, Ui};
use std::path::{Path, PathBuf};

pub struct Editor {
    settings: Settings,
    root: Option<PathBuf>,
    imported: Result<Collection>,
    global: bool,
    error: Option<String>,
}

impl Editor {
    pub fn new(root: Option<&Path>) -> Result<Self> {
        Ok(Self {
            settings: Settings::read(&settings_path()?)?,
            root: root.map(Path::to_owned),
            imported: root
                .map(Collection::read)
                .transpose()
                .map(Option::unwrap_or_default),
            global: root.is_none(),
            error: None,
        })
    }

    /// Some(true) means saved, Some(false) means dismissed.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<bool> {
        let mut done = None;
        let dialog = Modal::new(Id::new("network")).show(ctx, |ui| {
            ui.set_width(570.);
            ui.horizontal(|ui| {
                ui.heading("Network");
                if self.root.is_some() && tab(ui, "Collection", !self.global).clicked() {
                    self.global = false;
                }
                if tab(ui, "App defaults", self.global).clicked() {
                    self.global = true;
                }
            });
            ui.weak(
                "For passwords and passphrases use {{process.env.NAME}} from the selected dotenv.",
            );
            ui.separator();
            ScrollArea::vertical()
                .id_salt(self.global)
                .max_height(ctx.screen_rect().height() * 0.6)
                .show(ui, |ui| {
                    if let Some(root) = self.root.as_ref().filter(|_| !self.global) {
                        let mut local = self.settings.collections.contains_key(root);
                        if ui
                            .checkbox(&mut local, "Override the collection file on this device")
                            .changed()
                        {
                            if local {
                                let copy = self.imported.as_ref().ok().cloned().unwrap_or_default();
                                self.settings.collections.insert(root.clone(), copy);
                            } else {
                                self.settings.collections.remove(root);
                            }
                        }
                        if let Some(collection) = self.settings.collections.get_mut(root) {
                            collection_form(ui, collection);
                        } else {
                            match &mut self.imported {
                                Ok(collection) => {
                                    ui.add_enabled_ui(false, |ui| collection_form(ui, collection));
                                }
                                Err(error) => {
                                    ui.colored_label(red(), error.to_string());
                                }
                            }
                        }
                    } else {
                        proxy_form(ui, &mut self.settings.proxy, true);
                        ui.separator();
                        let ca = &mut self.settings.request.custom_ca_certificate;
                        ui.checkbox(&mut ca.enabled, "Trust an additional CA bundle (PEM)");
                        if ca.enabled {
                            path_field(
                                ui,
                                "CA bundle",
                                ca.file_path.get_or_insert_with(String::new),
                            );
                        }
                        ui.weak("Use absolute file paths for app defaults.");
                        certificates_form(ui, &mut self.settings.request.client_certificates);
                    }
                });
            ui.separator();
            if let Some(error) = &self.error {
                ui.colored_label(red(), error);
            }
            ui.horizontal(|ui| {
                if primary(ui, "Save locally").clicked() {
                    match settings_path().and_then(|path| self.settings.save(&path)) {
                        Ok(()) => done = Some(true),
                        Err(error) => self.error = Some(format!("{error:#}")),
                    }
                }
                if ui.button("Cancel").clicked() {
                    done = Some(false);
                }
                ui.weak("Saving resets cookies and session variables.");
            });
        });
        done.or_else(|| dialog.should_close().then_some(false))
    }
}

fn collection_form(ui: &mut Ui, settings: &mut Collection) {
    proxy_form(ui, &mut settings.proxy, false);
    certificates_form(ui, &mut settings.client_certificates);
}

fn field(ui: &mut Ui, label: &str, text: &mut String, hint: &str) {
    ui.horizontal(|ui| {
        ui.add_sized([110., 24.], egui::Label::new(label));
        ui.add(
            TextEdit::singleline(text)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        );
    });
}

fn path_field(ui: &mut Ui, label: &str, text: &mut String) {
    ui.horizontal(|ui| {
        ui.add_sized([110., 24.], egui::Label::new(label));
        ui.add(TextEdit::singleline(text).desired_width(ui.available_width() - 90.));
        let id = Id::new(("network-path-field", label));
        if ui.button("Browse…").clicked() {
            let dialog = rfd::FileDialog::new();
            crate::picker::open(ui.ctx(), id, move || dialog.pick_file());
        }
        if let Some(file) = crate::picker::answer::<std::path::PathBuf>(ui.ctx(), id) {
            *text = file.to_string_lossy().into_owned();
        }
    });
}

/// Set for one pass when PAC "Refetch" was clicked.
pub const PAC_REFETCH: &str = "pac-refetch";

fn proxy_form(ui: &mut Ui, proxy: &mut ProxySettings, global: bool) {
    proxy_fields(ui, proxy, global, true);
}

/// The proxy form, under its own heading unless the page has one.
fn proxy_fields(ui: &mut Ui, proxy: &mut ProxySettings, global: bool, heading: bool) {
    if heading {
        section(ui, "PROXY");
    }
    let inherit = if global {
        proxy.source == "inherit"
    } else {
        proxy.inherit
    };
    ui.horizontal(|ui| {
        let automatic = if global { "System" } else { "App defaults" };
        if ui
            .selectable_label(!proxy.disabled && inherit, automatic)
            .clicked()
        {
            proxy.disabled = false;
            proxy.inherit = true;
            proxy.source = "inherit".into();
        }
        if ui.selectable_label(proxy.disabled, "Direct").clicked() {
            proxy.disabled = true;
        }
        if ui
            .selectable_label(
                !proxy.disabled && !inherit && proxy.source != "pac",
                "Manual",
            )
            .clicked()
        {
            proxy.disabled = false;
            proxy.inherit = false;
            proxy.source = "manual".into();
        }
        if global
            && ui
                .selectable_label(!proxy.disabled && proxy.source == "pac", "PAC")
                .clicked()
        {
            proxy.disabled = false;
            proxy.inherit = false;
            proxy.source = "pac".into();
        }
    });
    if global && inherit && !proxy.disabled {
        // Bruno's System mode shows the System Proxy panel.
        let id = Id::new("system-proxy-panel");
        let panel = ui.data_mut(|d| {
            d.get_temp_mut_or_default::<std::sync::Arc<std::sync::Mutex<super::system_proxy::Panel>>>(id)
                .clone()
        });
        panel
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .show(ui);
    }
    if proxy.disabled || inherit {
        return;
    }
    if global && proxy.source == "pac" {
        path_field(ui, "PAC URL or file", &mut proxy.pac.source);
        if !proxy.pac.source.is_empty()
            && super::system_proxy::refresh_link(ui, "Refetch").clicked()
        {
            ui.data_mut(|d| d.insert_temp(Id::new(PAC_REFETCH), true));
        }
        ui.weak("FindProxyForURL runs for each request and redirect. Routes are tried in order if a connection fails.");
        return;
    }
    let config = &mut proxy.config;
    if config.protocol.is_empty() {
        config.protocol = "http".into();
    }
    ui.horizontal(|ui| {
        ComboBox::from_id_salt("protocol")
            .selected_text(config.protocol.to_uppercase())
            .show_ui(ui, |ui| {
                for protocol in ["http", "https", "socks4", "socks5", "socks5h"] {
                    ui.selectable_value(
                        &mut config.protocol,
                        protocol.into(),
                        protocol.to_uppercase(),
                    );
                }
            });
        ui.add(
            TextEdit::singleline(&mut config.hostname)
                .hint_text("Proxy host")
                .desired_width(290.),
        );
        ui.add(
            TextEdit::singleline(&mut config.port)
                .hint_text("Port")
                .desired_width(80.),
        );
    });
    field(
        ui,
        "Bypass",
        &mut config.bypass_proxy,
        "localhost, *.example.org, [::1]:8080",
    );
    let auth = &mut config.auth;
    let mut enabled = !auth.disabled;
    if ui.checkbox(&mut enabled, "Proxy authentication").changed() {
        auth.disabled = !enabled;
    }
    if enabled {
        field(ui, "Username", &mut auth.username, "Proxy user");
        field(
            ui,
            "Password",
            &mut auth.password,
            "{{process.env.PROXY_PASSWORD}}",
        );
    }
}

fn certificates_form(ui: &mut Ui, settings: &mut Certificates) {
    ui.separator();
    section(ui, "CLIENT CERTIFICATES");
    certificate_fields(ui, settings);
}

fn certificate_fields(ui: &mut Ui, settings: &mut Certificates) {
    ui.weak("First matching HTTPS rule wins. Collection rules come before app defaults.");
    let mut remove = None;
    let mut up = None;
    for (index, cert) in settings.certs.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    let mut enabled = !cert.disabled;
                    if ui.checkbox(&mut enabled, "Enabled").changed() {
                        cert.disabled = !enabled;
                    }
                    let pfx = matches!(cert.kind.as_str(), "pfx" | "pkcs12");
                    if ui.selectable_label(!pfx, "PEM").clicked() {
                        cert.kind = "cert".into();
                    }
                    if ui.selectable_label(pfx, "PKCS#12").clicked() {
                        cert.kind = "pfx".into();
                    }
                    if ui.add_enabled(index > 0, Button::new("Move up")).clicked() {
                        up = Some(index);
                    }
                    if ui.button("Remove").clicked() {
                        remove = Some(index);
                    }
                });
                field(
                    ui,
                    "Host",
                    &mut cert.domain,
                    "api.example.org:443 or *.example.org",
                );
                if matches!(cert.kind.as_str(), "pfx" | "pkcs12") {
                    path_field(ui, "PFX / P12", &mut cert.pfx_file_path);
                } else {
                    path_field(ui, "Certificate", &mut cert.cert_file_path);
                    path_field(ui, "Private key", &mut cert.key_file_path);
                }
                field(
                    ui,
                    "Passphrase",
                    &mut cert.passphrase,
                    "{{process.env.KEY_PASSWORD}}",
                );
            });
        });
    }
    if let Some(index) = remove {
        settings.certs.remove(index);
    }
    if let Some(index) = up {
        settings.certs.swap(index, index - 1);
    }
    if ui.button("+  Add certificate").clicked() {
        settings.certs.push(Certificate {
            kind: "cert".into(),
            ..Default::default()
        });
    }
}

/// Preferences > Proxy and Client Certificates: the app defaults of the
/// network settings, saved as soon as they are valid, as Bruno saves
/// preferences while they are edited.
pub struct AppDefaults {
    settings: Settings,
    error: Option<String>,
}

/// Which app default a Preferences tab edits.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Proxy,
    Certificates,
}

impl AppDefaults {
    pub fn load() -> Result<Self> {
        Ok(Self {
            settings: Settings::read(&settings_path()?)?,
            error: None,
        })
    }

    /// Draws `part`; true when a change was saved.
    pub fn show(&mut self, ui: &mut Ui, part: Part) -> bool {
        // Only these two parts are edited here.
        let before = (
            self.settings.proxy.clone(),
            self.settings.request.client_certificates.clone(),
        );
        ui.push_id(("app-defaults", part as u8), |ui| match part {
            Part::Proxy => proxy_fields(ui, &mut self.settings.proxy, true, false),
            Part::Certificates => {
                certificate_fields(ui, &mut self.settings.request.client_certificates)
            }
        });
        ui.weak("For passwords and passphrases use {{process.env.NAME}} from the selected dotenv.");
        if let Some(error) = &self.error {
            ui.colored_label(red(), error);
        }
        if self.settings.proxy == before.0 && self.settings.request.client_certificates == before.1
        {
            return false;
        }
        // Keep what was saved by other tabs since this one was opened.
        let saved = settings_path().and_then(|path| {
            let mut current = Settings::read(&path)?;
            match part {
                Part::Proxy => current.proxy = self.settings.proxy.clone(),
                Part::Certificates => {
                    current.request.client_certificates =
                        self.settings.request.client_certificates.clone()
                }
            }
            current.save(&path)
        });
        match saved {
            Ok(()) => {
                self.error = None;
                true
            }
            Err(error) => {
                self.error = Some(format!("{error:#}"));
                false
            }
        }
    }
}
