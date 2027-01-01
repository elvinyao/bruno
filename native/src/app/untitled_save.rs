//! Saving untitled requests. Where each one goes is asked in Bruno's Save
//! Request modal ([`super::save_request`], B24), one request after the
//! other, and its file is written off the UI thread ([`crate::picker`]).
//! While the modal is up the global shortcuts hold back
//! ([`App::modal_open`]).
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
    /// The Save Request modal for the tab in `asking` (B24).
    pub(super) form: Option<super::save_request::SaveForm>,
    /// The modal's Cancel was pressed.
    pub(super) cancelled: bool,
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

/// What a save's thread answers.
pub(super) enum Outcome {
    Saved(Result<Box<Document>, String>),
}

/// Where the tests' stand-in for the user answers the Save Request
/// modal: the file they would have picked, filled into the real modal.
#[cfg(test)]
fn fake_modal_id() -> Id {
    Id::new("untitled-save-fake-modal")
}

/// The folders from `root` down to `dir` (inside it), as the modal's
/// breadcrumbs.
#[cfg(test)]
fn crumbs_to(root: &Path, dir: &Path) -> Vec<(PathBuf, String)> {
    let mut crumbs = Vec::new();
    let mut at = root.to_owned();
    if let Ok(rest) = dir.strip_prefix(root) {
        for part in rest.components() {
            at.push(part);
            crumbs.push((at.clone(), part.as_os_str().to_string_lossy().into_owned()));
        }
    }
    crumbs
}

