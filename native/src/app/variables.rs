//! The Variables sidebar beside a collection's pages (Bruno's
//! `VariablesSidebar`), and writing a variable where it is defined, which
//! the sidebar and the editors' hover card share.
use super::*;
use crate::varpanel::{
    self,
    ui::{Action, Contents, Panel},
    write::{self, DataType},
    AddContext, AddScope, Disk, EnvLayer, FolderLayer, Inputs, Kind, Owner, RequestLayer,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The collection, the request file or folder in view, the selected
/// environment and the active global environment file.
pub(super) type VarKey = (PathBuf, PathBuf, Option<String>, Option<PathBuf>);

#[derive(Default)]
pub(super) struct VarState {
    pub(super) panel: Panel,
    /// The sidebar's width, as dragged.
    pub(super) width: Option<f32>,
    disk: HashMap<VarKey, (Instant, Arc<Disk>)>,
    pending: HashSet<VarKey>,
    /// The collection's sensitive values (B20), as last read.
    pub(super) sent: Option<(PathBuf, Arc<Vec<crate::sensitive_scan::SentField>>)>,
    pub(super) sent_pending: bool,
    /// The files changed since `sent` was read: a scan of the collection
    /// or a variable write. Read again on the next look, not on a timer.
    pub(super) sent_stale: bool,
    /// Sensitive-value reads started (tests count them).
    #[cfg(test)]
    pub(super) sent_reads: usize,
    /// Variable writes on their way (tests wait on it).
    pub(super) jobs: usize,
}

impl VarState {
    /// Read the files again on the next frame.
    pub(super) fn invalidate(&mut self) {
        self.disk.clear();
        self.sent_stale = true;
    }

    /// The collection's files were scanned again: its requests may send
    /// other values.
    pub(super) fn files_scanned(&mut self) {
        self.sent_stale = true;
    }

    pub(super) fn received(&mut self, key: VarKey, disk: Disk) {
        self.pending.remove(&key);
        if self.disk.len() > 64 {
            self.disk.clear();
        }
        self.disk.insert(key, (Instant::now(), Arc::new(disk)));
    }
}

/// What the sidebar looks at: a request tab, a folder's settings, or
/// neither.
#[derive(Clone)]
pub(super) enum Focus {
    Request(Option<PathBuf>, Box<Request>),
    Folder(PathBuf),
    None,
}

/// Read the folders around `dir` (innermost first, up to `root`), the
/// collection, the environments and `process.env`.
pub(super) fn read_disk(
    root: &Path,
    dir: &Path,
    names: &HashMap<PathBuf, String>,
    selection: &crate::workspace::Selection,
    global: Option<(PathBuf, String)>,
) -> Disk {
    let mut folders = Vec::new();
    let mut current = Some(dir.to_path_buf());
    while let Some(dir) = current {
        if dir == root || !dir.starts_with(root) {
            break;
        }
        let file = ["folder.bru", "folder.yml", "folder.yaml"]
            .iter()
            .map(|name| dir.join(name))
            .find(|path| path.is_file());
        let scope = file
            .and_then(|path| bruno_files::read_scope(&path).ok())
            .unwrap_or_default();
        let name = names.get(&dir).cloned().unwrap_or_else(|| {
            dir.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
        folders.push(FolderLayer {
            dir: dir.clone(),
            name,
            scope,
        });
        current = dir.parent().map(Path::to_path_buf);
    }
    let collection = bruno_files::read_collection(root).unwrap_or_default();
    let environment = selection
        .environment
        .as_deref()
        .and_then(|file| env_layer(root, file));
    let global = global.and_then(|(root, file)| env_layer(&root, &file));
    let scopes: Vec<bruno_files::Scope> = Vec::new();
    let (_, known) = selection.editor_surroundings(root, &scopes);
    Disk {
        folders,
        collection,
        environment,
        global,
        process_env: known.process_env().clone(),
    }
}

fn env_layer(root: &Path, file: &str) -> Option<EnvLayer> {
    let doc = bruno_files::EnvironmentDocument::open(root, file).ok()?;
    let inherited = doc
        .inherited_variables()
        .map(|rows| rows.map(|r| (r.field.clone(), r.secret)).collect())
        .unwrap_or_default();
    Some(EnvLayer {
        file: file.to_owned(),
        color: doc.color().map(str::to_owned),
        own: doc.variables().cloned().collect(),
        secrets: doc.active_secret_names().to_vec(),
        inherited,
    })
}

impl App {
    /// What the sidebar and the hover card look at now.
    pub(super) fn var_focus(&self) -> Focus {
        match self.c.page {
            Page::Requests => {
                let tab = &self.c.tabs[self.c.active];
                if tab.empty() {
                    Focus::None
                } else {
                    Focus::Request(
                        tab.path().map(Path::to_path_buf),
                        Box::new(tab.request.clone()),
                    )
                }
            }
            Page::Folder => self
                .c
                .folder
                .as_ref()
                .map_or(Focus::None, |f| Focus::Folder(f.dir.clone())),
            _ => Focus::None,
        }
    }

    fn global_file(&self) -> Option<(PathBuf, String)> {
        Some((self.global.root.clone()?, self.global.active.clone()?))
    }

    /// The files around `focus`, read at most every few seconds off the UI
    /// thread; the last answer stands until a fresh one arrives.
    pub(super) fn var_disk(&mut self, ctx: &egui::Context, focus: &Focus) -> Option<Arc<Disk>> {
        let root = self.c.root.clone()?;
        let dir = match focus {
            Focus::Request(Some(path), _) => path.parent().map(Path::to_path_buf)?,
            Focus::Folder(dir) => dir.clone(),
            _ => root.clone(),
        };
        let global = self.global_file();
        let key: VarKey = (
            root.clone(),
            dir.clone(),
            self.c.selection.environment.clone(),
            global.as_ref().map(|(r, f)| r.join("environments").join(f)),
        );
        let cached = self.vars.disk.get(&key).cloned();
        let stale = cached
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(3));
        if stale && !self.vars.pending.contains(&key) {
            self.vars.pending.insert(key.clone());
            let names: HashMap<PathBuf, String> = self
                .c
                .sidebar
                .tree
                .rows
                .iter()
                .filter(|r| r.directory)
                .map(|r| (r.path.clone(), r.title.clone()))
                .collect();
            let selection = self.c.selection.clone();
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            self.runtime.spawn_blocking(move || {
                let disk = read_disk(&root, &dir, &names, &selection, global);
                let _ = tx.send(Event::VarDisk(key, Box::new(disk)));
                ctx.request_repaint();
            });
        }
        cached.map(|(_, disk)| disk)
    }

    /// The sidebar's inputs for `focus`.
    fn var_inputs(&mut self, ctx: &egui::Context, focus: &Focus) -> Option<Inputs> {
        let disk = self.var_disk(ctx, focus)?;
        Some(Inputs {
            runtime: self.c.engine.runtime_vars(),
            request: match focus {
                Focus::Request(path, request) => Some(RequestLayer {
                    path: path.clone(),
                    request: (**request).clone(),
                }),
                _ => None,
            },
            disk: (*disk).clone(),
        })
    }

    /// Bruno's "Add to" choices for `focus`.
    pub(super) fn add_context(&self, focus: &Focus) -> AddContext {
        let folder = match focus {
            Focus::Request(Some(path), _) => path
                .parent()
                .filter(|dir| Some(*dir) != self.c.root.as_deref())
                .map(|dir| (self.folder_title(dir), false)),
            Focus::Folder(dir) => Some((self.folder_title(dir), true)),
            _ => None,
        };
        AddContext {
            environment: self
                .c
                .selection
                .environment
                .as_deref()
                .map(|f| crate::envmodel::stem(f).to_owned()),
            global: self
                .global
                .active
                .as_deref()
                .map(|f| crate::envmodel::stem(f).to_owned()),
            request: matches!(focus, Focus::Request(..)),
            folder,
            collection: self.c.root.is_some(),
        }
    }

    /// The folder a new folder variable goes to.
    fn add_folder(&self, focus: &Focus) -> Option<PathBuf> {
        match focus {
            Focus::Request(Some(path), _) => path
                .parent()
                .filter(|dir| Some(*dir) != self.c.root.as_deref())
                .map(Path::to_path_buf),
            Focus::Folder(dir) => Some(dir.clone()),
            _ => None,
        }
    }

    /// Bruno's "Variables" button in the collection header.
    pub(super) fn variables_toggle(&mut self, ui: &mut Ui) {
        let open = self.vars.panel.open;
        let (r, response) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::new("variables-toggle"), r));
        if open || response.hovered() {
            ui.painter()
                .rect_filled(r, 4, if open { lift() } else { edge() });
        }
        paint_glyph(
            ui,
            Glyph::Variable,
            r.center(),
            15.,
            if open || response.hovered() {
                ink()
            } else {
                muted()
            },
        );
        response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, open, "Variables"));
        if response.on_hover_text("Variables").clicked() {
            self.vars.panel.toggle();
        }
    }

    /// The sidebar, right of the collection's page, while it is open.
    pub(super) fn variables_sidebar(&mut self, ui: &mut Ui) {
        if !self.vars.panel.open || self.c.root.is_none() {
            return;
        }
        let width = self
            .vars
            .width
            .unwrap_or(varpanel::ui::DEFAULT_WIDTH)
            .clamp(varpanel::ui::MIN_WIDTH, varpanel::ui::MAX_WIDTH);
        let max =
            varpanel::ui::MAX_WIDTH.min((ui.available_width() - 200.).max(varpanel::ui::MIN_WIDTH));
        let shown = SidePanel::right("variables-sidebar")
            .resizable(true)
            .default_width(width)
            .width_range(varpanel::ui::MIN_WIDTH..=max)
            .frame(
                Frame::new()
                    .fill(bg())
                    .stroke(Stroke::new(1_f32, edge()))
                    .inner_margin(Margin::symmetric(10, 6)),
            )
            .show_inside(ui, |ui| self.variables_contents(ui));
        let now = shown.response.rect.width();
        if (now - width).abs() > 0.5 {
            self.vars.width = Some(now.clamp(varpanel::ui::MIN_WIDTH, varpanel::ui::MAX_WIDTH));
        }
    }

    fn variables_contents(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let focus = self.var_focus();
        let Some(inputs) = self.var_inputs(&ctx, &focus) else {
            ui.spinner();
            return;
        };
        let all = varpanel::all_sections(&inputs);
        let known = self.known.1.clone();
        let used = match &focus {
            Focus::Request(_, request) => {
                let references = varpanel::request_references(request, &inputs.disk);
                Some(varpanel::used_sections(&all, &references, &|text| {
                    known.interpolate(text)
                }))
            }
            _ => None,
        };
        let context = match &focus {
            Focus::Request(path, _) => format!(
                "request:{}:{}",
                self.c.tabs[self.c.active].id,
                path.as_deref().unwrap_or(Path::new("")).display()
            ),
            Focus::Folder(dir) => format!("folder:{}", dir.display()),
            Focus::None => String::new(),
        };
        let environments = format!(
            "{:?}:{:?}",
            self.c.selection.environment, self.global.active
        );
        let targets = varpanel::sidebar_order(varpanel::add_targets(&self.add_context(&focus)));
        let contents = Contents {
            all: &all,
            used: used.as_deref(),
            context,
            environments,
            targets: &targets,
        };
        let actions = self.vars.panel.show(ui, &contents);
        for action in actions {
            self.variable_action(&ctx, &focus, action);
        }
    }

    fn variable_action(&mut self, ctx: &egui::Context, focus: &Focus, action: Action) {
        match action {
            Action::Close => self.vars.panel.open = false,
            Action::Save {
                kind,
                owner,
                name,
                text,
                data_type,
            } => self.save_variable(ctx, kind, &owner, &name, &text, Some(&data_type)),
            Action::Clear { kind, owner, name } => {
                if kind == Kind::Runtime {
                    self.c.engine.remove_runtime_var(&name);
                    self.known.0 = 0;
                } else {
                    self.save_variable(ctx, kind, &owner, &name, "", None);
                }
            }
            Action::Define {
                name,
                text,
                scope,
                data_type,
            } => self.define_variable(ctx, focus, &name, &text, scope, Some(&data_type)),
            Action::Open(kind, owner) => self.open_definition(kind, &owner),
        }
    }

    /// Add `name` in `scope` (Bruno's `buildScopeInfo` + `updateVariableInScope`).
    pub(super) fn define_variable(
        &mut self,
        ctx: &egui::Context,
        focus: &Focus,
        name: &str,
        text: &str,
        scope: AddScope,
        data_type: Option<&str>,
    ) {
        match self.add_owner(focus, scope) {
            Ok(owner) => self.save_variable(ctx, scope.kind(), &owner, name, text, data_type),
            Err(Some(error)) => self.toasts.error(error),
            Err(None) => {}
        }
    }

    /// Where an added variable of `scope` goes; the error to show, if any.
    fn add_owner(&self, focus: &Focus, scope: AddScope) -> Result<Owner, Option<&'static str>> {
        Ok(match scope {
            AddScope::Request => match focus {
                Focus::Request(path, _) => Owner::Request(path.clone()),
                _ => return Err(None),
            },
            AddScope::Folder => match self.add_folder(focus) {
                Some(dir) => Owner::Folder(dir),
                None => return Err(None),
            },
            AddScope::Collection => Owner::Collection,
            AddScope::Environment => match &self.c.selection.environment {
                Some(file) => Owner::Environment(file.clone()),
                None => return Err(Some("Environment not found")),
            },
            AddScope::Global => match &self.global.active {
                Some(file) => Owner::Global(file.clone()),
                None => return Err(Some("No active global environment")),
            },
        })
    }

    /// Save the open request at `path` to its file, as it stands.
    fn save_request_file(&mut self, ctx: &egui::Context, path: &Path) {
        let Some(tab) = self.c.tabs.iter().find(|t| t.path() == Some(path)) else {
            return;
        };
        if let Some((path, doc)) = &tab.file {
            let (id, path, existing) = (tab.id, path.clone(), Some(doc.clone()));
            let request = Self::prepared(tab);
            self.spawn_save(ctx, id, path, request, existing);
        }
    }

    /// Bruno's SetAsVariablePopover save: write the variable, then answer
    /// the editor `id`, which replaces its selection only on success. A
    /// request-scope variable is written to the tab and the request is
    /// saved once the selection is replaced (Bruno's `saveRequest`).
    pub(super) fn set_from_selection(
        &mut self,
        ctx: &egui::Context,
        focus: &Focus,
        id: egui::Id,
        name: &str,
        value: &str,
        scope: AddScope,
    ) {
        use crate::codeedit::{answer_set_as_variable, SetAsVariableSaved};
        let data_type = varpanel::infer_data_type(value);
        let written = match self.add_owner(focus, scope) {
            Ok(owner) => self
                .write_variable_then(
                    ctx,
                    scope.kind(),
                    &owner,
                    name,
                    value,
                    Some(data_type),
                    super::var_jobs::Then::FromSelection {
                        id,
                        name: name.to_owned(),
                    },
                )
                .map_err(|error| {
                    let message = format!("{error:#}");
                    if message.is_empty() {
                        "Failed to save variable".to_owned()
                    } else {
                        message
                    }
                }),
            Err(error) => Err(error.unwrap_or("Failed to save variable").to_owned()),
        };
        self.vars.invalidate();
        self.surroundings.clear();
        self.known.0 = 0;
        match written {
            // Written now (the request or a runtime variable): answer now.
            Ok(Some(save_request)) => {
                answer_set_as_variable(ctx, id, SetAsVariableSaved::Done { save_request })
            }
            // Written off the UI thread: answered when the job is done.
            Ok(None) => {}
            Err(error) => {
                self.toasts.error(error);
                answer_set_as_variable(ctx, id, SetAsVariableSaved::Failed);
            }
        }
    }

    /// Write `name` = `text` where `owner` defines it, as Bruno's
    /// `updateVariableInScope`; `data_type` is None when a value is cleared.
    /// Files are written off the UI thread; the toast comes when done.
    pub(super) fn save_variable(
        &mut self,
        ctx: &egui::Context,
        kind: Kind,
        owner: &Owner,
        name: &str,
        text: &str,
        data_type: Option<&str>,
    ) {
        if let Err(error) = self.write_variable(ctx, kind, owner, name, text, data_type) {
            let message = format!("{error:#}");
            self.toasts.error(if message.is_empty() {
                "Failed to save the variable".into()
            } else {
                message
            });
        }
        self.vars.invalidate();
        self.surroundings.clear();
        self.known.0 = 0;
    }

    fn write_variable(
        &mut self,
        ctx: &egui::Context,
        kind: Kind,
        owner: &Owner,
        name: &str,
        text: &str,
        data_type: Option<&str>,
    ) -> anyhow::Result<()> {
        let then = super::var_jobs::Then::Saved {
            name: name.to_owned(),
        };
        self.write_variable_then(ctx, kind, owner, name, text, data_type, then)
            .map(|_| ())
    }

    /// [write_variable] answered by `then`. `Some(save_request)` when it
    /// was written at once (a request or runtime variable; for a
    /// "Set as variable", the request is saved later and `save_request`
    /// says whether there is a file to save to), None when a job on
    /// another thread writes it.
    #[allow(clippy::too_many_arguments)]
    fn write_variable_then(
        &mut self,
        ctx: &egui::Context,
        kind: Kind,
        owner: &Owner,
        name: &str,
        text: &str,
        data_type: Option<&str>,
        then: super::var_jobs::Then,
    ) -> anyhow::Result<Option<bool>> {
        use super::var_jobs::{Outcome, Then};
        if name.is_empty() {
            anyhow::bail!("Invalid scope information or variable name");
        }
        let root = self
            .c
            .root
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Collection not found"))?;
        let from_selection = matches!(then, Then::FromSelection { .. });
        let (name, text) = (name.to_owned(), text.to_owned());
        let data_type = data_type.map(str::to_owned);
        match (kind, owner) {
            (Kind::Runtime, _) => {
                let value =
                    crate::vartype::runtime_text(&text, data_type.as_deref().unwrap_or("string"))
                        .unwrap_or_else(|| text.clone());
                let existed = self.c.engine.runtime_vars().contains_key(&name);
                self.c.engine.set_runtime_var(&name, value);
                self.toasts.success(write::saved_toast(&name, existed));
                return Ok(Some(false));
            }
            (Kind::Request, Owner::Request(path)) => {
                let index = match path {
                    Some(path) => self.c.tabs.iter().position(|t| t.path() == Some(path)),
                    None => Some(self.c.active),
                }
                .ok_or_else(|| anyhow::anyhow!("Request not found"))?;
                let tab = &mut self.c.tabs[index];
                let existed = write::set_field(
                    &mut tab.request.vars,
                    &name,
                    &text,
                    DataType::Set(data_type.as_deref()),
                );
                tab.dirty = true;
                tab.preview = false;
                let has_file = tab.file.is_some();
                // "Set as variable" saves once the selection is replaced.
                if !from_selection {
                    if let Some((path, doc)) = &tab.file {
                        let (id, path, existing) = (tab.id, path.clone(), Some(doc.clone()));
                        let request = Self::prepared(tab);
                        self.spawn_save(ctx, id, path, request, existing);
                    }
                }
                self.toasts.success(write::saved_toast(&name, existed));
                return Ok(Some(has_file));
            }
            (Kind::Folder, Owner::Folder(dir)) => {
                let draft = self
                    .c
                    .folder
                    .as_mut()
                    .filter(|p| p.dir == *dir)
                    .and_then(|page| {
                        page.edit_for_save(&root, |vars| {
                            write::set_field(
                                vars,
                                &name,
                                &text,
                                DataType::Set(data_type.as_deref()),
                            )
                        })
                    });
                let dir = dir.clone();
                self.spawn_var_job(ctx, then, vec![], move || match draft {
                    Some((mut doc, existed)) => {
                        doc.save()?;
                        Ok(Outcome {
                            existed,
                            folder: Some(doc),
                            ..Default::default()
                        })
                    }
                    None => Ok(Outcome {
                        existed: write::write_folder(
                            &root,
                            &dir,
                            &name,
                            &text,
                            data_type.as_deref(),
                        )?,
                        ..Default::default()
                    }),
                });
            }
            (Kind::Collection, _) => {
                let draft = self.c.settings.edit_for_save(&root, |vars| {
                    write::set_field(vars, &name, &text, DataType::Set(data_type.as_deref()))
                });
                self.spawn_var_job(ctx, then, vec![], move || match draft {
                    Some((mut doc, existed)) => {
                        doc.save()?;
                        Ok(Outcome {
                            existed,
                            collection: Some(doc),
                            ..Default::default()
                        })
                    }
                    None => Ok(Outcome {
                        existed: write::write_collection(
                            &root,
                            &name,
                            &text,
                            data_type.as_deref(),
                        )?,
                        ..Default::default()
                    }),
                });
            }
            (Kind::Environment | Kind::Global, Owner::Environment(file) | Owner::Global(file)) => {
                let global = kind == Kind::Global;
                if global != matches!(owner, Owner::Global(_)) {
                    anyhow::bail!("Invalid scope information or variable name");
                }
                let env_root = if global {
                    self.global
                        .root
                        .clone()
                        .ok_or_else(|| anyhow::anyhow!("No active global environment"))?
                } else {
                    root
                };
                let editor = self.env_editor_for(global);
                if editor.viewing() == Some(file.as_str()) && editor.dirty() {
                    anyhow::bail!(
                        "Save or discard the changes to {} first",
                        crate::envmodel::stem(file)
                    );
                }
                let file = file.clone();
                let refresh = vec![(global, file.clone())];
                self.spawn_var_job(ctx, then, refresh, move || {
                    Ok(Outcome {
                        existed: write::write_environment(
                            &env_root,
                            &file,
                            &name,
                            &text,
                            data_type.as_deref(),
                        )?,
                        ..Default::default()
                    })
                });
            }
            (Kind::ProcessEnv, _) => {
                anyhow::bail!("Process environment variables cannot be edited")
            }
            _ => anyhow::bail!("Invalid scope information or variable name"),
        }
        Ok(None)
    }

    /// Open where `kind` / `owner` defines its variables (Bruno's
    /// `goToVariableDefinition`).
    pub(super) fn open_definition(&mut self, kind: Kind, owner: &Owner) {
        match (kind, owner) {
            (Kind::Request, Owner::Request(path)) => {
                let index = match path {
                    Some(path) => self.c.tabs.iter().position(|t| t.path() == Some(path)),
                    None => Some(self.c.active),
                };
                if let Some(index) = index {
                    self.c.active = index;
                    self.c.tabs[index].section = Section::Vars;
                    self.c.page = Page::Requests;
                }
            }
            (Kind::Folder, Owner::Folder(dir)) => {
                self.open_folder_settings(dir.clone(), Some(crate::folderconfig::FolderTab::Vars));
            }
            (Kind::Collection, _) => {
                self.c.page = Page::Overview;
                self.c.collection_section = collection::Section::Vars;
            }
            (Kind::Environment, Owner::Environment(file)) => {
                self.c.page = Page::Overview;
                self.c.collection_section = collection::Section::Environments;
                self.open_environment(file);
            }
            (Kind::Global, Owner::Global(file)) => {
                self.c.page = Page::Overview;
                self.c.collection_section = collection::Section::GlobalEnvironments;
                let file = file.clone();
                self.with_space(env_space::Space::Global, |app| app.open_environment(&file));
            }
            _ => {}
        }
    }

    /// Hand the editors' hover cards what they may add an undefined
    /// variable to this pass (Bruno's `buildAddToScopes`).
    pub(super) fn hand_card_context(&self, ctx: &egui::Context) {
        if self.c.root.is_none() {
            return;
        }
        let focus = self.var_focus();
        let initial = match &focus {
            Focus::Request(..) => AddScope::Request,
            Focus::Folder(_) => AddScope::Folder,
            Focus::None => AddScope::Collection,
        };
        let context = crate::codeedit::CardContext {
            targets: varpanel::add_targets(&self.add_context(&focus)),
            initial: Some(initial),
            // Bruno's supportsSetAsVariable: HTTP requests and anything that
            // is no request; not GraphQL, gRPC or WebSocket requests.
            set_as_variable: match self.c.page {
                Page::Requests => self
                    .c
                    .tabs
                    .get(self.c.active)
                    .is_none_or(|tab| tab.request.body_type != "graphql"),
                Page::WebSocket | Page::Grpc => false,
                _ => true,
            },
        };
        crate::codeedit::set_card_context(ctx, Arc::new(context));
    }

    /// Act on what a hover card asked for this frame.
    pub(super) fn card_actions(&mut self, ctx: &egui::Context) {
        use crate::codeedit::CardAction;
        let Some(action) = crate::codeedit::take_card_action(ctx) else {
            return;
        };
        if self.c.root.is_none() {
            return;
        }
        let focus = self.var_focus();
        match action {
            CardAction::Jump { name, scope } => {
                if let Some((kind, owner)) = self.card_owner(ctx, &focus, &name, scope) {
                    self.open_definition(kind, &owner);
                }
            }
            CardAction::Set { name, scope, value } => {
                match self.card_owner(ctx, &focus, &name, scope) {
                    Some((kind, owner)) => {
                        self.save_variable(ctx, kind, &owner, &name, &value, None)
                    }
                    None => self.toasts.error("Failed to update variable"),
                }
            }
            CardAction::Define { name, scope, value } => {
                self.define_variable(ctx, &focus, &name, &value, scope, None)
            }
            CardAction::CreateEnvironment { scope, name } => {
                self.create_scope_environment(scope, &name)
            }
            CardAction::SetFromSelection {
                id,
                name,
                scope,
                value,
            } => self.set_from_selection(ctx, &focus, id, &name, &value, scope),
            CardAction::SaveRequest => {
                if let Focus::Request(Some(path), _) = &focus {
                    self.save_request_file(ctx, path);
                }
            }
        }
    }

    /// Where a variable at `scope` is defined, for the secret popovers.
    pub(super) fn card_owner_for(
        &mut self,
        ctx: &egui::Context,
        focus: &Focus,
        name: &str,
        scope: crate::codeedit::Scope,
    ) -> Option<(Kind, Owner)> {
        self.card_owner(ctx, focus, name, scope)
    }

    /// Where a variable the card shows at `scope` is defined.
    fn card_owner(
        &mut self,
        ctx: &egui::Context,
        focus: &Focus,
        name: &str,
        scope: crate::codeedit::Scope,
    ) -> Option<(Kind, Owner)> {
        use crate::codeedit::Scope;
        Some(match scope {
            Scope::Request => match focus {
                Focus::Request(path, _) => (Kind::Request, Owner::Request(path.clone())),
                _ => return None,
            },
            Scope::Folder => {
                let disk = match self.var_disk(ctx, focus) {
                    Some(disk) => disk,
                    None => {
                        let root = self.c.root.clone()?;
                        let dir = match focus {
                            Focus::Request(Some(path), _) => path.parent()?.to_path_buf(),
                            Focus::Folder(dir) => dir.clone(),
                            _ => return None,
                        };
                        Arc::new(read_disk(
                            &root,
                            &dir,
                            &HashMap::new(),
                            &self.c.selection,
                            None,
                        ))
                    }
                };
                // The folder being edited holds its own (drafted) rows.
                if let Focus::Folder(dir) = focus {
                    if disk
                        .folders
                        .first()
                        .is_none_or(|f| !f.scope.vars.iter().any(|v| v.enabled && v.name == name))
                    {
                        return Some((Kind::Folder, Owner::Folder(dir.clone())));
                    }
                }
                let folder = disk
                    .folders
                    .iter()
                    .find(|f| f.scope.vars.iter().any(|v| v.enabled && v.name == name))?;
                (Kind::Folder, Owner::Folder(folder.dir.clone()))
            }
            Scope::Collection => (Kind::Collection, Owner::Collection),
            Scope::Environment => (
                Kind::Environment,
                Owner::Environment(self.c.selection.environment.clone()?),
            ),
            Scope::Global => (Kind::Global, Owner::Global(self.global.active.clone()?)),
            _ => return None,
        })
    }

    /// Bruno's `createEnvironmentForScope`: create the environment and
    /// select it, so the scope can take the variable.
    pub(super) fn create_scope_environment(&mut self, scope: AddScope, name: &str) {
        let name = name.trim().to_owned();
        match scope {
            AddScope::Environment => {
                let files = self.c.sidebar.tree.environments.clone();
                if let Some(error) = crate::envmodel::name_error(&name, &files, None) {
                    self.toasts.error(error);
                    return;
                }
                let file = format!("{name}.{}", self.environment_format());
                if self.create_environment(&name, "Environment created!") {
                    self.c.selection.environment = Some(file);
                }
            }
            AddScope::Global => {
                self.with_space(env_space::Space::Global, |app| {
                    let files = app.c.sidebar.tree.environments.clone();
                    if let Some(error) = crate::envmodel::name_error(&name, &files, None) {
                        app.toasts.error(error);
                        return;
                    }
                    let file = format!("{name}.{}", app.environment_format());
                    if app.create_environment(&name, "Global environment created!") {
                        app.set_global_active(Some(file));
                    }
                });
            }
            _ => {}
        }
        self.vars.invalidate();
    }
}
