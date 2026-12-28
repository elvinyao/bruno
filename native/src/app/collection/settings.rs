use super::{Section, *};
use bruno_files::{CollectionSettings, Scope};

#[derive(Default)]
pub(in crate::app) struct Editor {
    root: PathBuf,
    doc: Option<CollectionSettings>,
    error: Option<String>,
    post: bool,
    editing_docs: bool,
    /// The saved documentation while it is edited, for Cancel.
    docs_before: String,
    /// The headers as Bulk Edit text, while in bulk mode.
    bulk: Option<crate::editor::bulk::Bulk>,
    /// Plain Vars rows a sensitive field sends (B20).
    pub(in crate::app) warned: Vec<String>,
}

impl Editor {
    pub(in crate::app) fn dirty(&self) -> bool {
        self.doc.as_ref().is_some_and(CollectionSettings::is_dirty)
    }

    pub(in crate::app) fn scope(&self) -> Option<&Scope> {
        self.doc.as_ref().map(CollectionSettings::scope)
    }

    pub(super) fn editing_docs(&self) -> bool {
        self.editing_docs
    }

    pub(in crate::app) fn scanned(&mut self, root: &Path) {
        if self.root != root {
            *self = Self::default();
        } else if !self.dirty() {
            self.doc = None;
            self.error = None;
            self.bulk = None;
        }
    }

    fn load(&mut self, root: &Path) {
        if self.root != root {
            *self = Self::default();
        }
        if self.doc.is_none() && self.error.is_none() {
            self.root = root.to_owned();
            match CollectionSettings::open(root) {
                Ok(doc) => {
                    self.post =
                        doc.scope().pre_script.is_empty() && !doc.scope().post_script.is_empty();
                    self.doc = Some(doc);
                }
                Err(err) => self.error = Some(err.to_string()),
            }
        }
    }

    /// Start editing the documentation, as the Edit action or a double
    /// click on the preview does.
    pub(super) fn edit_docs(&mut self, root: &Path) {
        self.load(root);
        if let Some(doc) = &self.doc {
            self.docs_before.clone_from(&doc.scope().docs);
            self.editing_docs = true;
        }
    }

    /// Load the collection's settings and change its docs, as typing would.
    #[cfg(test)]
    pub(in crate::app) fn draft_docs(&mut self, root: &Path, docs: &str) {
        self.load(root);
        if let Some(doc) = &mut self.doc {
            doc.scope_mut().docs = docs.into();
        }
    }

    /// Change the variables of the draft for a save off the UI thread
    /// (B20): the edited draft's copy to save, or None when the page has
    /// not read this collection. The draft keeps the edit; [Self::rebase]
    /// takes the saved file state once written.
    pub(in crate::app) fn edit_for_save(
        &mut self,
        root: &Path,
        edit: impl FnOnce(&mut Vec<bruno_files::Field>) -> bool,
    ) -> Option<(bruno_files::CollectionSettings, bool)> {
        if self.root != root {
            return None;
        }
        let doc = self.doc.as_mut()?;
        let existed = edit(&mut doc.scope_mut().vars);
        Some((doc.clone(), existed))
    }

    /// A copy of the draft was saved: take its file state.
    pub(in crate::app) fn rebase(&mut self, saved: &bruno_files::CollectionSettings) {
        if let Some(doc) = &mut self.doc {
            if doc.rebase(saved) {
                self.error = None;
            }
        }
    }

    /// Save All and Remove: write the draft without the page.
    pub(in crate::app) fn save_draft(&mut self) -> bool {
        self.save()
    }

