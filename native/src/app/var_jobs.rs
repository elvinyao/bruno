//! Variable writes of the Variables sidebar, the hover card and the
//! sensitive-field popovers, run off the UI thread (B20 rework): the
//! checks that read only the app's own state run first, the disk work in
//! a blocking job, and its answer comes back as [Event::VarJob].
use super::*;
use crate::varpanel::{Kind, Owner};

/// What the UI does once a job's disk work is done.
pub(super) enum Then {
    /// A variable was set: "Variable "x" created/updated".
    Saved { name: String },
    /// "Mark as secret" moved a value into `.env`.
    Marked { id: egui::Id, name: String },
    /// "Save as a secret variable" finished; `remove` is the plain variable
    /// it replaces, removed next.
    SecretSaved {
        id: egui::Id,
        name: String,
        remove: Option<(Kind, Owner, String)>,
    },
    /// A plain variable was removed: nothing to say unless it failed.
    Removed,
    /// "Set as variable" wrote the variable: the editor `id` replaces its
    /// selection only now.
    FromSelection { id: egui::Id, name: String },
}

/// What a job's disk work found.
#[derive(Default)]
pub(super) struct Outcome {
    /// The variable was there before.
    pub(super) existed: bool,
    /// The folder page's draft, saved: its page takes the new file state.
    pub(super) folder: Option<bruno_files::FolderSettings>,
    /// The collection settings page's draft, saved.
    pub(super) collection: Option<bruno_files::CollectionSettings>,
    /// Said once the job is done, such as a `.env` Git would track.
    pub(super) warning: Option<String>,
}

pub(super) struct Done {
    pub(super) root: PathBuf,
    then: Then,
    /// The environment editors to read again: (global, file).
    refresh: Vec<(bool, String)>,
    result: std::result::Result<Outcome, String>,
}

/// Write `text` to `root/file` and say what is needed to undo it: the
/// text it replaced (None when the file was new) and the text written.
fn undo_dotenv(root: &Path, file: &str, before: Option<&str>, written: &str) -> Result<()> {
    match before {
        Some(text) => crate::dotenv::write_file(root, file, Some(written), text).map(drop),
        None => crate::dotenv::delete_file(root, file),
    }
}

/// The warning to show after a secret was written in plain text to
/// `root/file`, when Git would track that file.
pub(super) fn tracked_warning(root: &Path, file: &str) -> Option<String> {
    (bruno_git::ignored(root, &root.join(file)) == Some(false)).then(|| {
        format!("{file} is not ignored by Git: add it to .gitignore so the secret is not committed")
    })
}

/// D37's two-file write: `name` = `value` into `dotenv` (refused when the
/// file holds another value of that name), then the environment variable
/// `name` = `{{process.env.name}}` into `environment`. When the second
/// write fails, the `.env` file gets its old text back.
pub(super) fn write_secret(
    dotenv: &(PathBuf, String),
    environment: &(PathBuf, String),
    name: &str,
    value: &str,
) -> Result<Outcome> {
    let (dot_root, dot_file) = dotenv;
    let before = crate::dotenv::read_file(dot_root, dot_file).ok();
    let written =
        match crate::dotenvrows::add_secret(before.as_deref().unwrap_or(""), dot_file, name, value)
            .map_err(|e| anyhow::anyhow!(e))?
        {
            Some(text) => Some(crate::dotenv::write_file(
                dot_root,
                dot_file,
                before.as_deref(),
                &text,
            )?),
            None => None,
        };
    let reference = format!("{{{{process.env.{name}}}}}");
    if let Err(error) = crate::varpanel::write::write_environment(
        &environment.0,
        &environment.1,
        name,
        &reference,
        None,
    ) {
        if let Some(written) = &written {
            if let Err(undo) = undo_dotenv(dot_root, dot_file, before.as_deref(), written) {
                return Err(
                    error.context(format!("{dot_file} still holds the new value ({undo:#})"))
                );
            }
        }
        return Err(error);
    }
    let warning = written
        .is_some()
        .then(|| tracked_warning(dot_root, dot_file))
        .flatten();
    Ok(Outcome {
        warning,
        ..Default::default()
    })
}

