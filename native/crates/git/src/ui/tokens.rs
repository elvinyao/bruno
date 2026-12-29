//! Bruno's "Access tokens" dialog (GitPanel/CredentialsModal), backed by
//! the user's Git credential helper (D43). Every helper call runs on a
//! worker thread; the token typed here is wiped once it was handed over.
//! The dialog can be closed while a helper is asked: a listing is
//! stopped, a save or removal still finishes and reports to the panel.

use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
};

use egui::{vec2, Align, Button, Id, Layout, Modal, RichText, TextEdit, Ui};

use super::{caption, GitPanel, Glyph, ACCENT, MUTED, ON_ACCENT, RED};
use crate::git::credentials::{self, js_trim, wipe, Entry, Env, Listed, Token};

/// Room for a typed token, so typing doesn't reallocate (and leave
/// copies of) it.
const TOKEN_ROOM: usize = 1024;

enum Work {
    Load,
    Save {
        host: String,
        username: String,
        token: String,
    },
    Remove {
        host: String,
        username: String,
    },
}

impl Work {
    fn acts(&self) -> bool {
        !matches!(self, Self::Load)
    }
}

enum Done {
    Saved(String),
    Removed(String),
}

pub(crate) struct Reply {
    entries: Result<Vec<Entry>, &'static str>,
    /// Whether the user's config gives other credential settings inside
    /// this repository (includeIf).
    include_differs: bool,
    list: Result<Listed, &'static str>,
    action: Option<Result<Done, String>>,
}

/// What a finished save or removal changes for the host app: the host
/// list it keeps, and a toast.
pub(crate) enum Change {
    Saved(String),
    Removed(String),
}

/// A save or removal still running after its dialog was closed.
pub(crate) struct Pending(mpsc::Receiver<Reply>);

type Finished = Option<(Change, Option<Vec<Token>>)>;

impl Pending {
    /// None while it runs; then its change, if it made one.
    fn poll(&self) -> Option<Finished> {
        match self.0.try_recv() {
            Ok(reply) => Some(match reply.action {
                Some(Ok(Done::Saved(host))) => {
                    Some((Change::Saved(host), reply.list.ok().map(|l| l.rows)))
                }
                Some(Ok(Done::Removed(host))) => {
                    Some((Change::Removed(host), reply.list.ok().map(|l| l.rows)))
                }
                _ => None,
            }),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(None),
        }
    }
}

pub(crate) struct Tokens {
    root: PathBuf,
    host: String,
    username: String,
    token: String,
    /// The hosts asked about: saved here before, and the HTTPS remotes'.
    hosts: Vec<String>,
    pub(crate) rows: Vec<Token>,
    /// Hosts whose helper answer couldn't be read, left out of `rows`.
    pub(crate) unreadable: Vec<String>,
    /// The credential settings of the user's Git config, once read.
    pub(crate) entries: Option<Vec<Entry>>,
    include_differs: bool,
    load_error: Option<&'static str>,
    action_error: Option<String>,
    job: Option<mpsc::Receiver<Reply>>,
    acting: bool,
    /// Stops the running listing when the dialog goes.
    cancel: Arc<AtomicBool>,
    /// The token field's egui state, forgotten when the dialog goes.
    field: Option<(egui::Context, Id)>,
}

impl Drop for Tokens {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
        wipe(&mut self.token);
        if let Some((ctx, id)) = self.field.take() {
            forget_field(&ctx, id);
        }
    }
}

pub(crate) fn token_id(root: &Path) -> Id {
    Id::new(("git-token-value", root))
}

/// Forget what egui keeps of the token field (its undo history).
fn forget_field(ctx: &egui::Context, id: Id) {
    ctx.data_mut(|d| d.remove::<egui::text_edit::TextEditState>(id));
}

/// What the dialog says about the user's helpers for the host typed (or
/// for any host while none is).
pub(crate) struct View {
    /// The helper's name (never its whole command).
    pub(crate) name: Option<String>,
    pub(crate) warnings: Vec<&'static str>,
}

impl Tokens {
    pub(crate) fn open(env: &Env, root: &Path, hosts: Vec<String>) -> Self {
        let mut tokens = Self {
            root: root.to_owned(),
            host: String::new(),
            username: String::new(),
            token: String::with_capacity(TOKEN_ROOM),
            hosts,
            rows: Vec::new(),
            unreadable: Vec::new(),
            entries: None,
            include_differs: false,
            load_error: None,
            action_error: None,
            job: None,
            acting: false,
            cancel: Arc::default(),
            field: None,
        };
        tokens.start(env, Work::Load);
        tokens
    }

    pub(crate) fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// The host field (tests type into it).
    #[cfg(test)]
    pub(crate) fn set_host(&mut self, host: &str) {
        self.host = host.to_owned();
    }

    /// Start a save as the Save token button does (tests).
    #[cfg(test)]
    pub(crate) fn start_save(&mut self, env: &Env, host: &str, username: &str, token: &str) {
        self.start(
            env,
            Work::Save {
                host: host.into(),
                username: username.into(),
                token: token.into(),
            },
        );
    }

