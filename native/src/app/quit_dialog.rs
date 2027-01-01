//! Bruno's quit question (ConfirmAppClose › SaveRequestsModal, SH-030):
//! every unsaved item listed with where it is, Inspect to go there, and
//! Don't Save / Cancel / Save (All).
use super::*;

/// Where an unsaved item's Inspect button goes.
#[derive(Clone, PartialEq)]
pub(super) enum Inspect {
    /// A request tab (by id) of the open collection at the root.
    Tab(PathBuf, u64),
    /// A page of the open collection at the root.
    Page(PathBuf, Page),
    /// An example tab (by index) of the open collection at the root.
    Example(PathBuf, usize),
    /// The Environments section of the collection's settings.
    Environments(PathBuf),
}

/// What quit's Save All still does once the work before it is done, one
/// step after another (as D35's saves): each unsaved new request asks
/// where it goes (Bruno's closeWithSave then leaves the app open), and
/// with none the app quits once every write has landed.
pub(super) enum QuitStep {
    /// Save Request for these new tabs of the collection at the root
    /// (None: no collection open).
    Untitled(Option<PathBuf>, Vec<u64>),
    /// The save dialog of a new WebSocket or gRPC request, on its page.
    Socket(PathBuf, Page),
    /// Quit, unless something is still unsaved.
    Finish,
}

/// One row of the list: Bruno's prefix ("Request: ", "Folder: "…), the
/// name, a request's method and where Inspect goes.
#[derive(Clone, PartialEq)]
pub(super) struct QuitItem {
    pub(super) prefix: &'static str,
    pub(super) name: String,
    pub(super) method: Option<String>,
    pub(super) inspect: Option<Inspect>,
}

fn item(prefix: &'static str, name: impl Into<String>, inspect: Option<Inspect>) -> QuitItem {
    QuitItem {
        prefix,
        name: name.into(),
        method: None,
        inspect,
    }
}

fn stem(name: &str) -> String {
    Path::new(name)
        .file_stem()
        .map_or_else(|| name.to_owned(), |s| s.to_string_lossy().into_owned())
}

enum Choice {
    DontSave,
    Cancel,
    Save,
    Inspect(Inspect),
}

impl App {
    /// The open collection's unsaved items, in Bruno's order: the
    /// collection, its folder, its environments, then the requests.
    fn collection_quit_items(&self) -> Vec<QuitItem> {
        let Some(root) = self.c.root.clone() else {
            return vec![];
        };
        let mut items = vec![];
        let c = &self.c;
        if c.settings.dirty() || c.config_page.dirty() || c.collection_auth.dirty() {
            items.push(item(
                "Collection: ",
                c.sidebar.tree.title.clone(),
                Some(Inspect::Page(root.clone(), Page::Overview)),
            ));
        }
        if let Some(folder) = c.folder.as_ref().filter(|f| f.dirty()) {
            items.push(item(
                "Folder: ",
                self.folder_title(&folder.dir),
                Some(Inspect::Page(root.clone(), Page::Folder)),
            ));
        }
        let environments = Some(Inspect::Environments(root.clone()));
        if c.env_editor.dirty() {
            let name = c.env_editor.viewing().map(stem).unwrap_or_default();
            items.push(item("Collection Environment: ", name, environments.clone()));
        }
        if c.dotenv_pane.dirty() {
            let name = c.dotenv_pane.open_name().unwrap_or(".env");
            items.push(item("Collection Environment: ", name, environments.clone()));
        }
        if c.manager
            .as_ref()
            .is_some_and(crate::dotenv::Manager::dirty)
        {
            items.push(item("Collection Environment: ", ".env", None));
        }
        for tab in c.tabs.iter().filter(|tab| tab.dirty) {
            items.push(QuitItem {
                prefix: "Request: ",
                name: tab.request.name.clone(),
                method: Some(tab.request.method.clone()),
                inspect: Some(Inspect::Tab(root.clone(), tab.id)),
            });
        }
        for (i, page) in c.examples.iter().enumerate().filter(|(_, p)| p.dirty()) {
            items.push(item(
                "Request: ",
                page.title(),
                Some(Inspect::Example(root.clone(), i)),
            ));
        }
        if c.ws.is_dirty() {
            items.push(QuitItem {
                prefix: "Request: ",
                name: c.ws.doc.name().to_owned(),
                method: Some("WS".into()),
                inspect: Some(Inspect::Page(root.clone(), Page::WebSocket)),
            });
        }
        if c.grpc.dirty() {
            items.push(QuitItem {
                prefix: "Request: ",
                name: c.grpc.doc.name().to_owned(),
                method: Some("gRPC".into()),
                inspect: Some(Inspect::Page(root.clone(), Page::Grpc)),
            });
        }
        if c.git.as_ref().is_some_and(GitPanel::editing_conflict) {
            items.push(item(
                "Git conflict: ",
                c.sidebar.tree.title.clone(),
                Some(Inspect::Page(root, Page::Git)),
            ));
        }
        items
    }

