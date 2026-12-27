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
