//! B16: response examples in the app: the example tabs, the sidebar's
//! example rows and their menu, Create Example from the request menu and
//! Save Response as Example from the response pane, with Bruno's Create,
//! Rename and Delete Example dialogs.
use super::*;
use crate::example_page::{self, ExamplePage, PageAction};
use crate::sidebar::ExampleCommand;
use bruno_files::{Example, StoredExamples};

/// Bruno's 5 MB limit on a response saved as an example.
pub(super) const EXAMPLE_LIMIT: usize = 5 * 1024 * 1024;

/// What a dialog's button does once the dialog is drawn.
type Then<'a> = Box<dyn FnOnce(&mut App) + 'a>;

/// The example dialogs.
pub(super) enum ExampleDialog {
    /// Bruno's CreateExampleModal: from the request menu (a blank 200
    /// response) or from a response.
    Create {
        path: PathBuf,
        title: &'static str,
        name: String,
        description: String,
        error: bool,
        /// The example to store, without its name and description.
        example: Box<Example>,
        /// Open the new example in edit mode (Create Example does).
        edit: bool,
        focus: bool,
    },
    /// "Rename Example".
    Rename {
        path: PathBuf,
        index: usize,
        /// The example as read when the dialog opened: the rename applies
        /// only while the file still holds it at `index`.
        expected: Box<Example>,
        name: String,
        focus: bool,
    },
    /// DeleteResponseExampleModal.
    Delete {
        path: PathBuf,
        index: usize,
        expected: Box<Example>,
        name: String,
    },
    /// Closing an example tab with unsaved changes.
    Unsaved { tab: usize },
}

/// What an example job is for. Every read and write of a request file's
/// examples runs off the UI thread; the job says what to do with the
/// result back on it.
pub(super) enum ExampleJob {
    // Reads.
    Open {
        index: usize,
        editing: bool,
    },
    Command {
        index: usize,
        command: ExampleCommand,
    },
    CreateDialog,
    SaveResponse {
        example: Box<Example>,
    },
    Try {
        draft: Box<Example>,
    },
    GenerateCode {
        example: Box<Example>,
    },
    /// After a refused write: the sidebar and tabs follow the file.
    Refresh,
    // Writes, which hold the file like a request save (`file_pending`).
    Created {
        name: String,
        edit: bool,
    },
    Cloned,
    Saved {
        index: usize,
        close: bool,
    },
    Renamed {
        index: usize,
        name: String,
    },
    Deleted {
        index: usize,
    },
}

impl ExampleJob {
    fn writes(&self) -> bool {
        matches!(
            self,
            Self::Created { .. }
                | Self::Cloned
                | Self::Saved { .. }
                | Self::Renamed { .. }
                | Self::Deleted { .. }
        )
    }
}

/// An example job's result, sent back to the UI thread.
pub(super) struct ExampleDone {
    path: PathBuf,
    /// The collection the job started in.
    root: Option<PathBuf>,
    job: ExampleJob,
    result: bruno_files::Result<StoredExamples>,
}

impl ExampleDone {
    /// The collection the job belongs to.
    pub(super) fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }
}

type Work = Box<dyn FnOnce(&Path) -> bruno_files::Result<StoredExamples> + Send>;

/// The example at `index`, if it is still `expected`.
fn check(examples: &[Example], index: usize, expected: &Example) -> bruno_files::Result<()> {
    if examples.get(index) == Some(expected) {
        Ok(())
    } else {
        Err(bruno_files::Error::Stale)
    }
}

impl App {
    /// Run `work` on the request file at `path` off the UI thread and
    /// finish `job` with its result. A write waits for no other: it is
    /// refused while a request or example save is in flight.
    fn example_job(&mut self, ctx: &egui::Context, path: PathBuf, job: ExampleJob, work: Work) {
        if job.writes() {
            if self.file_pending || self.saves > 0 {
                self.toasts
                    .error("Wait for the file being saved, then try again");
                return;
            }
            self.file_pending = true;
        }
        self.example_jobs += 1;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let root = self.c.root.clone();
        self.runtime.spawn_blocking(move || {
            let result = work(&path);
            let done = ExampleDone {
                path,
                root,
                job,
                result,
            };
            let _ = tx.send(Event::Example(Box::new(done)));
            ctx.request_repaint();
        });
    }