impl App {
    /// Run `work` off the UI thread; `then` and `refresh` say what to do
    /// with its answer.
    pub(super) fn spawn_var_job(
        &mut self,
        ctx: &egui::Context,
        then: Then,
        refresh: Vec<(bool, String)>,
        work: impl FnOnce() -> Result<Outcome> + Send + 'static,
    ) {
        let Some(root) = self.c.root.clone() else {
            self.toasts.error("Collection not found");
            return;
        };
        self.vars.jobs += 1;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.runtime.spawn_blocking(move || {
            let result = work().map_err(|error| {
                let message = format!("{error:#}");
                if message.is_empty() {
                    "Failed to save the variable".into()
                } else {
                    message
                }
            });
            let _ = tx.send(Event::VarJob(Box::new(Done {
                root,
                then,
                refresh,
                result,
            })));
            ctx.request_repaint();
        });
    }

    /// The environment editor showing `global`'s environments right now.
    pub(super) fn env_editor_for(&mut self, global: bool) -> &mut env_editor::Editor {
        if global && self.env_space == env_space::Space::Collection {
            &mut self.global.editor
        } else {
            &mut self.c.env_editor
        }
    }

    pub(super) fn var_job_done(&mut self, ctx: &egui::Context, done: Done) {
        self.vars.jobs = self.vars.jobs.saturating_sub(1);
        let Done {
            root,
            then,
            refresh,
            result,
        } = done;
        for (global, file) in refresh {
            let editor = self.env_editor_for(global);
            if editor.viewing() == Some(file.as_str()) {
                editor.refresh();
            }
        }
        match result {
            Ok(outcome) => {
                if let Some(saved) = &outcome.folder {
                    if let Some(page) = &mut self.c.folder {
                        page.rebase(saved);
                    }
                }
                if let Some(saved) = &outcome.collection {
                    if self.c.root.as_ref() == Some(&root) {
                        self.c.settings.rebase(saved);
                    }
                }
                match then {
                    Then::Saved { name } => self
                        .toasts
                        .success(crate::varpanel::write::saved_toast(&name, outcome.existed)),
                    Then::Marked { id, name } => {
                        self.toasts.success(format!("\"{name}\" is moved to .env"));
                        crate::secret_popover::answer(ctx, id, Ok(name));
                    }
                    Then::SecretSaved { id, name, remove } => {
                        self.toasts.success(format!("Secret \"{name}\" created"));
                        crate::secret_popover::answer(ctx, id, Ok(name));
                        if let Some((kind, owner, moved)) = remove {
                            if let Err(error) = self.remove_variable(ctx, kind, &owner, &moved) {
                                self.toasts.error(format!("{error:#}"));
                            }
                        }
                    }
                    Then::Removed => {}
                    Then::FromSelection { id, name } => {
                        self.toasts
                            .success(crate::varpanel::write::saved_toast(&name, outcome.existed));
                        crate::codeedit::answer_set_as_variable(
                            ctx,
                            id,
                            crate::codeedit::SetAsVariableSaved::Done {
                                save_request: false,
                            },
                        );
                    }
                }
                if let Some(warning) = outcome.warning {
                    self.toasts.warning(warning);
                }
            }
            Err(error) => match then {
                Then::SecretSaved { id, .. } => crate::secret_popover::answer(ctx, id, Err(error)),
                Then::FromSelection { id, .. } => {
                    self.toasts.error(error);
                    crate::codeedit::answer_set_as_variable(
                        ctx,
                        id,
                        crate::codeedit::SetAsVariableSaved::Failed,
                    );
                }
                _ => self.toasts.error(error),
            },
        }
        self.vars.invalidate();
        self.surroundings.clear();
        self.known.0 = 0;
    }
}
