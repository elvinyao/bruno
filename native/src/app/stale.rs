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
                Refreshed::Rebased(doc) => tab.file = Some((path, *doc)),
                Refreshed::Reloaded(doc) if !tab.dirty => {
                    tab.request = doc.request.clone();
                    crate::query::on_open(&mut tab.request);
                    tab.file = Some((path, *doc));
                }
                Refreshed::Reloaded(_) => {}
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
        let Some(id) = self.stale_save else {
            return;
        };
        let name = self
            .c
            .tabs
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.request.name.clone());
        let Some(name) = name else {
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
            Some(Some(overwrite)) => self.resolve_stale(ctx, overwrite),
            Some(None) => self.stale_save = None,
            None => {}
        }
    }
}
