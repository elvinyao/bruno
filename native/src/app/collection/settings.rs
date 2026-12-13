use super::{Section, *};
use bruno_files::{CollectionSettings, Scope};

#[derive(Default)]
pub(in crate::app) struct Editor {
    root: PathBuf,
    doc: Option<CollectionSettings>,
    error: Option<String>,
    post: bool,
    pub(super) editing_docs: bool,
}

impl Editor {
    pub(in crate::app) fn dirty(&self) -> bool {
        self.doc.as_ref().is_some_and(CollectionSettings::is_dirty)
    }

    pub(super) fn scope(&self) -> Option<&Scope> {
        self.doc.as_ref().map(CollectionSettings::scope)
    }

    pub(in crate::app) fn scanned(&mut self, root: &Path) {
        if self.root != root {
            *self = Self::default();
        } else if !self.dirty() {
            self.doc = None;
            self.error = None;
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, root: &Path, section: Section) -> bool {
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
        let dirty = self.dirty();
        let mut save = false;
        let mut reload = false;
        ui.horizontal(|ui| {
            if section == Section::Script {
                ui.selectable_value(&mut self.post, false, "Pre Request");
                ui.selectable_value(&mut self.post, true, "Post Response");
            }
            if section == Section::Overview {
                ui.strong("Documentation");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                save = ui
                    .add_enabled_ui(dirty, |ui| primary(ui, "Save"))
                    .inner
                    .clicked();
                reload = ui
                    .button(if dirty {
                        "Discard collection changes"
                    } else {
                        "Reload"
                    })
                    .clicked();
                if dirty {
                    ui.colored_label(ACCENT, "Unsaved");
                }
                if section == Section::Overview && !dirty && ui.link("Preview").clicked() {
                    self.editing_docs = false;
                }
            });
        });
        if reload {
            *self = Self::default();
            return false;
        }
        if let Some(err) = &self.error {
            ui.colored_label(RED, err);
        }
        let Some(doc) = &mut self.doc else {
            return false;
        };
        ui.add_space(12.);
        let scope = doc.scope_mut();
        let id = ("collection-editor", root, section, self.post);
        ui.push_id(id, |ui| {
            ScrollArea::vertical().show(ui, |ui| match section {
                Section::Headers => editor::headers(ui, &mut scope.headers),
                Section::Vars => editor::variables(ui, &mut scope.vars, &mut scope.post_vars, true),
                Section::Script if self.post => {
                    editor::code(ui, &mut scope.post_script, "Post Response")
                }
                Section::Script => editor::code(ui, &mut scope.pre_script, "Pre Request"),
                Section::Tests => editor::code(ui, &mut scope.tests, "Tests"),
                Section::Overview => editor::code(ui, &mut scope.docs, "Markdown"),
                _ => unreachable!(),
            });
        });
        if doc.is_dirty() && (save || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S))) {
            match doc.save() {
                Ok(()) => {
                    self.error = None;
                    self.editing_docs = false;
                    return true;
                }
                Err(err) => self.error = Some(format!("Save failed — {err}")),
            }
        }
        false
    }
}
