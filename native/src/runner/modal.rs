//! Bruno's folder "Collection Runner" dialog: run the folder's own requests
//! or all of them with its subfolders, with a delay and the run's tags.

use super::{plan, tagpicker, Plan, Runner};
use crate::{engine::Engine, theme::*, workspace::Selection};
use eframe::egui::*;
use std::path::{Path, PathBuf};
use tokio::runtime::Runtime;

pub struct FolderRun {
    folder: PathBuf,
    /// Bruno starts the dialog's delay empty; it is not the Runner tab's.
    delay: String,
    pickers: [tagpicker::Picker; 2],
}

/// What the app does after the dialog.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Still open.
    Open,
    Closed,
    /// Show the Runner tab: a run started, or "View Run".
    ShowRunner,
}

impl FolderRun {
    pub fn new(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
            delay: String::new(),
            pickers: Default::default(),
        }
    }
}

/// The delay input of both runner forms: Bruno's number box.
pub(super) fn delay_input(ui: &mut Ui, delay: &mut String, width: f32) {
    let response = ui.add(
        TextEdit::singleline(delay)
            .hint_text("e.g. 5")
            .desired_width(width),
    );
    response.widget_info(|| {
        WidgetInfo::labeled(WidgetType::TextEdit, true, "Delay between requests (ms)")
    });
    if response.changed() {
        delay.retain(|c| c.is_ascii_digit() || c == '.');
    }
}

impl Runner {
    /// Show the folder dialog when it is open.
    pub fn show_dialog(
        &mut self,
        ctx: &Context,
        runtime: &Runtime,
        session: &Engine,
        selection: &Selection,
        loading: bool,
    ) -> Outcome {
        let Some(mut dialog) = self.modal.take() else {
            return Outcome::Closed;
        };
        // The Runner tab may be closed; read the run's progress here too.
        self.poll();
        let scope = |recursive| plan::Scope {
            folder: Some(dialog.folder.clone()),
            recursive,
        };
        let folder_count = plan::runnable_count(&self.items, &scope(false), &self.tags);
        let recursive_count = plan::runnable_count(&self.items, &scope(true), &self.tags);
        let in_progress = self.running();
        let mut outcome = Outcome::Open;
        let mut start = None;
        let shown = Modal::new(Id::new("folder-runner")).show(ctx, |ui| {
            ui.set_width(520.);
            ui.spacing_mut().item_spacing.y = 4.;
            ui.label(RichText::new("Collection Runner").font(bold(15.)));
            ui.add_space(10.);
            for (title, count, text) in [
                (
                    "Run",
                    folder_count,
                    "This will only run the requests in this folder.",
                ),
                (
                    "Recursive Run",
                    recursive_count,
                    "This will run all the requests in this folder and all its subfolders.",
                ),
            ] {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    ui.label(RichText::new(title).font(bold(13.)));
                    ui.label(
                        RichText::new(format!("({count} requests)"))
                            .size(11.)
                            .color(muted()),
                    );
                });
                ui.label(RichText::new(text).size(12.).color(muted()));
                ui.add_space(8.);
            }
            if loading {
                ui.label(
                    RichText::new("Requests in this folder are still loading.")
                        .size(12.)
                        .color(accent()),
                );
            }
            if in_progress {
                ui.label(
                    RichText::new("A Collection Run is already in progress.")
                        .size(12.)
                        .color(accent()),
                );
            }
            ui.add_space(4.);
            ui.separator();
            ui.add_space(8.);
            ui.label(RichText::new("Delay between requests (ms)").size(12.));
            delay_input(ui, &mut dialog.delay, 250.);
            ui.add_space(14.);
            if tagpicker::include_exclude(ui, &mut self.tags, &self.available, &mut dialog.pickers)
            {
                self.config.tags_changed(&self.items, &self.tags);
            }
            ui.add_space(18.);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 10.;
                let button = |label: &str| {
                    Button::new(RichText::new(label).color(on_accent()))
                        .fill(accent())
                        .stroke(Stroke::NONE)
                        .corner_radius(6)
                        .min_size(vec2(0., 30.))
                };
                if in_progress {
                    if ui.add(button("View Run")).clicked() {
                        outcome = Outcome::ShowRunner;
                    }
                } else {
                    if ui.add_enabled(folder_count > 0, button("Run")).clicked() {
                        start = Some(false);
                    }
                    if ui
                        .add_enabled(recursive_count > 0, button("Recursive Run"))
                        .clicked()
                    {
                        start = Some(true);
                    }
                }
                if ui
                    .add(Button::new("Cancel").frame(false).min_size(vec2(0., 30.)))
                    .clicked()
                {
                    outcome = Outcome::Closed;
                }
            });
        });
        if let Some(recursive) = start {
            let plan = Plan {
                scope: scope(recursive),
                delay: plan::delay_ms(&dialog.delay),
                configured: false,
            };
            self.start(ctx, runtime, session, selection, plan);
            outcome = Outcome::ShowRunner;
        }
        if outcome == Outcome::Open && shown.should_close() {
            outcome = Outcome::Closed;
        }
        if outcome == Outcome::Open {
            self.modal = Some(dialog);
        }
        outcome
    }
}
