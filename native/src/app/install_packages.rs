//! B15c: Bruno's Install packages dialog (PostmanPackageReport), shown
//! after a Postman import whose scripts use npm packages. The install
//! runs only when the user presses Install.
use super::*;
use crate::npminstall::{self as npm, Outcome, Report};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::JoinHandle,
};

pub(super) struct PackageDialog {
    pub(super) report: Report,
    pub(super) root: PathBuf,
    pub(super) installing: Option<JoinHandle<Outcome>>,
    pub(super) result: Option<Outcome>,
    pub(super) copied: Option<std::time::Instant>,
    /// Set by Cancel, or when the dialog goes away (Skip, the app
    /// closing): the running install and everything it started end.
    pub(super) cancel: Arc<AtomicBool>,
}

impl Drop for PackageDialog {
    /// Closing the dialog, or the app, never leaves npm running: it is
    /// stopped and waited for (briefly).
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(handle) = self.installing.take() {
            let start = std::time::Instant::now();
            while !handle.is_finished() && start.elapsed() < std::time::Duration::from_secs(3) {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
}

impl PackageDialog {
    /// The dialog for an import's package report, when it has anything
    /// to show.
    pub(super) fn for_import(report: &serde_json::Value, root: &Path) -> Option<Self> {
        let report = Report::from_value(report);
        report.actionable().then(|| Self {
            report,
            root: root.to_owned(),
            installing: None,
            result: None,
            copied: None,
            cancel: Arc::default(),
        })
    }

    fn done(&self) -> bool {
        self.result.as_ref().is_some_and(|r| r.success)
    }

    fn failed(&self) -> bool {
        self.result.as_ref().is_some_and(|r| !r.success)
    }

    /// The confirm button's label.
    pub(super) fn confirm_label(&self) -> String {
        if self.done() {
            "Done".into()
        } else if self.installing.is_some() {
            "Installing…".into()
        } else if !self.report.needs_install.is_empty() {
            format!("Install {}", npm::packages(self.report.needs_install.len()))
        } else {
            "Done".into()
        }
    }

    /// Whether the confirm button only closes the dialog.
    pub(super) fn dismisses(&self) -> bool {
        self.done() || self.report.needs_install.is_empty()
    }

    /// Whether "Skip" shows.
    pub(super) fn shows_skip(&self) -> bool {
        !(self.done() || (self.report.needs_install.is_empty() && !self.failed()))
    }

    /// Start `npm install` off the UI thread.
    pub(super) fn start_install(&mut self, ctx: &egui::Context) {
        if self.installing.is_some() || self.report.needs_install.is_empty() {
            return;
        }
        self.result = None;
        let (root, names) = (self.root.clone(), self.report.needs_install.clone());
        let ctx = ctx.clone();
        self.cancel = Arc::default();
        let cancel = self.cancel.clone();
        self.installing = Some(std::thread::spawn(move || {
            let outcome = npm::run_with(
                npm::resolve().as_ref(),
                &root,
                &names,
                npm::TIMEOUT,
                npm::MAX_OUTPUT,
                &cancel,
            );
            ctx.request_repaint();
            outcome
        }));
    }

    /// Stop a running install (the Cancel button).
    pub(super) fn cancel_install(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// A finished install, with its toast.
    pub(super) fn poll(&mut self, toasts: &mut crate::toast::Toasts) {
        if !self.installing.as_ref().is_some_and(|h| h.is_finished()) {
            return;
        }
        let outcome = self
            .installing
            .take()
            .unwrap()
            .join()
            .unwrap_or_else(|_| Outcome {
                stderr: "npm install stopped".into(),
                exit_code: -1,
                error_code: Some("SPAWN_ERROR"),
                ..Default::default()
            });
        if outcome.success {
            toasts.success(format!(
                "Installed {}",
                npm::packages(self.report.needs_install.len())
            ));
        } else if outcome.error_code == Some("CANCELLED") {
            toasts.info("npm install cancelled");
        } else {
            toasts.error("npm install failed. See details below.");
        }
        self.result = Some(outcome);
    }
}

fn package_list(ui: &mut Ui, names: &[String]) {
    for name in names {
        ui.label(RichText::new(format!("▪ {name}")).monospace().size(12.));
    }
}

fn section_head(ui: &mut Ui, title: &str, count: usize) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(bold(12.)));
        ui.label(RichText::new(count.to_string()).size(11.).color(muted()));
    });
}

