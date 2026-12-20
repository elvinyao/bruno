//! Generate Code, the Cookies manager and the Devtools in the app.

use super::App;
use crate::codegen;
use bruno_files::{Field, Request, Scope};
use eframe::egui::{self, *};
use std::path::{Path, PathBuf};

/// The auth mode and fields a request ends up with in Generate Code
/// (Bruno's `resolveInheritedAuth`: folders set to `none` are passed over,
/// and with nothing to inherit the mode is `none`).
pub(crate) fn effective_auth<'a>(req: &'a Request, scopes: &'a [Scope]) -> (&'a str, &'a [Field]) {
    match crate::engine::inherited_auth(req, scopes, true) {
        ("inherit", _) => ("none", &[]),
        found => found,
    }
}

/// What Generate Code reads from `req` and the files around it.
pub(crate) fn source(req: &Request, scopes: &[Scope]) -> codegen::Source {
    let (auth_type, auth) = effective_auth(req, scopes);
    codegen::Source {
        method: req.method.clone(),
        url: req.url.clone(),
        params: req.params.clone(),
        path_params: req.path_params.clone(),
        headers: scopes
            .iter()
            .flat_map(|s| s.headers.iter())
            .chain(&req.headers)
            .cloned()
            .collect(),
        body_type: req.body_type.clone(),
        body: req.body.clone(),
        graphql_query: req.graphql.query.clone(),
        graphql_variables: req.graphql.variables.clone(),
        form: req.form.clone(),
        multipart: req.multipart.clone(),
        binary: req.binary.clone(),
        auth_type: auth_type.to_owned(),
        auth: auth.to_vec(),
        encode_url: req.settings.encode_url,
    }
}

/// Bruno's bottom-bar toggle icon: a window with its bottom strip filled
/// while the devtools are open.
fn devtools_button(ui: &mut Ui, open: bool) -> Response {
    use crate::theme::*;
    let tip = if open {
        "Hide devtools"
    } else {
        "Show devtools"
    };
    let (rect, response) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 4, edge());
    }
    let color = if response.hovered() { ink() } else { muted() };
    let frame = Rect::from_center_size(rect.center(), vec2(14., 12.));
    ui.painter()
        .rect_stroke(frame, 2, Stroke::new(1.4_f32, color), StrokeKind::Inside);
    let strip = Rect::from_min_max(
        pos2(frame.left(), frame.bottom() - 4.),
        frame.right_bottom(),
    );
    if open {
        ui.painter().rect_filled(strip, 1, color);
    } else {
        ui.painter()
            .hline(frame.x_range(), strip.top(), Stroke::new(1.2_f32, color));
    }
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, tip));
    response.on_hover_text(tip)
}

impl App {
    /// Open Generate Code for `req` (at `path`, if saved).
    pub(super) fn open_generate_code(
        &mut self,
        ctx: &egui::Context,
        req: &Request,
        path: Option<&Path>,
    ) {
        if req.url.is_empty() {
            self.toasts.error("URL is required");
            return;
        }
        let scopes: Vec<Scope> = match (&self.root, path) {
            (Some(root), Some(path)) => {
                bruno_files::read_inheritance(root, path).unwrap_or_default()
            }
            (Some(root), None) => bruno_files::read_collection(root).into_iter().collect(),
            _ => Vec::new(),
        };
        let mut known = match &self.root {
            Some(root) => self.selection.editor_surroundings(root, &scopes).1,
            None => crate::codeedit::known(ctx)
                .map(|k| (*k).clone())
                .unwrap_or_default(),
        };
        known.add_fields(crate::codeedit::Scope::Request, &req.vars);
        let runtime = self.engine.runtime_vars();
        known.add(
            crate::codeedit::Scope::Runtime,
            runtime
                .iter()
                .filter(|(name, _)| !name.starts_with("process.env."))
                .map(|(name, value)| (name.as_str(), value.as_str())),
        );
        let vars = known.values().clone();
        self.generate = Some(codegen::Dialog::new(
            "Generate Code",
            source(req, &scopes),
            vars,
        ));
    }

    /// The URL bar's Generate Code button on the active tab.
    pub(super) fn generate_code_active(&mut self, ctx: &egui::Context) {
        let tab = &self.tabs[self.active];
        let request = tab.request.clone();
        let path = tab.path().map(Path::to_path_buf);
        self.open_generate_code(ctx, &request, path.as_deref());
    }

