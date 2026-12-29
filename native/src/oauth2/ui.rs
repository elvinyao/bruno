use super::{callback, Account, Placement};
use crate::{engine::Engine, workspace::Selection};
use anyhow::{Context, Result};
use bruno_files::{Field, Request};
use eframe::egui::{self, ComboBox, Grid, TextEdit, Ui};
use std::{
    future::Future,
    path::Path,
    sync::{mpsc, Arc},
};
use tokio::{runtime::Runtime, task::JoinHandle};

pub struct Controls<'a> {
    /// Whether Additional Parameters show: an HTTP request's own OAuth 2.0
    /// (collection, folder, gRPC and WebSocket settings hold none here).
    pub with_params: bool,
    pub panel: &'a mut Panel,
    pub engine: &'a Engine,
    pub runtime: &'a Runtime,
    pub root: Option<&'a Path>,
    pub path: Option<&'a Path>,
    pub selection: &'a Selection,
}

struct Job {
    handle: JoinHandle<()>,
    result: mpsc::Receiver<Result<Arc<Account>>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

#[derive(Default)]
pub struct Panel {
    account: Option<Arc<Account>>,
    job: Option<Job>,
    error: Option<String>,
}

impl Controls<'_> {
    fn start(
        &mut self,
        ui: &Ui,
        task: impl Future<Output = Result<Arc<Account>>> + Send + 'static,
    ) {
        let ctx = ui.ctx().clone();
        let (tx, result) = mpsc::channel();
        let handle = self.runtime.spawn(async move {
            let _ = tx.send(task.await);
            ctx.request_repaint();
        });
        self.panel.error = None;
        self.panel.job = Some(Job { handle, result });
    }

    pub fn show(&mut self, ui: &mut Ui, req: &mut Request) -> bool {
        ui.separator();
        self.panel.poll();
        if self.panel.job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("OAuth 2.0 in progress…");
                if ui.button("Cancel").clicked() {
                    self.panel.job = None;
                }
            });
        } else {
            if ui
                .button("Review OAuth 2.0 settings")
                .on_hover_text("Resolve variables and inherited auth locally")
                .clicked()
            {
                let engine = self.engine.clone();
                let req = req.clone();
                let root = self.root.map(Path::to_owned);
                let path = self.path.map(Path::to_owned);
                let selection = self.selection.clone();
                self.panel.account = None;
                self.start(ui, async move {
                    tokio::task::spawn_blocking(move || {
                        engine
                            .review_oauth(&req, root.as_deref(), path.as_deref(), selection)
                            .map(Arc::new)
                    })
                    .await?
                });
            }
            if let Some(account) = self.panel.account.clone() {
                self.actions(ui, account);
            }
        }
        if let Some(error) = &self.panel.error {
            ui.colored_label(crate::theme::red(), error);
        }
        if req.auth_type == "inherit" {
            return false;
        }
        ui.weak("Tokens stay in memory. Browser sign-in is always manual.");
        ui.separator();
        let mut changed = edit(ui, &mut req.auth);
        if self.with_params {
            changed |= additional_params(ui, req);
        }
        changed
    }

    fn actions(&mut self, ui: &mut Ui, account: Arc<Account>) {
        let settings = &account.settings;
        let browser = settings.authorization.is_some();
        if let Some(url) = &settings.authorization {
            ui.label(format!(
                "Browser sign-in · {}",
                url.origin().ascii_serialization()
            ));
        }
        ui.label(format!(
            "Token provider · {}",
            settings.token.origin().ascii_serialization()
        ));
        if settings.refresh.origin() != settings.token.origin() {
            ui.label(format!(
                "Refresh provider · {}",
                settings.refresh.origin().ascii_serialization()
            ));
        }
        if settings.auto_fetch || settings.auto_refresh {
            ui.weak(match (settings.auto_fetch, settings.auto_refresh) {
                (true, true) => "On send · Fetch missing tokens and refresh expired tokens",
                (true, false) => "On send · Fetch missing or expired tokens",
                _ => "On send · Refresh expired tokens when a refresh token is available",
            });
        }
        let (present, refresh) = match account.lock() {
            Ok(slot) => {
                let state = match slot.as_ref() {
                    Some(t) if t.expired() => "Expired",
                    Some(t) if settings.source == "id_token" && t.id.is_none() => {
                        "ID token missing"
                    }
                    Some(_) => "Token available",
                    None => "No token",
                };
                let placement = match settings.placement {
                    Placement::Header(_) => "Authorization header",
                    Placement::Query(_) => "URL query",
                };
                ui.label(format!("{state} · {placement}"));
                (
                    slot.is_some(),
                    slot.as_ref().is_some_and(|t| t.refresh.is_some()),
                )
            }
            Err(_) => {
                ui.label("Another tab is updating this token");
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(500));
                return;
            }
        };
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if browser {
                    "Sign in via browser"
                } else {
                    "Get token"
                })
                .clicked()
            {
                self.start(ui, async move {
                    account
                        .fetch(|url| {
                            webbrowser::open(url.as_str())
                                .ok()
                                .context("Could not open the system browser")
                        })
                        .await?;
                    Ok(account)
                });
            } else if ui
                .add_enabled(refresh, egui::Button::new("Refresh token"))
                .clicked()
            {
                self.start(ui, async move {
                    account.refresh().await?;
                    Ok(account)
                });
            } else if ui
                .add_enabled(present, egui::Button::new("Clear token"))
                .clicked()
            {
                match account.lock() {
                    Ok(mut slot) => {
                        *slot = None;
                        self.panel.error = None;
                    }
                    Err(e) => self.panel.error = Some(e.to_string()),
                }
            }
        });
    }
}