    fn clear_token(&mut self) {
        wipe(&mut self.token);
        self.token = String::with_capacity(TOKEN_ROOM);
    }

    pub(crate) fn view(&self) -> View {
        let typed = credentials::normalize_host(&self.host).ok();
        let host = typed.as_deref();
        let mut warnings = Vec::new();
        let mut name = None;
        if let Some(entries) = &self.entries {
            let helpers = credentials::helpers(entries, host);
            name = helpers
                .iter()
                .find(|h| h.sure)
                .or(helpers.first())
                .map(|h| credentials::helper_name(&h.command));
            if helpers.is_empty() {
                warnings.push(credentials::NO_HELPER);
            }
            if helpers.iter().any(|h| credentials::is_store(&h.command)) {
                warnings.push(credentials::STORE_WARNING);
            }
            if credentials::uses_http_path(entries, host) {
                warnings.push(credentials::HTTP_PATH_WARNING);
            }
        }
        if self.include_differs {
            warnings.push(credentials::INCLUDE_WARNING);
        }
        View { name, warnings }
    }

    fn start(&mut self, env: &Env, work: Work) {
        let env = env.clone();
        let hosts = self.hosts.clone();
        let root = self.root.clone();
        let acting = work.acts();
        let cancel = self.cancel.clone();
        let (sender, receiver) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("bruno-git".into())
            .spawn(move || {
                let _ = sender.send(run(&env, &cancel, &root, hosts, work));
            });
        match spawned {
            Ok(_) => {
                self.job = Some(receiver);
                self.acting = acting;
            }
            Err(_) => self.action_error = Some("Could not start a Git worker.".into()),
        }
    }

    /// A running save or removal, to finish after the dialog closes.
    fn detach(&mut self) -> Option<Pending> {
        let job = self.job.take()?;
        self.acting.then_some(Pending(job))
    }

    /// The finished job's change, if one finished.
    fn poll(&mut self) -> Option<Change> {
        let reply = match self.job.as_ref()?.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.job = None;
                self.action_error = Some("Could not update access tokens".into());
                return None;
            }
        };
        self.job = None;
        if let Ok(entries) = reply.entries {
            self.entries = Some(entries);
        }
        self.include_differs = reply.include_differs;
        match reply.list {
            Ok(listed) => {
                self.rows = listed.rows;
                self.unreadable = listed.unreadable;
                self.load_error = None;
            }
            Err(_) => self.load_error = Some("Could not read access tokens"),
        }
        match reply.action? {
            Ok(Done::Saved(host)) => {
                if !self.hosts.contains(&host) {
                    self.hosts.push(host.clone());
                }
                self.host.clear();
                self.username.clear();
                self.clear_token();
                Some(Change::Saved(host))
            }
            Ok(Done::Removed(host)) => {
                if !self.rows.iter().any(|row| row.host == host) {
                    self.hosts.retain(|h| *h != host);
                }
                Some(Change::Removed(host))
            }
            Err(error) => {
                self.action_error = Some(if error.is_empty() {
                    "Could not update access tokens".into()
                } else {
                    error
                });
                None
            }
        }
    }
}

fn run(
    env: &Env,
    cancel: &Arc<AtomicBool>,
    root: &Path,
    mut hosts: Vec<String>,
    work: Work,
) -> Reply {
    // A save or removal runs to its end; only reading stops when the
    // dialog goes.
    let action = match work {
        Work::Load => None,
        Work::Save {
            host,
            username,
            mut token,
        } => {
            let saved = credentials::approve(env, &host, &username, &mut token);
            wipe(&mut token);
            if let Ok(host) = &saved {
                hosts.push(host.clone());
            }
            Some(saved.map(Done::Saved))
        }
        Work::Remove { host, username } => {
            Some(credentials::reject(env, &host, &username).map(|()| Done::Removed(host)))
        }
    };
    let reading = env.with_cancel(cancel.clone());
    let entries = credentials::user_entries(&reading);
    let include_differs = match (&entries, credentials::user_entries_in(&reading, root)) {
        (Ok(outside), Ok(inside)) => *outside != inside,
        _ => false,
    };
    Reply {
        entries,
        include_differs,
        list: credentials::list_all(&reading, &hosts),
        action,
    }
}

impl GitPanel {
    /// Apply a finished save or removal: the host list the host app keeps,
    /// and the toast. `rows` is the new list, when it was read.
    fn token_change(&mut self, change: Change, rows: Option<&[Token]>) {
        match change {
            Change::Saved(host) => {
                self.toasts.push(format!("Saved the token for {host}"));
                if !self.token_hosts.contains(&host) {
                    self.token_hosts.push(host);
                    self.token_hosts.sort();
                    self.token_hosts_changed = true;
                }
            }
            Change::Removed(host) => {
                let left = rows.is_some_and(|rows| rows.iter().any(|row| row.host == host));
                if !left && self.token_hosts.contains(&host) {
                    self.token_hosts.retain(|h| *h != host);
                    self.token_hosts_changed = true;
                }
            }
        }
    }

