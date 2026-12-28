//! Bruno's "Mark as secret", "Save as a secret variable" and "Move to
//! environment" (B20). Bruno Native keeps secret values only in `.env`
//! files (D10): a secret is an environment variable whose value is
//! `{{process.env.NAME}}`, with the value itself in the `.env` file next
//! to that environment (D37).
use super::var_jobs::{self, Outcome, Then};
use super::*;
use crate::secret_popover::{self, SecretAction};
use crate::varpanel::{AddScope, Kind, Owner};

impl App {
    /// Hand the popovers where a secret can be saved this pass.
    pub(super) fn hand_secret_targets(&self, ctx: &egui::Context) {
        if self.c.root.is_none() {
            return;
        }
        let focus = self.var_focus();
        let targets = crate::varpanel::add_targets(&self.add_context(&focus));
        secret_popover::set_targets(ctx, std::sync::Arc::new(secret_popover::Targets(targets)));
    }

    /// The `.env` file a secret of `scope` lives in: the collection's
    /// selected one, or the workspace's own for a global environment. A
    /// global secret with no workspace has no `.env` of its own, so it is
    /// refused rather than written into one collection's file.
    fn secret_dotenv(&self, scope: AddScope) -> anyhow::Result<(PathBuf, String)> {
        if scope == AddScope::Global {
            if !self.global.has_workspace() {
                anyhow::bail!(
                    "Global secrets are kept in a workspace's .env file: open a workspace first"
                );
            }
            return self
                .global
                .root
                .clone()
                .map(|root| (root, ".env".to_owned()))
                .ok_or_else(|| anyhow::anyhow!("No active global environment"));
        }
        let name = self
            .c
            .selection
            .dotenv
            .clone()
            .unwrap_or_else(|| ".env".into());
        let root = self
            .c
            .root
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Collection not found"))?;
        Ok((root, name))
    }