impl App {
    /// Where the untitled requests' saves answer.
    pub(super) fn untitled_id() -> Id {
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
            form: None,
            cancelled: false,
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

    /// The tab `id` of the flow's collection, through `f`.
    pub(super) fn in_flow_tab<R>(
        &mut self,
        root: Option<&Path>,
        id: u64,
        f: impl FnOnce(&Tab) -> R,
    ) -> Option<Option<R>> {
        self.in_flow_collection(root, |app| {
            app.c.tabs.iter().find(|tab| tab.id == id).map(f)
        })
    }

    /// Take the save's answer when it came, and ask about the next
    /// request; called every frame.
    pub(super) fn untitled_step(&mut self, ctx: &egui::Context) {
        loop {
            let Some(flow) = &mut self.untitled else {
                return;
            };
            let root = flow.root.clone();
            if flow.cancelled {
                return self.untitled_done(ctx, false);
            }
            if let Some((id, name)) = flow.asking.clone() {
                #[cfg(test)]
                if self.fake_modal_answer(ctx) {
                    continue;
                }
                let Some(flow) = &mut self.untitled else {
                    return;
                };
                let Some(outcome) = crate::picker::answer::<Outcome>(ctx, Self::untitled_id())
                else {
                    return;
                };
                // A failed save keeps the modal up, as Bruno's toast does.
                if let (Outcome::Saved(Err(error)), Some(form)) = (&outcome, &mut flow.form) {
                    form.busy = None;
                    self.toasts.error(error.clone());
                    #[cfg(test)]
                    self.fake_modal_ask(ctx);
                    return;
                }
                flow.asking = None;
                let target = flow.form.as_ref().and_then(|form| form.target.clone());
                if flow.form.take().is_some() && matches!(outcome, Outcome::Saved(Ok(_))) {
                    self.toasts.success("Request saved successfully");
                }
                let Some(flow) = &mut self.untitled else {
                    return;
                };
                match outcome {
                    // No collection was open (Bruno's scratch collection)
                    // and the request went into another open collection:
                    // as Bruno, the transient tab closes and the saved
                    // request opens there. (A collection made in the modal
                    // took over the tab's state, so the tab stays.)
                    Outcome::Saved(Ok(doc))
                        if root.is_none()
                            && target.is_some()
                            && self.c.root.as_deref() != target.as_deref() =>
                    {
                        if let Some(target) = target {
                            self.saved_into_collection(ctx, id, &target, *doc);
                        }
                    }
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
            // The tab as it is now; one closed or saved meanwhile is skipped
            // (one without edits is still asked for: Bruno saves a transient
            // request on Cmd/Ctrl+S as it is).
            let job = self
                .in_flow_collection(root.as_deref(), |app| {
                    let tab = app.c.tabs.iter().find(|tab| tab.id == id)?;
                    let untitled = tab.file.is_none();
                    untitled.then(|| (tab.request.name.clone(), Self::prepared(tab)))
                })
                .flatten();
            let Some((name, request)) = job else {
                continue;
            };
            drop(request);
            if let Some(flow) = &mut self.untitled {
                flow.form = Some(super::save_request::SaveForm::new(&name, root.as_deref()));
                flow.asking = Some((id, name));
            }
            #[cfg(test)]
            self.fake_modal_ask(ctx);
            return;
        }
    }

    /// The untitled tab `id`, with no collection open, was saved as `doc`
    /// into the open collection at `target`: the tab closes, `target` is
    /// read again and the request opens there. The screen goes to
    /// `target` once no unsaved work is left without a collection (Bruno's
    /// scratch tabs stay; here the state that holds them would be
    /// dropped), else the request opens there in the background.
    fn saved_into_collection(
        &mut self,
        ctx: &egui::Context,
        id: u64,
        target: &Path,
        doc: Document,
    ) {
        self.close_now(&[id], false);
        let path = crate::workspaces::canonical(doc.path());
        let opened = self.in_collection(target, |app| {
            app.open_document_as(path.clone(), doc, false);
            if let Some(root) = app.c.root.clone() {
                app.scan(ctx, root);
            }
            if let Some(git) = &mut app.c.git {
                git.refresh();
            }
        });
        if opened.is_none() {
            // The collection was closed meanwhile: open it with the file.
            self.open_collection(ctx, target.to_owned(), Some(path));
            return;
        }
        let queued = self
            .untitled
            .as_ref()
            .is_some_and(|flow| !flow.queue.is_empty());
        if self.current.is_none() && !queued && !self.has_collection_drafts() {
            if let Some(i) = self.collection_index(target) {
                self.activate(i);
                if let Some(t) = self.c.tabs.iter().position(|t| t.path() == Some(&path)) {
                    self.c.active = t;
                    self.c.page = Page::Requests;
                }
            }
        }
    }

    /// The tests' stand-in for the user starts answering the modal: the
    /// file they would pick, from [`crate::picker::fake_save_files`].
    #[cfg(test)]
    fn fake_modal_ask(&mut self, ctx: &egui::Context) {
        if !crate::picker::has_fake_save(ctx) {
            return;
        }
        let choose = crate::picker::save_file(ctx, rfd::FileDialog::new());
        crate::picker::open(ctx, fake_modal_id(), move || Some(choose()));
    }

    /// The stand-in's answer, when it came: no file is the modal's Cancel;
    /// a file fills the real modal (its collection, folder and name) and
    /// presses its Save. True when it answered.
    #[cfg(test)]
    fn fake_modal_answer(&mut self, ctx: &egui::Context) -> bool {
        let Some(chosen) = crate::picker::answer::<Option<PathBuf>>(ctx, fake_modal_id()) else {
            return false;
        };
        let Some(mut form) = self.untitled.as_mut().and_then(|flow| flow.form.take()) else {
            return false;
        };
        let Some(chosen) = chosen else {
            self.save_request_cancel();
            return true;
        };
        let dir = chosen
            .parent()
            .and_then(|parent| bruno_files::paths::canonical(parent).ok());
        // The modal offers the collection's own folders; with no
        // collection open (Bruno's scratch list), any open collection's.
        let root = dir.as_ref().and_then(|dir| {
            if form.scratch {
                self.collections
                    .iter()
                    .map(|open| open.root.clone())
                    .filter(|root| bruno_files::paths::within(dir, root))
                    .max_by_key(|root| root.components().count())
            } else {
                form.target
                    .clone()
                    .filter(|root| bruno_files::paths::within(dir, root))
            }
        });
        match (root, dir) {
            (Some(root), Some(dir)) => {
                form.crumbs = crumbs_to(&root, &dir);
                form.target = Some(root);
                form.selecting = false;
                form.name = chosen
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                self.save_request_press_save(ctx, &mut form);
            }
            _ => {
                // The modal lists only the collection's own folders.
                self.toasts
                    .error("Choose a path inside the active collection");
                self.fake_modal_ask(ctx);
            }
        }
        if let Some(flow) = &mut self.untitled {
            if !flow.cancelled {
                flow.form = Some(form);
            }
        }
        true
    }

    /// The saves ended: `completed` when every dialog answered with a
    /// path, false when one was cancelled.
    fn untitled_done(&mut self, ctx: &egui::Context, completed: bool) {
        let Some(flow) = self.untitled.take() else {
            return;
        };
        // A Save Request cancelled ends quit's Save All steps.
        if !completed {
            self.quit_steps.clear();
        }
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

    /// While a save is asked about: the Save Request modal.
    pub(super) fn untitled_modal(&mut self, ctx: &egui::Context) {
        self.save_request_modal(ctx);
    }
}
