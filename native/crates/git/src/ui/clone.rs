//! Bruno's "Clone Git Repository" dialog (Sidebar/CloneGitRespository):
//! repository URL, location, branch, progress, and the collections found.
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use egui::{
    vec2, Align, Button, Checkbox, Context, Label, Layout, Modal, RichText, ScrollArea, TextEdit,
    Ui,
};

use super::{ACCENT, MUTED, ON_ACCENT, RED};
use crate::git::clone::{self, Cancel, Found, Progress};

/// What the host does for the dialog.
#[derive(Debug, PartialEq, Eq)]
pub enum CloneEvent {
    /// Ask for a folder and pass it to [CloneDialog::set_location].
    Browse,
    /// The dialog closed.
    Close,
    /// Open these collections, in the list's order, and close the dialog.
    Open(Vec<PathBuf>),
}

#[derive(Debug, PartialEq, Eq)]
enum Listing {
    Idle,
    Loading,
    Ready(Vec<String>, Option<String>),
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StepKind {
    Clone,
    Scan,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Step {
    kind: StepKind,
    title: &'static str,
    completed: bool,
    error: bool,
}

enum Message {
    /// The clone, or its error with the SSH clone to offer instead.
    Cloned(Result<PathBuf, (String, Option<clone::SshOffer>)>),
    Scanned(Result<(Vec<Found>, Vec<PathBuf>), String>),
}

type ListingResult = Result<(Vec<String>, Option<String>), &'static str>;

/// SkippedPathsWarning's line, with the clone's `itemNoun`.
fn skipped_text(count: usize) -> String {
    format!("{count} collections were skipped because their config could not be read.")
}

pub struct CloneDialog {
    url: String,
    location: String,
    branch: String,
    branch_filter: String,
    listing: Listing,
    listed_url: String,
    edited_at: Option<Instant>,
    listing_job: Option<(String, mpsc::Receiver<ListingResult>)>,
    submitted: bool,
    git_missing: bool,
    /// The `git --version` check, run off the UI thread.
    git_check: Option<mpsc::Receiver<bool>>,
    steps: Vec<Step>,
    progress: Progress,
    job: Option<mpsc::Receiver<Message>>,
    /// Stops the running clone.
    cancel: Cancel,
    error: Option<String>,
    cloned: Option<PathBuf>,
    found: Vec<Found>,
    skipped: Vec<PathBuf>,
    /// SkippedPathsWarning's View Details.
    skipped_details: bool,
    selected: BTreeSet<PathBuf>,
    search: String,
    toasts: Vec<&'static str>,
    /// Bruno's SshFallbackPanel: an HTTPS clone failed for want of
    /// credentials and `~/.ssh` holds keys.
    ssh: Option<SshFallback>,
    /// The SSH fallback is the view (Bruno's `view === 'ssh-fallback'`);
    /// false while its clone runs or after it failed.
    ssh_view: bool,
}

struct SshFallback {
    offer: clone::SshOffer,
    key: String,
    url: String,
    details: bool,
}

/// Bruno's useBranchListing debounce.
const DEBOUNCE: Duration = Duration::from_millis(500);

fn git_installed() -> bool {
    std::process::Command::new("git")
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

impl CloneDialog {
    /// A dialog cloning into `default_location` unless the user browses.
    pub fn new(default_location: impl Into<String>) -> Self {
        Self {
            url: String::new(),
            location: default_location.into(),
            branch: String::new(),
            branch_filter: String::new(),
            listing: Listing::Idle,
            listed_url: String::new(),
            edited_at: None,
            listing_job: None,
            submitted: false,
            git_missing: false,
            git_check: {
                let (sender, receiver) = mpsc::channel();
                thread::Builder::new()
                    .name("bruno-git-version".into())
                    .spawn(move || {
                        let _ = sender.send(git_installed());
                    })
                    .ok()
                    .map(|_| receiver)
            },
            steps: Vec::new(),
            progress: Default::default(),
            job: None,
            cancel: Cancel::default(),
            error: None,
            cloned: None,
            found: Vec::new(),
            skipped: Vec::new(),
            skipped_details: false,
            selected: BTreeSet::new(),
            search: String::new(),
            toasts: Vec::new(),
            ssh: None,
            ssh_view: false,
        }
    }

    /// The dialog for a repository already known, as Bruno opens it from a
    /// collection listed with a Git remote: the URL is filled in and its
    /// branches are listed at once.
    pub fn with_url(mut self, url: &str) -> Self {
        self.url = url.trim().to_owned();
        self.edited_at = Instant::now().checked_sub(DEBOUNCE);
        self
    }

    /// The repository URL in the form.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The folder the user picked after [CloneEvent::Browse].
    pub fn set_location(&mut self, path: &Path) {
        self.location = path.to_string_lossy().into_owned();
    }

    /// Success toasts ("Repository cloned successfully", "Repository
    /// scanned successfully") for the host's toast stack.
    pub fn take_toasts(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.toasts)
    }

    /// True while Git or the scan runs. Closing then cancels the clone.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Stop a running clone: Git is killed and its half-made folder removed.
    fn cancel_clone(&mut self) {
        self.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        self.job = None;
        if self.running() {
            self.step(StepKind::Clone, "Cloning failed", true, true);
            self.error = Some(clone::CANCELLED.into());
        }
    }

    fn url_error(&self) -> Option<&'static str> {
        let url = self.url.trim();
        if url.is_empty() {
            Some("Repository URL is required")
        } else if !clone::valid_url(url) || clone::repo_name(url).is_none() {
            Some("Please enter a valid git repository URL")
        } else {
            None
        }
    }

    fn location_error(&self) -> Option<&'static str> {
        self.location
            .trim()
            .is_empty()
            .then_some("Location is required")
    }