    fn example_read(&mut self, ctx: &egui::Context, path: PathBuf, job: ExampleJob) {
        self.example_job(ctx, path, job, Box::new(bruno_files::load_examples));
    }

    /// Example jobs still on their way (reads and writes).
    #[cfg(test)]
    pub(super) fn example_busy(&self) -> bool {
        self.example_jobs > 0
    }

    /// An example job came back.
    pub(super) fn example_done(&mut self, ctx: &egui::Context, done: ExampleDone) {
        self.example_jobs = self.example_jobs.saturating_sub(1);
        let ExampleDone {
            path,
            root,
            job,
            result,
        } = done;
        let writes = job.writes();
        if writes {
            self.file_pending = false;
        }
        if root != self.c.root {
            // Its collection was closed meanwhile.
            return;
        }
        let stored = match result {
            Ok(stored) => stored,
            Err(bruno_files::Error::Stale) if writes => {
                self.toasts
                    .error("The example changed on disk since it was opened; nothing was saved");
                return self.refresh_examples(ctx, path);
            }
            Err(error) => return self.toasts.error(format!("{error:#}")),
        };
        match job {
            ExampleJob::Refresh => self.examples_stored(ctx, &path, &stored),
            ExampleJob::Open { index, editing } => {
                self.open_stored_example(&path, index, &stored.examples, editing)
            }
            ExampleJob::Command { index, command } => {
                self.example_command_read(ctx, path, index, command, stored)
            }
            ExampleJob::CreateDialog => {
                let request = match self.saved_or_tab_request(&path, &stored, false) {
                    Ok(request) => request,
                    Err(error) => return self.toasts.error(format!("{error:#}")),
                };
                self.example_dialog = Some(ExampleDialog::Create {
                    title: "Create Response Example",
                    name: bruno_files::initial_example_name(&stored.examples),
                    description: String::new(),
                    error: false,
                    example: Box::new(example_page::blank_example(&request, "", "")),
                    edit: true,
                    focus: true,
                    path,
                });
            }
            ExampleJob::SaveResponse { example } => {
                self.example_dialog = Some(ExampleDialog::Create {
                    title: "Save Response as Example",
                    name: bruno_files::initial_example_name(&stored.examples),
                    description: String::new(),
                    error: false,
                    example,
                    edit: false,
                    focus: true,
                    path,
                });
            }
            ExampleJob::Try { draft } => match self.saved_or_tab_request(&path, &stored, true) {
                Ok(request) => self.try_with_method(ctx, &draft, &request.method),
                Err(error) => self.toasts.error(format!("{error:#}")),
            },
            ExampleJob::GenerateCode { example } => {
                match self.saved_or_tab_request(&path, &stored, false) {
                    Ok(base) => self.generate_code_with(ctx, &path, &example, base),
                    Err(error) => self.toasts.error(format!("{error:#}")),
                }
            }
            ExampleJob::Created { name, edit } => {
                let index = stored.examples.len().saturating_sub(1);
                self.examples_stored(ctx, &path, &stored);
                self.open_stored_example(&path, index, &stored.examples, edit);
                self.toasts
                    .success(format!("Example \"{name}\" created successfully"));
            }
            ExampleJob::Cloned => {
                let index = stored.examples.len().saturating_sub(1);
                self.examples_stored(ctx, &path, &stored);
                self.open_stored_example(&path, index, &stored.examples, false);
            }
            ExampleJob::Saved { index, close } => {
                let tab = self
                    .c
                    .examples
                    .iter()
                    .position(|p| p.path == path && p.index == index);
                if let (Some(i), Some(example)) = (tab, stored.examples.get(index)) {
                    // What the file now holds (trimmed as Bruno reads it back).
                    let page = &mut self.c.examples[i];
                    page.saved = example.clone();
                    page.draft = example.clone();
                    page.editing = false;
                }
                self.examples_stored(ctx, &path, &stored);
                if let Some(i) = tab.filter(|_| close) {
                    self.close_example(i, false);
                }
            }
            ExampleJob::Renamed { index, name } => {
                if let Some(example) = stored.examples.get(index) {
                    for page in &mut self.c.examples {
                        if page.path == path && page.index == index {
                            page.draft.name.clone_from(&example.name);
                            page.saved = example.clone();
                        }
                    }
                }
                self.examples_stored(ctx, &path, &stored);
                self.toasts
                    .success(format!("Example renamed to \"{name}\""));
            }
            ExampleJob::Deleted { index } => {
                // Its tab closes; later examples of the file move up.
                if let Some(i) = self
                    .c
                    .examples
                    .iter()
                    .position(|p| p.path == path && p.index == index)
                {
                    self.close_example(i, false);
                }
                for page in &mut self.c.examples {
                    if page.path == path && page.index > index {
                        page.index -= 1;
                    }
                }
                self.examples_stored(ctx, &path, &stored);
            }
        }
    }

