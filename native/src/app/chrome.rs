use super::{
    tab_close::{self, CloseScope},
    *,
};

impl App {
    fn network_settings(&mut self) {
        match crate::network::Editor::new(self.c.root.as_deref()) {
            Ok(editor) => self.network = Some(editor),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    pub(super) fn show_git(&mut self) {
        if let Some(root) = &self.c.root {
            self.c.page = Page::Git;
            if let Some(panel) = &mut self.c.git {
                panel.refresh();
            } else {
                self.c.git = Some(GitPanel::new(root.clone()));
            }
        }
    }

    /// Bruno's "Clone a collection from Git": the Clone Git Repository
    /// dialog, cloning into the default location from Preferences.
    pub(super) fn clone_from_git(&mut self) {
        let location = self.prefs.app.general.default_location.clone();
        self.git_clone = Some(bruno_git::CloneDialog::new(location));
    }

    pub(super) fn git_clone_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.git_clone else {
            return;
        };
        // What it clones opens in the workspace it was started in.
        if self.workspace_ui.clone_origin.is_none() {
            self.workspace_ui.clone_origin = Some(self.workspace.clone());
        }
        if let Some(dir) = crate::picker::answer::<PathBuf>(ctx, Id::new("clone-location")) {
            dialog.set_location(&dir);
        }
        let event = dialog.show(ctx);
        for text in dialog.take_toasts() {
            self.toasts.success(text);
        }
        match event {
            Some(bruno_git::CloneEvent::Browse) => {
                let picker = rfd::FileDialog::new().set_title("Clone to location");
                crate::picker::open(ctx, Id::new("clone-location"), move || picker.pick_folder());
            }
            Some(bruno_git::CloneEvent::Close) => {
                self.git_clone = None;
                self.workspace_ui.clone_origin = None;
            }
            Some(bruno_git::CloneEvent::Open(paths)) => {
                self.git_clone = None;
                // Every ticked collection joins the sidebar; the first
                // comes up.
                let origin = self.workspace_ui.clone_origin.take();
                self.open_in_workspace(ctx, origin, paths);
            }
            None => {}
        }
    }

    // Preserve each scope's commit message and selection. A workspace stays
    // reachable while resolving a conflict in its own workspace.yml.
    pub(super) fn git_scope(&mut self, ui: &mut Ui) {
        let (Some(root), Some(panel)) = (&self.c.root, &self.c.git) else {
            return;
        };
        let at_collection = root == panel.root();
        let workspace = if at_collection {
            self.c
                .other_git
                .as_ref()
                .map(GitPanel::root)
                .or_else(|| self.workspace_root())
        } else {
            Some(panel.root())
        };
        let Some(workspace) = workspace else { return };
        let mut switch = false;
        ui.add_enabled_ui(!panel.busy() && !panel.dialog_open(), |ui| {
            ui.horizontal(|ui| {
                if tab(ui, "Collection", at_collection)
                    .on_hover_text(root.display().to_string())
                    .clicked()
                    && !at_collection
                {
                    switch = true;
                }
                if tab(ui, "Workspace", !at_collection)
                    .on_hover_text(workspace.display().to_string())
                    .clicked()
                    && at_collection
                {
                    switch = true;
                }
            });
        });
        if switch {
            let workspace = workspace.to_owned();
            let next = match self.c.other_git.take() {
                Some(mut saved) => {
                    saved.refresh();
                    saved
                }
                None if at_collection => GitPanel::new(workspace),
                None => GitPanel::new(root.clone()),
            };
            self.c.other_git = self.c.git.replace(next);
        }
    }

    /// The open collection's runner, made on first use.
    fn runner(&mut self) -> Option<&mut Runner> {
        let root = self.c.root.as_ref()?;
        Some(
            self.c
                .runner
                .get_or_insert_with(|| Runner::new(root, &self.c.sidebar.tree)),
        )
    }

    /// Open the Runner tab, as Bruno's collection "Run".
    pub(super) fn run_collection(&mut self, _ctx: &egui::Context) {
        if self.runner().is_some() {
            self.c.runner_tab = true;
            self.c.page = Page::Runner;
        }
    }

    /// Bruno's folder "Run": the "Collection Runner" dialog for the folder.
    pub(super) fn run_folder(&mut self, ctx: &egui::Context, folder: Option<&Path>) {
        match folder {
            Some(folder) => {
                if let Some(runner) = self.runner() {
                    runner.open_folder_dialog(folder);
                }
            }
            None => self.run_collection(ctx),
        }
    }

    pub(super) fn close_runner_tab(&mut self) {
        self.c.runner_tab = false;
        if self.c.page == Page::Runner {
            self.c.page = if self.c.tabs[self.c.active].empty() {
                Page::Overview
            } else {
                Page::Requests
            };
        }
    }

    /// Keep the runner of the collection being left and take the next
    /// one's, as Bruno keeps a runner per collection for the session. The
    /// last few keep their results; older ones keep only their settings.
    pub(super) fn switch_runner(&mut self, next: &Path) {
        if let (Some(root), Some(runner)) = (self.c.root.clone(), self.c.runner.take()) {
            self.park_runner(root, runner);
        }
        self.c.runner = self
            .runners
            .iter()
            .position(|(root, _)| root == next)
            .map(|i| self.runners.remove(i).1);
        self.c.runner_tab = false;
        if self.c.page == Page::Runner {
            self.c.page = Page::Overview;
        }
    }

    /// Keep the runner of a collection that is closing (or switched
    /// away from) for its next open. The last few keep their results;
    /// older ones keep only their settings.
    pub(super) fn park_runner(&mut self, root: PathBuf, mut runner: Runner) {
        const KEEP_RESULTS: usize = 3;
        runner.cancel();
        self.runners.retain(|(parked, _)| *parked != root);
        self.runners.push((root, runner));
        let older = self.runners.len().saturating_sub(KEEP_RESULTS);
        for (_, runner) in &mut self.runners[..older] {
            runner.forget_results();
        }
    }

    fn menu(&mut self, ui: &mut Ui) {
        if ui.button("Open collection…").clicked() {
            self.choose(ui.ctx());
        }
        if ui.button("Import collection…").clicked() {
            self.open_collection_import();
        }
        if ui.button("Clone a collection from Git").clicked() {
            self.clone_from_git();
        }
        if ui.button("New request").clicked() {
            self.new_tab();
        }
        if ui
            .button("New request from cURL…")
            .on_hover_text("Paste a cURL command to create a request")
            .clicked()
        {
            self.curl.open_with(None);
        }
        for (page, label) in [
            (Page::Requests, "Requests"),
            (Page::WebSocket, "WebSocket"),
            (Page::Grpc, "gRPC"),
        ] {
            if ui.selectable_label(self.c.page == page, label).clicked() {
                self.c.page = page;
            }
        }
        ui.separator();
        if self.c.root.is_some() {
            if ui.button("Run collection").clicked() {
                self.run_collection(ui.ctx());
            }
            if ui.button("Git").clicked() {
                self.show_git();
            }
            // Bruno's settings menu offers OpenAPI only before it is set
            // up; then the header's own icon opens it.
            if !self.openapi_configured() && ui.button("OpenAPI").clicked() {
                self.open_openapi_sync();
            }
            // Bruno's "Switch to File Mode" / "Switch to Code Mode".
            let label = if self.c.file_mode {
                "Switch to Code Mode"
            } else {
                "Switch to File Mode"
            };
            if ui.button(label).clicked() {
                self.toggle_file_mode();
            }
            if ui.button("Refresh collection").clicked() {
                self.scan(ui.ctx(), self.c.root.clone().unwrap());
            }
        }
        if ui.button("Network").clicked() {
            self.network_settings();
        }
        if ui.button("Preferences").clicked() {
            self.open_preferences(crate::prefs::Tab::General);
        }
    }

    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.set_height(36.);
            ui.add_space(3.);
            let menu = Icon::Menu.button(ui, "Menu");
            Popup::menu(&menu).width(180.).show(|ui| {
                self.menu(ui);
                self.app_menu(ui);
            });
            if Icon::Home.button(ui, "Home").clicked() {
                self.workspace_ui.manage = false;
                self.workspace_ui.home = Some(super::workspace_ui::Home::Overview);
            }
            // Bruno's workspace dropdown (B14b).
            let active = self.active_workspace();
            let name = RichText::new(active.display_name()).size(13.);
            let name = if active.name.as_deref().is_none_or(str::is_empty) {
                name.italics().color(muted())
            } else {
                name
            };
            let workspace = ui
                .add(Button::new(name).frame(false))
                .on_hover_text(active.path.display().to_string());
            let center = ui.allocate_space(vec2(12., 14.)).1.center();
            Icon::ChevronDown.paint(ui, center, 13., muted());
            Popup::menu(&workspace)
                .width(240.)
                .show(|ui| self.workspace_menu(ui));
            let center = ui.max_rect().center();
            ui.painter().image(
                self.logo.id(),
                Rect::from_center_size(center - vec2(24., 0.), vec2(16., 16.)),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                bg(),
            );
            ui.painter().text(
                center + vec2(12., 0.),
                Align2::CENTER_CENTER,
                "Bruno",
                bold(13.),
                ink(),
            );
            // Bruno's titlebar actions: sidebar, devtools, response layout.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(7.);
                // Bruno's ResponseLayoutToggle: one button that flips the
                // orientation (kept in the preferences).
                let (icon, tip) = if self.stacked {
                    (Icon::LayoutColumns, "Switch to horizontal layout")
                } else {
                    (Icon::LayoutRows, "Switch to vertical layout")
                };
                if icon.button(ui, tip).clicked() {
                    self.stacked = !self.stacked;
                }
                self.devtools_toggle(ui);
                let label = if self.hide_sidebar {
                    "Show sidebar"
                } else {
                    "Hide sidebar"
                };
                if sidebar_toggle(ui, label, self.hide_sidebar).clicked() {
                    self.hide_sidebar = !self.hide_sidebar;
                }
            });
        });
    }

    pub(super) fn footer(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.set_height(24.);
            ui.add_space(10.);
            if Icon::Settings.button(ui, "Preferences").clicked() {
                self.open_preferences(crate::prefs::Tab::General);
            }
            self.theme_dropdown(ui);
            self.github_button(ui);
            if self.c.root.is_some() {
                if Icon::GitBranch.button(ui, "Git").clicked() {
                    self.show_git();
                }
                if Icon::Refresh.button(ui, "Refresh collection").clicked() {
                    self.scan(ui.ctx(), self.c.root.clone().unwrap());
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.);
                ui.label(
                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                        .size(12.)
                        .color(muted()),
                );
                ui.add_space(12.);
                self.status_tools(ui);
                if flat(ui, "Network").clicked() {
                    self.network_settings();
                }
                let pos = ui.allocate_space(vec2(12., 14.)).1.center();
                Icon::World.paint(ui, pos, 15., muted());
                if self.c.root.is_some() {
                    if flat(ui, "Git").clicked() {
                        self.show_git();
                    }
                    let pos = ui.allocate_space(vec2(12., 14.)).1.center();
                    Icon::GitBranch.paint(ui, pos, 15., muted());
                }
                // Bruno's status bar "Search": the Global Search modal (B23).
                if flat(ui, "Search").on_hover_text("Global Search").clicked() {
                    self.open_global_search();
                }
                let pos = ui.allocate_space(vec2(12., 14.)).1.center();
                Icon::Search.paint(ui, pos, 15., muted());
            });
        });
    }

    pub(super) fn collection_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.set_height(44.);
            ui.add_space(20.);
            let pos = ui.allocate_space(vec2(18., 18.)).1.center();
            Icon::Box.paint(ui, pos, 18., ink());
            let workspace_name = self.active_workspace().display_name().to_owned();
            let name = if self.c.root.is_some() {
                &self.c.sidebar.tree.title
            } else {
                &workspace_name
            };
            let w = (ui.available_width() - 492.).clamp(76., 146.);
            let name = ui
                .scope(|ui| {
                    ui.set_max_width(w);
                    ui.add(
                        Label::new(RichText::new(name).size(13.))
                            .truncate()
                            .sense(Sense::click())
                            .selectable(false),
                    )
                })
                .inner;
            if name.clicked() {
                self.c.page = Page::Overview;
            }
            let trigger = Icon::ChevronDown.button(ui, "Collection menu");
            Popup::menu(&trigger).show(|ui| self.menu(ui));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(10.);
                if self.c.root.is_none() {
                    if ui.button("Open collection").clicked() {
                        self.choose(ui.ctx());
                    }
                    self.environment_selector(ui);
                    return;
                }
                self.select_environment(ui);
                let more = Icon::Dots.button(ui, "More actions");
                Popup::menu(&more).width(180.).show(|ui| self.menu(ui));
                let shield = if self.c.selection.modules {
                    Icon::ShieldOff
                } else {
                    Icon::ShieldCheck
                };
                let mode = shield.button(ui, "Script permissions");
                Popup::menu(&mode).width(220.).show(|ui| {
                    ui.label(RichText::new("JavaScript Sandbox").strong().color(ink()));
                    ui.separator();
                    let mut modules = self.c.selection.modules;
                    if ui
                        .checkbox(&mut modules, "Collection modules")
                        .on_hover_text("Allow local CommonJS and JSON modules for this collection")
                        .changed()
                    {
                        self.set_sandbox_mode(modules);
                    }
                });
                self.variables_toggle(ui);
                if Icon::Run.button(ui, "Run collection").clicked() {
                    self.run_collection(ui.ctx());
                }
                if ui.available_width() > 28. && Icon::GitBranch.button(ui, "Git").clicked() {
                    self.show_git();
                }
                if ui.available_width() > 28. {
                    self.openapi_header_icon(ui);
                }
                if ui.available_width() > 120. {
                    self.migrate_pill(ui);
                }
            });
        });
    }

    /// The request tab context menu (Bruno's RequestTabMenu).
    fn tab_menu(&mut self, ui: &mut Ui, index: usize, menu: &mut Option<TabCommand>) {
        ui.set_min_width(200.);
        let count = self.c.tabs.len();
        let tab = &self.c.tabs[index];
        let shortcut = |key, shift: bool| {
            let modifiers = if shift {
                Modifiers::COMMAND | Modifiers::SHIFT
            } else {
                Modifiers::COMMAND
            };
            ui.ctx()
                .format_shortcut(&KeyboardShortcut::new(modifiers, key))
        };
        let active = self.c.page == Page::Requests && self.c.active == index;
        let items = [
            (
                "New Request",
                TabCommand::NewRequest,
                true,
                active.then(|| shortcut(Key::N, false)),
            ),
            (
                "Clone Request",
                TabCommand::Clone,
                tab.file.is_some() && self.c.root.is_some(),
                None,
            ),
            ("Revert Changes", TabCommand::Revert, tab.dirty, None),
            (
                "Close",
                TabCommand::Close,
                true,
                active.then(|| shortcut(Key::W, false)),
            ),
            ("Close Others", TabCommand::CloseOthers, count > 1, None),
            ("Close to the Left", TabCommand::CloseLeft, index > 0, None),
            (
                "Close to the Right",
                TabCommand::CloseRight,
                index + 1 < count,
                None,
            ),
            ("Close Saved", TabCommand::CloseSaved, true, None),
            (
                "Close All",
                TabCommand::CloseAll,
                true,
                Some(shortcut(Key::W, true)),
            ),
        ];
        for (label, command, enabled, keys) in items {
            let mut button = Button::new(label);
            if let Some(keys) = keys {
                button = button.shortcut_text(keys);
            }
            if ui.add_enabled(enabled, button).clicked() {
                *menu = Some(command);
            }
        }
    }

    fn tab_command(&mut self, ctx: &egui::Context, index: usize, command: TabCommand) {
        let scope = match command {
            TabCommand::NewRequest => {
                let dir = self.c.tabs[index]
                    .path()
                    .and_then(Path::parent)
                    .map(Path::to_owned)
                    .or_else(|| self.c.root.clone());
                match dir {
                    Some(dir) if self.c.root.is_some() => self.new_request_dialog(dir),
                    _ => self.new_tab(),
                }
                return;
            }
            TabCommand::Clone => {
                // The clone takes the tab's unsaved edits, like Bruno.
                if let Some(path) = self.c.tabs[index].path().map(Path::to_owned) {
                    self.clone_dialog(path, false);
                }
                return;
            }
            TabCommand::Revert => return self.revert(index),
            TabCommand::Close => return self.close_tab(ctx, self.c.tabs[index].id),
            TabCommand::CloseOthers => CloseScope::Others,
            TabCommand::CloseLeft => CloseScope::Left,
            TabCommand::CloseRight => CloseScope::Right,
            TabCommand::CloseSaved => CloseScope::Saved,
            TabCommand::CloseAll => CloseScope::All,
        };
        let dirty: Vec<bool> = self.c.tabs.iter().map(|tab| tab.dirty).collect();
        let ids = tab_close::tabs_to_close(scope, index, &dirty)
            .into_iter()
            .map(|i| self.c.tabs[i].id)
            .collect();
        self.close_tabs(ctx, ids)
    }

    /// Bruno's SaveRequestsModal for closing tabs with unsaved changes.
    pub(super) fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        let Some(Confirm::CloseTabs(ids)) = &self.confirm else {
            return;
        };
        let ids = ids.clone();
        let unsaved: Vec<(u64, String, String)> = self
            .c
            .tabs
            .iter()
            .filter(|tab| tab.dirty && ids.contains(&tab.id))
            .map(|tab| (tab.id, tab.request.method.clone(), tab.request.name.clone()))
            .collect();
        let mut choice = None;
        // Bruno's ConfirmRequestClose for one tab's own close.
        let single = match (&unsaved[..], self.close_one) {
            ([(id, _, name)], Some(one)) if ids == [one] && *id == one => Some(name.clone()),
            _ => None,
        };
        if let Some(name) = single {
            Modal::new(Id::new("unsaved-tab")).show(ctx, |ui| {
                ui.set_width(440.);
                ui.label(RichText::new("Unsaved changes").size(15.).strong());
                ui.add_space(8.);
                crate::theme::hold_on(ui, 30., accent());
                ui.add_space(8.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    ui.label("You have unsaved changes in request ");
                    ui.label(RichText::new(&name).strong());
                    ui.label(".");
                });
                ui.add_space(14.);
                ui.horizontal(|ui| {
                    let dont = Button::new(RichText::new("Don't Save").color(on_accent()).strong())
                        .fill(red())
                        .stroke(Stroke::NONE)
                        .corner_radius(4);
                    if ui.add(dont).clicked() {
                        choice = Some(Unsaved::DontSave);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let save = Button::new(RichText::new("Save").color(bg()).strong())
                            .fill(accent())
                            .stroke(Stroke::NONE)
                            .corner_radius(4);
                        if ui.add(save).clicked() {
                            choice = Some(Unsaved::Save);
                        }
                        if ui.button("Cancel").clicked() {
                            choice = Some(Unsaved::Cancel);
                        }
                    });
                });
            });
        } else {
            self.unsaved_list(ctx, &unsaved, &mut choice);
        }
        let Some(choice) = choice else { return };
        self.confirm = None;
        self.close_one = None;
        match choice {
            Unsaved::Cancel => {}
            Unsaved::DontSave => self.close_now(&ids, true),
            Unsaved::Inspect(id) => {
                if let Some(i) = self.c.tabs.iter().position(|tab| tab.id == id) {
                    self.c.active = i;
                    self.c.page = Page::Requests;
                }
            }
            Unsaved::Save => self.save_and_close(ctx, ids),
        }
    }

    /// Bruno's SaveRequestsModal: the unsaved tabs among those closing.
    fn unsaved_list(
        &mut self,
        ctx: &egui::Context,
        unsaved: &[(u64, String, String)],
        choice: &mut Option<Unsaved>,
    ) {
        let count = unsaved.len();
        Modal::new(Id::new("unsaved-tabs")).show(ctx, |ui| {
            ui.set_width(440.);
            crate::theme::hold_on(ui, 26., accent());
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.label("Do you want to save the changes you made to the following ");
                ui.label(RichText::new(count.to_string()).strong());
                ui.label(if count == 1 { " item?" } else { " items?" });
            });
            ui.add_space(6.);
            ScrollArea::vertical().max_height(180.).show(ui, |ui| {
                for (id, method, name) in unsaved {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(method.as_str())
                                .size(11.)
                                .color(method_color(method)),
                        );
                        ui.label(format!("Request: {name}"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if Icon::ChevronsRight.button(ui, "Inspect tab").clicked() {
                                *choice = Some(Unsaved::Inspect(*id));
                            }
                        });
                    });
                }
            });
            ui.add_space(12.);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        Button::new(RichText::new("Don't Save").color(on_accent()).strong())
                            .fill(red())
                            .stroke(Stroke::NONE)
                            .corner_radius(4),
                    )
                    .clicked()
                {
                    *choice = Some(Unsaved::DontSave);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if count > 1 { "Save All" } else { "Save" };
                    if ui
                        .add(
                            Button::new(RichText::new(label).color(bg()).strong())
                                .fill(accent())
                                .stroke(Stroke::NONE)
                                .corner_radius(4),
                        )
                        .clicked()
                    {
                        *choice = Some(Unsaved::Save);
                    }
                    if ui.button("Cancel").clicked() {
                        *choice = Some(Unsaved::Cancel);
                    }
                });
            });
        });
    }

    /// Bruno's revealTabInSidebar: open the collection and the folders
    /// above `path` (an example's request shows its examples too) and
    /// scroll its row into view.
    pub(super) fn reveal_in_sidebar(&mut self, path: &Path) {
        self.c.sidebar.reveal(path);
        if self.c.page == Page::Example {
            self.c.sidebar.show_examples(path);
        }
        self.shell.reveal = Some(path.to_owned());
    }

    /// A new unsaved request of `kind` (the "+" menu's labels): HTTP and
    /// GraphQL open a tab; gRPC and WebSocket, which are pages of their
    /// own here, show that page.
    pub(super) fn new_transient(&mut self, kind: &str) {
        match kind {
            "GraphQL" => {
                self.new_tab();
                let tab = self.c.tabs.last_mut().expect("the new tab");
                tab.request.method = "POST".into();
                tab.request.body_type = "graphql".into();
                tab.section = Section::Body;
            }
            "gRPC" => self.c.page = Page::Grpc,
            "WebSocket" => self.c.page = Page::WebSocket,
            _ => self.new_tab(),
        }
    }

    /// The close question's Save: save the tabs' changes, then close them.
    /// Untitled requests are asked where to go off the UI thread, one
    /// after the other (two or more first on the "Unsaved Transient
    /// Requests" list); the tabs close once all are saved (D35).
    pub(super) fn save_and_close(&mut self, ctx: &egui::Context, ids: Vec<u64>) {
        let mut close = ids;
        let mut saved = false;
        let mut untitled = Vec::new();
        let unsaved: Vec<(u64, String)> = self
            .c
            .tabs
            .iter()
            .filter(|tab| tab.dirty && close.contains(&tab.id))
            .map(|tab| (tab.id, tab.request.name.clone()))
            .collect();
        for (id, name) in unsaved {
            match self.save_now(id) {
                Ok(true) => saved = true,
                Ok(false) => untitled.push(id),
                Err(error) => {
                    close.retain(|i| *i != id);
                    self.toasts
                        .error(format!("Save failed — {name}: {error:#}"));
                }
            }
        }
        if !untitled.is_empty() {
            self.save_untitled(ctx, untitled, untitled_save::Then::Close(close), saved);
            return;
        }
        self.close_now(&close, true);
        if saved {
            if let Some(root) = self.c.root.clone() {
                self.scan(ctx, root);
            }
        }
    }

    pub(super) fn strip(&mut self, ui: &mut Ui) {
        let mut close = None;
        let mut menu = None;
        let mut drag_to: Option<(u64, usize)> = None;
        let mut reveal = None;
        // Bruno scrolls the active tab into view when it changes.
        let shown = (
            self.c.page,
            if self.c.page == Page::Requests {
                self.c.tabs[self.c.active].id
            } else {
                self.c.active_example as u64
            },
        );
        let follow = self.strip.shown != Some(shown);
        self.strip.shown = Some(shown);
        let overflow = self.strip.overflow;
        let mut slide = std::mem::take(&mut self.strip.slide);
        let scroll_to = self.strip.scroll_to.take();
        // The active chip's span in the strip's content, when it changed.
        let mut active_span: Option<(f32, f32)> = None;
        let bar = ui.horizontal(|ui| {
            ui.set_height(36.);
            ui.spacing_mut().item_spacing.x = 4.;
            ui.add_space(12.);
            // Bruno's scroll chevrons, only while the tabs overflow.
            if overflow && Icon::ChevronLeft.button(ui, "Left Chevron").clicked() {
                slide -= 120.;
            }
            let reserve = 34. + if overflow { 26. } else { 0. };
            let mut area = ScrollArea::horizontal()
                .id_salt("strip")
                .max_width((ui.available_width() - reserve).max(40.))
                .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden);
            if slide != 0. {
                area = area.horizontal_scroll_offset((self.strip.offset + slide).max(0.));
            } else if let Some(x) = scroll_to {
                area = area.horizontal_scroll_offset(x);
            }
            let strip = area.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(36.);
                    ui.spacing_mut().item_spacing.x = 4.;
                    let content_left = ui.cursor().min.x;
                    let mut follow_chip = |rect: Rect| {
                        active_span =
                            Some((rect.left() - content_left, rect.right() - content_left));
                    };
                    if self.c.root.is_some()
                        && request_tab(ui, "", "Collection", self.c.page == Page::Overview, false).0
                    {
                        self.c.page = Page::Overview;
                    }
                    for i in 0..self.c.tabs.len() {
                        let t = &self.c.tabs[i];
                        if t.empty() && self.c.page != Page::Requests && self.c.tabs.len() == 1 {
                            continue;
                        }
                        let (clicked, closed, response) = tab_chip(
                            ui,
                            Some(&t.request.method),
                            &t.request.name,
                            self.c.page == Page::Requests && self.c.active == i,
                            t.dirty,
                            t.preview,
                        );
                        // Bruno's double click on a tab keeps it.
                        if response.double_clicked() || response.triple_clicked() {
                            self.c.tabs[i].preview = false;
                        }
                        // Bruno's DraggableTab: the dragged tab takes the
                        // place of the tab it is dragged over. egui's
                        // drag-and-drop payload ends with the drag (release
                        // or Escape), so it never outlives it.
                        let tab_id = self.c.tabs[i].id;
                        response.dnd_set_drag_payload(TabDrag(tab_id));
                        if let Some(dragged) = response.dnd_hover_payload::<TabDrag>() {
                            if dragged.0 != tab_id && ui.input(|i| i.pointer.primary_down()) {
                                drag_to = Some((dragged.0, i));
                            }
                        }
                        let mut command = None;
                        response.context_menu(|ui| self.tab_menu(ui, i, &mut command));
                        if let Some(command) = command {
                            menu = Some((i, command));
                        }
                        let active = self.c.page == Page::Requests && self.c.active == i;
                        if active && follow {
                            follow_chip(response.rect);
                        }
                        if clicked {
                            // Bruno's handleClick: a click on the active tab
                            // reveals its request in the sidebar.
                            if active {
                                reveal = self.c.tabs[i].path().map(Path::to_owned);
                            }
                            self.c.active = i;
                            self.c.page = Page::Requests;
                        }
                        if closed {
                            close = Some(i);
                        }
                    }
                    let mut close_example = None;
                    for i in 0..self.c.examples.len() {
                        let page = &self.c.examples[i];
                        let active = self.c.page == Page::Example && self.c.active_example == i;
                        let (clicked, closed, response) =
                            example_tab(ui, page.title(), active, page.dirty());
                        if active && follow {
                            follow_chip(response.rect);
                        }
                        if closed {
                            close_example = Some(i);
                        } else if clicked {
                            if active {
                                reveal = Some(page.path.clone());
                            }
                            self.c.active_example = i;
                            self.c.page = Page::Example;
                        }
                    }
                    if let Some(i) = close_example {
                        self.close_example(i, true);
                    }
                    for (page, label, path) in [
                        (Page::WebSocket, "WebSocket", &self.c.ws.doc.path),
                        (Page::Grpc, "gRPC", &self.c.grpc.doc.path),
                    ] {
                        if self.c.page == page || path.is_some() {
                            let title = path
                                .as_ref()
                                .and_then(|p| p.file_stem())
                                .and_then(|s| s.to_str())
                                .unwrap_or(label);
                            if request_tab(ui, label, title, self.c.page == page, false).0 {
                                self.c.page = page;
                            }
                        }
                    }
                    if let Some(folder) = &self.c.folder {
                        let title = self.folder_title(&folder.dir);
                        let active = self.c.page == Page::Folder;
                        let (clicked, closed, response) =
                            request_tab(ui, "", &title, active, folder.dirty());
                        if active && follow {
                            follow_chip(response.rect);
                        }
                        response.on_hover_text(format!("{title} Settings"));
                        if closed {
                            self.close_folder_settings();
                        } else if clicked {
                            if active {
                                reveal = Some(folder.dir.clone());
                            }
                            self.c.page = Page::Folder;
                        }
                    }
                    if self.prefs_tab {
                        let active = self.c.page == Page::Preferences;
                        let (clicked, closed, _) =
                            request_tab(ui, "", "Preferences", active, false);
                        if closed {
                            self.close_preferences();
                        } else if clicked {
                            self.c.page = Page::Preferences;
                        }
                    }
                    if self.c.runner_tab && self.c.runner.is_some() {
                        let active = self.c.page == Page::Runner;
                        let (clicked, closed, _) = request_tab(ui, "", "Runner", active, false);
                        if closed {
                            self.close_runner_tab();
                        } else if clicked {
                            self.c.page = Page::Runner;
                        }
                    }
                    if self.c.openapi.is_some() {
                        let active = self.c.page == Page::OpenApiSync;
                        let (clicked, closed, _) = request_tab(ui, "", "OpenAPI", active, false);
                        if closed {
                            self.close_openapi_sync();
                        } else if clicked {
                            self.c.page = Page::OpenApiSync;
                        }
                    }
                    if self.c.api_spec.is_some() {
                        let active = self.c.page == Page::ApiSpec;
                        let (clicked, closed, _) = request_tab(ui, "", "API Spec", active, false);
                        if closed {
                            self.close_api_spec();
                        } else if clicked {
                            self.c.page = Page::ApiSpec;
                        }
                    }
                    if let Some(panel) = &self.c.git {
                        let active = self.c.page == Page::Git;
                        let (clicked, closed, _) = request_tab(ui, "", "Git", active, false);
                        if closed && !panel.busy() && !panel.dialog_open() {
                            self.c.git = None;
                            self.c.other_git = None;
                            if active {
                                self.c.page = if self.c.tabs[self.c.active].empty() {
                                    Page::Overview
                                } else {
                                    Page::Requests
                                };
                            }
                        } else if clicked {
                            self.show_git();
                        }
                    }
                });
            });
            self.strip.overflow = strip.content_size.x > strip.inner_rect.width() + 1.;
            self.strip.offset = strip.state.offset.x;
            // Bruno's scrollIntoView({ inline: 'nearest' }) on the next frame.
            if let Some((left, right)) = active_span {
                let (offset, width) = (self.strip.offset, strip.inner_rect.width());
                let target = if left < offset {
                    left
                } else if right > offset + width {
                    right - width
                } else {
                    offset
                };
                if (target - offset).abs() > 0.5 {
                    self.strip.scroll_to = Some(target.max(0.));
                    ui.ctx().request_repaint();
                }
            }
            ui.add_space(4.);
            // Bruno's CreateTransientRequest (B23): a click makes the
            // collection's preset type, a right click offers all.
            let plus = Icon::Plus.button(ui, "New Transient Request");
            if plus.clicked() {
                let graphql = self.c.root.clone().is_some_and(|root| {
                    self.c
                        .config_page
                        .config(&root)
                        .is_some_and(|c| c.presets.request_type == "graphql")
                });
                self.new_transient(if graphql { "GraphQL" } else { "HTTP" });
            }
            plus.context_menu(|ui| {
                for kind in ["HTTP", "GraphQL", "gRPC", "WebSocket"] {
                    if ui.button(kind).clicked() {
                        self.new_transient(kind);
                        ui.close();
                    }
                }
            });
            if overflow && Icon::ChevronRight.button(ui, "Right Chevron").clicked() {
                self.strip.slide = 120.;
            }
        });
        rule(ui, bar.response.rect);
        if let Some(path) = reveal {
            self.reveal_in_sidebar(&path);
        }
        if let Some((dragged, to)) = drag_to {
            self.move_tab_to(dragged, to);
            ui.ctx().request_repaint();
        }
        if let Some(i) = close {
            self.close_tab(ui.ctx(), self.c.tabs[i].id);
        }
        if let Some((i, command)) = menu {
            self.tab_command(ui.ctx(), i, command);
        }
    }
}

