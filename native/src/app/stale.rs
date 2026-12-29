//! Fix round 1: open request tabs and files the app itself rewrites (a
//! delete or move renumbering siblings, an OpenAPI sync). After every scan
//! the open tabs take their files' new bytes as the base where the request
//! in them is unchanged; a tab with no edits reads its changed file again.
//! A save that finds the file changed asks Reload / Overwrite / Cancel.
use super::*;

/// What a tab's file became, read off the UI thread.
pub(super) enum Refreshed {
    /// The file's request is as the tab last saw it: its new bytes are the
    /// base (the tab's edits stay).
    Rebased(Box<Document>),
    /// The tab had no edits and its file's request changed: read again.
    Reloaded(Box<Document>),
    /// The file is no longer there (Bruno's RequestNotFound).
    Missing,
}

/// Bruno's RequestNotFound page: its error banner and "Close Tab".
/// Returns whether Close Tab was pressed.
pub(super) fn request_not_found(ui: &mut Ui) -> bool {
    ui.add_space(24.);
    let mut close = false;
    ui.horizontal(|ui| {
        ui.add_space(24.);
        ui.vertical(|ui| {
            egui::Frame::new()
                .fill(crate::theme::red().gamma_multiply(0.12))
                .stroke(egui::Stroke::new(1.0_f32, crate::theme::red().gamma_multiply(0.5)))
                .corner_radius(6)
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Request no longer exists")
                            .strong()
                            .color(crate::theme::red()),
                    );
                    ui.label(
                        "This can happen when the file associated with this request was deleted on your filesystem.",
                    );
                });
            ui.add_space(16.);
            close = ui.button("Close Tab").clicked();
        });
    });
    close
}

/// One tab's refresh: its id, its file, the request it saw last, and what
/// became of the file.
pub(super) type TabRefresh = (u64, PathBuf, Request, Refreshed);

impl App {
    /// Read every open request tab's file again, off the UI thread.
    pub(super) fn refresh_open_tabs(&mut self, ctx: &egui::Context) {
        let jobs: Vec<(u64, PathBuf, Document, bool)> = self
            .c
            .tabs
            .iter()
            .filter_map(|tab| {
                let (path, doc) = tab.file.as_ref()?;
                Some((tab.id, path.clone(), doc.clone(), tab.dirty))
            })
            .collect();
        if jobs.is_empty() {
            return;
        }
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        self.runtime.spawn_blocking(move || {
            let mut out = Vec::new();
            for (id, path, doc, dirty) in jobs {
                let seen = doc.saved().clone();
                let mut rebased = doc.clone();
                match rebased.rebase() {
                    Ok(()) => out.push((id, path, seen, Refreshed::Rebased(Box::new(rebased)))),
                    Err(bruno_files::Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                        out.push((id, path, seen, Refreshed::Missing));
                    }
                    Err(bruno_files::Error::Stale) if !dirty => {
                        if let Ok(fresh) = Document::open(&path) {
                            out.push((id, path, seen, Refreshed::Reloaded(Box::new(fresh))));
                        }
                    }
                    Err(_) => {}
                }
            }
            if !out.is_empty() {
                let _ = tx.send(Event::TabsRefreshed(out));
                ctx.request_repaint();
            }
        });
    }

    /// Apply what the refresh found to tabs that did not change meanwhile.
    pub(super) fn tabs_refreshed(&mut self, found: Vec<TabRefresh>) {
        self.tab_refreshes += 1;
        for (id, path, seen, refreshed) in found {
            let Some(tab) = self.c.tabs.iter_mut().find(|t| t.id == id) else {
                continue;
            };
            let unchanged = tab
                .file
                .as_ref()
                .is_some_and(|(p, d)| *p == path && *d.saved() == seen);
            if !unchanged {
                continue;
            }
            match refreshed {
                Refreshed::Rebased(doc) => {
                    tab.missing = false;
                    tab.file = Some((path, *doc));
                }
                Refreshed::Reloaded(doc) if !tab.dirty => {
                    tab.missing = false;
                    tab.request = doc.request.clone();
                    crate::query::on_open(&mut tab.request);
                    tab.file = Some((path, *doc));
                }
                Refreshed::Reloaded(_) => tab.missing = false,
                Refreshed::Missing => tab.missing = true,
            }
        }
    }

    /// A save found the file changed on disk: ask what to do.
    pub(super) fn save_was_stale(&mut self, id: u64) {
        self.stale_save = Some(id);
    }

