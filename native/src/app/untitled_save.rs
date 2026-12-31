//! Saving untitled requests. Where each one goes is asked in the system's
//! save dialog off the UI thread ([`crate::picker`]), one request after
//! the other, and its file is written on the dialog's thread. While a
//! dialog is up the app shows that it waits, and the global shortcuts
//! hold back ([`App::modal_open`]).
use super::*;
use std::collections::VecDeque;

/// What the saves are for.
pub(super) enum Then {
    /// Save (Ctrl/Cmd+S or the Save button) of an untitled tab.
    Save,
    /// The close question's Save: these tabs close once every untitled
    /// request is saved. A cancelled dialog closes none of them, as
    /// Bruno's SaveRequestsModal leaves every tab open when it hands a
    /// transient request to its own save dialog.
    Close(Vec<u64>),
    /// Save of one draft in the Remove Collection or Move dialog, which
    /// stays up.
    Draft,
}

/// Untitled requests of one collection being saved.
pub(super) struct Flow {
    /// The collection the tabs belong to (None: no collection open).
    pub(super) root: Option<PathBuf>,
    /// Tabs still to ask about, in order.
    pub(super) queue: VecDeque<u64>,
    /// The tab whose dialog is up, with its name.
    pub(super) asking: Option<(u64, String)>,
    pub(super) then: Then,
    /// Whether a file was written (the collection is scanned at the end).
    pub(super) saved: bool,
}

/// Bruno's "Unsaved Transient Requests" (SaveTransientRequest/Container,
/// B23): two or more untitled requests the close question's Save could
/// not save on its own. Each row's Save asks where that one goes; with
/// one left, its own dialog. As D35, no tab of the close closes until
/// every one of them is saved or "Discard All" discards the rest; the
/// list's ✕ (or the last dialog's Cancel) closes none.
pub(super) struct Summary {
    pub(super) root: Option<PathBuf>,
    pub(super) ids: Vec<u64>,
    /// Every tab the close was for.
    pub(super) close: Vec<u64>,
}

/// Bruno's pluralizeWord.
fn plural_word(word: &str, count: usize) -> String {
    if count == 1 {
        word.to_owned()
    } else {
        format!("{word}s")
    }
}

/// What a dialog's thread answers.
enum Outcome {
    Cancelled,
    Saved(Result<Box<Document>, String>),
}

/// The save dialog for an untitled request of the collection at `root`
/// and the extension its file gets.
fn untitled_dialog(root: Option<&Path>) -> (rfd::FileDialog, &'static str) {
    let extension = if root.is_some_and(is_yaml_collection) {
        "yml"
    } else {
        "bru"
    };
    let mut dialog = rfd::FileDialog::new()
        .set_file_name(format!("request.{extension}"))
        .add_filter("Bruno", &[extension]);
    if let Some(root) = root {
        dialog = dialog.set_directory(root);
    }
    (dialog, extension)
}

/// The file an untitled request goes to, for `path` chosen in its
/// dialog: inside the collection at `root`.
pub(super) fn untitled_target(
    root: Option<&Path>,
    mut path: PathBuf,
    extension: &str,
) -> Result<PathBuf> {
    path.set_extension(extension);
    let parent = bruno_files::paths::canonical(path.parent().context("No parent folder")?)?;
    if root.is_some_and(|root| !bruno_files::paths::within(&parent, root)) {
        anyhow::bail!("Choose a path inside the active collection")
    }
    Ok(parent.join(path.file_name().context("Missing file name")?))
}

/// Write `request` where the dialog answered (runs on the dialog's thread).
fn write(
    chosen: Option<PathBuf>,
    root: Option<&Path>,
    extension: &str,
    mut request: Request,
) -> Outcome {
    let Some(chosen) = chosen else {
        return Outcome::Cancelled;
    };
    let written = untitled_target(root, chosen, extension).and_then(|path| {
        request.name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        engine::create(&path, &request)
    });
    Outcome::Saved(written.map(Box::new).map_err(|e| format!("{e:#}")))
}

impl App {
    /// Where the untitled requests' save dialog answers.
    fn untitled_id() -> Id {
        Id::new("untitled-save")
    }

