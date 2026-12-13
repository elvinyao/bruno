use super::*;

impl App {
    fn network_settings(&mut self) {
        match crate::network::Editor::new(self.root.as_deref()) {
            Ok(editor) => self.network = Some(editor),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn show_git(&mut self) {
        if let Some(root) = &self.root {
            self.page = Page::Git;
            if let Some(panel) = &mut self.git {
                panel.refresh();
            } else {
                self.git = Some(GitPanel::new(root.clone()));
            }
        }
    }

    // Preserve each scope's commit message and selection. A workspace stays
    // reachable while resolving a conflict in its own workspace.yml.
    pub(super) fn git_scope(&mut self, ui: &mut Ui) {
        let (Some(root), Some(panel)) = (&self.root, &self.git) else {
            return;
        };
        let at_collection = root == panel.root();
        let workspace = if at_collection {
            self.other_git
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
            let next = match self.other_git.take() {
                Some(mut saved) => {
                    saved.refresh();
                    saved
                }
                None if at_collection => GitPanel::new(workspace),
                None => GitPanel::new(root.clone()),
            };
            self.other_git = self.git.replace(next);
        }
    }

    fn run_collection(&mut self, ctx: &egui::Context) {
        let Some(root) = &self.root else { return };
        self.file_pending = true;
        let mut runner = Runner::new(root, &self.sidebar.tree, &self.selection);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.runtime.spawn_blocking(move || {
            runner.check_protocols();
            let _ = tx.send(Event::Runner(runner));
            ctx.request_repaint();
        });
    }

    fn menu(&mut self, ui: &mut Ui) {
        if ui.button("Open collection…").clicked() {
            self.choose(ui.ctx());
        }
        if ui.button("New request").clicked() {
            self.new_tab();
        }
        for (page, label) in [
            (Page::Requests, "Requests"),
            (Page::WebSocket, "WebSocket"),
            (Page::Grpc, "gRPC"),
        ] {
            if ui.selectable_label(self.page == page, label).clicked() {
                self.page = page;
            }
        }
        ui.separator();
        if self.root.is_some() {
            if ui.button("Run collection").clicked() {
                self.run_collection(ui.ctx());
            }
            if ui.button("Git").clicked() {
                self.show_git();
            }
            if ui.button("Refresh collection").clicked() {
                self.scan(ui.ctx(), self.root.clone().unwrap());
            }
        }
        if ui.button("Network").clicked() {
            self.network_settings();
        }
    }

    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.set_height(36.);
            ui.add_space(3.);
            let menu = Icon::Menu.button(ui, "Menu");
            Popup::menu(&menu).width(180.).show(|ui| self.menu(ui));
            if Icon::Home.button(ui, "Workspace").clicked() {
                self.page = Page::Overview;
            }
            let workspace =
                ui.add(Button::new(RichText::new("My Workspace").size(13.)).frame(false));
            let center = ui.allocate_space(vec2(12., 14.)).1.center();
            Icon::ChevronDown.paint(ui, center, 13., MUTED);
            Popup::menu(&workspace).width(185.).show(|ui| {
                if ui.button("Open collection…").clicked() {
                    self.choose(ui.ctx());
                }
                for path in self.prefs.selections.keys().cloned().collect::<Vec<_>>() {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    if ui
                        .selectable_label(self.root.as_ref() == Some(&path), name)
                        .on_hover_text(path.display().to_string())
                        .clicked()
                    {
                        self.confirm(ui.ctx(), Confirm::Switch(path));
                    }
                }
            });
            let center = ui.max_rect().center();
            ui.painter().image(
                self.logo.id(),
                Rect::from_center_size(center - vec2(24., 0.), vec2(16., 16.)),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                BG,
            );
            ui.painter().text(
                center + vec2(12., 0.),
                Align2::CENTER_CENTER,
                "Bruno",
                bold(13.),
                INK,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(7.);
                if Icon::LayoutColumns.button(ui, "Side by side").clicked() {
                    self.stacked = false;
                }
                if Icon::LayoutRows
                    .button(ui, "Stack request and response")
                    .clicked()
                {
                    self.stacked = true;
                }
                if Icon::LayoutSidebar.button(ui, "Toggle sidebar").clicked() {
                    self.hide_sidebar = !self.hide_sidebar;
                }
            });
        });
    }

    pub(super) fn footer(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.set_height(24.);
            ui.add_space(10.);
            if Icon::Settings.button(ui, "Network settings").clicked() {
                self.network_settings();
            }
            if self.root.is_some() {
                if Icon::GitBranch.button(ui, "Git").clicked() {
                    self.show_git();
                }
                if Icon::Refresh.button(ui, "Refresh collection").clicked() {
                    self.scan(ui.ctx(), self.root.clone().unwrap());
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.);
                ui.label(
                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                        .size(12.)
                        .color(MUTED),
                );
                ui.add_space(12.);
                if flat(ui, "Network").clicked() {
                    self.network_settings();
                }
                let pos = ui.allocate_space(vec2(12., 14.)).1.center();
                Icon::World.paint(ui, pos, 15., MUTED);
                if self.root.is_some() {
                    if flat(ui, "Git").clicked() {
                        self.show_git();
                    }
                    let pos = ui.allocate_space(vec2(12., 14.)).1.center();
                    Icon::GitBranch.paint(ui, pos, 15., MUTED);
                }
                if flat(ui, "Search").clicked() {
                    self.hide_sidebar = false;
                    if self.page == Page::Git {
                        self.page = Page::Overview;
                    }
                    self.sidebar.search();
                }
                let pos = ui.allocate_space(vec2(12., 14.)).1.center();
                Icon::Search.paint(ui, pos, 15., MUTED);
            });
        });
    }

    pub(super) fn collection_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.set_height(44.);
            ui.add_space(20.);
            let pos = ui.allocate_space(vec2(18., 18.)).1.center();
            Icon::Box.paint(ui, pos, 18., INK);
            let name = if self.root.is_some() {
                &self.sidebar.tree.title
            } else {
                "My Workspace"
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
                self.page = Page::Overview;
            }
            let trigger = Icon::ChevronDown.button(ui, "Collection menu");
            Popup::menu(&trigger).show(|ui| self.menu(ui));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(10.);
                if self.root.is_none() {
                    if ui.button("Open collection").clicked() {
                        self.choose(ui.ctx());
                    }
                    return;
                }
                self.select_environment(ui);
                let more = Icon::Dots.button(ui, "More actions");
                Popup::menu(&more).width(180.).show(|ui| self.menu(ui));
                let shield = if self.selection.modules {
                    Icon::ShieldOff
                } else {
                    Icon::ShieldCheck
                };
                let mode = shield.button(ui, "Script permissions");
                Popup::menu(&mode).width(220.).show(|ui| {
                    ui.checkbox(&mut self.selection.modules, "Collection modules")
                        .on_hover_text("Allow local CommonJS and JSON modules for this session");
                });
                if Icon::Run.button(ui, "Run collection").clicked() {
                    self.run_collection(ui.ctx());
                }
                if ui.available_width() > 28. && Icon::GitBranch.button(ui, "Git").clicked() {
                    self.show_git();
                }
            });
        });
    }

    pub(super) fn strip(&mut self, ui: &mut Ui) {
        let mut close = None;
        let strip = ScrollArea::horizontal()
            .id_salt("strip")
            .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(36.);
                    ui.spacing_mut().item_spacing.x = 4.;
                    ui.add_space(12.);
                    if self.root.is_some()
                        && request_tab(ui, "", "Collection", self.page == Page::Overview, false).0
                    {
                        self.page = Page::Overview;
                    }
                    for (i, t) in self.tabs.iter().enumerate() {
                        if t.empty() && self.page != Page::Requests && self.tabs.len() == 1 {
                            continue;
                        }
                        let (clicked, closed) = request_tab(
                            ui,
                            &t.request.method,
                            &t.request.name,
                            self.page == Page::Requests && self.active == i,
                            t.dirty,
                        );
                        if clicked {
                            self.active = i;
                            self.page = Page::Requests;
                        }
                        if closed {
                            close = Some(i);
                        }
                    }
                    for (page, label, path) in [
                        (Page::WebSocket, "WebSocket", &self.ws.doc.path),
                        (Page::Grpc, "gRPC", &self.grpc.doc.path),
                    ] {
                        if self.page == page || path.is_some() {
                            let title = path
                                .as_ref()
                                .and_then(|p| p.file_stem())
                                .and_then(|s| s.to_str())
                                .unwrap_or(label);
                            if request_tab(ui, label, title, self.page == page, false).0 {
                                self.page = page;
                            }
                        }
                    }
                    if let Some(panel) = &self.git {
                        let active = self.page == Page::Git;
                        let (clicked, closed) = request_tab(ui, "", "Git", active, false);
                        if closed && !panel.busy() && !panel.dialog_open() {
                            self.git = None;
                            self.other_git = None;
                            if active {
                                self.page = if self.tabs[self.active].empty() {
                                    Page::Overview
                                } else {
                                    Page::Requests
                                };
                            }
                        } else if clicked {
                            self.show_git();
                        }
                    }
                    ui.add_space(8.);
                    if Icon::Plus.button(ui, "New request").clicked() {
                        self.new_tab();
                    }
                });
            });
        rule(ui, strip.inner_rect);
        if let Some(i) = close {
            self.confirm(ui.ctx(), Confirm::Close(i));
        }
    }
}