    /// After a refused write: read the file again so the sidebar and the
    /// tabs show what it holds.
    fn refresh_examples(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.example_read(ctx, path, ExampleJob::Refresh);
    }

    /// The request a job works with: the open tab's (its edits for a new
    /// example, as Bruno's addResponseExample reads the draft; as saved
    /// for Try, as tryResponseExample reads item.request), else the
    /// file's.
    fn saved_or_tab_request(
        &self,
        path: &Path,
        stored: &StoredExamples,
        saved: bool,
    ) -> Result<Request> {
        if let Some(tab) = self.c.tabs.iter().find(|t| t.path() == Some(path)) {
            match (&tab.file, saved) {
                (Some((_, doc)), true) => return Ok(doc.saved().clone()),
                (_, false) => return Ok(tab.request.clone()),
                (None, true) => {}
            }
        }
        Ok(bruno_files::parse_request(path, &stored.text)?)
    }

    /// The open tab's request for `path`, without reading the file.
    fn tab_request(&self, path: &Path, saved: bool) -> Option<Request> {
        let tab = self.c.tabs.iter().find(|t| t.path() == Some(path))?;
        if saved {
            tab.file.as_ref().map(|(_, doc)| doc.saved().clone())
        } else {
            Some(tab.request.clone())
        }
    }

    /// The example tab for example `index` of `path`: the open one, else
    /// a new one once the file is read.
    pub(super) fn open_example_page(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        index: usize,
        editing: bool,
    ) {
        if !self.activate_example_page(path, index, editing) {
            self.example_read(ctx, path.to_owned(), ExampleJob::Open { index, editing });
        }
    }

    fn activate_example_page(&mut self, path: &Path, index: usize, editing: bool) -> bool {
        let Some(i) = self
            .c
            .examples
            .iter()
            .position(|p| p.path == path && p.index == index)
        else {
            return false;
        };
        self.c.active_example = i;
        self.c.examples[i].editing |= editing;
        self.c.page = Page::Example;
        true
    }

    fn open_stored_example(
        &mut self,
        path: &Path,
        index: usize,
        examples: &[Example],
        editing: bool,
    ) {
        if self.activate_example_page(path, index, editing) {
            return;
        }
        let Some(example) = examples.get(index) else {
            return self.toasts.error("Example not found");
        };
        let page = ExamplePage::new(
            path.to_owned(),
            index,
            self.title_of(path),
            example.clone(),
            editing,
        );
        self.c.examples.push(page);
        self.c.active_example = self.c.examples.len() - 1;
        self.c.page = Page::Example;
    }

    /// The request menu's "Create Example".
    pub(super) fn create_example_dialog(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.example_read(ctx, path, ExampleJob::CreateDialog);
    }

    /// The response pane's "Save current response as example".
    pub(super) fn save_response_dialog(&mut self, ctx: &egui::Context) {
        let tab = &self.c.tabs[self.c.active];
        let Some(path) = tab.path().map(Path::to_owned) else {
            return;
        };
        let reply = match &tab.reply {
            Some(Ok(reply)) => reply,
            _ => {
                self.toasts.error("No valid response to save as example");
                return;
            }
        };
        if reply.raw.len() >= EXAMPLE_LIMIT {
            self.toasts
                .error("Response size exceeds 5MB limit. Cannot save as example.");
            return;
        }
        let example = Box::new(example_page::response_example(&tab.request, reply, "", ""));
        self.example_read(ctx, path, ExampleJob::SaveResponse { example });
    }

    /// A sidebar example row's click or menu entry.
    pub(super) fn example_command(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        index: usize,
        command: ExampleCommand,
    ) {
        if command == ExampleCommand::Open {
            return self.open_example_page(ctx, &path, index, false);
        }
        self.example_read(ctx, path, ExampleJob::Command { index, command });
    }

