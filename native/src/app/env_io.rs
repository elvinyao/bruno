//! Bruno's ExportEnvironmentModal and ImportEnvironmentModal for the
//! collection's or the workspace's environments.
use super::{env_dialogs::EnvDialog, env_space::Space, *};
use crate::{
    envio::{self, ExportEnv, ExportFormat, ImportedEnv, Status, Step, Unreadable},
    envmodel,
};
use bruno_files::EnvironmentDocument;

pub(super) struct Export {
    space: Space,
    envs: Vec<ExportEnv>,
    visible: Vec<usize>,
    selected: Vec<bool>,
    format: ExportFormat,
    location: String,
}

#[derive(Default)]
pub(super) struct Import {
    space: Space,
    /// None until files were read: the upload step.
    envs: Option<Vec<ImportedEnv>>,
    invalid: Vec<Unreadable>,
    statuses: Vec<Status>,
    selected: HashSet<usize>,
    replace: HashSet<usize>,
    filter: String,
    /// Collapsed groups: New, Already exists, Could not be read.
    collapsed: [bool; 3],
}

pub(super) enum EnvIo {
    Export(Export),
    Import(Import),
}

impl EnvIo {
    fn space(&self) -> Space {
        match self {
            EnvIo::Export(e) => e.space,
            EnvIo::Import(i) => i.space,
        }
    }
}

fn kind(space: Space) -> &'static str {
    match space {
        Space::Collection => "collection",
        Space::Global => "global",
    }
}

/// A checkbox drawn in the app's style; `mixed` shows a dash.
fn check(ui: &mut Ui, checked: bool, mixed: bool, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(16., 16.), Sense::click());
    let on = checked || mixed;
    let r = Rect::from_center_size(rect.center(), vec2(14., 14.));
    if on {
        ui.painter().rect_filled(r, 3, accent());
    } else {
        let edge = if response.hovered() { muted() } else { edge() };
        ui.painter()
            .rect_stroke(r, 3, Stroke::new(1.2_f32, edge), StrokeKind::Inside);
    }
    if mixed && !checked {
        let y = r.center().y;
        ui.painter().line_segment(
            [pos2(r.left() + 3.5, y), pos2(r.right() - 3.5, y)],
            Stroke::new(1.6_f32, crate::theme::on_accent()),
        );
    } else if checked {
        Icon::Check.paint(ui, r.center(), 12., crate::theme::on_accent());
    }
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, checked, label));
    response
}

/// A small rounded count badge.
fn count(ui: &mut Ui, n: usize) {
    let text = ui
        .painter()
        .layout_no_wrap(n.to_string(), FontId::proportional(10.5), muted());
    let (rect, _) =
        ui.allocate_exact_size(vec2((text.size().x + 10.).max(18.), 16.), Sense::hover());
    ui.painter().rect_filled(rect, 8, lift());
    ui.painter()
        .galley(rect.center() - text.size() / 2., text, muted());
}