fn request_tab(
    ui: &mut Ui,
    method: &str,
    title: &str,
    selected: bool,
    dirty: bool,
) -> (bool, bool) {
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
    let name = painter.layout_no_wrap(title.into(), FontId::proportional(13.), INK);
    let width = method_width + name.size().x.min(170.) + 30.;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 35.), Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        6,
        if selected {
            BG
        } else if response.hovered() {
            EDGE
        } else {
            RAIL
        },
    );
    if selected {
        painter.rect_stroke(rect, 6, Stroke::new(1_f32, EDGE), StrokeKind::Inside);
    }
    let p = rect.left_center() + vec2(10., 0.);
    if method.is_empty() {
        let icon = if title == "Git" {
            Icon::GitBranch
        } else {
            Icon::Settings
        };
        icon.paint(ui, p + vec2(7., 0.), 14., ACCENT);
    } else {
        painter.text(
            p,
            Align2::LEFT_CENTER,
            method,
            FontId::proportional(11.),
            method_color(method),
        );
    }
    let closable =
        !matches!(method, "" | "gRPC" | "WebSocket") || method.is_empty() && title == "Git";
    let show_close = closable && response.hovered();
    let end = rect.right() - if show_close || dirty { 19. } else { 6. };
    painter
        .with_clip_rect(Rect::from_min_max(rect.min, pos2(end, rect.bottom())))
        .galley(p + vec2(method_width + 5., -name.size().y / 2.), name, INK);
    let close_pos = rect.right_center() - vec2(10., 0.);
    if show_close {
        Icon::X.paint(ui, close_pos, 13., MUTED);
    } else if dirty {
        painter.circle_filled(close_pos, 3., ACCENT);
    }
    let close = closable
        && (response.middle_clicked()
            || response.clicked() && response.interact_pointer_pos().is_some_and(|p| p.x > end));
    (response.clicked() && !close, close)
}
