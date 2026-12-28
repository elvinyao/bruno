use super::*;
use crate::{
    app::{
        env_dialogs::{EnvDialog, EnvList},
        env_editor::{Outcome, Request},
        env_space::Space,
    },
    envmodel::{self, Click},
};

// The file open for editing is independent of the one used to send requests.
fn viewed_file<'a>(
    files: &'a [String],
    viewed: Option<&String>,
    active: Option<&String>,
) -> Option<&'a String> {
    [viewed, active]
        .into_iter()
        .flatten()
        .find_map(|name| files.iter().find(|file| *file == name))
        .or_else(|| files.first())
}

enum ListAction {
    Open(String),
    Activate(String),
    StartCreate,
    /// A name from the inline row (true) or the search (false).
    Create(String, bool),
    Rename(String, String),
    Copy(String),
    Delete(Vec<String>),
    Export(Vec<String>),
    Import,
}

fn shortcut(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        mac
    } else {
        other
    }
}

/// Rename, Duplicate, Select all and Delete for `file`, or for the
/// selection it belongs to.
fn row_menu(
    ui: &mut Ui,
    list: &mut EnvList,
    file: &str,
    shown: &[&String],
    action: &mut Option<ListAction>,
) {
    let targets = envmodel::targets(&list.selection.visible(shown), file);
    if targets.len() == 1 {
        if ui.button("Rename").clicked() {
            list.renaming = Some((file.to_owned(), envmodel::stem(file).to_owned(), true, None));
        }
        if ui.button("Duplicate").clicked() {
            *action = Some(ListAction::Copy(file.to_owned()));
        }
    }
    let all = list.selection.is_all_selected(shown);
    let label = if all { "Unselect all" } else { "Select all" };
    if ui
        .add(Button::new(label).shortcut_text(shortcut("⌘A", "Ctrl+A")))
        .clicked()
    {
        list.selection.select_all(shown);
        list.focused = true;
    }
    if ui.button("Export").clicked() {
        *action = Some(ListAction::Export(targets.clone()));
    }
    ui.separator();
    let label = if targets.len() == 1 {
        "Delete".to_owned()
    } else {
        format!("Delete ({})", targets.len())
    };
    if ui
        .add(Button::new(RichText::new(label).color(red())).shortcut_text(shortcut("⌘⌫", "Delete")))
        .clicked()
    {
        *action = Some(ListAction::Delete(targets));
    }
}

/// The ✓ and ✕ of an inline name input. Returns (save, cancel, hovered).
fn inline_buttons(ui: &mut Ui) -> (bool, bool, bool) {
    let save = Icon::Check.button(ui, "Save");
    let cancel = Icon::X.button(ui, "Cancel");
    let hovered = save.hovered() || cancel.hovered();
    (save.clicked(), cancel.clicked(), hovered)
}