    fn scan_completed(&self) -> bool {
        self.steps
            .iter()
            .any(|s| s.kind == StepKind::Scan && s.completed && !s.error)
    }

    fn failed(&self) -> bool {
        self.steps.iter().any(|s| s.error)
    }

    fn running(&self) -> bool {
        self.steps.iter().any(|s| !s.completed)
    }

    /// Bruno's getConfirmText.
    fn confirm_text(&self) -> &'static str {
        if self.steps.is_empty() {
            "Clone"
        } else if self.running()
            || self.failed()
            || (self.scan_completed() && self.found.is_empty())
        {
            "Close"
        } else {
            "Open"
        }
    }

    fn confirm_disabled(&self) -> bool {
        if self.ssh_view && self.steps.is_empty() {
            return self
                .ssh
                .as_ref()
                .is_none_or(|ssh| ssh.url.trim().is_empty());
        }
        self.scan_completed() && !self.found.is_empty() && self.selected.is_empty()
    }

    fn step(&mut self, kind: StepKind, title: &'static str, completed: bool, error: bool) {
        if let Some(step) = self.steps.iter_mut().find(|s| s.kind == kind) {
            *step = Step {
                kind,
                title,
                completed,
                error,
            };
        } else {
            self.steps.push(Step {
                kind,
                title,
                completed,
                error,
            });
        }
    }

    fn start_clone(&mut self) {
        self.submitted = true;
        if self.url_error().is_some() || self.location_error().is_some() {
            return;
        }
        let url = self.url.trim().to_owned();
        self.clone_url(url, None);
    }

    /// Bruno's Clone from the SSH fallback: the SSH address with the key
    /// chosen.
    fn start_ssh_clone(&mut self) {
        let Some(ssh) = &self.ssh else { return };
        let url = ssh.url.trim().to_owned();
        if url.is_empty() {
            return;
        }
        let key = ssh.key.clone();
        self.ssh_view = false;
        self.clone_url(url, Some(key));
    }

    fn clone_url(&mut self, url: String, key: Option<String>) {
        let Some(name) = clone::repo_name(&url) else {
            self.step(StepKind::Clone, "Cloning failed", true, true);
            self.error = Some("Please enter a valid git repository URL".into());
            return;
        };
        let target = Path::new(self.location.trim()).join(name);
        let branch = match &self.listing {
            _ if !self.branch.is_empty() => self.branch.clone(),
            Listing::Ready(_, Some(default)) => default.clone(),
            _ => String::new(),
        };
        let progress = self.progress.clone();
        if let Ok(mut text) = progress.lock() {
            text.clear();
        }
        self.error = None;
        self.step(StepKind::Clone, "Cloning repository", false, false);
        self.cancel = Cancel::default();
        let cancel = self.cancel.clone();
        let (sender, receiver) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("bruno-git-clone".into())
            .spawn(move || {
                let ssh_dir = clone::ssh_dir();
                let cloned = match (&key, &ssh_dir) {
                    (Some(key), Some(dir)) => clone::clone_with_key(
                        &url,
                        &target,
                        &branch,
                        Some((dir, key)),
                        &progress,
                        &cancel,
                        clone::STALL,
                    ),
                    (Some(_), None) => Err("SSH keys are not available here.".to_owned()),
                    (None, _) => {
                        clone::clone_with(&url, &target, &branch, &progress, &cancel, clone::STALL)
                    }
                }
                .map(|()| target)
                .map_err(|error| {
                    // Reading ~/.ssh stays on this worker thread.
                    let offer = clone::ssh_offer(&url, &error, ssh_dir.as_deref());
                    (error, offer)
                });
                let next = cloned.clone().ok();
                let _ = sender.send(Message::Cloned(cloned));
                if let Some(target) = next {
                    let scanned = clone::scan(&target)
                        .map_err(|_| "Unable to read cloned repository".to_owned());
                    let _ = sender.send(Message::Scanned(scanned));
                }
            });
        match spawned {
            Ok(_) => self.job = Some(receiver),
            Err(_) => {
                self.step(StepKind::Clone, "Cloning failed", true, true);
                self.error = Some("Could not start Git.".into());
            }
        }
    }

    fn poll(&mut self) {
        if let Some(check) = &self.git_check {
            match check.try_recv() {
                Ok(installed) => {
                    self.git_missing = !installed;
                    self.git_check = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.git_check = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        while let Some(receiver) = &self.job {
            let message = receiver.try_recv();
            {
                match message {
                    Ok(Message::Cloned(Ok(path))) => {
                        self.toasts.push("Repository cloned successfully");
                        self.step(StepKind::Clone, "Cloning successful", true, false);
                        self.step(StepKind::Scan, "Scanning for Bruno files", false, false);
                        self.cloned = Some(path);
                    }
                    Ok(Message::Cloned(Err((error, offer)))) => {
                        self.job = None;
                        if let Some(offer) = offer {
                            // Bruno's SSH fallback replaces the progress view.
                            self.steps.clear();
                            self.error = None;
                            self.ssh = Some(SshFallback {
                                key: offer.keys[0].clone(),
                                url: offer.url.clone(),
                                offer,
                                details: false,
                            });
                            self.ssh_view = true;
                            break;
                        }
                        self.step(StepKind::Clone, "Cloning failed", true, true);
                        self.error = Some(error);
                        break;
                    }
                    Ok(Message::Scanned(Ok((found, skipped)))) => {
                        self.toasts.push("Repository scanned successfully");
                        self.step(StepKind::Scan, "Scan successful", true, false);
                        self.found = found;
                        self.skipped = skipped;
                        self.job = None;
                        break;
                    }
                    Ok(Message::Scanned(Err(error))) => {
                        self.step(StepKind::Scan, "Scan failed", true, true);
                        self.error = Some(error);
                        self.job = None;
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if self.running() {
                            self.error = Some("Git stopped unexpectedly.".into());
                            let kind = self.steps.last().map_or(StepKind::Clone, |s| s.kind);
                            self.step(kind, "Cloning failed", true, true);
                        }
                        self.job = None;
                        break;
                    }
                }
            }
        }
        // Branches of the URL being typed, after a pause, as useBranchListing.
        if let Some((url, receiver)) = &self.listing_job {
            match receiver.try_recv() {
                Ok(result) => {
                    if *url == self.url.trim() {
                        self.listing = match result {
                            Ok((branches, default)) => Listing::Ready(branches, default),
                            Err(_) => Listing::Failed,
                        };
                    }
                    self.listing_job = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.listing_job = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let url = self.url.trim().to_owned();
        if url != self.listed_url {
            let listable = clone::valid_url(&url);
            match self.edited_at {
                _ if !listable => {
                    self.listing = Listing::Idle;
                    self.listed_url = url;
                    self.edited_at = None;
                }
                Some(at) if at.elapsed() >= DEBOUNCE && self.listing_job.is_none() => {
                    self.listing = Listing::Loading;
                    self.listed_url = url.clone();
                    self.edited_at = None;
                    let (sender, receiver) = mpsc::channel();
                    let target = url.clone();
                    if thread::Builder::new()
                        .name("bruno-git-branches".into())
                        .spawn(move || {
                            let _ = sender.send(clone::list_branches(&target));
                        })
                        .is_ok()
                    {
                        self.listing_job = Some((url, receiver));
                    } else {
                        self.listing = Listing::Failed;
                    }
                }
                Some(_) => self.listing = Listing::Loading,
                None => self.edited_at = Some(Instant::now()),
            }
        }
    }

    /// Bruno's Back: from a failed SSH clone to the SSH fallback, else to
    /// the form.
    fn back(&mut self) {
        if self.ssh.is_some() && !self.ssh_view {
            self.steps.clear();
            self.error = None;
            self.ssh_view = true;
            return;
        }
        self.ssh = None;
        self.ssh_view = false;
        self.steps.clear();
        self.error = None;
        self.selected.clear();
        self.cloned = None;
        self.found.clear();
        self.skipped.clear();
    }

    /// Draw the dialog. Returns what the host should do.
    pub fn show(&mut self, ctx: &Context) -> Option<CloneEvent> {
        self.poll();
        if self.job.is_some()
            || self.listing_job.is_some()
            || self.edited_at.is_some()
            || self.git_check.is_some()
        {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        let mut event = None;
        let screen = ctx.screen_rect().size();
        let modal = Modal::new(egui::Id::new("git-clone-dialog")).show(ctx, |ui| {
            ui.set_width((screen.x - 44.).clamp(260., 520.));
            ui.spacing_mut().item_spacing = vec2(8., 6.);
            if self.git_missing {
                event = self.missing_git(ui);
                return;
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new("Clone Git Repository").size(17.).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(Button::new("×").frame(false))
                        .on_hover_text("Close")
                        .clicked()
                    {
                        if self.busy() {
                            self.cancel_clone();
                        }
                        event = Some(CloneEvent::Close);
                    }
                });
            });
            ui.separator();
            if self.steps.is_empty() && self.ssh_view {
                self.ssh_panel(ui);
            } else if self.steps.is_empty() {
                if let Some(e) = self.form(ui) {
                    event = Some(e);
                }
            } else {
                self.progress_view(ui, screen.y);
            }
            ui.add_space(10.);
            if self.running() {
                // Bruno's footer Cancel closes the dialog; here it also stops Git.
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Cancel").clicked() {
                        self.cancel_clone();
                        event = Some(CloneEvent::Close);
                    }
                });
            } else if let Some(e) = self.footer(ui) {
                event = Some(e);
            }
        });
        if modal.should_close() && !self.busy() && event.is_none() {
            event = Some(CloneEvent::Close);
        }
        event
    }

    /// The same dialog inside the Open collection modal's Git page
    /// (Bruno's `variant="inline"`: InlineLayout with GitPageFooter): no
    /// title of its own, and a "← Back" / Cancel / confirm footer.
    pub fn show_inline(&mut self, ui: &mut Ui) -> Option<CloneEvent> {
        self.poll();
        if self.job.is_some()
            || self.listing_job.is_some()
            || self.edited_at.is_some()
            || self.git_check.is_some()
        {
            ui.ctx().request_repaint_after(Duration::from_millis(60));
        }
        ui.spacing_mut().item_spacing = vec2(8., 6.);
        if self.git_missing {
            ui.label("Git was not found on this computer. Install Git, then restart Bruno.");
            return None;
        }
        let mut event = None;
        let footer = 34.;
        let height = (ui.available_height() - footer).max(120.);
        ScrollArea::vertical()
            .id_salt("clone-inline-body")
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if self.steps.is_empty() && self.ssh_view {
                    self.ssh_panel(ui);
                } else if self.steps.is_empty() {
                    event = self.form(ui);
                } else {
                    self.progress_view(ui, height + 200.);
                }
            });
        ui.add_space(8.);
        if self.running() {
            // Bruno hides the footer while Git runs; Cancel stays here so a
            // clone can be stopped (D39).
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Cancel").clicked() {
                    self.cancel_clone();
                    event = Some(CloneEvent::Close);
                }
            });
        } else if let Some(e) = self.page_footer(ui) {
            event = Some(e);
        }
        event
    }

    /// Bruno's GitPageFooter: "← Back" and the selection count on the
    /// left, Cancel and the confirm button on the right.
    fn page_footer(&mut self, ui: &mut Ui) -> Option<CloneEvent> {
        let mut event = None;
        let failed = self.failed();
        let hide_cancel = failed || (self.scan_completed() && self.found.is_empty());
        ui.horizontal(|ui| {
            if (failed || self.ssh_view) && ui.button("← Back").clicked() {
                self.back();
            }
            if self.scan_completed() && !self.found.is_empty() {
                ui.label(
                    RichText::new(format!(
                        "{} of {} selected",
                        self.selected.len(),
                        self.found.len()
                    ))
                    .color(MUTED()),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                event = self.confirm_button(ui);
                if !hide_cancel && ui.button("Cancel").clicked() {
                    event = Some(CloneEvent::Close);
                }
            });
        });
        event
    }

    fn confirm_button(&mut self, ui: &mut Ui) -> Option<CloneEvent> {
        let text = self.confirm_text();
        let button = Button::new(RichText::new(text).color(ON_ACCENT()).strong())
            .fill(ACCENT())
            .min_size(vec2(64., 26.));
        if !ui.add_enabled(!self.confirm_disabled(), button).clicked() {
            return None;
        }
        match text {
            "Clone" if self.ssh_view => self.start_ssh_clone(),
            "Clone" => self.start_clone(),
            "Open" => return Some(CloneEvent::Open(self.selected_in_order())),
            _ => return Some(CloneEvent::Close),
        }
        None
    }

    fn missing_git(&mut self, ui: &mut Ui) -> Option<CloneEvent> {
        ui.label(RichText::new("Git Not Found").size(17.).strong());
        ui.separator();
        ui.label("Git was not found on this computer. Install Git, then restart Bruno.");
        let (platform, suffix) = match std::env::consts::OS {
            "windows" => ("Windows", "win"),
            "macos" => ("macOS", "mac"),
            "linux" => ("Linux", "linux"),
            _ => ("your OS", ""),
        };
        ui.hyperlink_to(
            format!("Download Git for {platform}"),
            format!("https://git-scm.com/download/{suffix}"),
        );
        ui.add_space(8.);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.button("Close").clicked().then_some(CloneEvent::Close)
        })
        .inner
    }

    fn form(&mut self, ui: &mut Ui) -> Option<CloneEvent> {
        let mut event = None;
        ui.strong("Repository URL");
        let before = self.url.clone();
        let response = ui.add(
            TextEdit::singleline(&mut self.url)
                .desired_width(f32::INFINITY)
                .hint_text("https://github.com/org/repo"),
        );
        if ui.memory(|m| m.focused().is_none()) && self.url.is_empty() {
            response.request_focus();
        }
        if self.url != before {
            // Bruno resets the branch whenever the URL changes.
            self.branch.clear();
            self.branch_filter.clear();
            self.edited_at = Some(Instant::now());
        }
        ui.label(
            RichText::new("Any git host: GitHub, GitLab, Bitbucket or self-hosted.")
                .size(11.)
                .color(MUTED()),
        );
        if self.submitted {
            if let Some(error) = self.url_error() {
                ui.colored_label(RED(), error);
            }
        }
        ui.add_space(6.);
        ui.strong("Clone to location");
        let location = ui
            .add(
                TextEdit::singleline(&mut self.location.clone())
                    .desired_width(f32::INFINITY)
                    .interactive(false),
            )
            .interact(egui::Sense::click());
        if location.clicked() {
            event = Some(CloneEvent::Browse);
        }
        if self.submitted {
            if let Some(error) = self.location_error() {
                ui.colored_label(RED(), error);
            }
        }
        if ui
            .add(Label::new(RichText::new("Browse").color(ACCENT())).sense(egui::Sense::click()))
            .clicked()
        {
            event = Some(CloneEvent::Browse);
        }
        ui.add_space(10.);
        ui.strong("Branch");
        self.branch_select(ui);
        if self.listing == Listing::Failed {
            ui.label(
                RichText::new(
                    "Branches could not be listed for this repository. Cloning will use the default branch.",
                )
                .size(11.)
                .color(MUTED()),
            );
        }
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) && response.lost_focus() {
            self.start_clone();
        }
        event
    }

    fn branch_select(&mut self, ui: &mut Ui) {
        let (branches, default) = match &self.listing {
            Listing::Ready(branches, default) => (branches.clone(), default.clone()),
            _ => (Vec::new(), None),
        };
        let shown = if !self.branch.is_empty() {
            self.branch.clone()
        } else if let Some(default) = &default {
            default.clone()
        } else if self.listing == Listing::Loading {
            "Loading branches...".into()
        } else {
            "Repository default".into()
        };
        ui.add_enabled_ui(!branches.is_empty(), |ui| {
            egui::ComboBox::from_id_salt("git-clone-branch")
                .width(ui.available_width())
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.branch_filter)
                            .desired_width(f32::INFINITY)
                            .hint_text("Search"),
                    );
                    let filter = self.branch_filter.to_lowercase();
                    let mut any = false;
                    ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                        for branch in branches
                            .iter()
                            .filter(|b| b.to_lowercase().contains(&filter))
                        {
                            any = true;
                            let current = if self.branch.is_empty() {
                                default.as_deref() == Some(branch.as_str())
                            } else {
                                self.branch == *branch
                            };
                            if ui.selectable_label(current, branch).clicked() {
                                self.branch = branch.clone();
                                ui.close();
                            }
                        }
                    });
                    if !any {
                        ui.label(RichText::new("No branches match your search").color(MUTED()));
                    }
                });
        });
    }

    fn progress_view(&mut self, ui: &mut Ui, height: f32) {
        let progress = self.progress.lock().map(|p| p.clone()).unwrap_or_default();
        for step in self.steps.iter().filter(|s| !s.completed || s.error) {
            ui.horizontal(|ui| {
                if step.error {
                    ui.colored_label(RED(), "⚠");
                } else {
                    ui.add(egui::Spinner::new().size(14.).color(ACCENT()));
                }
                ui.label(step.title);
            });
            let info = if step.error {
                self.error.clone().unwrap_or_default()
            } else if step.kind == StepKind::Clone {
                progress.clone()
            } else {
                String::new()
            };
            if !info.is_empty() {
                let color = if step.error { RED() } else { MUTED() };
                ScrollArea::vertical()
                    .id_salt(("clone-info", step.kind == StepKind::Scan))
                    .max_height(140.)
                    .show(ui, |ui| {
                        ui.add(Label::new(RichText::new(info).monospace().color(color)).wrap());
                    });
            }
        }
        if !self.scan_completed() {
            return;
        }
        if let Some(path) = &self.cloned {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            ui.strong(name.as_ref());
            ui.add(
                Label::new(
                    RichText::new(format!("Cloned to {}", path.display()))
                        .size(11.)
                        .color(MUTED()),
                )
                .truncate(),
            );
        }
        if self.found.is_empty() {
            ui.horizontal(|ui| {
                ui.colored_label(ACCENT(), "⚠");
                ui.label("No Bruno collections were found in this repository.");
            });
        } else {
            ui.strong("Collections");
            let filter = self.search.to_lowercase();
            let shown: Vec<PathBuf> = self
                .found
                .iter()
                .filter(|f| {
                    f.name.to_lowercase().contains(&filter)
                        || f.path.to_string_lossy().to_lowercase().contains(&filter)
                })
                .map(|f| f.path.clone())
                .collect();
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.search)
                        .desired_width(ui.available_width() - 96.)
                        .hint_text("Search Collections"),
                );
                // Bruno's SelectionList: Select all acts on the rows shown.
                let ticked = shown.iter().filter(|p| self.selected.contains(*p)).count();
                let mut all = !shown.is_empty() && ticked == shown.len();
                let some = ticked > 0 && !all;
                if ui
                    .add(Checkbox::new(&mut all, "Select all").indeterminate(some))
                    .changed()
                {
                    for path in &shown {
                        if all {
                            self.selected.insert(path.clone());
                        } else {
                            self.selected.remove(path);
                        }
                    }
                }
            });
            let base = PathBuf::from(self.location.trim());
            ScrollArea::vertical()
                .id_salt("clone-collections")
                .max_height((height * 0.4).max(120.))
                .show(ui, |ui| {
                    for found in self.found.iter().filter(|f| {
                        f.name.to_lowercase().contains(&filter)
                            || f.path.to_string_lossy().to_lowercase().contains(&filter)
                    }) {
                        let mut checked = self.selected.contains(&found.path);
                        let relative = found
                            .path
                            .strip_prefix(&base)
                            .unwrap_or(&found.path)
                            .display()
                            .to_string();
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut checked, "").changed() {
                                if checked {
                                    self.selected.insert(found.path.clone());
                                } else {
                                    self.selected.remove(&found.path);
                                }
                            }
                            ui.vertical(|ui| {
                                ui.strong(&found.name);
                                ui.label(RichText::new(relative).size(11.).color(MUTED()));
                            });
                        });
                    }
                });
        }
        if !self.skipped.is_empty() {
            // Bruno's SkippedPathsWarning.
            ui.horizontal(|ui| {
                ui.colored_label(ACCENT(), "⚠");
                ui.label(skipped_text(self.skipped.len()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if self.skipped_details {
                        "Hide Details"
                    } else {
                        "View Details"
                    };
                    if ui.link(label).clicked() {
                        self.skipped_details = !self.skipped_details;
                    }
                });
            });
            if self.skipped_details {
                for path in &self.skipped {
                    ui.label(
                        RichText::new(path.display().to_string())
                            .size(11.)
                            .color(MUTED()),
                    );
                }
            }
        }
    }

    /// The ticked collections in the list's order.
    fn selected_in_order(&self) -> Vec<PathBuf> {
        self.found
            .iter()
            .filter(|found| self.selected.contains(&found.path))
            .map(|found| found.path.clone())
            .collect()
    }

    /// Bruno's SshFallbackPanel.
    fn ssh_panel(&mut self, ui: &mut Ui) {
        let Some(ssh) = &mut self.ssh else { return };
        ui.horizontal_top(|ui| {
            ui.colored_label(ACCENT(), "ⓘ");
            ui.vertical(|ui| {
                ui.label(RichText::new("Use your SSH credentials instead?").strong());
                ui.add(
                    Label::new(format!(
                        "We ran into a {} error while cloning over HTTPS, Bruno can't read stored credentials for this repo. We found SSH keys on your machine. Want to clone with one of those instead?",
                        ssh.offer.reason
                    ))
                    .wrap(),
                );
                let toggle = if ssh.details { "Hide details" } else { "Show details" };
                if ui
                    .add(Button::new(RichText::new(toggle).color(ACCENT())).frame(false))
                    .clicked()
                {
                    ssh.details = !ssh.details;
                }
                if ssh.details {
                    ScrollArea::vertical()
                        .id_salt("ssh-fallback-details")
                        .max_height(120.)
                        .show(ui, |ui| {
                            ui.add(
                                Label::new(RichText::new(&ssh.offer.raw).monospace().color(MUTED()))
                                    .wrap(),
                            );
                        });
                }
            });
        });
        ui.add_space(10.);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.strong("SSH account");
                egui::ComboBox::from_id_salt("ssh-account")
                    .selected_text(format!("🔑 {}", ssh.key))
                    .width(170.)
                    .show_ui(ui, |ui| {
                        for key in &ssh.offer.keys {
                            ui.selectable_value(&mut ssh.key, key.clone(), key);
                        }
                    });
                let n = ssh.offer.keys.len();
                ui.label(
                    RichText::new(format!(
                        "{n} {} found in ~/.ssh",
                        if n == 1 { "key" } else { "keys" }
                    ))
                    .size(11.)
                    .color(MUTED()),
                );
            });
            ui.vertical(|ui| {
                ui.strong("Repository URL");
                ui.add(
                    TextEdit::singleline(&mut ssh.url)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY),
                );
            });
        });
    }

    fn footer(&mut self, ui: &mut Ui) -> Option<CloneEvent> {
        let mut event = None;
        let failed = self.failed();
        let hide_cancel = failed || (self.scan_completed() && self.found.is_empty());
        ui.horizontal(|ui| {
            if failed || self.ssh_view {
                if ui.button("Back").clicked() {
                    self.back();
                }
            } else if self.scan_completed() && !self.found.is_empty() {
                ui.label(
                    RichText::new(format!(
                        "{} of {} selected",
                        self.selected.len(),
                        self.found.len()
                    ))
                    .color(MUTED()),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                event = self.confirm_button(ui);
                if !hide_cancel && ui.button("Cancel").clicked() {
                    event = Some(CloneEvent::Close);
                }
            });
        });
        event
    }
}