impl Panel {
    fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        match job.result.try_recv() {
            Ok(Ok(account)) => self.account = Some(account),
            Ok(Err(error)) => self.error = Some(format!("{error:#}")),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => self.error = Some("OAuth task stopped".into()),
        }
        self.job = None;
    }
}

fn field(key: &str, value: &str) -> Field {
    Field {
        data_type: String::new(),
        description: String::new(),
        name: key.into(),
        value: value.into(),
        enabled: true,
    }
}

/// Bruno's OAuth2 pane on a gRPC or WebSocket request: the HTTP pane's
/// Review and token controls and settings, over the protocol request's
/// own fields and variables. Without an engine (no collection open) only
/// the settings show. Returns whether the settings changed.
#[allow(clippy::too_many_arguments)]
pub fn protocol_settings(
    ui: &mut Ui,
    panel: &mut Panel,
    engine: Option<&Engine>,
    runtime: &Runtime,
    root: Option<&Path>,
    path: Option<&Path>,
    selection: &Selection,
    fields: &mut Vec<Field>,
    vars: Vec<Field>,
) -> bool {
    let Some(engine) = engine else {
        ui.weak("Tokens stay in memory. Browser sign-in is always manual.");
        return edit(ui, fields);
    };
    let mut req = Request {
        auth_type: "oauth2".into(),
        auth: std::mem::take(fields),
        vars,
        ..Default::default()
    };
    let changed = Controls {
        with_params: false,
        panel,
        engine,
        runtime,
        root,
        path,
        selection,
    }
    .show(ui, &mut req);
    *fields = req.auth;
    changed
}

/// Bruno's tabs of the Additional Parameters by grant type
/// (`getAvailableTabs`) and the places each tab's rows can go
/// (`sendInOptionsMap`).
pub fn param_tabs(grant: &str) -> &'static [(&'static str, &'static str)] {
    match grant {
        "authorization_code" => &[
            ("authorization", "Authorization"),
            ("token", "Token"),
            ("refresh", "Refresh"),
        ],
        "implicit" => &[("authorization", "Authorization")],
        _ => &[("token", "Token"), ("refresh", "Refresh")],
    }
}

pub fn send_in_options(kind: &str) -> &'static [&'static str] {
    if kind == "authorization" {
        &["headers", "queryparams"]
    } else {
        &["headers", "queryparams", "body"]
    }
}

