//! Collection and global environments share one settings page, list,
//! details pane and set of modals. The global ones live in `GlobalEnvs`
//! and are swapped into the collection's slots while the shared code runs
//! for them, so that code reads one set of fields.
use super::*;
use crate::globalenv;
use std::time::{Duration, Instant};

/// Which environments the settings code acts on.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum Space {
    #[default]
    Collection,
    Global,
}

/// The global environments of the current workspace and their page state.
#[derive(Default)]
pub(super) struct GlobalEnvs {
    /// The workspace and collection the root was resolved for.
    key: Option<(PathBuf, Option<PathBuf>)>,
    pub(super) root: Option<PathBuf>,
    /// Whether the root is the default workspace's.
    pub(super) default: bool,
    pub(super) files: Vec<String>,
    pub(super) colors: HashMap<String, String>,
    pub(super) active: Option<String>,
    scanned: Option<Instant>,
    /// The global environments were on screen this frame, and last frame.
    shown: (bool, bool),
    /// Whether the window had focus at the last sync.
    focused: bool,
    pub(super) editor: env_editor::Editor,
    pub(super) list: env_dialogs::EnvList,
    pub(super) viewed: Option<String>,
    pub(super) dotenv: super::dotenv_pane::Pane,
    pub(super) dotenv_files: Vec<String>,
}

impl GlobalEnvs {
    pub(super) fn dirty(&self) -> bool {
        self.editor.dirty() || self.dotenv.dirty()
    }

    /// Read the list again on the next sync.
    pub(super) fn rescan(&mut self) {
        self.scanned = None;
    }

    /// The global environments page or the selector's Global tab is on
    /// screen: keep the list fresh while it is.
    pub(super) fn watch(&mut self) {
        self.shown.0 = true;
    }

    /// Whether the root is a Bruno workspace with its own .env files.
    pub(super) fn has_workspace(&self) -> bool {
        self.root.is_some() && !self.default
    }
}

impl App {
    fn swap_global(&mut self) {
        let g = &mut self.global;
        std::mem::swap(&mut self.c.env_editor, &mut g.editor);
        std::mem::swap(&mut self.c.env_list, &mut g.list);
        std::mem::swap(&mut self.c.env_colors, &mut g.colors);
        std::mem::swap(&mut self.c.viewed_environment, &mut g.viewed);
        std::mem::swap(&mut self.c.sidebar.tree.environments, &mut g.files);
        std::mem::swap(&mut self.c.sidebar.tree.dotenv, &mut g.dotenv_files);
        std::mem::swap(&mut self.c.dotenv_pane, &mut g.dotenv);
    }

    /// Run `f` with `space`'s environments in the shared slots.
    pub(super) fn with_space<R>(&mut self, space: Space, f: impl FnOnce(&mut Self) -> R) -> R {
        let global = space == Space::Global && self.env_space == Space::Collection;
        if global {
            self.swap_global();
            self.env_space = Space::Global;
        }
        let result = f(self);
        if global {
            self.env_space = Space::Collection;
            self.swap_global();
        }
        result
    }

    /// The folder holding the `environments` folder of the current space.
    pub(super) fn env_root(&self) -> Option<PathBuf> {
        match self.env_space {
            Space::Collection => self.c.root.clone(),
            Space::Global => self.global.root.clone(),
        }
    }

    /// The folder holding the current space's .env files.
    pub(super) fn dotenv_root(&self) -> Option<PathBuf> {
        match self.env_space {
            Space::Collection => self.c.root.clone(),
            Space::Global => self
                .global
                .has_workspace()
                .then(|| self.global.root.clone())
                .flatten(),
        }
    }

    /// The active environment file of the current space.
    pub(super) fn active_environment(&self) -> Option<String> {
        match self.env_space {
            Space::Collection => self.c.selection.environment.clone(),
            Space::Global => self.global.active.clone(),
        }
    }

    /// Activate a file of the current space; `apply_selection` then resets
    /// the session and shows the toast.
    pub(super) fn activate_environment(&mut self, file: Option<String>, toast: (String, String)) {
        self.c.env_toast = Some(toast);
        match self.env_space {
            Space::Collection => self.c.selection.environment = file,
            Space::Global => self.set_global_active(file),
        }
    }

    /// Choose the active global environment and remember it per workspace.
    pub(super) fn set_global_active(&mut self, file: Option<String>) {
        let Some(root) = self.global.root.clone() else {
            return;
        };
        self.c.selection.global = file
            .as_deref()
            .and_then(|f| globalenv::active_path(&root, f));
        match &file {
            Some(file) => self.prefs.global_environments.insert(root, file.clone()),
            None => self.prefs.global_environments.remove(&root),
        };
        self.global.active = file;
        if let Err(e) = self.prefs.save() {
            self.error = Some(format!("Could not save preferences: {e}"));
        }
    }

    /// Follow the active workspace and the files on disk. The folder
    /// is read when a rescan was asked for, when the list comes on screen
    /// or the window gets focus, every few seconds while the list is shown
    /// and otherwise every half minute. Call outside `with_space`.
    pub(super) fn sync_global(&mut self, ctx: &egui::Context) {
        if self.env_space != Space::Collection {
            eprintln!("bruno-native: global environments not synced inside another space");
            return;
        }
        let key = (self.workspace.clone(), self.c.root.clone());
        if self.global.key.as_ref() != Some(&key) {
            // Bruno's global environments belong to the active workspace.
            let root = Some(self.workspace.clone());
            let default = self.workspace == self.default_workspace;
            if root != self.global.root {
                // Each workspace keeps its global environment page and
                // drafts while a collection of another workspace is active.
                let active = root
                    .as_ref()
                    .and_then(|r| self.prefs.global_environments.get(r).cloned());
                let next = match root.as_ref().and_then(|r| self.parked_globals.remove(r)) {
                    Some(mut parked) => {
                        parked.active = active;
                        parked.rescan();
                        parked
                    }
                    None => GlobalEnvs {
                        root,
                        active,
                        default,
                        ..Default::default()
                    },
                };
                let previous = std::mem::replace(&mut self.global, next);
                if previous.dirty() {
                    if let Some(root) = previous.root.clone() {
                        self.parked_globals.insert(root, previous);
                    }
                }
            }
            self.global.key = Some(key);
            self.global.default = default;
            // The workspace .env a run and the editors read (B14b).
            self.c.selection.workspace = (!default).then(|| self.workspace.clone());
            self.c.selection.global = match (&self.global.root, &self.global.active) {
                (Some(root), Some(file)) => globalenv::active_path(root, file),
                _ => None,
            };
        }
        let focused = ctx.input(|i| i.focused);
        let refocused = focused && !self.global.focused;
        self.global.focused = focused;
        // `shown.0` was set while the last frame was drawn.
        let shown = std::mem::take(&mut self.global.shown.0);
        let appeared = shown && !self.global.shown.1;
        self.global.shown.1 = shown;
        let interval = Duration::from_secs(if shown { 3 } else { 30 });
        let due = self
            .global
            .scanned
            .is_none_or(|at| at.elapsed() >= interval);
        if !(due || refocused || appeared) {
            return;
        }
        self.global.scanned = Some(Instant::now());
        let Some(root) = self.global.root.clone() else {
            return;
        };
        let (files, colors) = globalenv::scan(&root);
        if self.global.files != files {
            self.global.editor.refresh();
        }
        self.global.files = files;
        self.global.colors = colors;
        self.global.dotenv_files = if self.global.has_workspace() {
            crate::dotenv::list_files(&root).unwrap_or_default()
        } else {
            Vec::new()
        };
    }
}
