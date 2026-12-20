//! Bruno's Cookies manager (`components/Cookies`): the session's cookies by
//! domain, with search, add, edit, delete and clear by domain. Cookies are
//! kept for the session only; see the checklist notes.

use crate::theme::*;
use crate::toast::Toasts;
use bruno_http::{Client, CookieInput, StoredCookie};
use eframe::egui::*;
use std::time::{Duration, Instant, SystemTime};

/// One domain's cookies, as an accordion item shows them.
#[derive(Debug, PartialEq)]
pub struct Group<'a> {
    pub domain: &'a str,
    pub cookies: Vec<&'a StoredCookie>,
}

/// The cookies by domain whose domain contains `search`, ignoring case.
pub fn groups<'a>(list: &'a [StoredCookie], search: &str) -> Vec<Group<'a>> {
    let needle = search.to_lowercase();
    let mut out: Vec<Group<'a>> = Vec::new();
    for cookie in list {
        if !needle.is_empty() && !cookie.domain.to_lowercase().contains(&needle) {
            continue;
        }
        match out.iter_mut().find(|g| g.domain == cookie.domain) {
            Some(group) => group.cookies.push(cookie),
            None => out.push(Group {
                domain: &cookie.domain,
                cookies: vec![cookie],
            }),
        }
    }
    out
}

/// "(1 cookie)" or "(n cookies)".
pub fn count_label(n: usize) -> String {
    format!("({n} {})", if n == 1 { "cookie" } else { "cookies" })
}

/// The Expires column: local date and time, or "Session".
pub fn expires_label(expires: Option<SystemTime>) -> String {
    expires.map_or_else(|| "Session".into(), bruno_http::clock::locale_string)
}

/// The Add Cookie / Modify Cookie form.
#[derive(Clone, Debug, PartialEq)]
pub struct Modify {
    /// The cookie being changed; its key, path and domain stay.
    pub editing: Option<StoredCookie>,
    pub domain: String,
    pub path: String,
    pub key: String,
    pub value: String,
    /// A `datetime-local` value in the local zone, or empty.
    pub expires: String,
    pub secure: bool,
    pub http_only: bool,
    pub raw_mode: bool,
    pub raw: String,
    /// Whether a save was tried, so field errors show.
    pub touched: bool,
}

impl Modify {
    pub fn new(domain: Option<&str>, cookie: Option<&StoredCookie>) -> Self {
        let expires = cookie
            .and_then(|c| c.expires)
            .map(|at| bruno_http::clock::datetime_local(&bruno_http::clock::local(at)))
            .unwrap_or_default();
        Self {
            editing: cookie.cloned(),
            domain: cookie
                .map(|c| c.domain.clone())
                .or_else(|| domain.map(str::to_owned))
                .unwrap_or_default(),
            path: cookie.map_or_else(|| "/".into(), |c| c.path.clone()),
            key: cookie.map(|c| c.name.clone()).unwrap_or_default(),
            value: cookie.map(|c| c.value.clone()).unwrap_or_default(),
            expires,
            secure: cookie.is_some_and(|c| c.secure),
            http_only: cookie.is_some_and(|c| c.http_only),
            raw_mode: false,
            raw: String::new(),
            touched: false,
        }
    }

