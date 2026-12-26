//! The collection Protobuf tab: proto files that gRPC requests pick from and
//! the import paths their imports resolve against, saved to bruno.json
//! (`protobuf`) or opencollection.yml (`config.protobuf`) as Bruno does.
use super::*;

const PROTO_TIP: &str = "Keep your proto files within the collection folder or the corresponding git repository to ensure paths remain valid when sharing the collection.";
const IMPORT_TIP: &str = "Add directories that contain proto files to be imported. These paths help resolve import statements in your proto files.";

/// What a click in the tables asks for; file dialogs run after drawing.
enum Act {
    AddFiles,
    ReplaceFile(usize),
    RemoveFile(usize),
    AddDir,
    ReplaceDir(usize),
    RemoveDir(usize),
}

fn title(ui: &mut Ui, text: &str, tip: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(text).font(bold(13.)));
        ui.add_space(4.);
        info_tip(ui, tip);
    });
    ui.add_space(8.);
}

fn warning(ui: &mut Ui, text: &str) {
    Frame::new()
        .fill(red().gamma_multiply(0.07))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let rect = ui.allocate_space(vec2(14., 14.)).1;
                Icon::AlertTriangle.paint(ui, rect.center(), 13., red());
                ui.label(RichText::new(text).color(red()).size(12.));
            });
        });
    ui.add_space(8.);
}

fn cell<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        vec2(width, 26.),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_width(width);
            add(ui)
        },
    )
    .inner
}

/// A bordered table: column headings, then `rows` rows or the empty state.
fn table(
    ui: &mut Ui,
    columns: &[(&str, f32)],
    rows: usize,
    empty: (bool, &str),
    mut row: impl FnMut(&mut Ui, usize, &[f32]),
) {
    Frame::new()
        .stroke(Stroke::new(1_f32, edge()))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let fixed: f32 = columns.iter().map(|(_, w)| w).sum();
            let spacing = ui.spacing().item_spacing.x * (columns.len() as f32 - 1.);
            let flexible = (ui.available_width() - fixed - spacing).max(120.);
            let widths: Vec<f32> = columns
                .iter()
                .map(|(_, w)| if *w == 0. { flexible } else { *w })
                .collect();
            ui.horizontal(|ui| {
                for ((heading, _), width) in columns.iter().zip(&widths) {
                    cell(ui, *width, |ui| {
                        if *heading == "Actions" {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(*heading).color(muted()).size(11.5));
                            });
                        } else {
                            ui.label(RichText::new(*heading).color(muted()).size(11.5));
                        }
                    });
                }
            });
            let line = ui.available_rect_before_wrap();
            ui.painter()
                .hline(line.x_range(), line.top() + 2., Stroke::new(1_f32, edge()));
            ui.add_space(6.);
            if rows == 0 {
                ui.vertical_centered(|ui| {
                    ui.add_space(8.);
                    let rect = ui.allocate_space(vec2(26., 26.)).1;
                    if empty.0 {
                        Icon::Folder.paint(ui, rect.center(), 22., muted());
                    } else {
                        paint_glyph(ui, Glyph::File, rect.center(), 20., muted());
                    }
                    ui.label(RichText::new(empty.1).color(muted()).size(12.5));
                    ui.add_space(8.);
                });
            }
            for index in 0..rows {
                ui.horizontal(|ui| row(ui, index, &widths));
            }
        });
}

/// A name cell: the icon, the resolved name and the not-found marker.
fn name_cell(ui: &mut Ui, folder: bool, name: &str, exists: bool) {
    let rect = ui.allocate_space(vec2(16., 16.)).1;
    if folder {
        Icon::Folder.paint(ui, rect.center(), 15., muted());
    } else {
        paint_glyph(ui, Glyph::File, rect.center(), 14., muted());
    }
    ui.add(Label::new(name).truncate()).on_hover_text(name);
    if !exists {
        let rect = ui.allocate_space(vec2(14., 14.)).1;
        Icon::AlertTriangle.paint(ui, rect.center(), 12., red());
    }
}

fn add_link(ui: &mut Ui, label: &str) -> bool {
    ui.add_space(4.);
    ui.add(Button::new(RichText::new(label).color(accent()).size(12.5)).frame(false))
        .clicked()
}

impl App {
    pub(in crate::app::collection) fn protobuf_tab(&mut self, ui: &mut Ui, root: &Path) {
        let page = &mut self.c.config_page;
        page.load(root);
        if let Some(error) = &page.error {
            ui.colored_label(red(), error);
            if ui.link("Reload").clicked() {
                page.file = None;
                page.error = None;
            }
            ui.add_space(8.);
        }
        let Some(file) = &mut page.file else { return };
        let protobuf = &mut file.config.protobuf;
        let mut act = None;
        let mut save = false;
        ScrollArea::vertical()
            .id_salt(("collection-protobuf", root))
            .show(ui, |ui| {
                ui.set_max_width(820.);
                // Proto files.
                let files: Vec<(String, bool)> = protobuf
                    .proto_files
                    .iter()
                    .map(|path| {
                        (
                            collconfig::resolved_name(root, path),
                            collconfig::proto_file_exists(root, path),
                        )
                    })
                    .collect();
                title(
                    ui,
                    &format!("Proto Files ({})", protobuf.proto_files.len()),
                    PROTO_TIP,
                );
                if files.iter().any(|(_, exists)| !exists) {
                    warning(
                        ui,
                        "Some proto files cannot be found. Use the replace option to update their locations.",
                    );
                }
                table(
                    ui,
                    &[("File", 210.), ("Path", 0.), ("Actions", 56.)],
                    files.len(),
                    (false, "No proto files added"),
                    |ui, index, widths| {
                        let (name, exists) = &files[index];
                        cell(ui, widths[0], |ui| name_cell(ui, false, name, *exists));
                        cell(ui, widths[1], |ui| {
                            let path = &protobuf.proto_files[index];
                            ui.add(Label::new(RichText::new(path).color(muted()).size(12.)).truncate())
                                .on_hover_text(path.as_str());
                        });
                        cell(ui, widths[2], |ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if Icon::Trash.button(ui, "Remove file").clicked() {
                                    act = Some(Act::RemoveFile(index));
                                }
                                if !exists && glyph_button(ui, Glyph::Import, "Replace file").clicked() {
                                    act = Some(Act::ReplaceFile(index));
                                }
                            });
                        });
                    },
                );
                if add_link(ui, "+ Add Proto File") {
                    act = Some(Act::AddFiles);
                }
                ui.add_space(22.);