    /// Everything the quit question lists: the open collections' items,
    /// the global environment, API specs, and what only Bruno Native
    /// keeps (the workspace's Docs, a mock response, other workspaces).
    pub(super) fn quit_items(&mut self) -> Vec<QuitItem> {
        let mut items = vec![];
        self.each_collection(|app| items.extend(app.collection_quit_items()));
        if self.global.editor.dirty() {
            let name = self.global.editor.viewing().map(stem).unwrap_or_default();
            items.push(item("Global Environment: ", name, None));
        }
        if self.global.dotenv.dirty() {
            let name = self.global.dotenv.open_name().unwrap_or(".env").to_owned();
            items.push(item("Global Environment: ", name, None));
        }
        for name in self.api_specs.dirty_names() {
            items.push(item("API Spec: ", name, None));
        }
        if self.mocks.any_page_dirty() {
            items.push(item("Mock Response: ", "", None));
        }
        if self.docs_draft_of(&self.workspace) {
            items.push(item("Workspace Docs: ", self.workspace_name(), None));
        }
        let parked_globals = self
            .parked_globals
            .values()
            .any(env_space::GlobalEnvs::dirty);
        if parked_globals || self.parked_workspace_drafts() {
            items.push(item("Other workspaces", "", None));
        }
        items
    }

    fn workspace_name(&self) -> String {
        crate::workspaces::read(&self.workspace)
            .ok()
            .and_then(|c| c.name)
            .unwrap_or_default()
    }