/// A dialog closed by the host mid-clone stops the clone.
impl Drop for CloneDialog {
    fn drop(&mut self) {
        if self.busy() {
            self.cancel_clone();
        }
    }
}

#[cfg(test)]
impl CloneDialog {
    pub(crate) fn test_cancel(&mut self) {
        self.cancel_clone();
    }

    pub(crate) fn test_git_checked(&mut self) -> bool {
        let start = Instant::now();
        while self.git_check.is_some() {
            self.poll();
            assert!(start.elapsed() < crate::tests::scaled(Duration::from_secs(10)));
            thread::sleep(Duration::from_millis(5));
        }
        !self.git_missing
    }

    pub(crate) fn test_set_url(&mut self, url: &str) {
        self.url = url.into();
    }

    pub(crate) fn test_start(&mut self) {
        self.start_clone();
    }

    pub(crate) fn test_wait(&mut self) {
        let start = Instant::now();
        while self.job.is_some() {
            self.poll();
            assert!(start.elapsed() < crate::tests::scaled(Duration::from_secs(30)));
            thread::sleep(Duration::from_millis(5));
        }
    }

    pub(crate) fn test_state(&self) -> (&'static str, Vec<&'static str>, &[Found], Option<&str>) {
        (
            self.confirm_text(),
            self.steps.iter().map(|s| s.title).collect(),
            &self.found,
            self.error.as_deref(),
        )
    }