/// Bruno's IconSidebarToggle: the sidebar outline, its left panel filled
/// while the sidebar shows.
pub(super) fn sidebar_toggle(ui: &mut Ui, tip: &str, collapsed: bool) -> Response {
    let response = Icon::LayoutSidebar.button(ui, tip);
    if !collapsed {
        // The glyph's 24-unit box at 16 px: the rect x 4.6–9.4, y 4.6–19.4.
        let unit = 16. / 24.;
        let origin = response.rect.center() - vec2(8., 8.);
        let fill = Rect::from_min_max(
            origin + vec2(4.6, 4.6) * unit,
            origin + vec2(9.4, 19.4) * unit,
        );
        let color = if response.hovered() { ink() } else { muted() };
        ui.painter().rect_filled(fill, 0.8 * unit, color);
    }
    response
}

/// The tab strip between frames (RQ-009): whether its tabs overflowed,
/// its scroll offset, a chevron's pending scroll and the active tab it
/// last scrolled to.
#[derive(Default)]
pub(super) struct StripState {
    pub(super) overflow: bool,
    pub(super) offset: f32,
    slide: f32,
    shown: Option<(Page, u64)>,
    /// Where the strip scrolls to next frame (the active tab in view).
    scroll_to: Option<f32>,
}

#[derive(Clone, Copy)]
enum TabCommand {
    NewRequest,
    Clone,
    Revert,
    Close,
    CloseOthers,
    CloseLeft,
    CloseRight,
    CloseSaved,
    CloseAll,
}