    fn example_command_read(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        index: usize,
        command: ExampleCommand,
        stored: StoredExamples,
    ) {
        let examples = &stored.examples;
        let Some(example) = examples.get(index) else {
            return self.toasts.error("Example not found");
        };
        let name = example.shown_name().to_owned();
        match command {
            ExampleCommand::Open => self.open_stored_example(&path, index, examples, false),
            ExampleCommand::Rename => {
                self.example_dialog = Some(ExampleDialog::Rename {
                    path,
                    index,
                    expected: Box::new(example.clone()),
                    name: example.name.clone(),
                    focus: true,
                })
            }
            ExampleCommand::Delete => {
                self.example_dialog = Some(ExampleDialog::Delete {
                    path,
                    index,
                    expected: Box::new(example.clone()),
                    name,
                })
            }
            ExampleCommand::Clone => {
                if example.error.is_some() {
                    return self
                        .toasts
                        .error("An example that cannot be read cannot be cloned");
                }
                // Bruno's cloneResponseExample: the next free copy name,
                // at the end of the list, opened in a tab.
                let mut copy = example.clone();
                let names: Vec<String> = examples.iter().map(|e| e.name.clone()).collect();
                copy.name = crate::fsops::next_copy_name(&name, &names);
                if copy.request.body_type.is_empty() {
                    copy.request.body_type = "none".into();
                }
                self.example_job(
                    ctx,
                    path,
                    ExampleJob::Cloned,
                    Box::new(move |path| {
                        bruno_files::change_examples(path, |examples| {
                            examples.push(copy);
                            Ok(())
                        })
                    }),
                );
            }
            ExampleCommand::GenerateCode => {
                let example = example.clone();
                match self.saved_or_tab_request(&path, &stored, false) {
                    Ok(base) => self.generate_code_with(ctx, &path, &example, base),
                    Err(error) => self.toasts.error(format!("{error:#}")),
                }
            }
        }
    }

    /// Generate Code on an example: its request, with the request's auth
    /// and settings (Bruno's GenerateCodeItem with `isExample`).
    pub(super) fn generate_example_code(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        example: &Example,
    ) {
        match self.tab_request(path, false) {
            Some(base) => self.generate_code_with(ctx, path, example, base),
            None => self.example_read(
                ctx,
                path.to_owned(),
                ExampleJob::GenerateCode {
                    example: Box::new(example.clone()),
                },
            ),
        }
    }

    fn generate_code_with(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        example: &Example,
        base: Request,
    ) {
        if example.request.url.is_empty() && base.url.is_empty() {
            self.toasts.error("URL is required");
            return;
        }
        let mut request = base.clone();
        let part = example_page::request_part(&example.request);
        request.method = if part.method.trim().is_empty() {
            base.method.clone()
        } else {
            part.method.to_ascii_uppercase()
        };
        request.url = part.url;
        request.params = part.params;
        request.path_params = part.path_params;
        request.headers = part.headers;
        request.body_type = editor::example_mode(&example.request).to_owned();
        request.body = part.body;
        request.inactive_bodies = part.inactive_bodies;
        request.graphql = part.graphql;
        request.form = part.form;
        request.multipart = part.multipart;
        request.binary = part.binary;
        let title = format!(
            "Generate Code - {}",
            if example.name.is_empty() {
                "Example"
            } else {
                &example.name
            }
        );
        self.open_generate_code_titled(ctx, &request, Some(path), &title);
    }