    pub(crate) fn test_select(&mut self, path: &Path) {
        self.selected.insert(path.to_owned());
    }

    /// What Open would hand over: every ticked collection, in order.
    pub(crate) fn test_selected(&self) -> Vec<PathBuf> {
        self.selected_in_order()
    }

    /// Hand the dialog a failed clone of `url` as the worker would.
    pub(crate) fn test_failed(&mut self, url: &str, error: &str, ssh_dir: Option<&Path>) {
        let (sender, receiver) = mpsc::channel();
        let offer = clone::ssh_offer(url, error, ssh_dir);
        let _ = sender.send(Message::Cloned(Err((error.to_owned(), offer))));
        // As a clone started from the form or the SSH choice.
        self.ssh_view = false;
        self.step(StepKind::Clone, "Cloning repository", false, false);
        self.job = Some(receiver);
        self.poll();
    }

    pub(crate) fn test_ssh(&self) -> Option<(bool, &str, &str)> {
        self.ssh
            .as_ref()
            .map(|ssh| (self.ssh_view, ssh.key.as_str(), ssh.url.as_str()))
    }

    pub(crate) fn test_submitted_errors(&self) -> (Option<&'static str>, Option<&'static str>) {
        (self.url_error(), self.location_error())
    }
}

#[cfg(test)]
mod skipped_tests {
    #[test]
    fn the_skipped_warning_reads_like_bruno_s() {
        assert_eq!(
            super::skipped_text(2),
            "2 collections were skipped because their config could not be read."
        );
    }
}
