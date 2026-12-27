use super::{env_space::Space, *};
use std::{
    fs,
    time::{Duration, Instant, SystemTime},
};

#[derive(Default, PartialEq)]
pub(super) struct Files {
    names: Vec<String>,
    envs: Vec<String>,
    colors: Vec<(String, String)>,
    active: Fingerprint,
    viewed: EnvironmentStamps,
}

type Stamp = Option<(SystemTime, u64)>;
type EnvironmentStamps = Vec<(PathBuf, Stamp)>;

#[derive(Default, PartialEq)]
struct Fingerprint {
    dotenv: Stamp,
    environment: EnvironmentStamps,
    workspace: Option<(PathBuf, Stamp)>,
}

fn stamp(path: &Path) -> Stamp {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    Some((meta.modified().ok()?, meta.len()))
}

fn environment_stamps(path: &Path, previous: &EnvironmentStamps) -> EnvironmentStamps {
    if previous.first().is_some_and(|(p, _)| p == path)
        && previous.iter().all(|(p, old)| stamp(p) == *old)
    {
        return previous.clone();
    }
    bruno_files::environment_inputs(path)
        .into_iter()
        .map(|p| {
            let current = stamp(&p);
            (p, current)
        })
        .collect()
}

impl Files {
    fn read(
        root: &Path,
        workspace: Option<&Path>,
        active: &str,
        environment: Option<&str>,
        previous: EnvironmentStamps,
        viewed: Option<&str>,
        previous_view: EnvironmentStamps,
    ) -> std::io::Result<Self> {
        let mut files = Self::default();
        if let Some(dir) = workspace.map(Path::to_owned) {
            let stamp = dir
                .join(".env")
                .symlink_metadata()
                .ok()
                .and_then(|meta| Some((meta.modified().ok()?, meta.len())));
            files.active.workspace = Some((dir, stamp));
        }
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == "environments" && entry.file_type()?.is_dir() {
                for item in fs::read_dir(entry.path())? {
                    let item = item?;
                    if item.file_type()?.is_file() && crate::workspace::is_request(&item.path()) {
                        let name = item.file_name().to_string_lossy().into_owned();
                        if let Ok(Some(color)) = bruno_files::read_environment_color(&item.path()) {
                            files.colors.push((name.clone(), color));
                        }
                        if environment == Some(name.as_str()) {
                            files.active.environment = environment_stamps(&item.path(), &previous);
                        } else if viewed == Some(name.as_str()) {
                            files.viewed = environment_stamps(&item.path(), &previous_view);
                        }
                        files.envs.push(name);
                    }
                }
            }
            if !bruno_files::valid_dotenv_name(&name) || !entry.file_type()?.is_file() {
                continue;
            }
            if name == active {
                let meta = entry.metadata()?;
                files.active.dotenv = Some((meta.modified()?, meta.len()));
            }
            files.names.push(name);
        }
        files.names.sort();
        crate::envmodel::sort_files(&mut files.envs);
        Ok(files)
    }
}

#[derive(Default)]
pub(super) struct Monitor {
    pub(super) last: Option<Instant>,
    pending: Option<u64>,
    active: Option<Fingerprint>,
    viewed: EnvironmentStamps,
}

impl Monitor {
    /// Whether the file check `id` is this monitor's.
    pub(super) fn pending_is(&self, id: u64) -> bool {
        self.pending == Some(id)
    }

    /// Whether a file check is running.
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn invalidate_pending(&mut self) {
        self.pending = None;
        self.last = None;
    }

    pub(super) fn uses_environment(&self, active: &str, filename: &str) -> bool {
        active == filename
            || self.active.as_ref().is_some_and(|files| {
                files
                    .environment
                    .iter()
                    .any(|(path, _)| path.file_name() == Some(filename.as_ref()))
            })
    }
}

impl App {
    pub(super) fn workspace_root(&self) -> Option<&Path> {
        let (path, _) = self.c.monitor.active.as_ref()?.workspace.as_ref()?;
        Some(path)
    }