enum Unsaved {
    DontSave,
    Cancel,
    Save,
    Inspect(u64),
}

fn request_tab(
    ui: &mut Ui,
    method: &str,
    title: &str,
    selected: bool,
    dirty: bool,
) -> (bool, bool, Response) {
    tab_chip(ui, Some(method), title, selected, dirty, false)
}

/// A response example's tab: Bruno's example icon and the example name.
fn example_tab(ui: &mut Ui, title: &str, selected: bool, dirty: bool) -> (bool, bool, Response) {
    tab_chip(ui, None, title, selected, dirty, false)
}

/// `method` is None for an example tab.
/// A tab of the strip; `preview` writes its name in italics (Bruno's
/// preview tab).
/// The request tab being dragged in the tab strip.
struct TabDrag(u64);

fn tab_chip(
    ui: &mut Ui,
    lead: Option<&str>,
    title: &str,
    selected: bool,
    dirty: bool,
    preview: bool,
) -> (bool, bool, Response) {
    let method = lead.unwrap_or_default();
    let painter = ui.painter();
    let method_width = if method.is_empty() {
        16.
    } else {
        painter
            .layout_no_wrap(
                method.into(),
                FontId::proportional(11.),
                method_color(method),
            )
            .size()
            .x
    };
    let name = {
        let mut job = text::LayoutJob::default();
        job.append(
            title,
            0.,
            text::TextFormat {
                italics: preview,
                ..text::TextFormat::simple(FontId::proportional(13.), ink())
            },
        );
        painter.layout_job(job)
    };
    let width = method_width + name.size().x.min(170.) + 30.;
    // Request tabs drag to reorder (Bruno's DraggableTab).
    let sense = if lead.is_some() {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 35.), sense);
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        6,
        if selected {
            bg()
        } else if response.hovered() {
            edge()
        } else {
            rail()
        },
    );
    if selected {
        painter.rect_stroke(rect, 6, Stroke::new(1_f32, edge()), StrokeKind::Inside);
    }
    let p = rect.left_center() + vec2(10., 0.);
    if lead.is_none() {
        crate::theme::paint_example_icon(ui, p + vec2(7., 0.), 15., accent());
    } else if method.is_empty() {
        let icon = if title == "Git" {
            Icon::GitBranch
        } else {
            Icon::Settings
        };
        icon.paint(ui, p + vec2(7., 0.), 14., accent());
    } else {
        painter.text(
            p,
            Align2::LEFT_CENTER,
            method,
            FontId::proportional(11.),
            method_color(method),
        );
    }
    let closable = lead.is_none()
        || !matches!(method, "" | "gRPC" | "WebSocket")
        || method.is_empty() && matches!(title, "Git" | "Preferences");
    let show_close = closable && response.hovered();
    let end = rect.right() - if show_close || dirty { 19. } else { 6. };
    painter
        .with_clip_rect(Rect::from_min_max(rect.min, pos2(end, rect.bottom())))
        .galley(
            p + vec2(method_width + 5., -name.size().y / 2.),
            name,
            ink(),
        );
    let close_pos = rect.right_center() - vec2(10., 0.);
    if show_close {
        Icon::X.paint(ui, close_pos, 13., muted());
    } else if dirty {
        painter.circle_filled(close_pos, 3., accent());
    }
    let close = closable
        && (response.middle_clicked()
            || response.clicked() && response.interact_pointer_pos().is_some_and(|p| p.x > end));
    // Bruno's tab `title`: the full name on hover.
    let response = if title.is_empty() {
        response
    } else {
        response.on_hover_text(title)
    };
    (response.clicked() && !close, close, response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Tree;
    use std::fs;

    /// A collection with one request to a server that never answers.
    fn hanging(app: &App) -> Result<(tempfile::TempDir, PathBuf)> {
        let listener = app
            .runtime
            .block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))?;
        let url = format!("http://{}/hang", listener.local_addr()?);
        app.runtime.spawn(async move {
            let mut open = Vec::new();
            while let Ok((socket, _)) = listener.accept().await {
                open.push(socket);
            }
        });
        let dir = tempfile::tempdir()?;
        let root = bruno_files::paths::canonical(dir.path())?;
        fs::write(
            root.join("a.bru"),
            format!("meta {{\n  name: a\n  seq: 1\n}}\n\nget {{\n  url: {url}\n}}\n"),
        )?;
        Ok((dir, root))
    }

    fn runner_for(app: &mut App, root: &Path) -> Result<()> {
        app.c.root = Some(root.to_owned());
        app.c.runner = Some(Runner::new(root, &Tree::scan(root)?));
        Ok(())
    }

    #[test]
    fn only_switching_collections_cancels_a_run() -> Result<()> {
        let mut app = App::new(&egui::Context::default())?;
        let (_dir, root) = hanging(&app)?;
        runner_for(&mut app, &root)?;
        let engine = app.c.engine.clone();
        app.c
            .runner
            .as_mut()
            .unwrap()
            .run_all(&app.runtime, &engine);
        // An environment, .env, network or folder auth change resets the
        // session; the run goes on.
        app.reset_session()?;
        app.reset_session()?;
        assert!(app.c.runner.as_ref().unwrap().running());
        let other = tempfile::tempdir()?;
        app.switch_runner(other.path());
        assert!(app.c.runner.is_none());
        let (_, parked) = app.runners.last().unwrap();
        assert!(!parked.running() && parked.has_results());
        // Coming back finds the cancelled run.
        app.c.root = Some(other.path().to_owned());
        app.switch_runner(&root);
        assert!(app.c.runner.as_ref().unwrap().has_results());
        Ok(())
    }

    #[test]
    fn only_the_last_few_parked_runners_keep_results() -> Result<()> {
        let mut app = App::new(&egui::Context::default())?;
        let mut dirs = Vec::new();
        let mut roots = Vec::new();
        for _ in 0..5 {
            let (dir, root) = hanging(&app)?;
            dirs.push(dir);
            roots.push(root);
        }
        for root in &roots {
            if app.c.root.is_some() {
                app.switch_runner(root);
            }
            runner_for(&mut app, root)?;
            let engine = app.c.engine.clone();
            let runner = app.c.runner.as_mut().unwrap();
            runner.run_all(&app.runtime, &engine);
            runner.cancel();
        }
        let last = tempfile::tempdir()?;
        app.switch_runner(last.path());
        let kept: Vec<bool> = app
            .runners
            .iter()
            .map(|(_, runner)| runner.has_results())
            .collect();
        assert_eq!(kept, [false, false, true, true, true]);
        Ok(())
    }
}