fn footer(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    ui.add_space(6.);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
    ui.painter().rect_filled(line, 0, lift());
    ui.add_space(8.);
    ui.horizontal(|ui| {
        left(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(bold(16.)).color(ink()));
    ui.add_space(8.);
}

/// What a dropped or picked file holds.
fn read_paths(
    paths: Vec<(String, Option<PathBuf>, Option<Vec<u8>>)>,
) -> (Vec<ImportedEnv>, Vec<Unreadable>) {
    let mut files = Vec::new();
    let mut failed = Vec::new();
    for (name, path, bytes) in paths {
        match bytes.map(Ok).or_else(|| path.map(std::fs::read)) {
            Some(Ok(bytes)) => files.push((name, bytes)),
            Some(Err(error)) => failed.push(Unreadable {
                file_name: name,
                error: error.to_string(),
            }),
            None => {}
        }
    }
    let (envs, mut invalid) = envio::read_files(&files);
    failed.append(&mut invalid);
    (envs, failed)
}

impl App {
    fn env_names(&self) -> Vec<String> {
        self.c
            .sidebar
            .tree
            .environments
            .iter()
            .map(|f| envmodel::stem(f).to_owned())
            .collect()
    }

    /// Open the export modal for the current space, with `preselected`
    /// files (Bruno's row menu Export) or everything.
    pub(super) fn open_export(&mut self, preselected: &[String]) {
        let Some(root) = self.env_root() else {
            return;
        };
        let mut envs = Vec::new();
        let mut chosen = Vec::new();
        for file in &self.c.sidebar.tree.environments {
            let Ok(doc) = EnvironmentDocument::open(&root, file) else {
                continue;
            };
            if preselected.contains(file) {
                chosen.push(envs.len());
            }
            // Bruno exports the rows in file order, secrets among them.
            let active = doc.active_secret_names();
            let secrets: Vec<_> = doc
                .secret_names()
                .iter()
                .zip(doc.secret_slots())
                .map(|(n, slot)| (*slot, envio::EnvVar::secret(n, active.contains(n))))
                .collect();
            let mut variables = Vec::new();
            let mut pending = secrets.into_iter().peekable();
            for (i, field) in doc.variables().enumerate() {
                while let Some((_, var)) = pending.next_if(|(slot, _)| *slot <= i) {
                    variables.push(var);
                }
                variables.push(envio::EnvVar::from_field(field));
            }
            variables.extend(pending.map(|(_, var)| var));
            envs.push(ExportEnv {
                name: doc.name().to_owned(),
                variables,
                color: doc.color().map(str::to_owned),
                parent: doc.parent_name().map(str::to_owned),
            });
        }
        let links: Vec<_> = envs
            .iter()
            .map(|e| (e.name.clone(), e.parent.clone()))
            .collect();
        let visible = envio::export_visible(&links, &chosen);
        let selected = (0..envs.len())
            .map(|i| visible.contains(&i) && (chosen.is_empty() || chosen.contains(&i)))
            .collect::<Vec<_>>();
        let n = selected.iter().filter(|s| **s).count();
        self.c.env_io = Some(EnvIo::Export(Export {
            space: self.env_space,
            envs,
            visible,
            selected,
            format: envio::adjust_format(ExportFormat::SingleFile, n),
            location: String::new(),
        }));
    }

    /// Open the import modal, unless an environment or .env draft is open:
    /// an import may replace the file under it.
    pub(super) fn open_import(&mut self) {
        if self.c.env_editor.dirty() || self.c.dotenv_pane.dirty() {
            self.open_env_dialog(EnvDialog::ConfirmSwitch);
            return;
        }
        self.c.env_io = Some(EnvIo::Import(Import {
            space: self.env_space,
            ..Default::default()
        }));
    }

    pub(super) fn env_io(&mut self, ctx: &egui::Context) {
        let Some(space) = self.c.env_io.as_ref().map(EnvIo::space) else {
            return;
        };
        self.with_space(space, |app| {
            let Some(io) = app.c.env_io.take() else {
                return;
            };
            let keep = match io {
                EnvIo::Export(mut export) => {
                    let keep = app.export_modal(ctx, &mut export);
                    keep.then_some(EnvIo::Export(export))
                }
                EnvIo::Import(mut import) => {
                    let keep = app.import_modal(ctx, &mut import);
                    keep.then_some(EnvIo::Import(import))
                }
            };
            if app.c.env_io.is_none() {
                app.c.env_io = keep;
            }
        });
    }

    fn export_modal(&mut self, ctx: &egui::Context, export: &mut Export) -> bool {
        let mut keep = true;
        let mut run = false;
        let modal = Modal::new(Id::new("env-export")).show(ctx, |ui| {
            ui.set_width(440.);
            ui.spacing_mut().item_spacing.y = 6.;
            title(ui, "Export Environments");
            let heading = match export.space {
                Space::Global => "Global Environments",
                Space::Collection => "Collection Environments",
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(heading).font(bold(13.)));
                if !export.visible.is_empty() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let all = export.visible.iter().all(|&i| export.selected[i]);
                        let label = if all { "Deselect All" } else { "Select All" };
                        if ui
                            .link(RichText::new(label).size(12.).color(accent()))
                            .clicked()
                        {
                            for &i in &export.visible {
                                export.selected[i] = !all;
                            }
                        }
                    });
                }
            });
            if export.visible.is_empty() {
                ui.add_space(12.);
                ui.vertical_centered(|ui| {
                    ui.weak(format!("No {} environments", kind(export.space)));
                });
                ui.add_space(12.);
            } else {
                let links: Vec<_> = export
                    .envs
                    .iter()
                    .map(|e| (e.name.clone(), e.parent.clone()))
                    .collect();
                let warnings = envio::unselected_parents(&links, &export.selected);
                Frame::new()
                    .stroke(Stroke::new(1_f32, lift()))
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            for &i in &export.visible {
                                ui.horizontal(|ui| {
                                    let name = &export.envs[i].name;
                                    let toggle = check(ui, export.selected[i], false, name);
                                    let label = ui.add(
                                        Label::new(RichText::new(name).size(13.))
                                            .truncate()
                                            .sense(Sense::click()),
                                    );
                                    if toggle.clicked() || label.clicked() {
                                        export.selected[i] = !export.selected[i];
                                    }
                                });
                                if !warnings[i].is_empty() {
                                    ui.horizontal(|ui| {
                                        ui.add_space(22.);
                                        let (r, _) =
                                            ui.allocate_exact_size(vec2(14., 14.), Sense::hover());
                                        Icon::AlertTriangle.paint(ui, r.center(), 12., accent());
                                        ui.label(
                                            RichText::new("inherits").size(12.).color(muted()),
                                        );
                                        ui.label(
                                            RichText::new(warnings[i].join(", "))
                                                .size(12.)
                                                .strong(),
                                        );
                                    });
                                }
                            }
                        });
                    });
            }
            let n = export.selected.iter().filter(|s| **s).count();
            export.format = envio::adjust_format(export.format, n);
            if n > 0 {
                ui.add_space(8.);
                ui.label(RichText::new("Export Format").font(bold(13.)));
                let options = if n > 1 {
                    [
                        (
                            ExportFormat::SingleFile,
                            "All environments in one JSON array",
                        ),
                        (
                            ExportFormat::Folder,
                            "Each environment as a separate JSON file",
                        ),
                    ]
                } else {
                    [
                        (
                            ExportFormat::SingleObject,
                            "Export as a single environment JSON object",
                        ),
                        (
                            ExportFormat::Folder,
                            "Each environment as a separate JSON file",
                        ),
                    ]
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.;
                    for (format, tip) in options {
                        let label = if format == ExportFormat::Folder {
                            "Separate files in folder"
                        } else {
                            "Single JSON file"
                        };
                        let enabled = format != ExportFormat::Folder || n > 1;
                        ui.add_enabled_ui(enabled, |ui| {
                            ui.radio_value(&mut export.format, format, label)
                                .on_hover_text(tip);
                        });
                    }
                });
            }
            ui.add_space(8.);
            ui.label(RichText::new("Location").font(bold(13.)));
            ui.add_enabled_ui(n > 0, |ui| {
                let field = ui.add(
                    TextEdit::singleline(&mut export.location)
                        .hint_text("Select a target location")
                        .desired_width(f32::INFINITY),
                );
                // Bruno browses on any click of the field.
                let browse = Id::new("env-export-location");
                if field.clicked() {
                    let dialog = rfd::FileDialog::new();
                    crate::picker::open(ui.ctx(), browse, move || dialog.pick_folder());
                }
                if let Some(dir) = crate::picker::answer::<PathBuf>(ui.ctx(), browse) {
                    export.location = dir.display().to_string();
                }
            });
            let label = format!(
                "Export {}Environment{}",
                if n > 0 {
                    format!("{n} ")
                } else {
                    String::new()
                },
                if n == 1 { "" } else { "s" }
            );
            footer(
                ui,
                |_| {},
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    run = ui
                        .add_enabled_ui(n > 0, |ui| primary(ui, &label))
                        .inner
                        .clicked();
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                },
            );
        });
        if modal.should_close() {
            keep = false;
        }
        if run {
            let chosen: Vec<_> = export
                .envs
                .iter()
                .zip(&export.selected)
                .filter(|(_, s)| **s)
                .map(|(e, _)| e.clone())
                .collect();
            let location = export.location.trim();
            if location.is_empty() {
                self.toasts
                    .error("Please select a location to save the files");
            } else if chosen.is_empty() {
                self.toasts
                    .error("Please select at least one environment to export");
            } else {
                let now = envio::iso8601(std::time::SystemTime::now());
                let kind = kind(export.space);
                match envio::export(Path::new(location), &chosen, export.format, kind, &now) {
                    Ok(_) => {
                        self.toasts.success(if export.format == ExportFormat::Folder {
                            format!(
                                "Environments exported successfully to bruno-{kind}-environments folder"
                            )
                        } else {
                            "Environment(s) exported successfully".to_owned()
                        });
                        keep = false;
                    }
                    Err(error) => {
                        let message = error.to_string();
                        self.toasts.error(if message.is_empty() {
                            "Failed to export environments".to_owned()
                        } else {
                            message
                        });
                    }
                }
            }
        }
        keep
    }

    fn import_modal(&mut self, ctx: &egui::Context, import: &mut Import) -> bool {
        let heading = match import.space {
            Space::Global => "Import global environments",
            Space::Collection => "Import environments",
        };
        if import.envs.is_none() {
            return self.upload_step(ctx, import, heading);
        }
        let mut keep = true;
        let mut run = false;
        let modal = Modal::new(Id::new("env-import")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.spacing_mut().item_spacing.y = 6.;
            let envs = import.envs.as_deref().unwrap_or_default();
            let total = envs.len();
            ui.horizontal(|ui| {
                ui.label(RichText::new(heading).font(bold(16.)).color(ink()));
                ui.label(
                    RichText::new(format!("{} found", total + import.invalid.len()))
                        .size(12.)
                        .color(muted()),
                );
            });
            ui.add_space(6.);
            let duplicates = import
                .statuses
                .iter()
                .filter(|s| **s == Status::Duplicate)
                .count();
            if duplicates > 0 || !import.invalid.is_empty() {
                Frame::new()
                    .fill(accent().gamma_multiply(0.08))
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if duplicates > 0 {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(vec2(14., 14.), Sense::hover());
                                Icon::AlertTriangle.paint(ui, r.center(), 13., accent());
                                ui.label(RichText::new(duplicates.to_string()).strong());
                                let verb = if duplicates > 1 { "exist" } else { "exists" };
                                ui.label(format!("already {verb} with the same name"));
                            });
                        }
                        if !import.invalid.is_empty() {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(vec2(14., 14.), Sense::hover());
                                paint_glyph(ui, Glyph::Ban, r.center(), 13., red());
                                ui.label(RichText::new(import.invalid.len().to_string()).strong());
                                ui.label("could not be read and will be skipped");
                            });
                        }
                    });
                ui.add_space(4.);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                let (r, _) = ui.allocate_exact_size(vec2(22., 28.), Sense::hover());
                Icon::Search.paint(ui, r.center(), 13., muted());
                ui.add(
                    TextEdit::singleline(&mut import.filter)
                        .hint_text("Filter by name")
                        .frame(false)
                        .desired_width(f32::INFINITY),
                );
            });
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
            ui.painter().rect_filled(line, 0, lift());
            let query = import.filter.trim().to_lowercase();
            let matches = |name: &str| name.to_lowercase().contains(&query);
            let group = |status: Status| -> Vec<usize> {
                (0..total)
                    .filter(|&i| import.statuses[i] == status && matches(&envs[i].name))
                    .collect()
            };
            let new = group(Status::New);
            let dupes = group(Status::Duplicate);
            let invalid: Vec<usize> = (0..import.invalid.len())
                .filter(|&i| matches(&import.invalid[i].file_name))
                .collect();
            ScrollArea::vertical().max_height(300.).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (slot, title, rows) in [(0, "New", &new), (1, "Already exists", &dupes)] {
                    let on = rows.iter().filter(|i| import.selected.contains(i)).count();
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.;
                        let all = !rows.is_empty() && on == rows.len();
                        if check(ui, all, on > 0, title).clicked() {
                            for &i in rows {
                                if all {
                                    import.selected.remove(&i);
                                } else {
                                    import.selected.insert(i);
                                }
                            }
                        }
                        if group_header(ui, title, rows.len(), import.collapsed[slot]) {
                            import.collapsed[slot] = !import.collapsed[slot];
                        }
                    });
                    if import.collapsed[slot] {
                        continue;
                    }
                    for &i in rows {
                        ui.horizontal(|ui| {
                            ui.add_space(22.);
                            let name = &envs[i].name;
                            let on = import.selected.contains(&i);
                            let toggle = check(ui, on, false, name);
                            let width = ui.available_width() - if slot == 1 { 128. } else { 0. };
                            let label = ui.add_sized(
                                [width.max(60.), 26.],
                                Label::new(RichText::new(name).size(13.))
                                    .truncate()
                                    .sense(Sense::click()),
                            );
                            if toggle.clicked() || label.clicked() {
                                if on {
                                    import.selected.remove(&i);
                                } else {
                                    import.selected.insert(i);
                                }
                            }
                            if slot == 1 {
                                let replace = import.replace.contains(&i);
                                if resolution(ui, replace) != replace {
                                    if replace {
                                        import.replace.remove(&i);
                                    } else {
                                        import.replace.insert(i);
                                    }
                                }
                            }
                        });
                    }
                    ui.add_space(4.);
                }
                if !invalid.is_empty() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.;
                        let (r, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                        paint_glyph(ui, Glyph::Ban, r.center(), 13., red());
                        if group_header(ui, "Could not be read", invalid.len(), import.collapsed[2])
                        {
                            import.collapsed[2] = !import.collapsed[2];
                        }
                    });
                    if !import.collapsed[2] {
                        for &i in &invalid {
                            let item = &import.invalid[i];
                            ui.horizontal(|ui| {
                                ui.add_space(22.);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.;
                                    ui.add(
                                        Label::new(RichText::new(&item.file_name).size(13.))
                                            .truncate(),
                                    );
                                    ui.label(RichText::new(&item.error).size(11.5).color(red()));
                                });
                            });
                        }
                    }
                }
                if !query.is_empty() && new.is_empty() && dupes.is_empty() && invalid.is_empty() {
                    ui.add_space(12.);
                    ui.vertical_centered(|ui| ui.weak("No environments match your filter"));
                }
            });
            let n = import.selected.len();
            footer(
                ui,
                |ui| {
                    ui.label(RichText::new(format!("{n}/{total}")).strong());
                    ui.label(RichText::new("selected").color(muted()));
                },
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    let label = if n > 0 {
                        format!("Import ({n})")
                    } else {
                        "Import".to_owned()
                    };
                    run = ui
                        .add_enabled_ui(n > 0, |ui| primary(ui, &label))
                        .inner
                        .clicked();
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                },
            );
        });
        if modal.should_close() && !run {
            keep = false;
        }
        if run {
            if import.selected.is_empty() {
                self.toasts.error("No environments selected to import");
            } else {
                self.commit_import(import);
                keep = false;
            }
        }
        keep
    }

    fn upload_step(&mut self, ctx: &egui::Context, import: &mut Import, heading: &str) -> bool {
        let mut keep = true;
        let mut picked = None;
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            picked = Some(
                dropped
                    .into_iter()
                    .map(|f| {
                        let name = f
                            .path
                            .as_ref()
                            .and_then(|p| p.file_name())
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or(f.name);
                        (name, f.path, f.bytes.map(|b| b.to_vec()))
                    })
                    .collect::<Vec<_>>(),
            );
        }
        let modal = Modal::new(Id::new("env-import")).show(ctx, |ui| {
            ui.set_width(460.);
            title(ui, heading);
            let (rect, zone) =
                ui.allocate_exact_size(vec2(ui.available_width(), 180.), Sense::click());
            let active = hovering || zone.hovered();
            ui.painter().rect(
                rect,
                10,
                if active { accent().gamma_multiply(0.06) } else { rail() },
                Stroke::new(1_f32, if active { accent() } else { edge() }),
                StrokeKind::Inside,
            );
            let c = rect.center();
            let tint = if active { accent() } else { muted() };
            ui.painter().circle_filled(c - vec2(0., 38.), 22., bg());
            paint_glyph(ui, Glyph::Import, c - vec2(0., 38.), 20., tint);
            if hovering {
                ui.painter().text(
                    c + vec2(0., 6.),
                    Align2::CENTER_CENTER,
                    "Drop your environment files here",
                    bold(14.),
                    accent(),
                );
            } else {
                ui.painter().text(
                    c + vec2(0., 2.),
                    Align2::CENTER_CENTER,
                    "Import your environments",
                    bold(14.),
                    ink(),
                );
                let text = ui.painter().layout(
                    "Drag & drop JSON files or click to browse. Supports both Bruno and Postman formats."
                        .to_owned(),
                    FontId::proportional(12.),
                    muted(),
                    rect.width() - 80.,
                );
                let at = pos2(c.x - text.size().x / 2., c.y + 18.);
                ui.painter().galley(at, text, muted());
            }
            zone.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Import your environments"));
            let browse = Id::new("env-import-files");
            if zone.clicked() {
                let dialog = rfd::FileDialog::new().add_filter("JSON", &["json"]);
                crate::picker::open(ui.ctx(), browse, move || dialog.pick_files());
            }
            if let Some(files) = crate::picker::answer::<Vec<PathBuf>>(ui.ctx(), browse) {
                picked = Some(
                    files
                        .into_iter()
                        .map(|p| {
                            let name = p
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            (name, Some(p), None)
                        })
                        .collect(),
                );
            }
            footer(
                ui,
                |_| {},
                |ui| {
                    if ui.button("Cancel").clicked() {
                        keep = false;
                    }
                },
            );
        });
        if modal.should_close() {
            keep = false;
        }
        if let Some(files) = picked.filter(|f| !f.is_empty()) {
            let (envs, invalid) = read_paths(files);
            let existing = self.env_names();
            import.statuses = envio::statuses(&envs, &existing);
            import.selected = (0..envs.len()).collect();
            import.replace.clear();
            import.invalid = invalid;
            import.envs = Some(envs);
        }
        keep
    }

    fn commit_import(&mut self, import: &Import) {
        let Some(root) = self.env_root() else {
            return;
        };
        let envs = import.envs.as_deref().unwrap_or_default();
        if self.env_space == Space::Global {
            if let Err(error) = crate::globalenv::ensure(&root) {
                self.toasts.error(format!("{error:#}"));
                return;
            }
        }
        let files = self.c.sidebar.tree.environments.clone();
        let existing = self.env_names();
        let ext = self.environment_format();
        let mut chosen: Vec<_> = import.selected.iter().copied().collect();
        chosen.sort_unstable();
        let steps = envio::plan(envs, &import.statuses, &chosen, &import.replace, &existing);
        let (mut imported, mut failed) = (0, 0);
        let mut first_error: Option<String> = None;
        for (step, parent) in steps {
            let result = match &step {
                Step::Create { index, name } => {
                    let mut seed = envs[*index].seed();
                    seed.parent = parent;
                    let file = format!("{name}.{ext}");
                    // The planned name is sanitized; check what is left.
                    match envmodel::name_error(name, &[], None) {
                        Some(error) => Err(anyhow::anyhow!("{name}: {error}")),
                        None => EnvironmentDocument::create_seeded(&root, &file, &seed)
                            .map(|_| (file, seed.color))
                            .map_err(|e| anyhow::anyhow!("{name}: {e}")),
                    }
                }
                Step::Replace { index, existing } => {
                    let mut seed = envs[*index].seed();
                    seed.parent = parent;
                    let file = files
                        .iter()
                        .find(|f| envmodel::stem(f) == existing)
                        .cloned()
                        .unwrap_or_default();
                    if self.c.env_editor.viewing() == Some(file.as_str())
                        && self.c.env_editor.dirty()
                    {
                        // Never replace the file under an unsaved draft.
                        Err(anyhow::anyhow!(
                            "{existing}: save or discard its unsaved changes first"
                        ))
                    } else {
                        EnvironmentDocument::open(&root, &file)
                            .and_then(|doc| doc.replace_seeded(&seed))
                            .map(|_| (file, seed.color))
                            .map_err(|e| anyhow::anyhow!("{existing}: {e}"))
                    }
                }
            };
            match result {
                Ok((file, color)) => {
                    imported += 1;
                    match color {
                        Some(color) => self.c.env_colors.insert(file.clone(), color),
                        None => self.c.env_colors.remove(&file),
                    };
                    if matches!(step, Step::Replace { .. }) {
                        if self.c.env_editor.viewing() == Some(file.as_str()) {
                            self.c.env_editor.refresh();
                        }
                        self.c.monitor.invalidate_pending();
                    } else {
                        self.environment_added(file);
                    }
                }
                Err(error) => {
                    failed += 1;
                    first_error.get_or_insert(format!("{error:#}"));
                }
            }
        }
        if failed > 0 {
            let first = first_error.unwrap_or_default();
            self.toasts
                .error(format!("{failed} environment(s) failed to import: {first}"));
        } else if imported > 0 {
            self.toasts.success(if imported > 1 {
                format!("{imported} environments imported successfully")
            } else {
                "Environment imported successfully".to_owned()
            });
        }
        if imported > 0 {
            // A replaced file may be the active environment or its parent.
            // The file monitor picks that up on its next look and resets
            // the session then; requests that are running keep running.
            self.c.monitor.invalidate_pending();
            self.global.rescan();
        }
    }
}