    /// The sidebar's Generate Code on a request file: its open tab's draft,
    /// or the file.
    pub(super) fn generate_code_for(&mut self, ctx: &egui::Context, path: &Path) {
        let open = self
            .tabs
            .iter()
            .find(|t| t.path() == Some(path))
            .map(|t| t.request.clone());
        let request = match open {
            Some(request) => request,
            None => match bruno_files::Document::open(path) {
                Ok(doc) => doc.request,
                Err(error) => {
                    self.toasts.error(format!("{error:#}"));
                    return;
                }
            },
        };
        let path: PathBuf = path.to_owned();
        self.open_generate_code(ctx, &request, Some(&path));
    }

    /// Whether a tool's modal is open (it takes the keyboard).
    pub(super) fn tool_open(&self) -> bool {
        self.generate.is_some() || self.cookies.is_some()
    }

    pub(super) fn tool_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(dialog) = &mut self.generate {
            match dialog.show(ctx, &mut self.codegen_prefs) {
                codegen::dialog::Outcome::Open => {}
                codegen::dialog::Outcome::Closed => self.generate = None,
                codegen::dialog::Outcome::Copied => self.toasts.success("Copied to clipboard!"),
            }
        }
        if let Some((manager, client)) = &mut self.cookies {
            if !manager.show(ctx, client, &mut self.toasts) {
                self.cookies = None;
            }
        }
    }

    /// Open the Cookies manager on the session's jar. A client rebuilt for
    /// new network settings keeps that jar, so the one taken here stays
    /// current while the manager is open.
    pub(super) fn open_cookies(&mut self) {
        self.cookies = Some((Default::default(), self.engine.cookie_client()));
    }

    /// The title bar's devtools toggle.
    pub(super) fn devtools_toggle(&mut self, ui: &mut Ui) {
        if devtools_button(ui, self.devtools.open).clicked() {
            self.devtools.toggle();
        }
    }

    /// The status bar's Cookies and Dev Tools buttons (right to left).
    pub(super) fn status_tools(&mut self, ui: &mut Ui) {
        use crate::theme::*;
        let errors = crate::devtools::Panel::error_count();
        if errors > 0 {
            ui.label(
                RichText::new(errors.to_string())
                    .size(11.)
                    .color(on_accent())
                    .background_color(red()),
            );
        }
        let label = if errors > 0 {
            format!("Open Dev Tools ({errors} errors)")
        } else {
            "Open Dev Tools".into()
        };
        if flat(ui, "Dev Tools").on_hover_text(label).clicked() {
            self.devtools.open = true;
        }
        if flat(ui, "Cookies").on_hover_text("Open Cookies").clicked() {
            self.open_cookies();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(mode: &str) -> Scope {
        Scope {
            auth_type: mode.into(),
            auth: vec![Field {
                name: "token".into(),
                value: mode.into(),
                enabled: true,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn generate_code_passes_over_folders_set_to_none() {
        let req = Request {
            auth_type: "inherit".into(),
            ..Default::default()
        };
        // Collection bearer, folder none, inner folder inherit.
        let scopes = [scope("bearer"), scope("none"), scope("inherit")];
        let (mode, fields) = effective_auth(&req, &scopes);
        assert_eq!(mode, "bearer");
        assert_eq!(fields[0].value, "bearer");
        // Sending still stops at the folder set to none.
        assert_eq!(
            crate::engine::inherited_auth(&req, &scopes, false).0,
            "none"
        );
        // A deeper folder with its own auth wins.
        let scopes = [scope("bearer"), scope("basic"), scope("none")];
        assert_eq!(effective_auth(&req, &scopes).0, "basic");
        // Nothing to inherit gives none.
        assert_eq!(
            effective_auth(&req, &[scope("none"), scope("")]),
            ("none", &[][..])
        );
        assert_eq!(effective_auth(&req, &[]).0, "none");
        // A request's own auth is kept.
        let own = Request {
            auth_type: "basic".into(),
            ..Default::default()
        };
        assert_eq!(effective_auth(&own, &scopes).0, "basic");
    }

    #[test]
    fn the_cookies_manager_keeps_its_client_and_follows_a_new_session() -> anyhow::Result<()> {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut app = App::new(&ctx)?;
        app.open_cookies();
        let taken = app.cookies.as_ref().unwrap().1.clone();
        assert!(taken.shares_cookies_with(&app.engine.cookie_client()));
        app.reset_session()?;
        let (_, client) = app.cookies.as_ref().unwrap();
        assert!(!client.shares_cookies_with(&taken));
        assert!(client.shares_cookies_with(&app.engine.cookie_client()));
        Ok(())
    }
}