    /// Reload (drop the tab's edits and read the file) or Overwrite (save
    /// the tab's request over the file as it is now), off the UI thread.
    pub(super) fn resolve_stale(&mut self, ctx: &egui::Context, overwrite: bool) {
        let Some(id) = self.stale_save.take() else {
            return;
        };
        let Some(tab) = self.c.tabs.iter().find(|t| t.id == id) else {
            return;
        };
        let Some((path, doc)) = tab.file.clone() else {
            return;
        };
        let request = Self::prepared(tab);
        self.file_pending = true;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        self.runtime.spawn_blocking(move || {
            let result = if overwrite {
                let mut doc = doc;
                doc.take_disk_base()
                    .and_then(|()| {
                        doc.request = request;
                        doc.save()
                    })
                    .map(|()| doc)
            } else {
                Document::open(&path)
            };
            let _ = tx.send(Event::StaleResolved(
                id,
                overwrite,
                result.map(Box::new).map_err(Into::into),
            ));
            ctx.request_repaint();
        });
    }

    pub(super) fn stale_resolved(
        &mut self,
        ctx: &egui::Context,
        id: u64,
        overwrite: bool,
        result: Result<Box<Document>>,
    ) {
        self.file_pending = false;
        let saved = result.map(|doc| {
            if let Some(tab) = self.c.tabs.iter_mut().find(|t| t.id == id) {
                if !overwrite {
                    tab.request = doc.request.clone();
                    crate::query::on_open(&mut tab.request);
                } else {
                    tab.request.name.clone_from(&doc.request.name);
                }
                tab.file = Some((doc.path().to_owned(), *doc));
                tab.dirty = false;
            }
        });
        self.after_save(ctx, saved);
    }

    /// Whether a request tab of the collection at `root` has unsaved edits
    /// (an OpenAPI sync may rewrite its file).
    pub(super) fn tab_drafts_in(&self, root: &Path) -> bool {
        self.c.tabs.iter().any(|tab| {
            tab.dirty
                && tab
                    .file
                    .as_ref()
                    .is_some_and(|(p, _)| bruno_files::paths::within(p, root))
        }) || self.c.ws.is_dirty()
            || self.c.grpc.dirty()
    }

    /// The question a stale save asks.
    pub(super) fn stale_dialog(&mut self, ctx: &egui::Context) {
        if self.stale_save.is_none() && self.stale_protocol.is_none() {
            return;
        }
        let Some(name) = self.stale_name() else {
            self.stale_save = None;
            return;
        };
        let mut choice = None;
        let modal = Modal::new(Id::new("stale-save")).show(ctx, |ui| {
            ui.set_width(440.);
            ui.label(RichText::new("The file changed on disk").size(17.).strong());
            ui.add_space(6.);
            ui.label(format!(
                "\"{name}\" was changed since it was opened. Reload it (your edits are dropped) or overwrite the file with your version?"
            ));
            ui.add_space(12.);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    choice = Some(None);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Overwrite").clicked() {
                        choice = Some(Some(true));
                    }
                    if ui.button("Reload").clicked() {
                        choice = Some(Some(false));
                    }
                });
            });
        });
        if modal.should_close() && choice.is_none() {
            choice = Some(None);
        }
        match choice {
            Some(Some(overwrite)) if self.stale_protocol.is_some() => {
                self.resolve_stale_protocol(ctx, overwrite)
            }
            Some(Some(overwrite)) => self.resolve_stale(ctx, overwrite),
            Some(None) => {
                self.stale_save = None;
                self.stale_protocol = None;
            }
            None => {}
        }
    }
}

/// The WebSocket or gRPC page's document (fix round 2: the same stale
/// handling as request tabs).
#[derive(Clone)]
pub(super) enum ProtocolDoc {
    Ws(Box<crate::ws::Document>),
    Grpc(Box<crate::grpc::Document>),
}

/// Which protocol page's save found its file changed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Protocol {
    Ws,
    Grpc,
}

impl ProtocolDoc {
    fn path(&self) -> Option<PathBuf> {
        match self {
            Self::Ws(d) => d.path.clone(),
            Self::Grpc(d) => d.path.clone(),
        }
    }

    fn dirty(&self) -> bool {
        match self {
            Self::Ws(d) => d.dirty(),
            Self::Grpc(d) => d.dirty(),
        }
    }

    fn rebase(&mut self) -> Result<()> {
        match self {
            Self::Ws(d) => d.rebase(),
            Self::Grpc(d) => d.rebase(),
        }
    }

    fn reopen(&self, path: &Path) -> Result<Self> {
        Ok(match self {
            Self::Ws(_) => Self::Ws(Box::new(crate::ws::Document::open(path)?)),
            Self::Grpc(_) => Self::Grpc(Box::new(crate::grpc::Document::open(path)?)),
        })
    }

    fn overwrite(&mut self, path: &Path) -> Result<()> {
        match self {
            Self::Ws(d) => d.take_disk_base().and_then(|()| d.save(path)),
            Self::Grpc(d) => d.take_disk_base().and_then(|()| d.save(path)),
        }
    }
}

/// Whether `error` says the file changed or went since it was read.
pub(super) fn is_stale(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<bruno_files::Error>(),
        Some(bruno_files::Error::Stale)
    )
}

