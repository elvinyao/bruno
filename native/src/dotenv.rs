//! Collection-local dotenv selection is independent of the open editor.
use crate::{
    theme::{accent, edge, ink, muted, red},
    workspace::Selection,
};
use anyhow::{ensure, Context as _, Result};
use eframe::egui::{self, *};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub struct Manager {
    root: PathBuf,
    workspace: Option<PathBuf>,
    files: Vec<String>,
    draft: Option<Draft>,
    pending: Option<Action>,
    error: Option<String>,
}

struct Draft {
    name: String,
    original: Option<String>,
    text: String,
}

enum Action {
    Open(String),
    New,
    Close,
}

fn linked(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

/// The collection's own folder must be a real folder, not a link. The
/// folders above it are the user's business, as in Bruno: a home or temp
/// folder reached through a link (macOS's /var, a moved /home, a Windows
/// junction) is fine.
fn check_root(root: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(root)?;
    ensure!(
        meta.is_dir() && !linked(&meta),
        "Expected a collection folder without links."
    );
    Ok(())
}

fn list(root: &Path) -> Result<Vec<String>> {
    check_root(root)?;
    let mut files = Vec::new();
    for item in fs::read_dir(root)? {
        let item = item?;
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        if bruno_files::valid_dotenv_name(&name) {
            let meta = fs::symlink_metadata(item.path())?;
            if meta.is_file() && !linked(&meta) {
                files.push(name);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn open_regular(root: &Path, name: &str) -> Result<File> {
    ensure!(
        bruno_files::valid_dotenv_name(name),
        "Invalid .env file name."
    );
    check_root(root)?;
    let path = root.join(name);
    let meta =
        fs::symlink_metadata(&path).context("File missing or unavailable. Refresh the list.")?;
    ensure!(
        meta.is_file() && !linked(&meta),
        "Expected a regular file without links."
    );
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(OPEN_REPARSE_POINT);
    }
    let file = options.open(&path)?;
    let actual = file.metadata()?;
    ensure!(actual.is_file() && !linked(&actual), "File was replaced.");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            (meta.dev(), meta.ino()) == (actual.dev(), actual.ino()),
            "File was replaced."
        );
    }
    Ok(file)
}

fn read_text(mut file: &File) -> Result<String> {
    let mut text = String::new();
    file.read_to_string(&mut text)
        .context("Cannot read this file as UTF-8.")?;
    Ok(text)
}

impl Draft {
    fn open(root: &Path, name: String) -> Result<Self> {
        let text = read_text(&open_regular(root, &name)?)?;
        Ok(Self {
            name,
            original: Some(text.clone()),
            text,
        })
    }

    fn save(&mut self, root: &Path) -> Result<()> {
        ensure!(
            bruno_files::valid_dotenv_name(&self.name),
            "Use .env or .env.<name> with letters, digits, dots, _ or -."
        );
        check_root(root)?;
        let path = root.join(&self.name);
        // Keep the existing newline convention when Enter inserts LF on Windows.
        let source = match self.original.as_deref() {
            Some(old)
                if old.contains("\r\n")
                    && old.lines().count() == old.split_terminator("\r\n").count() =>
            {
                self.text.replace("\r\n", "\n").replace('\n', "\r\n")
            }
            _ => self.text.clone(),
        };
        let mut staged = NamedTempFile::new_in(bruno_files::paths::long(root))?;
        staged.write_all(source.as_bytes())?;
        staged.as_file().sync_all()?;
        if let Some(original) = &self.original {
            // Coordinate with native writers and compare the exact source just before rename.
            #[cfg(unix)]
            let _lock = {
                let dir = File::open(root)?;
                dir.try_lock()
                    .context("Collection busy. Try saving again.")?;
                dir
            };
            let current = open_regular(root, &self.name)?;
            #[cfg(windows)]
            current.try_lock().context("File busy. Try saving again.")?;
            let permissions = current.metadata()?.permissions();
            ensure!(!permissions.readonly(), "This file is read-only.");
            ensure!(
                read_text(&current)? == *original,
                "File changed on disk. Reload to review the disk version."
            );
            // Windows refuses to replace a file that is still open, so the
            // checked handle (and its lock) goes before the rename.
            drop(current);
            staged.as_file().set_permissions(permissions)?;
            staged
                .persist(bruno_files::paths::long(&path))
                .map_err(|e| e.error)?;
        } else {
            staged
                .persist_noclobber(bruno_files::paths::long(&path))
                .map_err(|e| e.error)
                .context(
                    "Could not create file. Check for an existing name or a read-only folder.",
                )?;
        }
        self.original = Some(source.clone());
        self.text = source;
        Ok(())
    }
}

/// The `.env` files directly in `root`, sorted. Links are left out.
pub(crate) fn list_files(root: &Path) -> Result<Vec<String>> {
    list(root)
}

/// The text of `root/name`, a regular `.env` file.
pub(crate) fn read_file(root: &Path, name: &str) -> Result<String> {
    read_text(&open_regular(root, name)?)
}

/// Write `text` to `root/name`. With `original`, the file must still hold
/// it; without, the file must not exist. Returns the text written, which
/// keeps the file's newline convention.
pub(crate) fn write_file(
    root: &Path,
    name: &str,
    original: Option<&str>,
    text: &str,
) -> Result<String> {
    let mut draft = Draft {
        name: name.to_owned(),
        original: original.map(str::to_owned),
        text: text.to_owned(),
    };
    draft.save(root)?;
    Ok(draft.text)
}

/// Remove `root/name`, a regular, writable `.env` file.
pub(crate) fn delete_file(root: &Path, name: &str) -> Result<()> {
    let file = open_regular(root, name)?;
    ensure!(
        !file.metadata()?.permissions().readonly(),
        "This file is read-only."
    );
    drop(file);
    fs::remove_file(root.join(name)).context("Could not delete the file.")
}

impl Manager {
    /// The editor of the active workspace's own `.env` (B14b: the
    /// workspace a run reads it from).
    pub fn workspace(dir: &Path) -> Result<Self> {
        ensure!(crate::workspaces::has_file(dir), "Workspace unavailable");
        let mut manager = Self::new(dir)?;
        manager.workspace = Some(dir.to_owned());
        manager.draft = Some(if manager.files.iter().any(|f| f == ".env") {
            Draft::open(dir, ".env".into())?
        } else {
            Draft {
                name: ".env".into(),
                original: None,
                text: String::new(),
            }
        });
        Ok(manager)
    }

    pub fn new(root: &Path) -> Result<Self> {
        let root = std::path::absolute(root)?;
        Ok(Self {
            files: list(&root)?,
            workspace: None,
            root,
            draft: None,
            pending: None,
            error: None,
        })
    }

    pub fn dirty(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|d| d.original.as_ref() != Some(&d.text))
    }

    fn activate(&self, name: &str, selection: &mut Selection) -> Result<()> {
        let _file = open_regular(&self.root, name)?;
        selection.dotenv = (name != ".env").then(|| name.to_owned());
        Ok(())
    }

    fn save(&mut self) -> Result<()> {
        let Some(draft) = &mut self.draft else {
            return Ok(());
        };
        if let Some(workspace) = &self.workspace {
            ensure!(
                crate::workspaces::has_file(workspace) && draft.name == ".env",
                "Workspace changed. Reopen the editor."
            );
        }
        draft.save(&self.root)?;
        if let Err(i) = self.files.binary_search(&draft.name) {
            self.files.insert(i, draft.name.clone());
        }
        Ok(())
    }

    fn request(&mut self, action: Action) -> bool {
        if self.dirty() {
            self.pending = Some(action);
            false
        } else {
            self.perform(action)
        }
    }

    fn perform(&mut self, action: Action) -> bool {
        self.error = None;
        match action {
            Action::Close => {
                self.draft = None;
                return true;
            }
            Action::New => {
                let name = if self.files.iter().any(|s| s == ".env") {
                    ".env."
                } else {
                    ".env"
                };
                self.draft = Some(Draft {
                    name: name.into(),
                    original: None,
                    text: String::new(),
                });
            }
            Action::Open(name) => match Draft::open(&self.root, name) {
                Ok(draft) => self.draft = Some(draft),
                Err(err) => self.error = Some(err.to_string()),
            },
        }
        false
    }

    fn file_list(
        &self,
        ui: &mut Ui,
        active: &str,
        height: f32,
        muted: Color32,
        accent: Color32,
    ) -> (Option<Action>, Option<String>) {
        let left = ui.available_width();
        let mut activate = None;
        let mut action = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new(".ENV FILES").size(11.).strong().color(muted));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("+ New").clicked() {
                    action = Some(Action::New);
                }
            });
        });
        if self.files.is_empty() {
            ui.colored_label(muted, "No .env files yet");
        }
        ScrollArea::vertical()
            .id_salt("files")
            .max_height(height - 32.)
            .show(ui, |ui| {
                ui.set_width(left);
                for name in &self.files {
                    ui.horizontal(|ui| {
                        let selected = self
                            .draft
                            .as_ref()
                            .is_some_and(|d| d.original.is_some() && d.name == *name);
                        let row = Button::selectable(selected, name).truncate();
                        if ui
                            .add_sized([left - 64., 26.], row)
                            .on_hover_text(name)
                            .clicked()
                            && !selected
                        {
                            action = Some(Action::Open(name.clone()));
                        }
                        if name == active {
                            ui.label(RichText::new("In use").strong().size(12.).color(accent));
                        } else if ui
                            .add(Button::new(RichText::new("Use").color(accent)).frame(false))
                            .clicked()
                        {
                            activate = Some(name.clone());
                        }
                    });
                }
            });
        (action, activate)
    }

    fn editor(
        &mut self,
        ui: &mut Ui,
        height: f32,
        editing: Id,
        muted: Color32,
        accent: Color32,
        edge: Color32,
    ) {
        ui.set_min_height(height);
        let dirty = self.dirty();
        let Some(draft) = &mut self.draft else {
            ui.vertical_centered(|ui| {
                ui.add_space(height * 0.42);
                ui.colored_label(muted, "Select a file to edit or create a new one.");
            });
            return;
        };
        let creating = draft.original.is_none();
        ui.horizontal(|ui| {
            if creating && self.workspace.is_none() {
                ui.add(
                    TextEdit::singleline(&mut draft.name)
                        .desired_width(ui.available_width() - 92.)
                        .hint_text(".env.local"),
                );
            } else {
                ui.add_sized(
                    [ui.available_width() - 92., 24.],
                    Label::new(RichText::new(&draft.name).strong()).truncate(),
                );
            }
            if dirty {
                ui.colored_label(accent, "Unsaved");
            }
        });
        Frame::new()
            .stroke(Stroke::new(1_f32, edge))
            .corner_radius(4)
            .inner_margin(8)
            .show(ui, |ui| {
                let editor_height = height - 54.;
                let width = ui.available_width();
                ScrollArea::vertical()
                    .id_salt("raw")
                    .max_height(editor_height)
                    .show(ui, |ui| {
                        ui.add(
                            TextEdit::multiline(&mut draft.text)
                                .id(editing)
                                .font(FontId::monospace(13.))
                                .frame(false)
                                .code_editor()
                                .desired_width(width)
                                .min_size(vec2(width, editor_height))
                                .hint_text("KEY=value"),
                        );
                    });
            });
    }

    pub fn show(&mut self, ctx: &egui::Context, selection: &mut Selection) -> bool {
        let workspace = self.workspace.is_some();
        let id = Id::new(if workspace {
            "workspace-dotenv"
        } else {
            "collection-dotenv"
        });
        let editing = id.with((&self.root, "text"));
        let confirming = self.pending.is_some();
        let mut action = None;
        let mut discard = false;
        let mut cancel = false;
        // The active theme's colours and the shell's proportional font.
        let (ink, muted, edge, accent, red) = (ink(), muted(), edge(), accent(), red());
        let frame = Frame::popup(&ctx.style())
            .fill(crate::theme::palette().modal_bg)
            .stroke(Stroke::new(1_f32, edge))
            .corner_radius(8)
            .inner_margin(18);
        let response = Modal::new(id)
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(72))
            .show(ctx, |ui| {
                let style = ui.style_mut();
                style.visuals.override_text_color = Some(ink);
                style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, edge);
                style.visuals.selection.bg_fill = accent.gamma_multiply(0.13);
                style.visuals.selection.stroke = Stroke::new(1_f32, ink);
                style.spacing.item_spacing = vec2(8., 7.);
                style.spacing.button_padding = vec2(10., 4.);
                style
                    .text_styles
                    .insert(TextStyle::Body, FontId::proportional(13.));
                style
                    .text_styles
                    .insert(TextStyle::Button, FontId::proportional(13.));
                let primary = |title: &str| {
                    Button::new(
                        RichText::new(title)
                            .color(crate::theme::on_accent())
                            .strong(),
                    )
                    .fill(accent)
                    .stroke(Stroke::NONE)
                    .corner_radius(4)
                };
                if confirming {
                    ui.set_width(344.);
                    ui.label(RichText::new("Discard unsaved changes?").strong().size(16.));
                    ui.add_space(8.);
                    ui.horizontal(|ui| {
                        cancel = ui.button("Keep editing").clicked();
                        discard = ui.add(primary("Discard changes")).clicked();
                    });
                    return;
                }
                let size = ctx.screen_rect().size();
                ui.set_width((size.x - 72.).clamp(460., 748.));
                let height = (size.y - 206.).clamp(154., 332.);
                ui.horizontal(|ui| {
                    let title = if workspace {
                        "Workspace .env"
                    } else {
                        "Manage .env files"
                    };
                    ui.label(RichText::new(title).size(17.).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            action = Some(Action::Close);
                        }
                        if !workspace && ui.button("Refresh").clicked() {
                            match list(&self.root) {
                                Ok(files) => {
                                    self.files = files;
                                    self.error = None;
                                }
                                Err(err) => self.error = Some(err.to_string()),
                            }
                        }
                    });
                });
                ui.separator();
                let active = selection.dotenv.as_deref().unwrap_or(".env");
                if workspace {
                    ui.weak(self.root.display().to_string());
                } else if selection.dotenv.is_some()
                    && !self.files.iter().any(|name| name == active)
                {
                    ui.colored_label(red, format!("{active} (missing)"));
                }
                let mut activate = None;
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), height),
                    Layout::left_to_right(Align::Min),
                    |ui| {
                        if workspace {
                            ui.vertical(|ui| self.editor(ui, height, editing, muted, accent, edge));
                            return;
                        }
                        let left = (ui.available_width() * 0.31).min(215.);
                        let (requested, chosen) = ui
                            .allocate_ui_with_layout(
                                vec2(left, height),
                                Layout::top_down(Align::Min),
                                |ui| self.file_list(ui, active, height, muted, accent),
                            )
                            .inner;
                        if requested.is_some() {
                            action = requested;
                        }
                        activate = chosen;
                        ui.separator();
                        ui.vertical(|ui| self.editor(ui, height, editing, muted, accent, edge));
                    },
                );
                if let Some(error) = &self.error {
                    ui.colored_label(red, error);
                }
                ui.separator();
                let mut save = ui.input_mut(|i| crate::prefs::keymap::consume(i, "save"));
                ui.horizontal(|ui| {
                    if let Some(draft) = &self.draft {
                        let creating = draft.original.is_none();
                        if !creating && ui.button("Reload").clicked() {
                            action = Some(Action::Open(draft.name.clone()));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            save |= ui
                                .add_enabled(
                                    self.dirty(),
                                    primary(if creating { "Create" } else { "Save" }),
                                )
                                .clicked();
                        });
                    }
                });
                if let Some(name) = activate {
                    self.error = self.activate(&name, selection).err().map(|e| e.to_string());
                }
                if save && self.dirty() {
                    self.error = self.save().err().map(|e| e.to_string());
                }
            });
        if confirming {
            if cancel || response.should_close() {
                self.pending = None;
            } else if discard {
                ctx.data_mut(|data| data.remove::<egui::text_edit::TextEditState>(editing));
                if let Some(next) = self.pending.take() {
                    return self.perform(next);
                }
            }
            return false;
        }
        if response.should_close() {
            action = Some(Action::Close);
        }
        if let Some(next) = action {
            // Never carry undo history from one dotenv buffer to the next.
            if !self.dirty() {
                ctx.data_mut(|data| data.remove::<egui::text_edit::TextEditState>(editing));
            }
            return self.request(next);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn selection_is_local_and_survives_missing_files() -> Result<()> {
        let dir = tempdir()?;
        let root = dir.path();
        for name in [
            ".env",
            ".env.demo-2",
            ".env.test_1.local",
            "other",
            ".envbad",
            ".env.bad name",
        ] {
            fs::write(root.join(name), "KEY=sample\n")?;
        }
        fs::create_dir(root.join(".env.folder"))?;
        let mut manager = Manager::new(root)?;
        assert_eq!(manager.files, [".env", ".env.demo-2", ".env.test_1.local"]);
        let mut selected = Selection {
            environment: Some("dev.bru".into()),
            ..Default::default()
        };
        manager.activate(".env.demo-2", &mut selected)?;
        manager.request(Action::Open(".env".into()));
        assert_eq!(selected.dotenv.as_deref(), Some(".env.demo-2"));
        fs::remove_file(root.join(".env.demo-2"))?;
        for invalid in [
            ".env.demo-2",
            ".env.folder",
            ".env.bad name",
            ".env.",
            ".env.bad.",
            ".env../x",
            ".env.\\x",
            "../.env",
            ".env:stream",
        ] {
            assert!(manager.activate(invalid, &mut selected).is_err());
            assert_eq!(selected.dotenv.as_deref(), Some(".env.demo-2"));
        }
        manager.activate(".env", &mut selected)?;
        assert!(selected.dotenv.is_none());
        assert_eq!(selected.environment.as_deref(), Some("dev.bru"));
        Ok(())
    }

    #[test]
    fn create_edit_and_reload_raw_file() -> Result<()> {
        let dir = tempdir()?;
        let root = dir.path();
        let mut manager = Manager::new(root)?;
        assert!(!manager.dirty());
        manager.request(Action::New);
        let draft = manager.draft.as_mut().unwrap();
        draft.name = ".env.local".into();
        draft.text = "\u{feff}# demo\r\nexport KEY=\"first\r\nsecond\"\r\n".into();
        manager.save()?;
        assert!(!manager.dirty());
        assert_eq!(manager.files, [".env.local"]);
        manager.request(Action::Open(".env.local".into()));
        manager.draft.as_mut().unwrap().text.push_str("B=2\n");
        assert!(manager.dirty());
        manager.save()?;
        let file = root.join(".env.local");
        assert_eq!(
            fs::read_to_string(&file)?,
            "\u{feff}# demo\r\nexport KEY=\"first\r\nsecond\"\r\nB=2\r\n"
        );
        assert_eq!(
            bruno_files::read_active_dotenv(root, ".env.local")?.len(),
            2
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(file)?.permissions().mode() & 0o077, 0);
        }
        Ok(())
    }

    #[test]
    fn no_clobber_and_external_change_preserve_draft() -> Result<()> {
        let dir = tempdir()?;
        let root = dir.path();
        let file = root.join(".env");
        let mut manager = Manager::new(root)?;
        manager.request(Action::New);
        let draft = manager.draft.as_mut().unwrap();
        draft.name = "../.env".into();
        assert!(draft.save(root).is_err());
        draft.name = ".env".into();
        fs::write(&file, "KEY=existing")?;
        assert!(draft.save(root).is_err());
        assert_eq!(fs::read_to_string(&file)?, "KEY=existing");
        manager.perform(Action::Open(".env".into()));
        manager.draft.as_mut().unwrap().text = "KEY=draft-marker".into();
        fs::write(&file, "KEY=disk-marker")?;
        let error = manager.save().unwrap_err().to_string();
        assert!(error.contains("changed on disk") && !error.contains("marker"));
        assert_eq!(fs::read_to_string(&file)?, "KEY=disk-marker");
        fs::remove_file(&file)?;
        assert!(manager.save().is_err());
        assert!(!file.exists());
        assert!(manager.dirty());
        assert!(!manager.request(Action::Open(".env".into())));
        assert!(manager.pending.is_some());
        let next = manager.pending.take().unwrap();
        manager.perform(next);
        assert!(manager.dirty());
        assert_eq!(manager.draft.unwrap().text, "KEY=draft-marker");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn links_are_excluded_even_when_swapped_in_after_open() -> Result<()> {
        use std::os::unix::fs::symlink;
        let dir = tempdir()?;
        let root = dir.path();
        let target = root.join("outside");
        fs::write(&target, "KEY=original")?;
        let path = root.join(".env");
        fs::write(&path, "KEY=original")?;
        let mut draft = Draft::open(root, ".env".into())?;
        draft.text = "KEY=update".into();
        fs::remove_file(&path)?;
        symlink(&target, &path)?;
        let manager = Manager::new(root)?;
        assert!(manager.files.is_empty());
        assert!(manager.activate(".env", &mut Selection::default()).is_err());
        assert!(Draft::open(root, ".env".into()).is_err());
        assert!(draft.save(root).is_err());
        draft.original = None;
        assert!(draft.save(root).is_err());
        assert_eq!(fs::read_to_string(target)?, "KEY=original");
        let link = root.join("alias");
        symlink(root, &link)?;
        assert!(Manager::new(&link).is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_link_above_the_collection_folder_is_fine() -> Result<()> {
        // macOS's temp folders are under /var, a link to /private/var.
        let dir = tempdir()?;
        let real = dir.path().join("real");
        fs::create_dir_all(real.join("api"))?;
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&real, &alias)?;
        let root = alias.join("api");
        fs::write(root.join(".env"), "KEY=one\n")?;
        let mut manager = Manager::new(&root)?;
        assert_eq!(manager.files, [".env"]);
        let mut draft = Draft::open(&root, ".env".into())?;
        draft.text = "KEY=two\n".into();
        draft.save(&root)?;
        assert_eq!(fs::read_to_string(real.join("api/.env"))?, "KEY=two\n");
        // A link inside the collection is still left out.
        fs::remove_file(root.join(".env"))?;
        std::os::unix::fs::symlink(dir.path().join("elsewhere"), root.join(".env"))?;
        manager = Manager::new(&root)?;
        assert!(manager.files.is_empty());
        Ok(())
    }

    #[test]
    fn workspace_editor_checks_the_workspace_before_writing() -> Result<()> {
        let dir = tempdir()?;
        let root = dir.path().join("api");
        fs::create_dir(&root)?;
        assert!(Manager::workspace(dir.path()).is_err());
        let manifest = dir.path().join("workspace.yml");
        fs::write(
            &manifest,
            "info: {type: workspace, name: Demo}\ncollections: [{path: api}]",
        )?;
        let mut manager = Manager::workspace(dir.path())?;
        manager.draft.as_mut().unwrap().text = "MODE=workspace".into();
        manager.save()?;
        assert!(!root.join(".env").exists());
        fs::remove_file(manifest)?;
        manager.draft.as_mut().unwrap().text.clear();
        assert!(manager.save().is_err());
        assert_eq!(
            fs::read_to_string(dir.path().join(".env"))?,
            "MODE=workspace"
        );
        Ok(())
    }

    #[test]
    fn large_list_and_long_editor_stay_inside_modal() -> Result<()> {
        let dir = tempdir()?;
        let ctx = egui::Context::default();
        let mut manager = Manager::new(dir.path())?;
        manager.files = (0..60).map(|i| format!(".env.example-{i}")).collect();
        manager.request(Action::New);
        manager.draft.as_mut().unwrap().text = "# sample line\n".repeat(100);
        let mut selection = Selection::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(940., 620.));
        for _ in 0..3 {
            let input = RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                assert!(!manager.show(ctx, &mut selection));
            });
        }
        ctx.memory(|memory| {
            let id = Id::new("collection-dotenv");
            assert_eq!(memory.top_modal_layer().map(|layer| layer.id), Some(id));
            let area = memory.area_rect(id).unwrap();
            assert!(screen.contains_rect(area), "{area:?}");
        });
        Ok(())
    }

    #[test]
    fn escape_confirms_before_discarding_and_cancel_keeps_changes() -> Result<()> {
        let dir = tempdir()?;
        let mut manager = Manager::new(dir.path())?;
        let ctx = egui::Context::default();
        let mut selected = Selection::default();
        manager.request(Action::New);
        let mut render = |manager: &mut Manager, escape: bool| {
            let mut input = RawInput::default();
            if escape {
                input.events.push(Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            }
            let mut closed = false;
            let _ = ctx.run(input, |ctx| closed = manager.show(ctx, &mut selected));
            closed
        };
        assert!(!render(&mut manager, false));
        assert!(!render(&mut manager, true));
        assert!(matches!(manager.pending, Some(Action::Close)));
        assert!(!render(&mut manager, true));
        assert!(manager.dirty() && manager.pending.is_none());
        assert!(!manager.request(Action::Close));
        let action = manager.pending.take().unwrap();
        assert!(manager.perform(action));
        assert!(!manager.dirty());
        Ok(())
    }
}