    pub(super) fn check_files(&mut self, ctx: &egui::Context) {
        let Some(root) = self.c.root.clone() else {
            return;
        };
        if self.c.monitor.pending.is_some() {
            return;
        }
        let interval = Duration::from_secs(1);
        if let Some(elapsed) = self
            .c
            .monitor
            .last
            .map(|at| at.elapsed())
            .filter(|age| *age < interval)
        {
            ctx.request_repaint_after(interval - elapsed);
            return;
        }
        let name = self
            .c
            .selection
            .dotenv
            .clone()
            .unwrap_or_else(|| ".env".into());
        let environment = self.c.selection.environment.clone();
        let workspace = self.c.selection.workspace.clone();
        let viewed = self.c.viewed_environment.clone();
        let previous_view = self.c.monitor.viewed.clone();
        let previous = self
            .c
            .monitor
            .active
            .as_ref()
            .map(|f| f.environment.clone())
            .unwrap_or_default();
        let id = self.next();
        self.c.monitor.pending = Some(id);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.runtime.spawn_blocking(move || {
            let _ = tx.send(Event::Files(
                id,
                Files::read(
                    &root,
                    workspace.as_deref(),
                    &name,
                    environment.as_deref(),
                    previous,
                    viewed.as_deref(),
                    previous_view,
                ),
            ));
            ctx.request_repaint();
        });
    }

    pub(super) fn files_changed(&mut self, id: u64, result: std::io::Result<Files>) {
        if self.c.monitor.pending != Some(id) {
            return;
        }
        self.c.monitor.pending = None;
        self.c.monitor.last = Some(Instant::now());
        if let Ok(files) = result {
            self.c.sidebar.tree.dotenv = files.names;
            if self.c.sidebar.tree.environments != files.envs
                || self.c.monitor.viewed != files.viewed
            {
                self.c.env_editor.refresh();
            }
            self.c.monitor.viewed = files.viewed;
            self.c.env_colors = files.colors.into_iter().collect();
            self.c.sidebar.tree.environments = files.envs;
            if self
                .c
                .monitor
                .active
                .as_ref()
                .is_some_and(|prev| *prev != files.active)
            {
                self.c.env_editor.refresh();
                if let Err(err) = self.reset_session() {
                    self.error = Some(err.to_string());
                }
            }
            self.c.monitor.active = Some(files.active);
        }
    }

    /// "Manage .env files": the .env section of the environment settings.
    pub(super) fn manage_env(&mut self) {
        self.manage_dotenv();
    }

    pub(super) fn apply_selection(&mut self, previous: Selection) {
        let toast = self.c.env_toast.take();
        if self.c.selection == previous {
            return;
        }
        let toast = toast.filter(|_| {
            previous.environment != self.c.selection.environment
                || previous.global != self.c.selection.global
        });
        if previous.dotenv != self.c.selection.dotenv {
            if let Some(root) = &self.c.root {
                let name = self.c.selection.dotenv.as_deref().unwrap_or(".env");
                if !bruno_files::valid_dotenv_name(name)
                    || !root
                        .join(name)
                        .symlink_metadata()
                        .is_ok_and(|m| m.is_file())
                {
                    self.error = Some(format!(
                        "Could not select {name}. Choose an existing .env file in the collection."
                    ));
                    self.c.selection = previous;
                    return;
                }
            }
        }
        match self.reset_session() {
            Ok(()) => {
                self.c.monitor = Default::default();
                self.store();
                if let Some((success, _)) = toast {
                    self.toasts.success(success);
                }
            }
            Err(error) => {
                if previous.global != self.c.selection.global {
                    // Put back the global choice and its stored preference.
                    let file = previous
                        .global
                        .as_deref()
                        .and_then(Path::file_name)
                        .and_then(|n| n.to_str())
                        .map(str::to_owned);
                    self.set_global_active(file);
                }
                self.c.selection = previous;
                self.error = Some(error.to_string());
                if let Some((_, failure)) = toast {
                    self.toasts.error(failure);
                }
            }
        }
    }