/// A group's chevron, title and count. Returns whether it was clicked.
fn group_header(ui: &mut Ui, title: &str, n: usize, collapsed: bool) -> bool {
    let response = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            let chevron = if collapsed {
                Icon::ChevronRight
            } else {
                Icon::ChevronDown
            };
            let (r, _) = ui.allocate_exact_size(vec2(12., 26.), Sense::hover());
            chevron.paint(ui, r.center(), 11., muted());
            ui.label(RichText::new(title).font(bold(13.)));
            count(ui, n);
        })
        .response
        .interact(Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::CollapsingHeader, true, title));
    response.clicked()
}

/// The New / Replace switch of a duplicate. Returns whether Replace is on.
fn resolution(ui: &mut Ui, replace: bool) -> bool {
    let mut choice = replace;
    Frame::new()
        .fill(rail())
        .corner_radius(6)
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            for (label, value, tip) in [
                ("New", false, "Import as a new environment"),
                ("Replace", true, "Replace existing"),
            ] {
                let selected = replace == value;
                let text =
                    RichText::new(label)
                        .size(12.)
                        .color(if selected { ink() } else { muted() });
                let button = Button::new(text)
                    .fill(if selected { bg() } else { Color32::TRANSPARENT })
                    .stroke(Stroke::NONE)
                    .corner_radius(4)
                    .min_size(vec2(54., 20.));
                if ui.add(button).on_hover_text(tip).clicked() {
                    choice = value;
                }
            }
        });
    choice
}