    /// After a request file's examples changed on disk: the sidebar's
    /// rows, the open tabs' file bases and the example tabs of the file.
    fn examples_stored(&mut self, ctx: &egui::Context, path: &Path, stored: &StoredExamples) {
        let examples = &stored.examples;
        self.c.sidebar.set_examples(
            path,
            examples.iter().map(|e| e.shown_name().to_owned()).collect(),
        );
        let mut stale = false;
        for tab in &mut self.c.tabs {
            if let Some((file, doc)) = &mut tab.file {
                if file == path {
                    // Unsaved request edits stay; the file's new bytes are
                    // the base they save over.
                    stale |= doc.rebase_text(stored.text.clone()).is_err();
                }
            }
        }
        if stale {
            self.toasts.error(format!(
                "{} changed on disk: its open tab no longer matches the file and cannot be saved over it",
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
        for page in &mut self.c.examples {
            if page.path != path || examples.get(page.index) == Some(&page.saved) {
                continue;
            }
            // The example moved (another program changed the file): the
            // tab follows it. One that is gone leaves an unsaved tab as it
            // is, which then refuses to save over another example.
            if let Some(i) = examples.iter().position(|e| *e == page.saved) {
                page.index = i;
            } else if let Some(stored) = examples.get(page.index).filter(|_| !page.dirty()) {
                page.saved = stored.clone();
                page.draft = stored.clone();
            }
        }
        self.rescan(ctx);
    }

    /// Bruno's handleSave on the example tab.
    pub(super) fn save_example(&mut self, ctx: &egui::Context) {
        self.save_example_tab(ctx, self.c.active_example, false);
    }

    /// Save example tab `tab` (and close it once saved, for the unsaved
    /// changes dialog). Writes nothing unless the file still holds the
    /// example the tab was opened on at its index.
    fn save_example_tab(&mut self, ctx: &egui::Context, tab: usize, close: bool) {
        let Some(page) = self.c.examples.get(tab) else {
            return;
        };
        let (path, index) = (page.path.clone(), page.index);
        let (expected, draft) = (page.saved.clone(), page.draft.clone());
        self.example_job(
            ctx,
            path,
            ExampleJob::Saved { index, close },
            Box::new(move |path| {
                bruno_files::change_examples(path, |examples| {
                    check(examples, index, &expected)?;
                    examples[index] = draft;
                    Ok(())
                })
            }),
        );
    }

    /// Save every example tab with changes now, for Save All when closing
    /// a collection. False when one could not be saved.
    pub(super) fn save_example_drafts(&mut self) -> bool {
        for i in 0..self.c.examples.len() {
            let page = &self.c.examples[i];
            if !page.dirty() {
                continue;
            }
            let (path, index) = (page.path.clone(), page.index);
            let (expected, draft) = (page.saved.clone(), page.draft.clone());
            let result = bruno_files::change_examples(&path, |examples| {
                check(examples, index, &expected)?;
                examples[index] = draft;
                Ok(())
            });
            match result.and_then(|stored| {
                stored
                    .examples
                    .get(index)
                    .cloned()
                    .ok_or(bruno_files::Error::Stale)
            }) {
                Ok(example) => {
                    let page = &mut self.c.examples[i];
                    page.saved = example.clone();
                    page.draft = example;
                    page.editing = false;
                }
                Err(error) => {
                    self.toasts.error(format!("{error:#}"));
                    return false;
                }
            }
        }
        true
    }

    pub(super) fn try_example(&mut self, ctx: &egui::Context) {
        let Some(page) = self.c.examples.get(self.c.active_example) else {
            return;
        };
        let (path, draft) = (page.path.clone(), page.draft.clone());
        // Bruno's tryResponseExample falls back to item.request.method:
        // the request as saved, not a tab's unsaved edits.
        match self.tab_request(&path, true) {
            Some(request) => self.try_with_method(ctx, &draft, &request.method),
            None => self.example_read(
                ctx,
                path,
                ExampleJob::Try {
                    draft: Box::new(draft),
                },
            ),
        }
    }

    fn try_with_method(&mut self, ctx: &egui::Context, draft: &Example, method: &str) {
        match example_page::try_request(draft, method) {
            Ok(mut request) => {
                // Bruno's transient request inherits its auth.
                request.name = "Untitled".into();
                request.auth_type = "inherit".into();
                self.new_tab_with(request);
                self.send(ctx, false, false);
            }
            Err(error) => self.toasts.error(error),
        }
    }

    /// The Example page.
    pub(super) fn example_content(&mut self, ui: &mut Ui) {
        if self.c.examples.is_empty() {
            self.c.page = Page::Requests;
            return;
        }
        self.c.active_example = self.c.active_example.min(self.c.examples.len() - 1);
        let root = self.c.root.clone();
        let stacked = self.stacked;
        let index = self.c.active_example;
        let path = self.c.examples[index].path.clone();
        self.c.examples[index].request_name = self.title_of(&path);
        let action = ui
            .push_id(
                ("example-page", &path, self.c.examples[index].index),
                |ui| self.c.examples[index].show(ui, root.as_deref(), stacked),
            )
            .inner;
        let ctx = ui.ctx().clone();
        match action {
            Some(PageAction::Save) => self.save_example(&ctx),
            Some(PageAction::Cancel) => self.c.examples[index].cancel(),
            Some(PageAction::Try) => self.try_example(&ctx),
            Some(PageAction::GenerateCode) => {
                let example = self.c.examples[index].draft.clone();
                self.generate_example_code(&ctx, &path, &example);
            }
            None => {}
        }
    }

    /// Close example tab `i`, asking first when it has unsaved changes.
    pub(super) fn close_example(&mut self, i: usize, ask: bool) {
        if i >= self.c.examples.len() {
            return;
        }
        if ask && self.c.examples[i].dirty() {
            self.example_dialog = Some(ExampleDialog::Unsaved { tab: i });
            return;
        }
        self.c.examples.remove(i);
        if self.c.active_example >= i && self.c.active_example > 0 {
            self.c.active_example -= 1;
        }
        if self.c.page == Page::Example && self.c.examples.is_empty() {
            self.c.page = Page::Requests;
        }
    }

    /// Drop the example tabs of files under a deleted path.
    pub(super) fn forget_examples(&mut self, deleted: &Path) {
        self.c.examples.retain(|p| !p.path.starts_with(deleted));
        if self.c.examples.is_empty() && self.c.page == Page::Example {
            self.c.page = Page::Requests;
        }
    }

    /// Follow a renamed or moved request file.
    pub(super) fn retarget_examples(&mut self, old: &Path, new: &Path) {
        for page in &mut self.c.examples {
            if let Ok(rest) = page.path.strip_prefix(old) {
                page.path = if rest.as_os_str().is_empty() {
                    new.to_owned()
                } else {
                    new.join(rest)
                };
            }
        }
    }

    pub(super) fn example_dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.example_dialog.take() else {
            return;
        };
        let mut keep = true;
        let mut done: Option<Then> = None;
        let modal = Modal::new(Id::new("example-dialog")).show(ctx, |ui| {
            ui.set_width(440.);
            ui.spacing_mut().item_spacing.y = 6.;
            match &mut dialog {
                ExampleDialog::Create {
                    path,
                    title,
                    name,
                    description,
                    error,
                    example,
                    edit,
                    focus,
                } => {
                    dialog_title(ui, title);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        ui.label(RichText::new("Example Name").strong());
                        ui.label(RichText::new("*").color(red()));
                    });
                    let input = ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY));
                    if std::mem::take(focus) {
                        input.request_focus();
                    }
                    if input.changed() {
                        *error = false;
                    }
                    if *error {
                        ui.colored_label(red(), "Example name is required");
                    }
                    ui.label(RichText::new("Description").strong());
                    ui.add(
                        TextEdit::multiline(description)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(10.);
                    let enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let mut confirm = enter;
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            confirm |= dialog_primary(ui, "Create Example");
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    });
                    if confirm {
                        if name.trim().is_empty() {
                            *error = true;
                        } else {
                            let mut example = (**example).clone();
                            example.name = name.trim().to_owned();
                            example.description = description.trim().to_owned();
                            let (path, edit) = (path.clone(), *edit);
                            keep = false;
                            done = Some(Box::new(move |app: &mut App| {
                                app.finish_create(ctx, &path, example, edit)
                            }));
                        }
                    }
                }
                ExampleDialog::Rename {
                    path,
                    index,
                    expected,
                    name,
                    focus,
                } => {
                    dialog_title(ui, "Rename Example");
                    ui.label(RichText::new("Example Name").strong());
                    let input = ui.add(
                        TextEdit::singleline(name)
                            .hint_text("Enter example name...")
                            .desired_width(f32::INFINITY),
                    );
                    if std::mem::take(focus) {
                        input.request_focus();
                    }
                    ui.add_space(10.);
                    let valid = !name.trim().is_empty();
                    let mut confirm =
                        valid && input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            confirm |= ui
                                .add_enabled_ui(valid, |ui| dialog_primary(ui, "Rename"))
                                .inner;
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    });
                    if confirm {
                        let (path, index, name) = (path.clone(), *index, name.clone());
                        let expected = (**expected).clone();
                        keep = false;
                        done = Some(Box::new(move |app: &mut App| {
                            app.finish_rename(ctx, &path, index, expected, &name)
                        }));
                    }
                }
                ExampleDialog::Delete {
                    path,
                    index,
                    expected,
                    name,
                } => {
                    dialog_title(ui, "Delete Example");
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        ui.label("Are you sure you want to delete the example ");
                        ui.label(RichText::new(name.as_str()).strong());
                        ui.label("?");
                    });
                    ui.add_space(14.);
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if dialog_danger(ui, "Delete") {
                                let (path, index) = (path.clone(), *index);
                                let expected = (**expected).clone();
                                keep = false;
                                done = Some(Box::new(move |app: &mut App| {
                                    app.finish_delete(ctx, &path, index, expected)
                                }));
                            }
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    });
                }
                ExampleDialog::Unsaved { tab } => {
                    dialog_title(ui, "You have unsaved changes in this example.");
                    ui.add_space(10.);
                    let tab = *tab;
                    ui.horizontal(|ui| {
                        if ui.button("Don't Save").clicked() {
                            keep = false;
                            done =
                                Some(Box::new(move |app: &mut App| app.close_example(tab, false)));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if dialog_primary(ui, "Save") {
                                keep = false;
                                done = Some(Box::new(move |app: &mut App| {
                                    app.c.active_example = tab;
                                    app.save_example_tab(ctx, tab, true);
                                }));
                            }
                            if ui.button("Cancel").clicked() {
                                keep = false;
                            }
                        });
                    });
                }
            }
        });
        if modal.should_close() {
            keep = false;
        }
        if keep && self.example_dialog.is_none() {
            self.example_dialog = Some(dialog);
        }
        if let Some(done) = done {
            done(self);
        }
    }

    pub(super) fn finish_create(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        example: Example,
        edit: bool,
    ) {
        let name = example.name.clone();
        self.example_job(
            ctx,
            path.to_owned(),
            ExampleJob::Created { name, edit },
            Box::new(move |path| {
                bruno_files::change_examples(path, |examples| {
                    examples.push(example);
                    Ok(())
                })
            }),
        );
    }

    /// Rename example `index`, while the file still holds `expected` there.
    pub(super) fn finish_rename(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        index: usize,
        expected: Example,
        name: &str,
    ) {
        let new = name.to_owned();
        self.example_job(
            ctx,
            path.to_owned(),
            ExampleJob::Renamed {
                index,
                name: name.to_owned(),
            },
            Box::new(move |path| {
                bruno_files::change_examples(path, |examples| {
                    check(examples, index, &expected)?;
                    examples[index].name = new;
                    Ok(())
                })
            }),
        );
    }

    /// Delete example `index`, while the file still holds `expected` there.
    pub(super) fn finish_delete(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        index: usize,
        expected: Example,
    ) {
        self.example_job(
            ctx,
            path.to_owned(),
            ExampleJob::Deleted { index },
            Box::new(move |path| {
                bruno_files::change_examples(path, |examples| {
                    check(examples, index, &expected)?;
                    examples.remove(index);
                    Ok(())
                })
            }),
        );
    }
}