    pub(super) fn select_environment(&mut self, ui: &mut Ui) {
        self.environment_selector(ui);
        let tree = &self.c.sidebar.tree;
        let active = self
            .c
            .selection
            .dotenv
            .clone()
            .unwrap_or_else(|| ".env".to_string());
        let absent = !tree.dotenv.contains(&active);
        let missing = absent && active != ".env";
        let empty = absent && !missing;
        let icon = if missing {
            Icon::AlertTriangle
        } else {
            Icon::Key
        };
        let color = if missing {
            red()
        } else if empty {
            muted()
        } else {
            ink()
        };
        let key = self::picker(ui, &active, Some(icon), color).on_hover_text(if missing {
            format!("{active} (missing)")
        } else if empty {
            "This collection has no .env file".into()
        } else {
            format!("Use {active} for {{{{process.env.*}}}}")
        });
        let mut manage = false;
        Popup::menu(&key).width(204.).show(|ui| {
            ui.weak(".env file in use");
            if tree.dotenv.is_empty() {
                ui.weak("No .env files yet");
            }
            if missing {
                ui.colored_label(red(), format!("{active} (missing)"));
            }
            ScrollArea::vertical().max_height(300.).show(ui, |ui| {
                for name in &tree.dotenv {
                    let selected = &active == name;
                    let row = ui.selectable_label(selected, name);
                    if selected {
                        Icon::Check.paint(
                            ui,
                            row.rect.right_center() - vec2(12., 0.),
                            15.,
                            green(),
                        );
                    }
                    if row.clicked() {
                        self.c.selection.dotenv = (name != ".env").then(|| name.clone());
                    }
                }
            });
            ui.separator();
            manage = ui.button("Manage .env files").clicked();
        });
        if manage {
            self.manage_env();
        }
    }
}

fn display_name(name: &str) -> &str {
    Path::new(name)
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or(name)
}

fn picker(ui: &mut Ui, label: &str, icon: Option<Icon>, color: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::proportional(12.), color);
    let left = if icon.is_some() { 28. } else { 9. };
    let max_label = (ui.clip_rect().width() * 0.17).clamp(80., 140.);
    let width = galley.size().x.min(max_label) + left + 23.;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 24.), Sense::click());
    let border = if color == red() {
        red()
    } else if response.hovered() {
        muted()
    } else {
        edge()
    };
    if response.hovered() {
        ui.painter().rect_filled(rect, 6, rail());
    }
    ui.painter()
        .rect_stroke(rect, 6, Stroke::new(1_f32, border), StrokeKind::Inside);
    if let Some(icon) = icon {
        icon.paint(ui, rect.left_center() + vec2(15., 0.), 15., color);
    }
    let p = rect.left_center() + vec2(left, -galley.size().y / 2.);
    ui.painter_at(Rect::from_min_max(rect.min, rect.max - vec2(20., 0.)))
        .galley(p, galley, color);
    Icon::ChevronDown.paint(ui, rect.right_center() - vec2(12., 0.), 12., color);
    response
}

/// A selector row: the color dot and the name in the environment's color.
fn selector_row(ui: &mut Ui, label: &str, color: Option<Color32>, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::click());
    if selected || response.hovered() {
        ui.painter()
            .rect_filled(rect, 4, if selected { lift() } else { rail() });
    }
    color_dot(ui, rect.left_center() + vec2(10., 0.), 8., color);
    let x = if color.is_some() { 22. } else { 8. };
    let font = if selected {
        bold(13.)
    } else {
        FontId::proportional(13.)
    };
    ui.painter_at(rect.shrink2(vec2(4., 0.))).text(
        rect.left_center() + vec2(x, 0.),
        Align2::LEFT_CENTER,
        label,
        font,
        color.unwrap_or(ink()),
    );
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, label));
    if label.chars().count() >= 90 {
        response.on_hover_text(label)
    } else {
        response
    }
}

/// One part of the selector's trigger: icon, label, color and whether the
/// file is missing.
struct Segment<'a> {
    global: bool,
    label: &'a str,
    color: Option<Color32>,
    invalid: bool,
}

