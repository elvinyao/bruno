//! B15c: Bruno's Create Collection dialog (Sidebar/CreateCollection) and
//! the sidebar's inline creator (InlineCollectionCreator): a new
//! collection folder that opens in the active workspace.
use super::*;
use crate::collnew::{self, InlineOutcome};
use crate::transfer::write::FileFormat;

/// The Create Collection form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct CollectionForm {
    pub(super) name: String,
    pub(super) folder: String,
    pub(super) location: String,
    pub(super) format: FileFormat,
    /// The folder name is edited by hand rather than following the name.
    pub(super) editing: bool,
    /// Options › Show Advanced Options: the File Format choice.
    pub(super) advanced: bool,
    /// Create was pressed: the errors show.
    pub(super) touched: bool,
    /// Focus and select the name on the first frame.
    pub(super) focus: bool,
}

impl CollectionForm {
    pub(super) fn new(name: &str, location: &str) -> Self {
        Self {
            name: name.to_owned(),
            folder: if name.is_empty() {
                String::new()
            } else {
                crate::fsops::sanitize_name(name)
            },
            location: location.to_owned(),
            focus: true,
            ..Default::default()
        }
    }

    /// The name as typed: the folder name follows it unless edited.
    pub(super) fn set_name(&mut self, name: &str) {
        self.name = name.to_owned();
        if !self.editing {
            self.folder = crate::fsops::sanitize_name(name);
        }
    }

    /// The folder name's edit / undo icon.
    pub(super) fn toggle_editing(&mut self) {
        self.editing = !self.editing;
        if !self.editing {
            self.folder = crate::fsops::sanitize_name(&self.name);
        }
    }

    pub(super) fn errors(&self) -> Vec<(&'static str, String)> {
        collnew::create_errors(&self.name, &self.folder, &self.location)
    }

    pub(super) fn error(&self, field: &str) -> Option<String> {
        if !self.touched {
            return None;
        }
        self.errors()
            .into_iter()
            .find(|(f, _)| *f == field)
            .map(|(_, e)| e)
    }
}

impl App {
    /// Where a new collection goes: the default location in the default
    /// workspace, else the workspace's `collections` folder.
    pub(super) fn new_collection_location(&self) -> String {
        if self.default_active() {
            self.prefs.app.general.default_location.clone()
        } else {
            self.workspace
                .join("collections")
                .to_string_lossy()
                .into_owned()
        }
    }

    /// The Create Collection dialog, with `name` filled in.
    pub(super) fn open_create_collection(&mut self, name: &str) {
        self.shell.creating = None;
        let location = self.new_collection_location();
        self.create_collection = Some(CollectionForm::new(name, &location));
    }

    /// Bruno's useCreateCollectionInWorkspace: make sure the workspace has
    /// its `collections` folder, show the sidebar and the inline creator.
    pub(super) fn start_inline_create(&mut self) {
        if self.shell.creating.is_some() {
            return;
        }
        if self.workspace.as_os_str().is_empty() {
            self.toasts.error("Workspace path not found");
            return;
        }
        if std::fs::create_dir_all(self.workspace.join("collections")).is_err() {
            self.toasts
                .error("Error preparing workspace for collection creation");
            return;
        }
        self.hide_sidebar = false;
        let location = self.new_collection_location();
        let name = if location.is_empty() {
            collnew::UNTITLED.to_owned()
        } else {
            collnew::unique_name(collnew::UNTITLED, Path::new(&location))
        };
        self.shell.start_create(name);
    }

    /// The inline creator submitted `typed`.
    pub(super) fn inline_create(&mut self, ctx: &egui::Context, typed: &str, outside: bool) {
        let location = self.new_collection_location();
        match collnew::inline_outcome(typed, outside, &location) {
            InlineOutcome::Cancel => self.shell.creating = None,
            InlineOutcome::Error { message, close } => {
                self.toasts.error(message);
                if close {
                    self.shell.creating = None;
                }
            }
            InlineOutcome::Create(name) => {
                let folder = crate::fsops::sanitize_name(&name);
                match self.create_collection_now(ctx, &name, &folder, &location, FileFormat::Yml) {
                    Ok(_) => self.shell.creating = None,
                    Err(error) => self.toasts.error(format!(
                        "An error occurred while creating the collection\n{error:#}"
                    )),
                }
            }
        }
    }

    /// Bruno's `createCollection`: write the folder and open it in the
    /// active workspace (which records it in Recents).
    pub(super) fn create_collection_now(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        folder: &str,
        location: &str,
        format: FileFormat,
    ) -> Result<PathBuf> {
        let dir = collnew::create(name, folder, Path::new(location), format)?;
        let dir = crate::workspaces::canonical(&dir);
        self.workspace_ui.home = None;
        self.workspace_ui.manage = false;
        self.request_open(ctx, dir.clone());
        self.toasts.success("Collection created!");
        Ok(dir)
    }