    pub fn title(&self) -> &'static str {
        if self.editing.is_some() {
            "Modify Cookie"
        } else {
            "Add Cookie"
        }
    }

    fn expires_at(&self) -> Result<Option<SystemTime>, ()> {
        if self.expires.trim().is_empty() {
            return Ok(None);
        }
        bruno_http::clock::parse_datetime_local(&self.expires)
            .and_then(|c| bruno_http::clock::from_local(&c))
            .map(Some)
            .ok_or(())
    }

    /// Field errors, by field name, in Bruno's words.
    pub fn errors(&self, now: SystemTime) -> Vec<(&'static str, &'static str)> {
        let mut errors = Vec::new();
        if self.domain.is_empty() {
            errors.push(("domain", "Domain is required"));
        }
        if self.key.is_empty() {
            errors.push(("key", "Key is required"));
        }
        if self.value.is_empty() {
            errors.push(("value", "Value is required"));
        }
        // An unreadable date counts as none, as moment's isValid does.
        if let Ok(Some(at)) = self.expires_at() {
            if at <= now {
                errors.push(("expires", "Expiration date must be in the future"));
            }
        }
        errors
    }

    pub fn input(&self) -> CookieInput {
        CookieInput {
            domain: self.domain.clone(),
            path: self.path.clone(),
            name: self.key.clone(),
            value: self.value.clone(),
            expires: self.expires_at().ok().flatten(),
            secure: self.secure,
            http_only: self.http_only,
            host_only: self.editing.as_ref().is_some_and(|c| c.host_only),
        }
    }

    /// Switch "Edit Raw" on or off. Off reads the string back into the
    /// form; an unreadable string leaves the form as it was.
    pub fn toggle_raw(&mut self) {
        if self.raw_mode {
            self.raw_mode = false;
            let _ = self.read_raw();
        } else {
            self.raw = bruno_http::set_cookie_string(&self.input());
            self.raw_mode = true;
        }
    }

    /// Take the raw string's values; key, path and domain of an existing
    /// cookie stay.
    pub fn read_raw(&mut self) -> Result<(), &'static str> {
        let parsed =
            bruno_http::parse_set_cookie(&self.raw).ok_or("Please enter a valid cookie string")?;
        if self.editing.is_none() {
            self.key = parsed.name;
            if let Some(domain) = parsed.domain {
                self.domain = domain;
            }
            if let Some(path) = parsed.path {
                self.path = path;
            }
        }
        self.value = parsed.value;
        self.expires = parsed
            .expires
            .map(|at| bruno_http::clock::datetime_local(&bruno_http::clock::local(at)))
            .unwrap_or_default();
        self.secure = parsed.secure;
        self.http_only = parsed.http_only;
        Ok(())
    }

    /// Save: Ok with the success toast, Err with the error toast.
    pub fn save(&mut self, client: &Client) -> Result<&'static str, String> {
        if self.raw_mode {
            self.read_raw().map_err(str::to_owned)?;
        }
        self.touched = true;
        let errors = self.errors(SystemTime::now());
        if !errors.is_empty() {
            return Err(errors
                .iter()
                .map(|(_, e)| *e)
                .collect::<Vec<_>>()
                .join("\n"));
        }
        let editing = self.editing.is_some();
        match client.put_cookie(&self.input()) {
            Ok(()) if editing => Ok("Cookie modified successfully"),
            Ok(()) => Ok("Cookie added successfully"),
            Err(_) if editing => Err("An error occurred while modifying cookie".into()),
            Err(_) => Err("An error occurred while adding cookie".into()),
        }
    }
}

#[derive(Default)]
pub struct Manager {
    search: String,
    list: Vec<StoredCookie>,
    read_at: Option<Instant>,
    modify: Option<Modify>,
    delete: Option<(String, String, String)>,
    clear: Option<String>,
}

fn hold_on(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(32., 32.), Sense::hover());
        Icon::AlertTriangle.paint(ui, rect.center(), 28., warning());
        ui.label(RichText::new("Hold on..").size(17.).strong());
    });
    ui.add_space(10.);
    ui.label(text);
    ui.add_space(14.);
}

fn confirm(ui: &mut Ui, action: &str) -> (bool, bool) {
    let mut result = (false, false);
    ui.horizontal(|ui| {
        result.0 = ui.add(Button::new("Close").frame(false)).clicked();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            result.1 = ui
                .add(
                    Button::new(RichText::new(action).color(on_accent()).strong())
                        .fill(red())
                        .stroke(Stroke::NONE)
                        .corner_radius(4),
                )
                .clicked();
        });
    });
    result
}

fn add_button(ui: &mut Ui) -> bool {
    ui.add(
        Button::new(RichText::new("+ Add Cookie").color(on_accent()))
            .fill(accent())
            .stroke(Stroke::NONE)
            .corner_radius(4),
    )
    .clicked()
}