/// Bruno's DropdownTrigger: the collection environment and the global
/// one side by side, each tinted with its color, with one caret at the end.
fn trigger(ui: &mut Ui, segments: &[Segment]) -> Response {
    let max_label = (ui.clip_rect().width() * 0.14).clamp(70., 140.);
    let galleys: Vec<_> = segments
        .iter()
        .map(|seg| {
            let tint = if seg.invalid {
                red()
            } else if seg.label == "No Environment" {
                muted()
            } else {
                seg.color.unwrap_or(ink())
            };
            let galley =
                ui.painter()
                    .layout_no_wrap(seg.label.into(), FontId::proportional(12.), tint);
            (galley, tint)
        })
        .collect();
    let widths: Vec<f32> = galleys
        .iter()
        .map(|(g, _)| g.size().x.min(max_label) + 36.)
        .collect();
    let total = widths.iter().sum::<f32>() + 15.;
    let (rect, response) = ui.allocate_exact_size(vec2(total, 24.), Sense::click());
    let hovered = response.hovered();
    let colored = segments.iter().any(|s| s.color.is_some());
    let mut x = rect.left();
    for (i, (seg, (galley, tint))) in segments.iter().zip(galleys).enumerate() {
        let last = i + 1 == segments.len();
        let width = widths[i] + if last { 15. } else { 0. };
        let part = Rect::from_min_size(pos2(x, rect.top()), vec2(width, 24.));
        let corners = CornerRadius {
            nw: if i == 0 { 6 } else { 0 },
            sw: if i == 0 { 6 } else { 0 },
            ne: if last { 6 } else { 0 },
            se: if last { 6 } else { 0 },
        };
        let fill = match seg.color {
            Some(color) => color.gamma_multiply(if hovered { 0.2 } else { 0.12 }),
            None if hovered => rail(),
            None => Color32::TRANSPARENT,
        };
        ui.painter().rect_filled(part, corners, fill);
        let icon = if seg.color.is_some() || seg.invalid {
            tint
        } else {
            muted()
        };
        let at = part.left_center() + vec2(15., 0.);
        if seg.global {
            Icon::World.paint(ui, at, 14., icon);
        } else {
            paint_glyph(ui, Glyph::Database, at, 14., icon);
        }
        let clip = Rect::from_min_max(part.min, part.max - vec2(if last { 20. } else { 6. }, 0.));
        let text_at = part.left_center() + vec2(28., -galley.size().y / 2.);
        ui.painter_at(clip).galley(text_at, galley, tint);
        x += widths[i];
        if !last {
            ui.painter()
                .vline(x, rect.y_range().shrink(5.), Stroke::new(1_f32, edge()));
        }
        if last {
            Icon::ChevronDown.paint(ui, rect.right_center() - vec2(12., 0.), 12., icon);
        }
    }
    let invalid = segments.iter().any(|s| s.invalid);
    let border = if invalid {
        red()
    } else if colored {
        Color32::TRANSPARENT
    } else if hovered {
        muted()
    } else {
        edge()
    };
    ui.painter()
        .rect_stroke(rect, 6, Stroke::new(1_f32, border), StrokeKind::Inside);
    response
}

