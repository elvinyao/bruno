use super::*;
use bruno_files::CollectionAuth;

#[derive(Default)]
pub(super) struct Editor {
    root: Option<PathBuf>,
    doc: Option<CollectionAuth>,
    oauth: crate::oauth2::Panel,
    selection: Selection,
    error: Option<String>,
}

impl Editor {
    pub(super) fn reset_session(&mut self) {
        self.oauth = Default::default();
    }

    /// Save All and Remove: write the draft without the page.
    pub(super) fn save_draft(&mut self) -> bool {
        let Some(doc) = &mut self.doc else {
            return true;
        };
        match doc.save() {
            Ok(()) => {
                self.error = None;
                true
            }
            Err(err) => {
                self.error = Some(format!("Save failed — {err}"));
                false
            }
        }
    }

    pub(super) fn dirty(&self) -> bool {
        self.doc.as_ref().is_some_and(CollectionAuth::is_dirty)
    }

    // Refresh clean snapshots on rescan. Preserve unsaved work on the same
    // collection so the writer can detect changes made outside this editor.
    pub(super) fn scanned(&mut self, root: &Path) {
        if self.root.as_deref() != Some(root) || !self.dirty() {
            *self = Self::default();
        }
    }

    fn load(&mut self, root: &Path) {
        match CollectionAuth::open(root) {
            Ok(doc) => {
                self.doc = Some(doc);
                self.error = None;
                self.oauth = Default::default();
            }
            Err(err) => self.error = Some(err.to_string()),
        }
    }

    fn show(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        runtime: &Runtime,
        engine: &Engine,
        selection: &Selection,
    ) -> bool {
        if self.root.as_deref() != Some(root) {
            *self = Self {
                root: Some(root.to_owned()),
                ..Default::default()
            };
            self.load(root);
        }
        if self.selection != *selection {
            self.selection = selection.clone();
            self.oauth = Default::default();
        }
        let dirty = self.dirty();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            let text = |t: &str| RichText::new(t).color(muted()).size(12.);
            ui.label(text("Configures authentication for the entire collection. This applies to all requests using the "));
            ui.label(text("Inherit").strong());
            ui.label(text(" option in the "));
            ui.label(text("Auth").strong());
            ui.label(text(" tab."));
        });
        if let Some(error) = &self.error {
            ui.colored_label(red(), error);
        }
        let Some(doc) = &mut self.doc else {
            return false;
        };
        ui.add_space(10.);
        ScrollArea::both()
            .id_salt("collection-auth")
            .max_height((ui.available_height() - 64.).max(160.))
            .show(ui, |ui| {
                let mut controls = crate::oauth2::Controls {
                    with_params: false,
                    panel: &mut self.oauth,
                    runtime,
                    engine,
                    root: Some(root),
                    path: None,
                    selection,
                };
                let req = doc.request_mut();
                if !matches!(
                    req.auth_type.as_str(),
                    "none"
                        | "basic"
                        | "bearer"
                        | "apikey"
                        | "oauth1"
                        | "oauth2"
                        | "digest"
                        | "ntlm"
                        | "wsse"
                        | "awsv4"
                        | "akamai-edgegrid"
                ) {
                    ui.label(format!(
                        "Unsupported authentication mode: {}",
                        req.auth_type
                    ));
                    return;
                }
                // The panel may fill in omitted fields for display. Only commit the
                // result when the user actually changes the form.
                let mut draft = req.clone();
                if editor::auth_panel(ui, &mut draft, &mut controls, true) {
                    *req = draft;
                    self.oauth = Default::default();
                    self.error = None;
                }
            });
        let mut save = false;
        let mut reload = false;
        ui.add_space(12.);
        ui.horizontal(|ui| {
            save = primary(ui, "Save").clicked() && dirty;
            if dirty {
                ui.add_space(8.);
                reload = ui
                    .link(RichText::new("Discard changes").color(muted()))
                    .clicked();
            }
        });
        if reload {
            self.load(root);
            return false;
        }
        let Some(doc) = &mut self.doc else {
            return false;
        };
        if save || (doc.is_dirty() && ui.input_mut(|i| crate::prefs::keymap::consume(i, "save"))) {
            match doc.save() {
                Ok(()) => {
                    self.error = None;
                    return true;
                }
                Err(err) => self.error = Some(format!("Save failed — {err}")),
            }
        }
        false
    }
}

impl App {
    pub(super) fn collection_auth_ui(&mut self, ui: &mut Ui) {
        let Some(root) = &self.c.root else { return };
        if self
            .c
            .collection_auth
            .show(ui, root, &self.runtime, &self.c.engine, &self.c.selection)
        {
            self.c.settings.scanned(root);
            if let Err(err) = self.reset_session() {
                self.error = Some(err.to_string());
            }
            self.after_save(ui.ctx(), Ok(()));
        }
    }
}