/// Bruno's `updateAdditionalParameters`: rows with neither a name nor a
/// value are dropped whenever a row changes.
pub fn drop_empty_params(params: &mut Vec<bruno_files::OAuth2Param>) {
    params.retain(|p| !(p.name.trim().is_empty() && p.value.trim().is_empty()));
}

/// Bruno's AdditionalParams: a tab per OAuth request, a Key / Value /
/// Send In table with an enable box and delete per row, and
/// "Add Parameter" (off while the tab has an empty row).
fn additional_params(ui: &mut Ui, req: &mut Request) -> bool {
    let grant = value(&req.auth, "grant_type", "client_credentials").to_owned();
    let tabs = param_tabs(&grant);
    let id = ui.id().with("oauth2-additional-params-tab");
    let first = if matches!(grant.as_str(), "authorization_code" | "implicit") {
        "authorization"
    } else {
        "token"
    };
    let mut active: &str = ui
        .data(|d| d.get_temp::<&'static str>(id))
        .filter(|tab| tabs.iter().any(|(k, _)| k == tab))
        .unwrap_or(first);
    let mut changed = false;
    ui.add_space(8.);
    ui.label(egui::RichText::new("Additional Parameters").strong());
    ui.horizontal(|ui| {
        for (key, label) in tabs {
            if ui.selectable_label(active == *key, *label).clicked() {
                active = key;
                ui.data_mut(|d| d.insert_temp(id, *key));
            }
        }
    });
    let rows: Vec<usize> = (0..req.oauth2_params.len())
        .filter(|&i| req.oauth2_params[i].kind == active)
        .collect();
    let mut delete = None;
    let mut edited = false;
    Grid::new(("oauth2-additional-params", active))
        .num_columns(4)
        .spacing([8., 4.])
        .show(ui, |ui| {
            ui.strong("Key");
            ui.strong("Value");
            ui.strong("Send In");
            ui.label("");
            ui.end_row();
            for &i in &rows {
                let param = &mut req.oauth2_params[i];
                edited |= ui
                    .add(TextEdit::singleline(&mut param.name).desired_width(140.))
                    .changed();
                edited |= ui
                    .add(TextEdit::singleline(&mut param.value).desired_width(160.))
                    .changed();
                ComboBox::from_id_salt(("oauth2-param-send-in", i))
                    .selected_text(param.send_in.clone())
                    .show_ui(ui, |ui| {
                        for option in send_in_options(active) {
                            edited |= ui
                                .selectable_value(&mut param.send_in, (*option).to_owned(), *option)
                                .changed();
                        }
                    });
                ui.horizontal(|ui| {
                    edited |= ui.checkbox(&mut param.enabled, "").changed();
                    if ui.small_button("🗑").on_hover_text("Delete").clicked() {
                        delete = Some(i);
                    }
                });
                ui.end_row();
            }
        });
    if let Some(i) = delete {
        req.oauth2_params.remove(i);
        drop_empty_params(&mut req.oauth2_params);
        changed = true;
    } else if edited {
        drop_empty_params(&mut req.oauth2_params);
        changed = true;
    }
    let has_empty = req
        .oauth2_params
        .iter()
        .any(|p| p.kind == active && p.name.trim().is_empty() && p.value.trim().is_empty());
    if ui
        .add_enabled(!has_empty, egui::Button::new("+ Add Parameter"))
        .clicked()
    {
        req.oauth2_params.push(bruno_files::OAuth2Param {
            kind: active.to_owned(),
            send_in: "headers".into(),
            name: String::new(),
            value: String::new(),
            enabled: true,
        });
        changed = true;
    }
    changed
}

pub fn defaults() -> Vec<Field> {
    vec![
        field("grant_type", "client_credentials"),
        field("credentials_placement", "body"),
        field("credentials_id", "credentials"),
        field("token_source", "access_token"),
        field("token_placement", "header"),
        field("token_header_prefix", "Bearer"),
        field("auto_fetch_token", "true"),
        field("auto_refresh_token", "false"),
    ]
}

fn value<'a>(fields: &'a [Field], key: &str, default: &'a str) -> &'a str {
    fields
        .iter()
        .find(|f| f.name == key)
        .map_or(default, |f| &f.value)
}

fn input(
    ui: &mut Ui,
    fields: &mut Vec<Field>,
    key: &str,
    label: &str,
    default: &str,
    options: &[&str],
) -> bool {
    let mut text = value(fields, key, default).to_owned();
    ui.label(label);
    let changed = if options.is_empty() {
        if matches!(key, "client_secret" | "password") {
            crate::theme::secret_edit(ui, key, &mut text, "Value or {{variable}}", 340.).changed()
        } else {
            ui.add(
                TextEdit::singleline(&mut text)
                    .desired_width(340.)
                    .hint_text("Value or {{variable}}"),
            )
            .changed()
        }
    } else {
        let mut changed = false;
        ComboBox::from_id_salt(key)
            .width(215.)
            .selected_text(&text)
            .show_ui(ui, |ui| {
                for &option in options {
                    changed |= ui
                        .selectable_value(&mut text, option.into(), option)
                        .changed();
                }
            });
        changed
    };
    if changed {
        if let Some(item) = fields.iter_mut().find(|f| f.name == key) {
            item.value = text;
        } else {
            fields.push(field(key, &text));
        }
    }
    ui.end_row();
    changed
}

fn edit(ui: &mut Ui, fields: &mut Vec<Field>) -> bool {
    Grid::new("oauth-settings")
        .show(ui, |ui| {
            let mut changed = input(
                ui,
                fields,
                "grant_type",
                "Grant",
                "",
                &[
                    "client_credentials",
                    "authorization_code",
                    "implicit",
                    "password",
                ],
            );
            if changed {
                fields.retain(|f| {
                    !matches!(
                        f.name.as_str(),
                        "authorization_url"
                            | "callback_url"
                            | "state"
                            | "pkce"
                            | "username"
                            | "password"
                    )
                });
                match value(fields, "grant_type", "") {
                    "authorization_code" => {
                        fields.push(field("pkce", "true"));
                        fields.push(field("callback_url", callback::DEFAULT_CALLBACK));
                    }
                    "implicit" => fields.push(field("callback_url", callback::DEFAULT_CALLBACK)),
                    _ => {}
                }
            }
            let grant = value(fields, "grant_type", "").to_owned();
            let browser = matches!(grant.as_str(), "authorization_code" | "implicit");
            if browser {
                changed |= input(
                    ui,
                    fields,
                    "authorization_url",
                    "Authorization URL",
                    "",
                    &[],
                );
                changed |= input(
                    ui,
                    fields,
                    "callback_url",
                    "Callback URL",
                    callback::DEFAULT_CALLBACK,
                    &[],
                );
                if grant == "authorization_code" {
                    changed |= input(
                        ui,
                        fields,
                        "pkce",
                        "PKCE (S256)",
                        "true",
                        &["true", "false"],
                    );
                }
                changed |= input(ui, fields, "state", "State (optional)", "", &[]);
            }
            if value(fields, "grant_type", "") == "password" {
                changed |= input(ui, fields, "username", "Username", "", &[]);
                changed |= input(ui, fields, "password", "Password", "", &[]);
            }
            if !browser {
                changed |= input(
                    ui,
                    fields,
                    "auto_fetch_token",
                    "Auto-fetch on send",
                    "true",
                    &["true", "false"],
                );
            }
            changed |= input(
                ui,
                fields,
                "auto_refresh_token",
                "Auto-refresh on expiry",
                "false",
                &["true", "false"],
            );
            for (key, label) in [
                ("access_token_url", "Token URL"),
                ("refresh_token_url", "Refresh URL"),
                ("client_id", "Client ID"),
                ("client_secret", "Client secret"),
                ("scope", "Scope"),
                ("credentials_id", "Credentials ID"),
            ] {
                // Bruno's implicit grant has no token endpoint or secret.
                if grant == "implicit"
                    && matches!(
                        key,
                        "access_token_url" | "refresh_token_url" | "client_secret"
                    )
                {
                    continue;
                }
                changed |= input(ui, fields, key, label, "", &[]);
            }
            if grant != "implicit" {
                changed |= input(
                    ui,
                    fields,
                    "credentials_placement",
                    "Send credentials in",
                    "body",
                    &["body", "basic_auth_header"],
                );
            }
            changed |= input(
                ui,
                fields,
                "token_source",
                "Use token",
                "access_token",
                &["access_token", "id_token"],
            );
            if input(
                ui,
                fields,
                "token_placement",
                "Place token in",
                "header",
                &["header", "url"],
            ) {
                fields.retain(|f| {
                    !matches!(f.name.as_str(), "token_header_prefix" | "token_query_key")
                });
                fields.push(if value(fields, "token_placement", "") == "url" {
                    field("token_query_key", "access_token")
                } else {
                    field("token_header_prefix", "Bearer")
                });
                changed = true;
            }
            if value(fields, "token_placement", "") == "url" {
                changed |= input(
                    ui,
                    fields,
                    "token_query_key",
                    "Query key",
                    "access_token",
                    &[],
                );
            } else if input(
                ui,
                fields,
                "token_header_prefix",
                "Header prefix",
                "Bearer",
                &[],
            ) {
                if value(fields, "token_placement", "").is_empty() {
                    fields.retain(|f| f.name != "token_placement");
                    fields.push(field("token_placement", "header"));
                }
                changed = true;
            }
            changed
        })
        .inner
}

#[cfg(test)]
mod params_tests {
    use super::*;

    fn draw(req: &mut Request, events: Vec<egui::Event>) -> (bool, Vec<(String, egui::Rect)>) {
        let ctx = egui::Context::default();
        let mut changed = false;
        let mut buttons = vec![];
        for events in [vec![], events] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900., 600.),
                )),
                events,
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    changed |= additional_params(ui, req);
                });
            });
            buttons = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::epaint::Shape::Text(t) => {
                        Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
                    }
                    _ => None,
                })
                .collect();
        }
        (changed, buttons)
    }

    fn click(at: egui::Pos2) -> Vec<egui::Event> {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        vec![egui::Event::PointerMoved(at), button(true), button(false)]
    }

    /// Bruno's tabs follow the grant type; client credentials start on
    /// Token, and "Add Parameter" adds one empty row to the tab, then is off
    /// until that row has a name or value.
    #[test]
    fn tabs_and_add_parameter_as_bruno() {
        assert_eq!(
            param_tabs("authorization_code")
                .iter()
                .map(|t| t.1)
                .collect::<Vec<_>>(),
            ["Authorization", "Token", "Refresh"]
        );
        assert_eq!(param_tabs("implicit").len(), 1);
        assert_eq!(send_in_options("authorization"), ["headers", "queryparams"]);
        let mut req = Request {
            auth_type: "oauth2".into(),
            auth: defaults(),
            ..Default::default()
        };
        let (_, texts) = draw(&mut req, vec![]);
        let names: Vec<_> = texts.iter().map(|t| t.0.as_str()).collect();
        assert!(
            names.contains(&"Token") && names.contains(&"Refresh"),
            "{names:?}"
        );
        assert!(!names.contains(&"Authorization"), "{names:?}");
        let add = texts.iter().find(|t| t.0 == "+ Add Parameter").unwrap().1;
        let (changed, _) = draw(&mut req, click(add.center()));
        assert!(changed);
        assert_eq!(req.oauth2_params.len(), 1);
        assert_eq!(req.oauth2_params[0].kind, "token");
        assert_eq!(req.oauth2_params[0].send_in, "headers");
        // A second click adds nothing while the empty row is there.
        let (_, texts) = draw(&mut req, vec![]);
        let add = texts.iter().find(|t| t.0 == "+ Add Parameter").unwrap().1;
        draw(&mut req, click(add.center()));
        assert_eq!(req.oauth2_params.len(), 1);
        // Editing drops rows with neither name nor value.
        let mut params = req.oauth2_params.clone();
        params.push(bruno_files::OAuth2Param {
            kind: "token".into(),
            name: "a".into(),
            ..Default::default()
        });
        drop_empty_params(&mut params);
        assert_eq!(params.len(), 1);
        assert_eq!(params[0].name, "a");
    }
}