impl App {
    /// Bruno's EnvironmentSelector: collection and global environments.
    pub(super) fn environment_selector(&mut self, ui: &mut Ui) {
        let workspace = self.c.root.is_none();
        // Without a collection only the global tab exists. The stored tab
        // is left alone so a collection opened into this slot later starts
        // on its own (Collection) tab, as Bruno's selector mounts.
        let tab = if workspace {
            Space::Global
        } else {
            self.c.selector_tab
        };
        let collection_files = self.c.sidebar.tree.environments.clone();
        let collection_active = self.c.selection.environment.clone().filter(|_| !workspace);
        let global_files = self.global.files.clone();
        let global_active = self.global.active.clone();
        let mut segments = Vec::new();
        if let Some(file) = &collection_active {
            segments.push(Segment {
                global: false,
                label: display_name(file),
                color: env_color(self.c.env_colors.get(file).map(String::as_str)),
                invalid: !collection_files.contains(file),
            });
        }
        if let Some(file) = &global_active {
            segments.push(Segment {
                global: true,
                label: display_name(file),
                color: env_color(self.global.colors.get(file).map(String::as_str)),
                invalid: !global_files.contains(file),
            });
        }
        if segments.is_empty() {
            segments.push(Segment {
                global: workspace,
                label: "No Environment",
                color: None,
                invalid: false,
            });
        }
        let names: Vec<&str> = segments.iter().map(|s| s.label).collect();
        let hover = names.join(" · ");
        let trigger = trigger(ui, &segments);
        trigger
            .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Select environment"));
        let trigger = if collection_active.is_some() || global_active.is_some() {
            trigger.on_hover_text(hover)
        } else {
            trigger
        };
        let popup = Popup::default_response_id(&trigger);
        let open = Popup::is_id_open(ui.ctx(), popup);
        if open && tab == Space::Global {
            self.global.watch();
        }
        // Escape clears the search and leaves the field but keeps the list
        // open, as in Bruno (its dropdown does not close on Escape).
        let escape = open && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if !open || escape {
            self.c.env_search.clear();
        }
        let (files, active, colors) = match tab {
            Space::Collection => (&collection_files, &collection_active, &self.c.env_colors),
            Space::Global => (&global_files, &global_active, &self.global.colors),
        };
        let search = &mut self.c.env_search;
        let mut switch = None;
        let mut choice: Option<Option<String>> = None;
        let mut configure = false;
        let mut create = false;
        let mut import = false;
        Popup::menu(&trigger)
            .width(crate::envmodel::dropdown_width(files).max(260.))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.horizontal(|ui| {
                    if workspace {
                        let (r, _) = ui.allocate_exact_size(vec2(16., 20.), Sense::hover());
                        Icon::World.paint(ui, r.center(), 15., ink());
                        ui.label(RichText::new("Global Environments").font(bold(13.)));
                        return;
                    }
                    for (space, label) in [(Space::Collection, "Collection"), (Space::Global, "Global")] {
                        if crate::theme::tab(ui, label, tab == space).clicked() && tab != space {
                            switch = Some(space);
                        }
                    }
                });
                ui.add_space(4.);
                if files.is_empty() {
                    ui.add_space(8.);
                    ui.vertical_centered(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(32., 32.), Sense::hover());
                        if tab == Space::Global {
                            Icon::World.paint(ui, r.center(), 26., muted());
                        } else {
                            paint_glyph(ui, Glyph::Database, r.center(), 26., muted());
                        }
                        ui.label(RichText::new("Ready to get started?").strong());
                        ui.weak(match tab {
                            Space::Collection => "Create your first environment to begin working with your collection.",
                            Space::Global => "Create your first global environment to begin working across collections.",
                        });
                        ui.add_space(6.);
                        ui.horizontal(|ui| {
                            ui.add_space((ui.available_width() - 150.).max(0.) / 2.);
                            ui.spacing_mut().item_spacing.x = 8.;
                            if primary(ui, "Create").clicked() {
                                create = true;
                                ui.close();
                            }
                            if ui.add_sized([72., 34.], Button::new("Import")).clicked() {
                                import = true;
                                ui.close();
                            }
                        });
                    });
                    ui.add_space(8.);
                    return;
                }
                let id = Id::new("env-selector-search");
                let typing = ui.input(|i| {
                    i.events
                        .iter()
                        .any(|e| matches!(e, egui::Event::Text(t) if !t.trim().is_empty()))
                });
                if typing && !ui.memory(|m| m.has_focus(id)) {
                    ui.memory_mut(|m| m.request_focus(id));
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    let (r, _) = ui.allocate_exact_size(vec2(18., 22.), Sense::hover());
                    Icon::Search.paint(ui, r.center(), 13., muted());
                    let input = ui.add(
                        TextEdit::singleline(search)
                            .id(id)
                            .hint_text("Search environments...")
                            .frame(false)
                            .desired_width(f32::INFINITY),
                    );
                    if escape {
                        input.surrender_focus();
                    }
                });
                ui.separator();
                ScrollArea::vertical().max_height(300.).show(ui, |ui| {
                    if selector_row(ui, "No Environment", None, active.is_none()).clicked() {
                        choice = Some(None);
                        ui.close();
                    }
                    let shown = crate::envmodel::filter(files, search);
                    for file in &shown {
                        let color = env_color(colors.get(*file).map(String::as_str));
                        let selected = active.as_ref() == Some(*file);
                        if selector_row(ui, display_name(file), color, selected).clicked() {
                            choice = Some(Some((*file).clone()));
                            ui.close();
                        }
                    }
                    if shown.is_empty() {
                        ui.add_space(6.);
                        ui.vertical_centered(|ui| ui.weak("No results found"));
                        ui.add_space(6.);
                    }
                });
                ui.separator();
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(rect, 4, rail());
                }
                Icon::Settings.paint(ui, rect.left_center() + vec2(12., 0.), 14., muted());
                ui.painter().text(
                    rect.left_center() + vec2(26., 0.),
                    Align2::LEFT_CENTER,
                    "Configure",
                    FontId::proportional(13.),
                    ink(),
                );
                response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Configure"));
                if response.clicked() {
                    configure = true;
                    ui.close();
                }
            });
        if let Some(space) = switch {
            self.c.selector_tab = space;
            self.c.env_search.clear();
        }
        let active = active.clone();
        if let Some(choice) = choice.filter(|c| *c != active) {
            let toast = (
                match &choice {
                    Some(file) => format!("Environment changed to {}", display_name(file)),
                    None => "No Environments are active now".into(),
                },
                "An error occurred while selecting the environment".into(),
            );
            self.with_space(tab, |app| app.activate_environment(choice, toast));
        }
        if configure {
            self.c.page = Page::Overview;
            self.c.collection_section = match tab {
                Space::Collection => collection::Section::Environments,
                Space::Global => collection::Section::GlobalEnvironments,
            };
        }
        if create {
            self.with_space(tab, |app| {
                app.open_env_dialog(env_dialogs::EnvDialog::create());
            });
        }
        if import {
            self.with_space(tab, App::open_import);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_to_viewed_parent_refresh_the_editor_only() -> Result<()> {
        let root = tempfile::tempdir()?;
        let envs = root.path().join("environments");
        fs::create_dir(&envs)?;
        fs::write(envs.join("local.bru"), "vars {\n}\n")?;
        fs::write(envs.join("qa.bru"), "extends: base\nvars {\n}\n")?;
        fs::write(envs.join("base.bru"), "vars {\n}\n")?;
        let poll = |previous| {
            Files::read(
                root.path(),
                None,
                ".env",
                Some("local.bru"),
                vec![],
                Some("qa.bru"),
                previous,
            )
        };
        let before = poll(vec![])?;
        fs::write(envs.join("base.bru"), "vars {\n  host: staging\n}\n")?;
        let after = poll(before.viewed.clone())?;
        assert_ne!(before.viewed, after.viewed);
        assert!(before.active == after.active);
        Ok(())
    }

    #[test]
    fn refreshes_on_parent_change_and_chain_repair_only() -> Result<()> {
        let root = tempfile::tempdir()?;
        let envs = root.path().join("environments");
        fs::create_dir(&envs)?;
        fs::write(envs.join("qa.bru"), "extends: base\nvars {\n}\n")?;
        let poll = |previous| {
            Files::read(
                root.path(),
                None,
                ".env",
                Some("qa.bru"),
                previous,
                None,
                vec![],
            )
        };
        let missing = poll(vec![])?.active;
        fs::write(envs.join("base.bru"), "vars {\n  host: test\n}\n")?;
        let repaired = poll(missing.environment.clone())?.active;
        assert!(missing != repaired);
        fs::write(envs.join("other.bru"), "vars {\n}\n")?;
        assert!(poll(repaired.environment.clone())?.active == repaired);
        fs::write(envs.join("base.bru"), "vars {\n  host: staging\n}\n")?;
        let modified = poll(repaired.environment.clone())?.active;
        assert!(modified != repaired);
        fs::remove_file(envs.join("base.bru"))?;
        assert!(poll(modified.environment)?.active == missing);
        Ok(())
    }
}