    /// The environment root and file of `scope`: `file`, or the active one.
    fn secret_environment(
        &self,
        scope: AddScope,
        file: Option<String>,
    ) -> anyhow::Result<(PathBuf, String)> {
        match scope {
            AddScope::Global => Ok((
                self.global
                    .root
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("No active global environment"))?,
                file.or_else(|| self.global.active.clone())
                    .ok_or_else(|| anyhow::anyhow!("No active global environment"))?,
            )),
            _ => Ok((
                self.c
                    .root
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("Collection not found"))?,
                file.or_else(|| self.c.selection.environment.clone())
                    .ok_or_else(|| anyhow::anyhow!("Environment not found"))?,
            )),
        }
    }

    /// The environment and `.env` file a secret of `scope` is written to,
    /// once the editor showing that environment has no unsaved changes.
    fn secret_files(
        &mut self,
        scope: AddScope,
        file: Option<String>,
    ) -> anyhow::Result<((PathBuf, String), (PathBuf, String))> {
        let environment = self.secret_environment(scope, file)?;
        let editor = self.env_editor_for(scope == AddScope::Global);
        if editor.viewing() == Some(environment.1.as_str()) && editor.dirty() {
            anyhow::bail!(
                "Save or discard the changes to {} first",
                crate::envmodel::stem(&environment.1)
            );
        }
        let dotenv = self.secret_dotenv(scope)?;
        Ok((environment, dotenv))
    }

    /// Bruno's "Mark as secret": the value moves to the `.env` file and
    /// the variable refers to it (D37), off the UI thread. `id` is the
    /// popover to answer.
    pub(super) fn mark_as_secret(
        &mut self,
        ctx: &egui::Context,
        scope: AddScope,
        name: &str,
        file: Option<String>,
        id: egui::Id,
    ) -> anyhow::Result<()> {
        let (environment, dotenv) = self.secret_files(scope, file)?;
        let refresh = vec![(scope == AddScope::Global, environment.1.clone())];
        let then = Then::Marked {
            id,
            name: name.to_owned(),
        };
        let name = name.to_owned();
        self.spawn_var_job(ctx, then, refresh, move || {
            let doc = bruno_files::EnvironmentDocument::open(&environment.0, &environment.1)?;
            let value = doc
                .variables()
                .filter(|f| f.enabled && f.name == name)
                .last()
                .map(|f| f.value.clone())
                .ok_or_else(|| anyhow::anyhow!("\"{name}\" was not found"))?;
            drop(doc);
            if crate::sensitive::is_dotenv_reference(&value) {
                return Ok(Outcome::default());
            }
            var_jobs::write_secret(&dotenv, &environment, &name, &value)
        });
        Ok(())
    }

    /// Bruno's `findOverridingVariableScope`: a scope nearer the request
    /// than `target` that already defines `name` (the moved variable
    /// aside).
    fn overriding_scope(&self, name: &str, target: AddScope, moved: bool) -> Option<&'static str> {
        use crate::codeedit::{Found, Scope};
        let Found::Var(var) = self.known.1.find(name) else {
            return None;
        };
        let rank = |scope: Scope| match scope {
            Scope::Request => 5,
            Scope::Folder => 4,
            Scope::Environment => 3,
            Scope::Collection => 2,
            Scope::Global => 1,
            _ => 0,
        };
        let target_rank = match target {
            AddScope::Global => 1,
            _ => 3,
        };
        if moved || rank(var.scope) <= target_rank {
            return None;
        }
        Some(match var.scope {
            Scope::Request => "Request Vars",
            Scope::Folder => "Folder Vars",
            Scope::Collection => "Collection Vars",
            _ => "Collection Environment",
        })
    }

    /// Save a secret to the environment of `target` (D37) off the UI
    /// thread, then drop the plain variable it replaces. `id` is the
    /// popover to answer.
    pub(super) fn save_secret(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        value: &str,
        target: AddScope,
        moved: Option<&(crate::codeedit::Scope, String)>,
        id: egui::Id,
    ) -> anyhow::Result<()> {
        if let Some(scope) = self.overriding_scope(name, target, moved.is_some()) {
            anyhow::bail!("\"{name}\" already exists in {scope}. Use a different name.");
        }
        let (environment, dotenv) = self.secret_files(target, None)?;
        let remove = match moved {
            Some((scope, moved_name)) => {
                let focus = self.var_focus();
                self.card_owner_for(ctx, &focus, moved_name, *scope)
                    .map(|(kind, owner)| (kind, owner, moved_name.clone()))
            }
            None => None,
        };
        let refresh = vec![(target == AddScope::Global, environment.1.clone())];
        let then = Then::SecretSaved {
            id,
            name: name.to_owned(),
            remove,
        };
        let (name, value) = (name.to_owned(), value.to_owned());
        self.spawn_var_job(ctx, then, refresh, move || {
            var_jobs::write_secret(&dotenv, &environment, &name, &value)
        });
        Ok(())
    }

    /// Remove the plain variable `name` from where `owner` defines it:
    /// the request tab's draft (saved off the UI thread), or the folder's
    /// or collection's file in a job.
    pub(super) fn remove_variable(
        &mut self,
        ctx: &egui::Context,
        kind: Kind,
        owner: &Owner,
        name: &str,
    ) -> anyhow::Result<()> {
        let drop_last = {
            let name = name.to_owned();
            move |fields: &mut Vec<bruno_files::Field>| {
                if let Some(at) = fields.iter().rposition(|f| f.enabled && f.name == name) {
                    fields.remove(at);
                }
                true
            }
        };
        let root = self
            .c
            .root
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Collection not found"))?;
        match (kind, owner) {
            (Kind::Request, Owner::Request(path)) => {
                let index = match path {
                    Some(path) => self.c.tabs.iter().position(|t| t.path() == Some(path)),
                    None => Some(self.c.active),
                }
                .ok_or_else(|| anyhow::anyhow!("Request not found"))?;
                let tab = &mut self.c.tabs[index];
                drop_last.clone()(&mut tab.request.vars);
                tab.dirty = true;
                if let Some((path, doc)) = &tab.file {
                    let (id, path, existing) = (tab.id, path.clone(), Some(doc.clone()));
                    let request = Self::prepared(tab);
                    self.spawn_save(ctx, id, path, request, existing);
                }
            }
            (Kind::Folder, Owner::Folder(dir)) => {
                let draft = self
                    .c
                    .folder
                    .as_mut()
                    .filter(|p| p.dir == *dir)
                    .and_then(|page| page.edit_for_save(&root, drop_last.clone()));
                let dir = dir.clone();
                self.spawn_var_job(ctx, Then::Removed, vec![], move || {
                    let mut doc = match draft {
                        Some((doc, _)) => doc,
                        None => {
                            let seed = crate::fsops::folder_seed(&root, &dir)?;
                            let mut doc = bruno_files::FolderSettings::open(&dir, seed)?;
                            drop_last(&mut doc.scope_mut().vars);
                            doc
                        }
                    };
                    doc.save()?;
                    Ok(Outcome {
                        folder: Some(doc),
                        ..Default::default()
                    })
                });
            }
            (Kind::Collection, _) => {
                let draft = self.c.settings.edit_for_save(&root, drop_last.clone());
                self.spawn_var_job(ctx, Then::Removed, vec![], move || {
                    let mut doc = match draft {
                        Some((doc, _)) => doc,
                        None => {
                            let mut doc = bruno_files::CollectionSettings::open(&root)?;
                            drop_last(&mut doc.scope_mut().vars);
                            doc
                        }
                    };
                    doc.save()?;
                    Ok(Outcome {
                        collection: Some(doc),
                        ..Default::default()
                    })
                });
            }
            _ => anyhow::bail!("Invalid scope information or variable name"),
        }
        Ok(())
    }

    /// Act on what a sensitive field's popover asked for this frame.
    pub(super) fn secret_actions(&mut self, ctx: &egui::Context) {
        let Some(action) = secret_popover::take_action(ctx) else {
            return;
        };
        match action {
            SecretAction::MarkAsSecret {
                id,
                scope,
                name,
                file,
            } => {
                if let Err(error) = self.mark_as_secret(ctx, scope, &name, file, id) {
                    self.toasts.error(format!("{error:#}"));
                }
            }
            SecretAction::SaveSecret {
                id,
                name,
                value,
                target,
                moved,
            } => {
                if let Err(error) = self.save_secret(ctx, &name, &value, target, moved.as_ref(), id)
                {
                    secret_popover::answer(ctx, id, Err(format!("{error:#}")));
                }
            }
            SecretAction::CreateEnvironment { scope, name } => {
                self.create_scope_environment(scope, &name)
            }
        }
        self.vars.invalidate();
        self.surroundings.clear();
        self.known.0 = 0;
    }

    /// The collection's sensitive values, read off the UI thread once and
    /// again after the collection's files are scanned or a variable is
    /// written.
    pub(super) fn sent_fields(
        &mut self,
        ctx: &egui::Context,
    ) -> Option<std::sync::Arc<Vec<crate::sensitive_scan::SentField>>> {
        let root = self.c.root.clone()?;
        let cached = self
            .vars
            .sent
            .as_ref()
            .filter(|(r, _)| *r == root)
            .map(|(_, fields)| fields.clone());
        let stale = cached.is_none() || self.vars.sent_stale;
        if stale && !self.vars.sent_pending {
            self.vars.sent_pending = true;
            self.vars.sent_stale = false;
            #[cfg(test)]
            {
                self.vars.sent_reads += 1;
            }
            let rows = &self.c.sidebar.tree.rows;
            let requests: Vec<PathBuf> = rows
                .iter()
                .filter(|r| !r.directory && !matches!(r.method.as_str(), "WS" | "GRPC"))
                .map(|r| r.path.clone())
                .collect();
            let folders: Vec<PathBuf> = rows
                .iter()
                .filter(|r| r.directory)
                .map(|r| r.path.clone())
                .collect();
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            self.runtime.spawn_blocking(move || {
                let fields = crate::sensitive_scan::scan(&root, &requests, &folders);
                let _ = tx.send(Event::SentFields(root, fields));
                ctx.request_repaint();
            });
        }
        cached
    }

    /// The active collection environment's variables, own and inherited.
    pub(super) fn active_environment_fields(
        &mut self,
        ctx: &egui::Context,
    ) -> Vec<bruno_files::Field> {
        let focus = self.var_focus();
        self.var_disk(ctx, &focus)
            .and_then(|disk| {
                disk.environment.as_ref().map(|env| {
                    env.own
                        .iter()
                        .cloned()
                        .chain(env.inherited.iter().map(|(f, _)| f.clone()))
                        .collect()
                })
            })
            .unwrap_or_default()
    }

    /// The plain rows of `target` that a sensitive field sends.
    pub(super) fn sensitive_used(
        &mut self,
        ctx: &egui::Context,
        target: &crate::sensitive_scan::Target,
        environment: Vec<bruno_files::Field>,
        global: Option<Vec<bruno_files::Field>>,
    ) -> HashSet<String> {
        let Some(fields) = self.sent_fields(ctx) else {
            return HashSet::new();
        };
        let collection = self.c.sidebar.tree.scope.vars.clone();
        let global = global.unwrap_or_else(|| self.global_fields(ctx));
        crate::sensitive_scan::used_names(&fields, target, &environment, &collection, &global)
    }

    fn global_fields(&mut self, ctx: &egui::Context) -> Vec<bruno_files::Field> {
        let focus = self.var_focus();
        self.var_disk(ctx, &focus)
            .and_then(|disk| disk.global.as_ref().map(|env| env.own.clone()))
            .unwrap_or_default()
    }
}