impl App {
    fn protocol_doc(&self, which: Protocol) -> ProtocolDoc {
        match which {
            Protocol::Ws => ProtocolDoc::Ws(Box::new(self.c.ws.doc.clone())),
            Protocol::Grpc => ProtocolDoc::Grpc(Box::new(self.c.grpc.doc.clone())),
        }
    }

    /// Read the WebSocket and gRPC pages' files again, off the UI thread,
    /// as [`App::refresh_open_tabs`] does for request tabs.
    pub(super) fn refresh_protocol_docs(&mut self, ctx: &egui::Context) {
        for which in [Protocol::Ws, Protocol::Grpc] {
            let seen = self.protocol_doc(which);
            let Some(path) = seen.path() else {
                continue;
            };
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            self.runtime.spawn_blocking(move || {
                let mut rebased = seen.clone();
                let found = match rebased.rebase() {
                    Ok(()) => Some((rebased, false)),
                    Err(e) if is_stale(&e) && !seen.dirty() => {
                        seen.reopen(&path).ok().map(|fresh| (fresh, true))
                    }
                    Err(_) => None,
                };
                if let Some((new, reloaded)) = found {
                    let _ = tx.send(Event::ProtocolRefreshed(Box::new((seen, new)), reloaded));
                    ctx.request_repaint();
                }
            });
        }
    }

    /// Apply a refresh to the page's document when it did not change
    /// meanwhile: the new bytes become its base, or, with no edits, the
    /// changed file is read again.
    pub(super) fn protocol_refreshed(
        &mut self,
        seen: ProtocolDoc,
        new: ProtocolDoc,
        reloaded: bool,
    ) {
        self.tab_refreshes += 1;
        match (seen, new) {
            (ProtocolDoc::Ws(seen), ProtocolDoc::Ws(new)) => {
                let doc = &mut self.c.ws.doc;
                if !doc.same_base(&seen) {
                    return;
                }
                if !reloaded {
                    doc.adopt_base(*new);
                } else if !doc.dirty() {
                    self.c.ws.reloaded(*new);
                }
            }
            (ProtocolDoc::Grpc(seen), ProtocolDoc::Grpc(new)) => {
                let doc = &mut self.c.grpc.doc;
                if !doc.same_base(&seen) {
                    return;
                }
                if !reloaded {
                    doc.adopt_base(*new);
                } else if !doc.dirty() {
                    *doc = *new;
                }
            }
            _ => {}
        }
    }

    /// A WebSocket or gRPC save finished: a stale one asks what to do.
    pub(super) fn protocol_saved(
        &mut self,
        ctx: &egui::Context,
        which: Protocol,
        result: Result<ProtocolDoc>,
    ) {
        match result {
            Err(e) if is_stale(&e) => {
                self.file_pending = false;
                self.stale_protocol = Some(which);
            }
            result => {
                let saved = result.map(|doc| match doc {
                    ProtocolDoc::Ws(doc) => self.c.ws.doc = *doc,
                    ProtocolDoc::Grpc(doc) => self.c.grpc.doc = *doc,
                });
                self.after_save(ctx, saved);
            }
        }
    }

    /// Reload or Overwrite the page whose save was stale, off the UI
    /// thread.
    pub(super) fn resolve_stale_protocol(&mut self, ctx: &egui::Context, overwrite: bool) {
        let Some(which) = self.stale_protocol.take() else {
            return;
        };
        let mut doc = self.protocol_doc(which);
        let Some(path) = doc.path() else {
            return;
        };
        self.file_pending = true;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        self.runtime.spawn_blocking(move || {
            let result = if overwrite {
                doc.overwrite(&path).map(|()| doc)
            } else {
                doc.reopen(&path)
            };
            let _ = tx.send(Event::ProtocolStaleResolved(which, overwrite, result));
            ctx.request_repaint();
        });
    }

    pub(super) fn protocol_stale_resolved(
        &mut self,
        ctx: &egui::Context,
        which: Protocol,
        overwrite: bool,
        result: Result<ProtocolDoc>,
    ) {
        if overwrite {
            return self.protocol_saved(ctx, which, result);
        }
        self.file_pending = false;
        let reloaded = result.map(|doc| match doc {
            ProtocolDoc::Ws(doc) => self.c.ws.reloaded(*doc),
            ProtocolDoc::Grpc(doc) => self.c.grpc.doc = *doc,
        });
        if let Err(error) = reloaded {
            self.error = Some(format!("Reload failed — {error:#}"));
        }
    }

    /// The name of what a stale save is about, if a save is stale.
    fn stale_name(&self) -> Option<String> {
        if let Some(which) = self.stale_protocol {
            return Some(match which {
                Protocol::Ws => self.c.ws.doc.name().to_owned(),
                Protocol::Grpc => self.c.grpc.doc.name().to_owned(),
            });
        }
        let id = self.stale_save?;
        self.c
            .tabs
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.request.name.clone())
    }
}