    fn save(&mut self) -> bool {
        let Some(doc) = &mut self.doc else {
            return false;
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

    fn errors(&mut self, ui: &mut Ui) -> bool {
        if let Some(err) = &self.error {
            ui.colored_label(red(), err);
            if ui.link("Reload").clicked() {
                let root = std::mem::take(&mut self.root);
                *self = Self::default();
                self.load(&root);
            }
        }
        self.doc.is_some()
    }

    /// The documentation editor of the Overview: Markdown with Cancel and
    /// Save. Returns true after a save.
    pub(super) fn docs(&mut self, ui: &mut Ui, root: &Path) -> bool {
        self.load(root);
        let mut save = false;
        let mut cancel = false;
        ui.horizontal(|ui| {
            heading_inline(ui, Icon::Terminal, "Documentation");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                save = primary(ui, "Save").clicked();
                cancel = ui
                    .add(Button::new("Cancel").min_size(vec2(0., 34.)))
                    .clicked();
            });
        });
        ui.add_space(10.);
        if !self.errors(ui) {
            return false;
        }
        let Some(doc) = &mut self.doc else {
            return false;
        };
        ui.push_id(("collection-docs", root), |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                editor::code(
                    ui,
                    &mut doc.scope_mut().docs,
                    "Markdown",
                    crate::codeedit::Mode::Plain,
                );
            });
        });
        if cancel {
            doc.scope_mut().docs = std::mem::take(&mut self.docs_before);
            self.editing_docs = false;
            return false;
        }
        if (save || ui.input_mut(|i| crate::prefs::keymap::consume(i, "save")))
            && (!doc.is_dirty() || self.save())
        {
            self.editing_docs = false;
            return true;
        }
        false
    }

    /// Headers, Vars, Script and Tests, each with Bruno's description and a
    /// Save button. Returns true after a save.
    pub(super) fn panel(&mut self, ui: &mut Ui, root: &Path, section: Section) -> bool {
        self.load(root);
        let description = match section {
            Section::Headers => {
                Some("Add request headers that will be sent with every request in this collection.")
            }
            Section::Script => Some(
                "Write pre and post-request scripts that will run before and after any request in this collection is sent.",
            ),
            Section::Tests => {
                Some("These tests will run any time a request in this collection is sent.")
            }
            _ => None,
        };
        if let Some(text) = description {
            ui.label(RichText::new(text).color(muted()).size(12.));
            ui.add_space(12.);
        }
        if !self.errors(ui) {
            return false;
        }
        let Some(doc) = &mut self.doc else {
            return false;
        };
        let scope = doc.scope_mut();
        if section == Section::Script {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.;
                for (post, title, text) in [
                    (false, "Pre Request", &scope.pre_script),
                    (true, "Post Response", &scope.post_script),
                ] {
                    let mark = if text.trim().is_empty() {
                        Mark::None
                    } else {
                        Mark::Dot
                    };
                    if tab_marked(ui, title, self.post == post, mark).clicked() {
                        self.post = post;
                    }
                }
            });
            ui.add_space(8.);
        }
        let id = ("collection-editor", root, section, self.post);
        let footer = 64.;
        ui.push_id(id, |ui| {
            ScrollArea::vertical()
                .max_height((ui.available_height() - footer).max(160.))
                .show(ui, |ui| match section {
                    Section::Headers => {
                        editor::headers_inline(ui, &mut scope.headers, &mut self.bulk);
                    }
                    Section::Vars => {
                        editor::variables_warned(
                            ui,
                            &mut scope.vars,
                            &mut scope.post_vars,
                            &self.warned,
                            "collection",
                        );
                    }
                    Section::Script if self.post => {
                        crate::codeedit::script(
                            ui,
                            &mut scope.post_script,
                            "",
                            crate::codeedit::Script::PostResponse,
                        );
                    }
                    Section::Script => {
                        crate::codeedit::script(
                            ui,
                            &mut scope.pre_script,
                            "",
                            crate::codeedit::Script::PreRequest,
                        );
                    }
                    Section::Tests => {
                        crate::codeedit::script(
                            ui,
                            &mut scope.tests,
                            "",
                            crate::codeedit::Script::Tests,
                        );
                    }
                    _ => {}
                });
        });
        let dirty = doc.is_dirty();
        let mut save = false;
        let mut discard = false;
        ui.add_space(12.);
        ui.horizontal(|ui| {
            save = primary(ui, "Save").clicked();
            if dirty {
                ui.add_space(8.);
                discard = ui
                    .link(RichText::new("Discard changes").color(muted()))
                    .clicked();
            }
        });
        if discard {
            let root = std::mem::take(&mut self.root);
            *self = Self::default();
            self.load(&root);
            return false;
        }
        if dirty && (save || ui.input_mut(|i| crate::prefs::keymap::consume(i, "save"))) {
            return self.save();
        }
        false
    }
}