    /// Save the untitled requests `ids` of the collection in `c`, asking
    /// where for each in turn; `saved` says that other files of the
    /// collection were written already. Nothing happens while saves are
    /// already on their way (Save pressed again): false then.
    pub(super) fn save_untitled(
        &mut self,
        ctx: &egui::Context,
        ids: Vec<u64>,
        then: Then,
        saved: bool,
    ) -> bool {
        if self.untitled.is_some() {
            return false;
        }
        // Bruno lists two or more transient requests first (B23).
        if let (Then::Close(close), true) = (&then, ids.len() >= 2) {
            // Every tab stays open until the list is done (D35).
            if saved {
                if let Some(root) = self.c.root.clone() {
                    self.scan(ctx, root);
                }
            }
            self.overlay.transient_summary = Some(Summary {
                root: self.c.root.clone(),
                ids,
                close: close.clone(),
            });
            return true;
        }
        self.untitled = Some(Flow {
            root: self.c.root.clone(),
            queue: ids.into(),
            asking: None,
            then,
            saved,
        });
        self.untitled_step(ctx);
        true
    }

    /// Run `f` in the collection a flow's tabs belong to.
    fn in_flow_collection<R>(
        &mut self,
        root: Option<&Path>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> Option<R> {
        match root {
            Some(root) if self.c.root.as_deref() != Some(root) => self.in_collection(root, f),
            _ => Some(f(self)),
        }
    }

    /// Take the dialog's answer when it came, and ask about the next
    /// request; called every frame.
    pub(super) fn untitled_step(&mut self, ctx: &egui::Context) {
        loop {
            let Some(flow) = &mut self.untitled else {
                return;
            };
            let root = flow.root.clone();
            if let Some((id, name)) = flow.asking.clone() {
                let Some(outcome) = crate::picker::answer::<Outcome>(ctx, Self::untitled_id())
                else {
                    return;
                };
                flow.asking = None;
                match outcome {
                    // Cancel in the dialog stops it all: the tab stays open
                    // with its changes, and so do the others.
                    Outcome::Cancelled => return self.untitled_done(ctx, false),
                    Outcome::Saved(Ok(doc)) => {
                        flow.saved = true;
                        self.in_flow_collection(root.as_deref(), |app| {
                            if let Some(tab) = app.c.tabs.iter_mut().find(|tab| tab.id == id) {
                                tab.request.name.clone_from(&doc.request.name);
                                tab.file = Some((doc.path().to_owned(), *doc));
                                tab.dirty = false;
                            }
                        });
                    }
                    Outcome::Saved(Err(error)) => match &mut flow.then {
                        Then::Save => self.error = Some(format!("Save failed — {error}")),
                        Then::Close(close) => {
                            close.retain(|i| *i != id);
                            self.toasts.error(format!("Save failed — {name}: {error}"));
                        }
                        Then::Draft => self.toasts.error(format!("Save failed — {error}")),
                    },
                }
                continue;
            }
            let Some(id) = flow.queue.pop_front() else {
                return self.untitled_done(ctx, true);
            };
            // The tab as it is now; one closed or saved meanwhile is skipped.
            let job = self
                .in_flow_collection(root.as_deref(), |app| {
                    let tab = app.c.tabs.iter().find(|tab| tab.id == id)?;
                    let untitled = tab.dirty && tab.file.is_none();
                    untitled.then(|| (tab.request.name.clone(), Self::prepared(tab)))
                })
                .flatten();
            let Some((name, request)) = job else {
                continue;
            };
            let (dialog, extension) = untitled_dialog(root.as_deref());
            let choose = crate::picker::save_file(ctx, dialog);
            crate::picker::open(ctx, Self::untitled_id(), move || {
                Some(write(choose(), root.as_deref(), extension, request))
            });
            if let Some(flow) = &mut self.untitled {
                flow.asking = Some((id, name));
            }
            return;
        }
    }

    /// The saves ended: `completed` when every dialog answered with a
    /// path, false when one was cancelled.
    fn untitled_done(&mut self, ctx: &egui::Context, completed: bool) {
        let Some(flow) = self.untitled.take() else {
            return;
        };
        self.in_flow_collection(flow.root.as_deref(), |app| {
            if let (true, Then::Close(ids)) = (completed, &flow.then) {
                app.close_now(ids, true);
            }
            if flow.saved {
                if let Some(root) = app.c.root.clone() {
                    app.scan(ctx, root);
                }
                if let Some(git) = &mut app.c.git {
                    git.refresh();
                }
            }
        });
    }

    /// The "Unsaved Transient Requests" list, while no save dialog is up.
    pub(super) fn transient_summary_dialog(&mut self, ctx: &egui::Context) {
        if self.untitled.is_some() {
            return;
        }
        let Some(summary) = self.overlay.transient_summary.take() else {
            return;
        };
        let root = summary.root.clone();
        // The requests still unsaved, with their names and collection.
        let rows: Vec<(u64, String, String)> = self
            .in_flow_collection(root.as_deref(), |app| {
                let collection = if app.c.root.is_some() {
                    app.c.title().to_owned()
                } else {
                    String::new()
                };
                summary
                    .ids
                    .iter()
                    .filter_map(|id| {
                        let tab = app.c.tabs.iter().find(|tab| tab.id == *id)?;
                        (tab.dirty && tab.file.is_none())
                            .then(|| (*id, tab.request.name.clone(), collection.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        match rows.len() {
            // All saved: the close goes ahead.
            0 => {
                self.in_flow_collection(root.as_deref(), |app| app.close_now(&summary.close, true));
                return;
            }
            // Bruno shows the last one's own save dialog; once it is saved
            // the close goes ahead, and Cancel closes none (D35).
            1 => {
                let close = summary.close.clone();
                self.in_flow_collection(root.as_deref(), |app| {
                    app.save_untitled(ctx, vec![rows[0].0], Then::Close(close), false)
                });
                return;
            }
            _ => {}
        }
        let count = rows.len();
        let mut save = None;
        let mut discard = false;
        let mut cancel = false;
        Modal::new(Id::new("unsaved-transient-requests")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Unsaved Transient Requests").font(bold(15.)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cancel = Icon::X.button(ui, "Close").clicked();
                });
            });
            ui.add_space(8.);
            ui.horizontal(|ui| {
                let rect = ui.allocate_space(vec2(32., 32.)).1;
                Icon::AlertTriangle.paint(ui, rect.center(), 28., palette().warning);
                ui.label(RichText::new("You have unsaved transient requests").font(bold(16.)));
            });
            ui.add_space(8.);
            ui.label(format!(
                "You have {count} {} that need to be saved.",
                plural_word("request", count)
            ));
            ui.add_space(8.);
            ui.label(
                RichText::new(format!(
                    "Transient {} ({count})",
                    plural_word("Request", count)
                ))
                .strong()
                .size(12.),
            );
            ui.label(
                RichText::new("These requests need to be saved before you can proceed.")
                    .size(11.)
                    .color(palette().warning),
            );
            ScrollArea::vertical()
                .id_salt("unsaved-transient-list")
                .max_height(380.)
                .show(ui, |ui| {
                    for (id, name, collection) in &rows {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width() - 80.);
                                ui.add(Label::new(RichText::new(name).size(13.)).truncate());
                                ui.add(
                                    Label::new(RichText::new(collection).size(11.).color(muted()))
                                        .truncate(),
                                );
                            });
                            if ui.button("Save").clicked() {
                                save = Some(*id);
                            }
                        });
                    }
                });
            ui.add_space(12.);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                discard = ui.add(danger_fill("Discard All")).clicked();
            });
        });
        if cancel {
            return;
        }
        if discard {
            // The rest are dropped and the close goes ahead.
            self.in_flow_collection(root.as_deref(), |app| app.close_now(&summary.close, true));
            self.toasts.success(format!(
                "Discarded {count} {}",
                plural_word("request", count)
            ));
            return;
        }
        if let Some(id) = save {
            self.in_flow_collection(root.as_deref(), |app| {
                app.save_untitled(ctx, vec![id], Then::Save, false)
            });
        }
        self.overlay.transient_summary = Some(summary);
    }

    /// While a save dialog is up: the request it is for, over the page.
    pub(super) fn untitled_modal(&self, ctx: &egui::Context) {
        let Some(Flow {
            asking: Some((_, name)),
            ..
        }) = &self.untitled
        else {
            return;
        };
        Modal::new(Id::new("untitled-save-wait")).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("Choose where to save {name}"));
            });
        });
    }
}