    /// Saves and removals that outlived their dialog. True while any
    /// still runs.
    pub(crate) fn poll_token_jobs(&mut self) -> bool {
        let mut finished = Vec::new();
        self.token_jobs.retain(|job| match job.poll() {
            None => true,
            Some(change) => {
                finished.extend(change);
                false
            }
        });
        for (change, rows) in finished {
            self.token_change(change, rows.as_deref());
        }
        !self.token_jobs.is_empty()
    }

    /// The Access tokens dialog, while open.
    pub(crate) fn tokens_dialog(&mut self, ui: &mut Ui) {
        let Some(mut tokens) = self.tokens.take() else {
            return;
        };
        let field = token_id(&self.root);
        tokens.field = Some((ui.ctx().clone(), field));
        if let Some(change) = tokens.poll() {
            if matches!(change, Change::Saved(_)) {
                forget_field(ui.ctx(), field);
            }
            let rows = tokens.rows.clone();
            self.token_change(change, Some(&rows));
        }
        let busy = tokens.busy();
        let view = tokens.view();
        let mut close = false;
        let mut work = None;
        let size = ui.ctx().screen_rect().size();
        let result = Modal::new(Id::new(("git-tokens", &self.root))).show(ui.ctx(), |ui| {
            ui.set_width((size.x - 44.).clamp(240., 560.));
            ui.spacing_mut().item_spacing = vec2(8., 8.);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Access tokens").size(17.).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ui
                        .add(Button::new("×").frame(false))
                        .on_hover_text("Close")
                        .clicked();
                });
            });
            ui.separator();
            let kept = match &view.name {
                Some(name) => format!("It is kept by your Git credential helper ({name})"),
                None => "It is kept by your Git credential helper".to_owned(),
            };
            ui.label(
                RichText::new(format!(
                    "A token is used for HTTPS remotes on its host when you fetch, pull or push. {kept} and is never written to the collection or to Git config."
                ))
                .size(12.)
                .color(MUTED()),
            );
            for warning in &view.warnings {
                ui.colored_label(ACCENT(), *warning);
            }
            for row in &tokens.rows {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(22., 22.), egui::Sense::hover());
                        if super::icon(
                            ui,
                            rect,
                            Id::new(("git-token-remove", &row.host)),
                            Glyph::Trash,
                            &format!("Remove the token for {}", row.host),
                            !busy,
                        ) {
                            work = Some(Work::Remove {
                                host: row.host.clone(),
                                username: row.username.clone(),
                            });
                        }
                        ui.label(RichText::new(&row.username).color(MUTED()));
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(&row.host).truncate());
                        });
                    });
                });
            }
            for host in &tokens.unreadable {
                ui.colored_label(
                    RED(),
                    format!("Could not read the token for {host} from your Git credential helper."),
                );
            }
            ui.add_enabled_ui(!busy, |ui| {
                ui.columns(3, |columns| {
                    columns[0].label("Host");
                    columns[0].add(
                        TextEdit::singleline(&mut tokens.host)
                            .hint_text("github.com")
                            .desired_width(f32::INFINITY),
                    );
                    columns[1].label("Username");
                    columns[1].add(
                        TextEdit::singleline(&mut tokens.username)
                            .hint_text("your username")
                            .desired_width(f32::INFINITY),
                    );
                    columns[2].label("Token");
                    columns[2].add(
                        TextEdit::singleline(&mut tokens.token)
                            .id(field)
                            .password(true)
                            .desired_width(f32::INFINITY),
                    );
                });
            });
            if let Some(error) = tokens.action_error.as_deref().or(tokens.load_error) {
                ui.colored_label(RED(), error);
            }
            if busy {
                caption(ui, "Asking your Git credential helper…");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ready = !busy
                    && !js_trim(&tokens.host).is_empty()
                    && !js_trim(&tokens.username).is_empty()
                    && !js_trim(&tokens.token).is_empty();
                let save = Button::new(RichText::new("Save token").color(ON_ACCENT()).strong())
                    .fill(ACCENT())
                    .min_size(vec2(64., 26.));
                if ui.add_enabled(ready, save).clicked() {
                    work = Some(Work::Save {
                        host: tokens.host.clone(),
                        username: tokens.username.clone(),
                        token: tokens.token.clone(),
                    });
                }
            });
        });
        if let Some(work) = work {
            tokens.action_error = None;
            tokens.start(&self.credential_env, work);
        }
        if close || result.should_close() {
            self.close_tokens(tokens);
            return;
        }
        let busy = tokens.busy();
        self.tokens = Some(tokens);
        if busy {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(40));
        }
    }

    /// Close the dialog, also while it waits for the helper: a listing
    /// stops (dropping the dialog sets its cancel flag), a save or removal
    /// finishes and reports through [Self::poll_token_jobs].
    pub(crate) fn close_tokens(&mut self, mut tokens: Tokens) {
        if let Some(job) = tokens.detach() {
            self.token_jobs.push(job);
        }
    }
}