impl Manager {
    fn refresh(&mut self, client: &Client, force: bool) {
        let stale = self
            .read_at
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(1));
        if force || stale {
            self.list = client.cookies();
            self.read_at = Some(Instant::now());
        }
    }

    /// The modal; false once it is closed.
    pub fn show(&mut self, ctx: &Context, client: &Client, toasts: &mut Toasts) -> bool {
        self.refresh(client, false);
        let mut keep = true;
        let dialog_open = self.modify.is_some() || self.delete.is_some() || self.clear.is_some();
        let modal = Modal::new(Id::new("cookies")).show(ctx, |ui| {
            ui.set_width(860.);
            ui.add_enabled_ui(!dialog_open, |ui| self.body(ui, &mut keep));
        });
        if modal.should_close() && !dialog_open {
            keep = false;
        }
        self.dialogs(ctx, client, toasts);
        keep
    }

    fn body(&mut self, ui: &mut Ui, keep: &mut bool) {
        let has_cookies = !self.list.is_empty();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Cookies").size(16.).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if Icon::X.button(ui, "Close").clicked() {
                    *keep = false;
                }
                if has_cookies {
                    if add_button(ui) {
                        self.modify = Some(Modify::new(None, None));
                    }
                    ui.add(
                        TextEdit::singleline(&mut self.search)
                            .hint_text("Search by domain")
                            .desired_width(220.),
                    );
                }
            });
        });
        ui.add_space(10.);
        if !has_cookies {
            ui.vertical_centered(|ui| {
                ui.add_space(20.);
                ui.label(RichText::new("No cookies found").size(16.).strong());
                ui.label(RichText::new("Add cookies to get started").color(muted()));
                ui.add_space(16.);
                if add_button(ui) {
                    self.modify = Some(Modify::new(None, None));
                }
                ui.add_space(20.);
            });
            return;
        }
        let list = std::mem::take(&mut self.list);
        let shown = groups(&list, &self.search);
        if shown.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(20.);
                ui.label(RichText::new("No search results").size(16.).strong());
                ui.label(RichText::new("Try a different search term").color(muted()));
                ui.add_space(20.);
            });
        }
        ScrollArea::vertical()
            .max_height(460.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (i, group) in shown.iter().enumerate() {
                    self.group(ui, group, i == 0);
                }
            });
        self.list = list;
    }

    fn group(&mut self, ui: &mut Ui, group: &Group<'_>, first: bool) {
        let id = ui.make_persistent_id(("cookie-domain", group.domain));
        let state = collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, first);
        let header = state.show_header(ui, |ui| {
            ui.label(group.domain);
            ui.label(
                RichText::new(count_label(group.cookies.len()))
                    .size(11.)
                    .color(muted()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if Icon::Trash.button(ui, "Clear domain cookies").clicked() {
                    self.clear = Some(group.domain.to_owned());
                }
                if Icon::Plus.button(ui, "Add Cookie").clicked() {
                    self.modify = Some(Modify::new(Some(group.domain), None));
                }
            });
        });
        header.body(|ui| {
            Grid::new(("cookie-table", group.domain))
                .num_columns(7)
                .spacing(vec2(16., 6.))
                .striped(true)
                .show(ui, |ui| {
                    for title in [
                        "Name",
                        "Value",
                        "Path",
                        "Expires",
                        "Secure",
                        "HTTP Only",
                        "Actions",
                    ] {
                        ui.label(RichText::new(title).strong());
                    }
                    ui.end_row();
                    for cookie in &group.cookies {
                        cell(ui, &cookie.name, 110.);
                        cell(ui, &cookie.value, 190.);
                        cell(
                            ui,
                            if cookie.path.is_empty() {
                                "/"
                            } else {
                                &cookie.path
                            },
                            90.,
                        );
                        cell(ui, &expires_label(cookie.expires), 160.);
                        ui.label(if cookie.secure { "✓" } else { "" });
                        ui.label(if cookie.http_only { "✓" } else { "" });
                        ui.horizontal(|ui| {
                            if glyph_button(ui, Glyph::Pencil, "Edit").clicked() {
                                self.modify = Some(Modify::new(Some(group.domain), Some(cookie)));
                            }
                            if Icon::Trash.button(ui, "Delete").clicked() {
                                self.delete = Some((
                                    cookie.domain.clone(),
                                    cookie.path.clone(),
                                    cookie.name.clone(),
                                ));
                            }
                        });
                        ui.end_row();
                    }
                });
        });
    }

    fn dialogs(&mut self, ctx: &Context, client: &Client, toasts: &mut Toasts) {
        if let Some(domain) = self.clear.clone() {
            let modal = Modal::new(Id::new("clear-domain-cookies")).show(ctx, |ui| {
                ui.set_width(420.);
                ui.label(RichText::new("Clear Domain Cookies").strong());
                ui.add_space(8.);
                hold_on(
                    ui,
                    &format!("Are you sure you want to clear all cookies for the domain {domain}?"),
                );
                confirm(ui, "Clear All")
            });
            let (close, clear) = modal.inner;
            if clear {
                client.clear_domain_cookies(&domain);
                toasts.success("Domain cookies cleared successfully");
                self.refresh(client, true);
            }
            if close || clear || modal.should_close() {
                self.clear = None;
            }
        }
        if let Some((domain, path, name)) = self.delete.clone() {
            let modal = Modal::new(Id::new("delete-cookie")).show(ctx, |ui| {
                ui.set_width(420.);
                ui.label(RichText::new("Delete Cookie").strong());
                ui.add_space(8.);
                hold_on(
                    ui,
                    &format!("Are you sure you want to delete the cookie {name}?"),
                );
                confirm(ui, "Delete")
            });
            let (close, delete) = modal.inner;
            if delete {
                if client.remove_cookie(&domain, &path, &name) {
                    toasts.success("Cookie deleted successfully");
                } else {
                    toasts.error("Failed to delete cookie");
                }
                self.refresh(client, true);
            }
            if close || delete || modal.should_close() {
                self.delete = None;
            }
        }
        if let Some(form) = &mut self.modify {
            let mut close = false;
            let mut save = false;
            let modal = Modal::new(Id::new("modify-cookie")).show(ctx, |ui| {
                ui.set_width(560.);
                modify_form(ui, form, &mut close, &mut save);
            });
            if save {
                match form.save(client) {
                    Ok(message) => {
                        toasts.success(message);
                        close = true;
                        self.refresh(client, true);
                    }
                    Err(message) => toasts.error(message),
                }
            }
            if close || modal.should_close() {
                self.modify = None;
            }
        }
    }
}