    /// The dialog.
    pub(super) fn create_collection_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.create_collection.clone() else {
            return;
        };
        let mut close = false;
        let mut submit = false;
        let mut browse = false;
        let modal = Modal::new(Id::new("create-collection")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.label(RichText::new("Create Collection").size(15.).strong());
            ui.add_space(10.);
            ui.label(RichText::new("Name").strong());
            let mut name = form.name.clone();
            let id = Id::new("collection-name");
            let input = TextEdit::singleline(&mut name)
                .id(id)
                .desired_width(f32::INFINITY)
                .show(ui);
            if std::mem::take(&mut form.focus) {
                input.response.request_focus();
                let mut state = input.state.clone();
                state.cursor.set_char_range(Some(text::CCursorRange::two(
                    text::CCursor::new(0),
                    text::CCursor::new(name.chars().count()),
                )));
                state.store(ui.ctx(), id);
            }
            if name != form.name {
                form.set_name(&name);
            }
            if input.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }
            if let Some(e) = form.error("name") {
                ui.colored_label(red(), e);
            }
            ui.add_space(8.);
            ui.label(RichText::new("Location").strong()).on_hover_text(
                "Bruno stores your collections on your computer's filesystem.\n\nChoose the location where you want to store this collection.",
            );
            let mut location = form.location.clone();
            if ui
                .add(
                    TextEdit::singleline(&mut location)
                        .interactive(false)
                        .desired_width(f32::INFINITY),
                )
                .interact(Sense::click())
                .clicked()
            {
                browse = true;
            }
            if let Some(e) = form.error("location") {
                ui.colored_label(red(), e);
            }
            if ui.link("Browse").clicked() {
                browse = true;
            }
            if !form.name.trim().is_empty() {
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Folder Name").strong()).on_hover_text(
                        "The name of the folder used to store the collection.\n\nYou can choose a folder name different from your collection's name or one compatible with filesystem rules.",
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (label, tip) = if form.editing {
                            ("↺", "Follow the name")
                        } else {
                            ("✎", "Edit")
                        };
                        if ui
                            .add(Button::new(label).frame(false))
                            .on_hover_text(tip)
                            .clicked()
                        {
                            form.toggle_editing();
                        }
                    });
                });
                if form.editing {
                    ui.add(
                        TextEdit::singleline(&mut form.folder)
                            .id(Id::new("collection-folder-name"))
                            .desired_width(f32::INFINITY),
                    );
                } else {
                    // Bruno's PathDisplay: the folder name alone.
                    ui.label(RichText::new(&form.folder).size(12.).color(muted()));
                }
                if let Some(e) = form.error("folder") {
                    ui.colored_label(red(), e);
                }
            }
            if form.advanced {
                ui.add_space(8.);
                ui.label(RichText::new("File Format").strong()).on_hover_text(
                    "Choose the file format for storing requests in this collection.\n\nOpenCollection (YAML): Industry-standard YAML format (.yml files)\n\nBRU: Bruno's native file format (.bru files)",
                );
                ComboBox::from_id_salt("collection-format")
                    .width(ui.available_width())
                    .selected_text(form.format.label())
                    .show_ui(ui, |ui| {
                        for format in [FileFormat::Yml, FileFormat::Bru] {
                            ui.selectable_value(&mut form.format, format, format.label());
                        }
                    });
            }
            ui.add_space(16.);
            ui.horizontal(|ui| {
                let options = ui.add(Button::new("Options ⏷").frame(false));
                Popup::menu(&options).show(|ui| {
                    let label = if form.advanced {
                        "Hide Advanced Options"
                    } else {
                        "Show Advanced Options"
                    };
                    if ui.button(label).clicked() {
                        form.advanced = !form.advanced;
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if super::workspace_ui::primary(ui, "Create").clicked() {
                        submit = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        });
        if modal.should_close() {
            close = true;
        }
        let browse_id = Id::new("create-collection-location");
        if browse {
            let dialog = rfd::FileDialog::new();
            crate::picker::open(ctx, browse_id, move || dialog.pick_folder());
        }
        if let Some(dir) = crate::picker::answer::<PathBuf>(ctx, browse_id) {
            form.location = dir.to_string_lossy().into_owned();
        }
        if submit {
            form.touched = true;
            if form.errors().is_empty() {
                let (name, folder, location, format) = (
                    form.name.trim().to_owned(),
                    form.folder.clone(),
                    form.location.clone(),
                    form.format,
                );
                match self.create_collection_now(ctx, &name, &folder, &location, format) {
                    Ok(_) => close = true,
                    Err(error) => self.toasts.error(format!(
                        "An error occurred while creating the collection\n{error:#}"
                    )),
                }
            }
        }
        self.create_collection = if close { None } else { Some(form) };
    }
}