fn dialog_title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(16.).strong());
    ui.add_space(4.);
}

fn dialog_primary(ui: &mut Ui, label: &str) -> bool {
    ui.add(
        Button::new(RichText::new(label).color(bg()).strong())
            .fill(accent())
            .stroke(Stroke::NONE)
            .corner_radius(4),
    )
    .clicked()
}

fn dialog_danger(ui: &mut Ui, label: &str) -> bool {
    ui.add(
        Button::new(RichText::new(label).color(bg()).strong())
            .fill(red())
            .stroke(Stroke::NONE)
            .corner_radius(4),
    )
    .clicked()
}

#[cfg(test)]
impl App {
    /// Let every example job finish (tests).
    pub(super) fn wait_examples(&mut self, ctx: &egui::Context) {
        let start = std::time::Instant::now();
        while self.example_busy() {
            assert!(
                start.elapsed() < crate::test_time::scaled(std::time::Duration::from_secs(20)),
                "example jobs timed out"
            );
            self.receive(ctx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// Rename example `index` as the dialog does, expecting what the file
    /// holds now (tests).
    pub(super) fn rename_now(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        index: usize,
        name: &str,
    ) {
        let expected = bruno_files::read_examples(path).unwrap().swap_remove(index);
        self.finish_rename(ctx, path, index, expected, name);
        self.wait_examples(ctx);
    }

    /// Delete example `index` as the dialog does (tests).
    pub(super) fn delete_now(&mut self, ctx: &egui::Context, path: &Path, index: usize) {
        let expected = bruno_files::read_examples(path).unwrap().swap_remove(index);
        self.finish_delete(ctx, path, index, expected);
        self.wait_examples(ctx);
    }
}