impl App {
    fn environment_list(&mut self, ui: &mut Ui, width: f32) -> Option<ListAction> {
        let mut action = None;
        let files = self.c.sidebar.tree.environments.clone();
        let open = self
            .c
            .env_editor
            .viewing()
            .map(str::to_owned)
            .or_else(|| self.c.viewed_environment.clone())
            .filter(|_| self.c.dotenv_pane.doc.is_none());
        let active = self.active_environment();
        let colors = &self.c.env_colors;
        let list = &mut self.c.env_list;
        let top = ui.cursor().min;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            let (rect, header) = ui.allocate_exact_size(vec2(width - 72., 24.), Sense::click());
            let chevron = if list.collapsed {
                Icon::ChevronRight
            } else {
                Icon::ChevronDown
            };
            chevron.paint(ui, rect.left_center() + vec2(6., 0.), 11., muted());
            ui.painter().text(
                rect.left_center() + vec2(16., 0.),
                Align2::LEFT_CENTER,
                "ENVIRONMENTS",
                bold(11.),
                muted(),
            );
            header.widget_info(|| {
                WidgetInfo::labeled(WidgetType::CollapsingHeader, true, "Environments")
            });
            if header.clicked() {
                list.collapsed = !list.collapsed;
            }
            if glyph_button(ui, Glyph::Import, "Import environments").clicked() {
                action = Some(ListAction::Import);
            }
            let export = ui.add_enabled_ui(!files.is_empty(), |ui| {
                glyph_button(ui, Glyph::Export, "Export environments")
            });
            if export.inner.clicked() {
                action = Some(ListAction::Export(Vec::new()));
            }
            if Icon::Plus.button(ui, "Create environment").clicked() {
                action = Some(ListAction::StartCreate);
            }
        });
        if list.collapsed {
            return action;
        }
        if !files.is_empty() {
            ui.add_space(2.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                let (r, _) = ui.allocate_exact_size(vec2(20., 24.), Sense::hover());
                Icon::Search.paint(ui, r.center(), 13., muted());
                let room = if list.search.is_empty() { 20. } else { 44. };
                ui.add(
                    TextEdit::singleline(&mut list.search)
                        .hint_text("Search environments...")
                        .frame(false)
                        .desired_width(width - room),
                );
                if !list.search.is_empty() && Icon::X.button(ui, "Clear search").clicked() {
                    list.search.clear();
                }
            });
            ui.add_space(2.);
        }
        let shown = envmodel::filter(&files, &list.search);
        for file in &shown {
            let file: &str = file;
            if let Some((_, text, focus, error)) =
                list.renaming.as_mut().filter(|(target, ..)| target == file)
            {
                let mut submit = false;
                let mut cancel = false;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    let input = ui.add(TextEdit::singleline(text).desired_width(width - 52.));
                    if std::mem::take(focus) {
                        input.request_focus();
                    }
                    if input.changed() {
                        *error = None;
                    }
                    let (save, close, hovered) = inline_buttons(ui);
                    let escape = ui.input(|i| i.key_pressed(Key::Escape));
                    cancel = close || (input.lost_focus() && escape);
                    submit = save || (input.lost_focus() && !escape && !hovered);
                });
                if let Some(error) = error {
                    ui.colored_label(red(), error.as_str());
                }
                if cancel {
                    list.renaming = None;
                } else if submit {
                    action = Some(ListAction::Rename(file.to_owned(), text.clone()));
                }
                continue;
            }
            let (rect, response) = ui.allocate_exact_size(vec2(width, 30.), Sense::click());
            let is_open = open.as_deref() == Some(file);
            let selected = list.selection.is_selected(file, &shown);
            let inside = ui.rect_contains_pointer(rect);
            let fill = if selected {
                accent().gamma_multiply(0.14)
            } else if is_open {
                lift()
            } else if inside {
                rail()
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().rect_filled(rect, 4, fill);
            let color = env_color(colors.get(file).map(String::as_str));
            color_dot(ui, rect.left_center() + vec2(12., 0.), 8., color);
            let x = if color.is_some() { 24. } else { 9. };
            let name = envmodel::stem(file);
            let font = if is_open {
                bold(13.)
            } else {
                FontId::proportional(13.)
            };
            let text = ui.painter().layout_no_wrap(name.to_owned(), font, ink());
            let truncated = text.size().x > rect.width() - x - 52.;
            ui.painter_at(Rect::from_min_max(rect.min, rect.max - vec2(52., 0.)))
                .galley(
                    rect.left_center() + vec2(x, -text.size().y / 2.),
                    text,
                    ink(),
                );
            let more_rect =
                Rect::from_center_size(rect.right_center() - vec2(14., 0.), vec2(22., 22.));
            let act_rect =
                Rect::from_center_size(rect.right_center() - vec2(38., 0.), vec2(22., 22.));
            let more = ui.interact(more_rect, ui.id().with(("env-more", file)), Sense::click());
            let activate = ui.interact(act_rect, ui.id().with(("env-act", file)), Sense::click());
            let menu_open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&more));
            let buttons = inside || menu_open;
            if active.as_deref() == Some(file) {
                Icon::Check.paint(ui, act_rect.center(), 15., green());
                activate.on_hover_text("Active environment");
            } else if buttons {
                let tint = if activate.hovered() { green() } else { muted() };
                Icon::Check.paint(ui, act_rect.center(), 15., tint);
                activate.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Activate environment")
                });
                if activate.on_hover_text("Activate environment").clicked() {
                    action = Some(ListAction::Activate(file.to_owned()));
                }
            }
            if buttons {
                if more.hovered() {
                    ui.painter().rect_filled(more_rect, 4, edge());
                }
                let tint = if more.hovered() { ink() } else { muted() };
                Icon::Dots.paint(ui, more_rect.center(), 15., tint);
            }
            more.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "More actions"));
            Popup::menu(&more.on_hover_text("More actions"))
                .width(200.)
                .show(|ui| row_menu(ui, list, file, &shown, &mut action));
            response.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, true, is_open, name)
            });
            let response = if truncated {
                response.on_hover_text(name)
            } else {
                response
            };
            response.context_menu(|ui| {
                ui.set_min_width(200.);
                row_menu(ui, list, file, &shown, &mut action);
            });
            if response.double_clicked() {
                list.renaming = Some((file.to_owned(), name.to_owned(), true, None));
            } else if response.clicked() {
                list.focused = true;
                let modifiers = ui.input(|i| i.modifiers);
                let how = if modifiers.command {
                    Click::Toggle
                } else if modifiers.shift {
                    Click::Range
                } else {
                    Click::Plain
                };
                if list.selection.click(file, how, &shown, open.as_deref()) {
                    action = Some(ListAction::Open(file.to_owned()));
                }
            }
        }
        let query = list.search.trim().to_owned();
        if !query.is_empty()
            && !files
                .iter()
                .any(|file| envmodel::stem(file).trim().to_lowercase() == query.to_lowercase())
        {
            let (rect, response) = ui.allocate_exact_size(vec2(width, 30.), Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(rect, 4, rail());
            }
            Icon::Plus.paint(ui, rect.left_center() + vec2(12., 0.), 13., accent());
            let label = format!("Create \"{query}\"");
            ui.painter_at(rect).text(
                rect.left_center() + vec2(24., 0.),
                Align2::LEFT_CENTER,
                &label,
                FontId::proportional(13.),
                accent(),
            );
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
            if response.clicked() {
                action = Some(ListAction::Create(query.clone(), false));
            }
            if let Some((_, error)) = list.search_error.as_ref().filter(|(q, _)| *q == query) {
                ui.colored_label(red(), error.as_str());
            }
        }
        if files.is_empty() && list.creating.is_none() {
            ui.add_space(4.);
            ui.weak("No environments");
        }
        if let Some((text, focus, error)) = &mut list.creating {
            let mut submit = false;
            let mut cancel = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                let input = ui.add(
                    TextEdit::singleline(text)
                        .hint_text("Environment name...")
                        .desired_width(width - 52.),
                );
                if std::mem::take(focus) {
                    input.request_focus();
                }
                if input.changed() {
                    *error = None;
                }
                let (save, close, hovered) = inline_buttons(ui);
                let enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                submit = save || enter;
                // Escape or a click elsewhere cancels.
                cancel = close || (input.lost_focus() && !enter && !hovered);
            });
            if let Some(error) = error {
                ui.colored_label(red(), error.as_str());
            }
            if cancel {
                list.creating = None;
            } else if submit {
                action = Some(ListAction::Create(text.clone(), true));
            }
        }
        // Clicking below the rows clears the selection.
        let (_, rest) = ui.allocate_exact_size(vec2(width, 16.), Sense::click());
        if rest.clicked() {
            list.selection.clear();
        }
        let area = Rect::from_min_max(top, pos2(top.x + width, ui.cursor().min.y));
        let pressed_outside = ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|pos| !area.contains(pos))
        });
        if pressed_outside {
            list.focused = false;
        }
        if list.focused && !ui.ctx().wants_keyboard_input() {
            let delete = ui.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Delete)
                    || i.consume_key(Modifiers::COMMAND, Key::Backspace)
            });
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
                list.selection.select_all(&shown);
            } else if delete {
                let selected = list.selection.visible(&shown);
                let targets = if selected.is_empty() {
                    open.iter().filter(|f| shown.contains(f)).cloned().collect()
                } else {
                    selected
                };
                if !targets.is_empty() {
                    action = Some(ListAction::Delete(targets));
                }
            } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                list.selection.clear();
            }
        }
        action
    }

    fn list_action(&mut self, action: ListAction) {
        let Some(root) = self.env_root() else {
            return;
        };
        let files = self.c.sidebar.tree.environments.clone();
        match action {
            ListAction::Open(file) => self.open_environment(&file),
            ListAction::Activate(file) => {
                let name = envmodel::stem(&file);
                let toast = (
                    format!("Environment \"{name}\" activated"),
                    "Failed to activate environment".into(),
                );
                self.activate_environment(Some(file), toast);
            }
            ListAction::Import => self.open_import(),
            ListAction::Export(files) => self.open_export(&files),
            ListAction::StartCreate => {
                if self.c.env_editor.dirty() || self.c.dotenv_pane.dirty() {
                    self.open_env_dialog(EnvDialog::ConfirmSwitch);
                } else {
                    self.c.env_list.creating = Some((String::new(), true, None));
                }
            }
            ListAction::Create(name, inline) => {
                if let Some(error) = envmodel::name_error(&name, &files, None) {
                    match &mut self.c.env_list.creating {
                        Some((_, _, slot)) if inline => *slot = Some(error),
                        _ => self.c.env_list.search_error = Some((name, error)),
                    }
                } else if self.create_environment(
                    &name,
                    if self.env_space == Space::Global {
                        "Global environment created!"
                    } else {
                        "Environment created!"
                    },
                ) {
                    if inline {
                        self.c.env_list.creating = None;
                    } else {
                        self.c.env_list.search.clear();
                    }
                }
            }
            ListAction::Rename(file, name) => {
                if name == envmodel::stem(&file) {
                    self.c.env_list.renaming = None;
                    return;
                }
                if let Some(error) = envmodel::rename_error(&name, &files, Some(&file)) {
                    if let Some(renaming) = &mut self.c.env_list.renaming {
                        renaming.3 = Some(error);
                    }
                    return;
                }
                if let Some(blocker) = self.c.env_editor.rename_blocker(&root, &file) {
                    self.toasts.error(blocker);
                    return;
                }
                match self.c.env_editor.rename(&root, &file, &name) {
                    Ok((target, failed)) => {
                        crate::app::env_editor::rename_toast(&mut self.toasts, &failed);
                        self.c.env_list.renaming = None;
                        self.environment_renamed(&file, &target);
                    }
                    Err(error) => {
                        self.toasts
                            .error("An error occurred while renaming the environment");
                        if let Some(renaming) = &mut self.c.env_list.renaming {
                            renaming.3 = Some(format!("{error:#}"));
                        }
                    }
                }
            }
            ListAction::Copy(file) => self.open_env_dialog(EnvDialog::copy(&file)),
            ListAction::Delete(files) => self.open_env_dialog(EnvDialog::Delete { files }),
        }
    }

    fn environment_renamed(&mut self, from: &str, to: &str) {
        self.c.monitor.invalidate_pending();
        let files = &mut self.c.sidebar.tree.environments;
        files.retain(|file| file != from);
        envmodel::insert_file(files, to);
        if self.active_environment().as_deref() == Some(from) {
            match self.env_space {
                Space::Collection => self.c.selection.environment = Some(to.to_owned()),
                Space::Global => self.set_global_active(Some(to.to_owned())),
            }
        }
        self.global.rescan();
        if self.c.viewed_environment.as_deref() == Some(from) {
            self.c.viewed_environment = Some(to.to_owned());
        }
        if let Some(color) = self.c.env_colors.remove(from) {
            self.c.env_colors.insert(to.to_owned(), color);
        }
        self.c.env_list.selection.rename(from, to);
    }

    fn environment_outcome(&mut self, ctx: &egui::Context, outcome: Outcome) {
        if let Some((from, to)) = &outcome.renamed {
            self.environment_renamed(from, to);
        }
        if let Some((file, color)) = outcome.color {
            match color {
                Some(color) => self.c.env_colors.insert(file, color),
                None => self.c.env_colors.remove(&file),
            };
        }
        match outcome.request {
            Some(Request::Create) => self.open_env_dialog(EnvDialog::create()),
            Some(Request::Copy(file)) => self.open_env_dialog(EnvDialog::copy(&file)),
            Some(Request::Delete(files)) => self.open_env_dialog(EnvDialog::Delete { files }),
            Some(Request::Open(file)) => self.open_environment(&file),
            Some(Request::Import) => self.open_import(),
            None => {}
        }
        if outcome.wrote {
            // Keep the file selected even if a poll that started before the
            // write completes before the collection rescan.
            self.c.monitor.invalidate_pending();
            // Saving a different environment should keep the active session,
            // unless it was a parent of the current one.
            let uses = match (self.active_environment(), self.c.env_editor.viewing()) {
                // A global environment may be a parent of the active one.
                (Some(_), Some(_)) if self.env_space == Space::Global => true,
                (Some(active), Some(file)) => self.c.monitor.uses_environment(&active, file),
                _ => false,
            };
            self.global.rescan();
            if uses && outcome.renamed.is_none() {
                self.c.monitor = Default::default();
                if let Err(error) = self.reset_session() {
                    self.error = Some(error.to_string());
                }
            }
            self.after_save(ctx, Ok(()));
        }
    }

    pub(in crate::app) fn environments(&mut self, ui: &mut Ui) {
        let global = self.env_space == Space::Global;
        if global {
            self.global.watch();
        }
        let Some(root) = self.env_root() else {
            ui.weak("Global environments are unavailable: no settings folder was found.");
            return;
        };
        let previous = self.c.selection.clone();
        let workspace = self.workspace_root().map(Path::to_owned);
        let active = self.active_environment();
        if self.c.env_editor.can_browse() {
            self.c.viewed_environment = viewed_file(
                &self.c.sidebar.tree.environments,
                self.c.viewed_environment.as_ref(),
                active.as_ref(),
            )
            .cloned();
        }
        let dotenv = self.dotenv_root().is_some();
        if !dotenv {
            self.c.dotenv_pane.close();
        }
        let mut action = None;
        let mut dot_action = None;
        let mut outcome = None;
        let mut manage_workspace = false;
        ui.horizontal_top(|ui| {
            let width = (ui.available_width() * 0.24).clamp(184., 248.);
            ui.vertical(|ui| {
                ui.set_width(width);
                ScrollArea::vertical().id_salt("env-list").show(ui, |ui| {
                    action = self.environment_list(ui, width);
                    if active.is_some() && ui.link("Deactivate environment").clicked() {
                        let toast = (
                            "No Environments are active now".into(),
                            "An error occurred while selecting the environment".into(),
                        );
                        self.activate_environment(None, toast);
                    }
                    if dotenv {
                        ui.add_space(14.);
                        ui.separator();
                        dot_action = self.dotenv_section(ui, width);
                    }
                    if let (false, Some(dir)) = (global, &workspace) {
                        ui.add_space(14.);
                        ui.separator();
                        section(ui, "WORKSPACE");
                        manage_workspace = ui
                            .link("Edit workspace .env")
                            .on_hover_text(dir.display().to_string())
                            .clicked();
                    }
                });
            });
            ui.separator();
            ui.add_space(6.);
            ui.vertical(|ui| {
                if self.c.dotenv_pane.doc.is_some() {
                    self.dotenv_details(ui);
                    return;
                }
                // Plain rows a sensitive field sends warn (B20).
                let target = if global {
                    crate::sensitive_scan::Target::Global
                } else {
                    crate::sensitive_scan::Target::Environment
                };
                let viewed: Vec<bruno_files::Field> = self
                    .c
                    .env_editor
                    .doc
                    .as_ref()
                    .map(|doc| {
                        let mut rows: Vec<bruno_files::Field> = doc.variables().cloned().collect();
                        if let Ok(inherited) = doc.inherited_variables() {
                            rows.extend(inherited.map(|r| r.field.clone()));
                        }
                        rows
                    })
                    .unwrap_or_default();
                let used = if global {
                    let environment = self.active_environment_fields(ui.ctx());
                    self.sensitive_used(ui.ctx(), &target, environment, Some(viewed))
                } else {
                    self.sensitive_used(ui.ctx(), &target, viewed, None)
                };
                self.c.env_editor.sensitive = (used, if global { "global" } else { "environment" });
                ScrollArea::vertical().id_salt("env-details").show(ui, |ui| {
                    let files = self.c.sidebar.tree.environments.clone();
                    outcome = Some(self.c.env_editor.show(
                        ui,
                        &root,
                        &self.c.viewed_environment,
                        &files,
                        &self.c.env_colors,
                        &mut self.toasts,
                    ));
                    if !global {
                        ui.add_space(20.);
                        ui.separator();
                        ui.add_space(8.);
                        heading(ui, Icon::Terminal, "System variables");
                        ui.weak("Share names with this collection. Collection and workspace .env values take precedence.");
                        system_variables(ui, &mut self.c.system_key, &mut self.c.selection.system_keys);
                    }
                });
            });
        });
        if let Some(outcome) = outcome {
            self.environment_outcome(ui.ctx(), outcome);
        }
        if let Some(action) = action {
            self.list_action(action);
        }
        if let Some(action) = dot_action {
            self.dotenv_action(action);
        }
        self.apply_selection(previous);
        if manage_workspace {
            if let Some(dir) = self.c.selection.workspace.clone() {
                match crate::dotenv::Manager::workspace(&dir) {
                    Ok(manager) => self.c.manager = Some(manager),
                    Err(err) => self.error = Some(err.to_string()),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browsing_another_environment_keeps_the_active_choice() {
        let files = vec!["Local.bru".to_string(), "QA.bru".to_string()];
        let active = Some(&files[0]);
        let viewed = Some(&files[1]);
        assert_eq!(viewed_file(&files, viewed, active), viewed);
        assert_eq!(viewed_file(&files[..1], viewed, active), active);
        assert_eq!(viewed_file(&files, None, viewed), viewed);
        assert_eq!(viewed_file(&[], viewed, active), None);
    }
}