    /// Bruno's SaveRequestsModal for the quit flow.
    pub(super) fn quit_dialog(&mut self, ctx: &egui::Context) {
        // Listed once per question: finding them swaps every collection in.
        if self.quit_list.is_none() {
            self.quit_list = Some(self.quit_items());
        }
        let items = self.quit_list.clone().unwrap_or_default();
        let count = items.len();
        let mut choice = None;
        Modal::new(Id::new("quit-unsaved")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.label(RichText::new("Unsaved changes").size(15.).strong());
            ui.add_space(8.);
            crate::theme::hold_on(ui, 30., accent());
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.label("Do you want to save the changes you made to the following ");
                ui.label(RichText::new(count.to_string()).strong());
                ui.label(if count == 1 { " item?" } else { " items?" });
            });
            ui.add_space(8.);
            ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                for entry in &items {
                    ui.horizontal(|ui| {
                        if let Some(method) = &entry.method {
                            ui.label(RichText::new(method).size(11.).color(method_color(method)));
                        }
                        ui.label(format!("{}{}", entry.prefix, entry.name));
                        if let Some(inspect) = &entry.inspect {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if Icon::ChevronsRight.button(ui, "Inspect tab").clicked() {
                                    choice = Some(Choice::Inspect(inspect.clone()));
                                }
                            });
                        }
                    });
                }
            });
            ui.add_space(14.);
            ui.horizontal(|ui| {
                let dont = Button::new(RichText::new("Don't Save").color(on_accent()).strong())
                    .fill(red())
                    .stroke(Stroke::NONE)
                    .corner_radius(4);
                if ui.add(dont).clicked() {
                    choice = Some(Choice::DontSave);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if count > 1 { "Save All" } else { "Save" };
                    let save = Button::new(RichText::new(label).color(bg()).strong())
                        .fill(accent())
                        .stroke(Stroke::NONE)
                        .corner_radius(4);
                    if ui.add(save).clicked() {
                        choice = Some(Choice::Save);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(Choice::Cancel);
                    }
                });
            });
        });
        // Escape is the modal's Cancel.
        if choice.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            choice = Some(Choice::Cancel);
        }
        if choice.is_some() {
            self.quit_list = None;
        }
        match choice {
            None => {}
            Some(Choice::Cancel) => self.confirm = None,
            Some(Choice::DontSave) => {
                if let Some(action) = self.confirm.take() {
                    self.perform(ctx, action);
                }
            }
            Some(Choice::Inspect(target)) => {
                self.confirm = None;
                self.inspect(target);
            }
            Some(Choice::Save) => {
                self.confirm = None;
                self.save_and_quit(ctx);
            }
        }
    }

    /// Bruno's goToTab: bring the item's collection and its tab up.
    pub(super) fn inspect(&mut self, target: Inspect) {
        let root = match &target {
            Inspect::Tab(root, _)
            | Inspect::Page(root, _)
            | Inspect::Example(root, _)
            | Inspect::Environments(root) => root.clone(),
        };
        if let Some(i) = self.collection_index(&root) {
            self.activate(i);
        }
        match target {
            Inspect::Tab(_, id) => {
                if let Some(i) = self.c.tabs.iter().position(|tab| tab.id == id) {
                    self.c.active = i;
                    self.c.page = Page::Requests;
                }
            }
            Inspect::Page(_, page) => {
                if page == Page::Git {
                    self.show_git();
                } else {
                    self.c.page = page;
                }
            }
            Inspect::Example(_, i) => {
                if i < self.c.examples.len() {
                    self.c.active_example = i;
                    self.c.page = Page::Example;
                }
            }
            Inspect::Environments(_) => {
                self.c.page = Page::Overview;
                self.c.collection_section = super::collection::Section::Environments;
            }
        }
    }

    /// Bruno's closeWithSave: write every draft that can be written here
    /// (request files off the UI thread); then each unsaved new request,
    /// in every collection, asks where it goes and the app stays open (as
    /// in Bruno); with none, the app quits once the writes have landed,
    /// unless something only its own page saves is left.
    pub(super) fn save_and_quit(&mut self, ctx: &egui::Context) {
        let mut failed = false;
        let mut asks = std::collections::VecDeque::new();
        let mut sockets = vec![];
        self.each_collection(|app| {
            let drafts = app.drafts();
            if drafts.count() > drafts.transient.len() + drafts.unsaveable.len() {
                failed |= !app.save_drafts(Some(ctx));
                if let Some(root) = app.c.root.clone() {
                    app.scan(ctx, root);
                }
            }
            let ids: Vec<u64> = drafts.transient.iter().map(|(id, _)| *id).collect();
            if !ids.is_empty() {
                asks.push_back(QuitStep::Untitled(app.c.root.clone(), ids));
            }
            if let Some(root) = &app.c.root {
                for (page, _) in &drafts.new_sockets {
                    sockets.push(QuitStep::Socket(root.clone(), *page));
                }
            }
        });
        if self.global.editor.dirty() {
            let saved = self.with_space(env_space::Space::Global, |app| {
                app.c.env_editor.save(&mut app.toasts)
            });
            failed |= !saved;
        }
        if self.global.dotenv.dirty() {
            let saved = self.with_space(env_space::Space::Global, |app| {
                app.save_dotenv();
                !app.c.dotenv_pane.dirty()
            });
            failed |= !saved;
        }
        if failed {
            self.toasts.error("Failed to save drafts!");
            return;
        }
        asks.extend(sockets);
        if asks.is_empty() {
            asks.push_back(QuitStep::Finish);
        }
        self.quit_steps = asks;
        self.quit_step = None;
        self.run_quit_steps(ctx);
    }

    /// Run quit's next step once nothing before it is still on its way:
    /// a Save Request or save dialog answered, the writes landed. A save
    /// cancelled ends the steps (the app stays open).
    pub(super) fn run_quit_steps(&mut self, ctx: &egui::Context) {
        if self.quit_steps.is_empty() && self.quit_step.is_none() {
            return;
        }
        let dialog = ["ws-save-request", "grpc-save-request"]
            .iter()
            .any(|id| crate::picker::is_open::<FileAction>(ctx, Id::new(*id)));
        if dialog || self.untitled.is_some() || self.file_pending || self.saves > 0 {
            return;
        }
        if let Some(QuitStep::Socket(root, page)) = self.quit_step.take() {
            let unsaved = self
                .in_collection(&root, |app| match page {
                    Page::Grpc => app.c.grpc.dirty() && app.c.grpc.doc.path.is_none(),
                    _ => app.c.ws.is_dirty() && app.c.ws.doc.path.is_none(),
                })
                .unwrap_or(false);
            if unsaved {
                self.quit_steps.clear();
                return;
            }
        }
        let Some(step) = self.quit_steps.pop_front() else {
            return;
        };
        match step {
            QuitStep::Untitled(root, ids) => {
                let then = untitled_save::Then::Save;
                let started = match root {
                    Some(root) => self
                        .in_collection(&root, |app| app.save_untitled(ctx, ids, then, false))
                        .unwrap_or(false),
                    None => self.save_untitled(ctx, ids, then, false),
                };
                if !started {
                    self.quit_steps.clear();
                }
            }
            QuitStep::Socket(root, page) => {
                if let Some(i) = self.collection_index(&root) {
                    self.activate(i);
                }
                if self.c.root.as_deref() != Some(root.as_path()) {
                    self.quit_steps.clear();
                    return;
                }
                self.c.page = page;
                if page == Page::Grpc {
                    self.c.grpc.request_save(ctx, Some(&root));
                } else {
                    self.c.ws.request_save(ctx, Some(&root));
                }
                self.quit_step = Some(QuitStep::Socket(root, page));
            }
            QuitStep::Finish => {
                if self.any_drafts() {
                    self.toasts
                        .error("Save or discard the remaining changes on their own pages first");
                } else {
                    self.perform(ctx, Confirm::Quit);
                }
            }
        }
    }
}