fn cell(ui: &mut Ui, text: &str, width: f32) {
    ui.add_sized([width, 18.], Label::new(text).truncate())
        .on_hover_text(text);
}

fn error(ui: &mut Ui, form: &Modify, field: &str) {
    if !form.touched {
        return;
    }
    if let Some((_, message)) = form
        .errors(SystemTime::now())
        .into_iter()
        .find(|(f, _)| *f == field)
    {
        ui.label(RichText::new(message).color(red()).size(11.));
    }
}

fn labeled(ui: &mut Ui, label: &str, required: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        ui.label(label);
        if required {
            ui.label(RichText::new("*").color(red()));
        }
    });
}

fn modify_form(ui: &mut Ui, form: &mut Modify, close: &mut bool, save: &mut bool) {
    let locked = form.editing.is_some();
    ui.horizontal(|ui| {
        ui.label(RichText::new(form.title()).size(16.).strong());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label("Edit Raw");
            let mut raw = form.raw_mode;
            if ui.checkbox(&mut raw, "").changed() {
                form.toggle_raw();
            }
        });
    });
    ui.add_space(10.);
    if form.raw_mode {
        ui.horizontal(|ui| {
            ui.label("Set-Cookie String");
            info_tip(
                ui,
                "Key, Path, and Domain are immutable properties and cannot be modified for existing cookies",
            );
        });
        ui.add(
            TextEdit::multiline(&mut form.raw)
                .hint_text("key=value; key2=value2")
                .desired_rows(4)
                .desired_width(f32::INFINITY),
        );
    } else {
        Grid::new("cookie-form")
            .num_columns(2)
            .spacing(vec2(16., 4.))
            .show(ui, |ui| {
                labeled(ui, "Domain", true);
                ui.label("Path");
                ui.end_row();
                ui.add_enabled(
                    !locked,
                    TextEdit::singleline(&mut form.domain).desired_width(250.),
                );
                ui.add_enabled(
                    !locked,
                    TextEdit::singleline(&mut form.path).desired_width(250.),
                );
                ui.end_row();
                error(ui, form, "domain");
                ui.label("");
                ui.end_row();
                labeled(ui, "Key", true);
                labeled(ui, "Value", true);
                ui.end_row();
                ui.add_enabled(
                    !locked,
                    TextEdit::singleline(&mut form.key).desired_width(250.),
                );
                ui.add(TextEdit::singleline(&mut form.value).desired_width(250.));
                ui.end_row();
                error(ui, form, "key");
                error(ui, form, "value");
                ui.end_row();
            });
        ui.add_space(8.);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(format!("Expiration ({})", bruno_http::clock::zone_name()));
                ui.add(
                    TextEdit::singleline(&mut form.expires)
                        .hint_text("YYYY-MM-DDTHH:MM")
                        .desired_width(200.),
                );
                error(ui, form, "expires");
            });
            ui.with_layout(Layout::right_to_left(Align::Max), |ui| {
                ui.checkbox(&mut form.http_only, "HTTP Only");
                ui.checkbox(&mut form.secure, "Secure");
            });
        });
    }
    ui.add_space(14.);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            *save = ui
                .add(
                    Button::new(RichText::new("Save").color(on_accent()).strong())
                        .fill(accent())
                        .stroke(Stroke::NONE)
                        .corner_radius(4),
                )
                .clicked();
            *close = ui.button("Cancel").clicked();
        });
    });
}

#[cfg(test)]
mod tests;