impl App {
    /// Whether the collection at `root` may load collection modules
    /// (the port's sandbox switch, standing in for Developer Mode).
    fn modules_on(&self, root: &Path) -> bool {
        if self.c.root.as_deref() == Some(root) {
            self.c.selection.modules
        } else {
            self.prefs.selections.get(root).is_some_and(|s| s.modules)
        }
    }

    pub(super) fn package_dialog(&mut self, ctx: &egui::Context) {
        let modules = match &self.package_report {
            Some(dialog) => self.modules_on(&dialog.root.clone()),
            None => return,
        };
        let Some(dialog) = self.package_report.as_mut() else {
            return;
        };
        dialog.poll(&mut self.toasts);
        if dialog.installing.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        let mut close = false;
        let mut confirm = false;
        let mut copy = None;
        let mut cancel = false;
        let mut switch = false;
        let installing = dialog.installing.is_some();
        let done = dialog.done();
        let modal = Modal::new(Id::new("postman-package-report")).show(ctx, |ui| {
            ui.set_width(480.);
            ui.label(RichText::new("Install packages").size(15.).strong());
            ui.add_space(10.);
            let report = &dialog.report;
            if !report.needs_install.is_empty() {
                section_head(ui, "Packages used in scripts", report.needs_install.len());
                if !installing && !done {
                    ui.label(
                        RichText::new(
                            "These npm packages are referenced by scripts in your imported collection but aren't installed in this collection's folder.",
                        )
                        .size(12.)
                        .color(muted()),
                    );
                }
                package_list(ui, &report.needs_install);
                if !installing && !done {
                    ui.add_space(6.);
                    ui.label(RichText::new("Or install manually").size(11.).color(muted()));
                    ui.horizontal(|ui| {
                        let command = report.command();
                        ui.add(Label::new(RichText::new(&command).monospace().size(12.)).wrap());
                        let copied = dialog
                            .copied
                            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(1500));
                        let label = if copied { "✓" } else { "⧉" };
                        if ui.button(label).on_hover_text("Copy command").clicked() {
                            copy = Some(command);
                        }
                    });
                }
                if installing {
                    ui.horizontal(|ui| {
                        ui.add(Spinner::new());
                        ui.label(format!(
                            "Installing {}…",
                            npm::packages(report.needs_install.len())
                        ));
                    });
                }
                if done {
                    let count = dialog
                        .result
                        .as_ref()
                        .map(|r| r.installed.len())
                        .unwrap_or(report.needs_install.len());
                    ui.colored_label(
                        accent(),
                        format!("Installed {} into this collection.", npm::packages(count)),
                    );
                    // B24: installed packages load through the collection's
                    // modules switch (Bruno's Developer Mode).
                    let installed_ok = dialog.result.as_ref().is_none_or(|r| r.success);
                    if installed_ok && modules {
                        ui.label(
                            RichText::new("This collection runs in Developer Mode - your scripts can use these packages right away.")
                                .size(12.)
                                .color(accent()),
                        );
                    } else if installed_ok {
                        ui.add_space(6.);
                        ui.label(
                            RichText::new("External modules require Developer Mode").font(bold(12.)),
                        );
                        // `installResult.installed || needsInstall`: an
                        // empty list is still the list.
                        let names = dialog
                            .result
                            .as_ref()
                            .map(|r| r.installed.clone())
                            .unwrap_or_else(|| report.needs_install.clone());
                        ui.label(
                            RichText::new(format!(
                                "Custom npm packages (such as {}) are installed, but this collection is currently running in Safe Mode.",
                                npm::examples(&names)
                            ))
                            .size(12.),
                        );
                        ui.label(
                            RichText::new("Only enable Developer Mode for collections you trust.")
                                .size(11.)
                                .color(muted()),
                        );
                        if ui
                            .add(primary_fill("Switch to Developer Mode"))
                            .clicked()
                        {
                            switch = true;
                        }
                    }
                }
                ui.add_space(8.);
            }
            if report.needs_dev_mode_only() && !done && !installing {
                ui.label(
                    RichText::new("Scripts use libraries that need Developer Mode").font(bold(12.)),
                );
                ui.label(
                    RichText::new(format!(
                        "Your imported scripts call {}, which need Developer Mode to run.",
                        npm::examples(&report.dev_mode)
                    ))
                    .size(12.),
                );
                package_list(ui, &report.dev_mode);
                ui.label(
                    RichText::new("Only enable Developer Mode for collections you trust.")
                        .size(11.)
                        .color(muted()),
                );
                ui.add_space(8.);
            }
            if !report.unsupported.is_empty() && !done && !installing {
                section_head(ui, "Not supported in Bruno", report.unsupported.len());
                ui.label(
                    RichText::new(
                        "Postman-specific packages without a Bruno equivalent. Scripts that call these will fail at runtime.",
                    )
                    .size(12.)
                    .color(muted()),
                );
                package_list(ui, &report.unsupported);
                ui.add_space(8.);
            }
            if let Some(result) = dialog.result.as_ref().filter(|r| !r.success) {
                ui.colored_label(red(), result.failure_message());
                let tail = result.log_tail();
                if !tail.is_empty() {
                    ScrollArea::vertical().max_height(120.).show(ui, |ui| {
                        ui.add(Label::new(RichText::new(tail).monospace().size(11.)).wrap());
                    });
                }
            }
            ui.add_space(8.);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = dialog.confirm_label();
                    let button = if dialog.dismisses() {
                        Button::new(label)
                    } else {
                        Button::new(RichText::new(label).color(on_accent()).strong())
                            .fill(accent())
                            .stroke(Stroke::NONE)
                            .corner_radius(4)
                    };
                    if ui.add_enabled(!installing, button).clicked() {
                        confirm = true;
                    }
                    if installing {
                        let stopping = dialog.cancel.load(Ordering::Relaxed);
                        if ui.add_enabled(!stopping, Button::new("Cancel")).clicked() {
                            cancel = true;
                        }
                    } else if dialog.shows_skip() && ui.button("Skip").clicked() {
                        close = true;
                    }
                });
            });
        });
        if modal.should_close() && !installing {
            close = true;
        }
        if cancel {
            dialog.cancel_install();
        }
        if switch {
            let root = dialog.root.clone();
            self.switch_to_developer_mode(&root);
        }
        let Some(dialog) = self.package_report.as_mut() else {
            return;
        };
        if let Some(command) = copy {
            ctx.copy_text(command);
            dialog.copied = Some(std::time::Instant::now());
        }
        if confirm {
            if dialog.dismisses() {
                close = true;
            } else {
                dialog.start_install(ctx);
            }
        }
        if close {
            self.package_report = None;
        }
    }

    /// PostmanPackageReport's handleSwitchToDeveloperMode: the collection's
    /// modules switch turned on.
    fn switch_to_developer_mode(&mut self, root: &Path) {
        let switched = self.in_collection(root, |app| app.save_sandbox_mode(true));
        match switched {
            Some(true) => self.toasts.success("Developer Mode enabled"),
            Some(false) => self.toasts.error("Failed to switch sandbox mode"),
            None => self
                .toasts
                .error("Could not locate the imported collection to switch modes."),
        }
    }
}