                // Import paths.
                let dirs: Vec<(String, bool)> = protobuf
                    .import_paths
                    .iter()
                    .map(|import| {
                        (
                            collconfig::resolved_name(root, &import.path),
                            collconfig::import_path_exists(root, &import.path),
                        )
                    })
                    .collect();
                title(
                    ui,
                    &format!("Import Paths ({})", protobuf.import_paths.len()),
                    IMPORT_TIP,
                );
                if dirs.iter().any(|(_, exists)| !exists) {
                    warning(
                        ui,
                        "Some import paths cannot be found at their specified locations.",
                    );
                }
                table(
                    ui,
                    &[("", 22.), ("Directory", 190.), ("Path", 0.), ("Actions", 56.)],
                    dirs.len(),
                    (true, "No import paths added"),
                    |ui, index, widths| {
                        let (name, exists) = &dirs[index];
                        let import = &mut protobuf.import_paths[index];
                        cell(ui, widths[0], |ui| {
                            let tip = if import.enabled {
                                "Disable this import path"
                            } else {
                                "Enable this import path"
                            };
                            ui.add(Checkbox::without_text(&mut import.enabled))
                                .on_hover_text(tip);
                        });
                        cell(ui, widths[1], |ui| name_cell(ui, true, name, *exists));
                        cell(ui, widths[2], |ui| {
                            ui.add(
                                Label::new(RichText::new(&import.path).color(muted()).size(12.))
                                    .truncate(),
                            )
                            .on_hover_text(import.path.as_str());
                        });
                        cell(ui, widths[3], |ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if Icon::Trash.button(ui, "Remove import path").clicked() {
                                    act = Some(Act::RemoveDir(index));
                                }
                                if !exists
                                    && glyph_button(ui, Glyph::Import, "Replace directory")
                                        .clicked()
                                {
                                    act = Some(Act::ReplaceDir(index));
                                }
                            });
                        });
                    },
                );
                if add_link(ui, "+ Add Import Path") {
                    act = Some(Act::AddDir);
                }
                ui.add_space(10.);
                save = save_button(ui);
            });
        let proto_dialog = || {
            rfd::FileDialog::new()
                .add_filter("Proto Files", &["proto"])
                .set_directory(root)
        };
        let relative = |path: &Path| collconfig::relative_path(root, path);
        let dir_dialog = || rfd::FileDialog::new().set_directory(root);
        // The dialogs run off the UI thread; what was picked arrives here
        // in a later frame.
        let picker = Id::new(("protobuf-picker", root));
        let ctx = ui.ctx().clone();
        let open = |dialog: rfd::FileDialog, pick: fn(rfd::FileDialog) -> Option<Picked>| {
            crate::picker::open(&ctx, picker, move || pick(dialog));
        };
        match act {
            Some(Act::AddFiles) => open(proto_dialog(), |d| d.pick_files().map(Picked::Files)),
            Some(Act::ReplaceFile(index)) => {
                let dialog = proto_dialog();
                crate::picker::open(&ctx, picker, move || {
                    dialog.pick_file().map(|p| Picked::File(index, p))
                });
            }
            Some(Act::RemoveFile(index)) => {
                protobuf.proto_files.remove(index);
            }
            Some(Act::AddDir) => open(dir_dialog(), |d| d.pick_folder().map(Picked::Dir)),
            Some(Act::ReplaceDir(index)) => {
                let dialog = dir_dialog();
                crate::picker::open(&ctx, picker, move || {
                    dialog.pick_folder().map(|p| Picked::DirAt(index, p))
                });
            }
            Some(Act::RemoveDir(index)) => {
                protobuf.import_paths.remove(index);
            }
            None => {}
        }
        match crate::picker::answer::<Picked>(&ctx, picker) {
            Some(Picked::Files(paths)) => {
                for path in paths {
                    protobuf.add_proto_file(relative(&path));
                }
            }
            Some(Picked::File(index, path)) => {
                if let Some(file) = protobuf.proto_files.get_mut(index) {
                    *file = relative(&path);
                }
            }
            Some(Picked::Dir(path)) => {
                protobuf.add_import_path(relative(&path));
            }
            Some(Picked::DirAt(index, path)) => {
                if let Some(dir) = protobuf.import_paths.get_mut(index) {
                    dir.path = relative(&path);
                }
            }
            None => {}
        }
        if save {
            page.save(&mut self.toasts);
        }
    }
}

/// What a protobuf settings dialog picked.
enum Picked {
    Files(Vec<PathBuf>),
    File(usize, PathBuf),
    Dir(PathBuf),
    DirAt(usize, PathBuf),
}
