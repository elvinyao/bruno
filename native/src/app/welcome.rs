//! B15b: Bruno's WelcomeModal, the first start's four steps (welcome,
//! appearance, storage, get started), shown while the preferences say
//! `onboarding.hasSeenWelcomeModal: false`.
use super::workspace_ui::OpenPage;
use super::*;

pub(super) const TOTAL_STEPS: usize = 4;

/// The four highlights of the first step.
pub(super) const HIGHLIGHTS: [(&str, &str); 4] = [
    (
        "Filesystem only",
        "Collections are plain files on your disk. No cloud sync, no proprietary lock-in.",
    ),
    (
        "Git-friendly",
        "Every request is a readable file. Commit, branch, review, and collaborate using the tools you already know.",
    ),
    (
        "Privacy-focused",
        "No account, no login. Bruno works entirely offline, your API keys never leave your machine.",
    ),
    (
        "Fast and lightweight",
        "Built to be snappy. No bloated runtimes, just a fast, focused tool for exploring and testing APIs.",
    ),
];

/// The modal's state: the step (1 to 4) and the storage folder chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Welcome {
    pub(super) step: usize,
    pub(super) location: String,
}

/// What a step's buttons ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WelcomeAction {
    /// Skip, or "I'll explore on my own": save and close.
    Dismiss,
    Create,
    Import,
    Open,
    Request,
}

impl Welcome {
    pub(super) fn new(location: &str) -> Self {
        Self {
            step: 1,
            location: location.to_owned(),
        }
    }

    pub(super) fn heading(&self) -> &'static str {
        match self.step {
            1 => "Welcome to Bruno",
            TOTAL_STEPS => "Ready to go!",
            _ => "Set up Bruno",
        }
    }

    /// The forward button's label; none on the last step.
    pub(super) fn next_label(&self) -> Option<&'static str> {
        match self.step {
            1 => Some("Get Started"),
            TOTAL_STEPS => None,
            _ => Some("Next"),
        }
    }

    pub(super) fn go(&mut self, step: usize) {
        self.step = step.clamp(1, TOTAL_STEPS);
    }
}

impl App {
    /// Bruno's onboardUser on the first start (see
    /// [`crate::prefs::Onboarding::first_start`]); the modal comes up for
    /// a new user.
    ///
    /// A new user also gets Bruno's sample collection (B15c), written into
    /// the default location (`~/Documents/bruno`) unless
    /// `DISABLE_SAMPLE_COLLECTION_IMPORT=true`; its folder is returned to
    /// open in the default workspace.
    pub(super) fn onboard(&mut self) -> Option<PathBuf> {
        let existing = self.prefs.last.is_some()
            || !self.prefs.open.is_empty()
            || !self.prefs.workspaces.last_opened_workspaces.is_empty()
            || !self.prefs.recent_collections.is_empty();
        let new_user = !self.prefs.app.onboarding.has_launched_before && !existing;
        let sample = (new_user
            && !crate::collnew::sample_disabled(
                std::env::var("DISABLE_SAMPLE_COLLECTION_IMPORT")
                    .ok()
                    .as_deref(),
            ))
        .then(|| {
            // A test never makes the default location or writes the sample
            // outside a temp folder (the child tests that check it give
            // HOME one, under /tmp on Unix; macOS's own temp folder is
            // elsewhere, under /var, a link to /private/var).
            let home_in_temp = || {
                let real = |p: PathBuf| p.canonicalize().unwrap_or(p);
                let Some(home) = directories::BaseDirs::new() else {
                    return false;
                };
                let home = real(home.home_dir().to_owned());
                let mut temps = vec![std::env::temp_dir()];
                if cfg!(unix) {
                    temps.push(PathBuf::from("/tmp"));
                }
                temps.into_iter().any(|t| home.starts_with(real(t)))
            };
            if cfg!(test) && !home_in_temp() {
                return None;
            }
            crate::collnew::resolve_default_location()
                .and_then(|location| crate::collnew::import_sample(&location))
                .ok()
        })
        .flatten();
        if self.prefs.app.onboarding.first_start(existing) {
            self.save_preferences();
        }
        if self.prefs.app.onboarding.show_welcome() {
            self.workspace_ui.welcome =
                Some(Welcome::new(&self.prefs.app.general.default_location));
        }
        sample
    }

    /// Close the modal: the storage folder becomes the default location
    /// when it changed, and the modal does not come back.
    pub(super) fn dismiss_welcome(&mut self, then: WelcomeAction) {
        let Some(welcome) = self.workspace_ui.welcome.take() else {
            return;
        };
        if !welcome.location.is_empty()
            && welcome.location != self.prefs.app.general.default_location
        {
            self.prefs.app.general.default_location = welcome.location;
        }
        self.prefs.app.onboarding.has_seen_welcome_modal = Some(true);
        self.save_preferences();
        match then {
            WelcomeAction::Dismiss => {}
            WelcomeAction::Create => self.open_create_collection(""),
            WelcomeAction::Import => self.open_collection_modal(Some(OpenPage::Import)),
            WelcomeAction::Open => self.open_collection_modal(Some(OpenPage::ChooseFolder)),
            WelcomeAction::Request => self.new_tab(),
        }
    }

    /// The modal.
    pub(super) fn welcome_modal(&mut self, ctx: &egui::Context) {
        let Some(mut welcome) = self.workspace_ui.welcome.clone() else {
            return;
        };
        let theme_before = self.prefs.app.theme.clone();
        let mut action = None;
        let mut browse = false;
        Modal::new(Id::new("welcome-modal")).show(ctx, |ui| {
            ui.set_width(560.);
            ui.vertical_centered(|ui| {
                ui.add(Image::new(egui::load::SizedTexture::new(
                    self.logo.id(),
                    vec2(48., 48.),
                )));
                ui.label(RichText::new(welcome.heading()).font(bold(20.)));
                if welcome.step == 1 {
                    ui.label(
                        RichText::new("A fast, Git-friendly, and open-source API client.")
                            .color(muted()),
                    );
                }
            });
            ui.add_space(14.);
            match welcome.step {
                1 => {
                    for (title, text) in HIGHLIGHTS {
                        ui.label(RichText::new(title).font(bold(13.)));
                        ui.label(RichText::new(text).size(12.).color(muted()));
                        ui.add_space(6.);
                    }
                }
                2 => {
                    step_heading(
                        ui,
                        "Appearance",
                        "Choose your theme",
                        "Pick a look that feels right. You can always change this later in Preferences.",
                    );
                    ScrollArea::vertical()
                        .max_height(330.)
                        .show(ui, |ui| crate::prefs::theme_picker(ui, &mut self.prefs.app));
                }
                3 => {
                    step_heading(
                        ui,
                        "Storage",
                        "Where should we store your collections?",
                        "Bruno saves collections as plain files on your filesystem, perfect for version control with Git.",
                    );
                    let response = Frame::new()
                        .fill(lift())
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(12, 9))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                if welcome.location.is_empty() {
                                    ui.label(
                                        RichText::new("Click to choose a folder...").color(muted()),
                                    );
                                } else {
                                    ui.label(&welcome.location);
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    browse |= ui.link("Browse").clicked();
                                });
                            });
                        })
                        .response;
                    browse |= response.interact(Sense::click()).clicked();
                    ui.label(
                        RichText::new(
                            "Each collection and workspace gets its own folder inside this directory. You can change this later.",
                        )
                        .size(11.)
                        .color(muted()),
                    );
                }
                _ => {
                    step_heading(
                        ui,
                        "Your first collection",
                        "You're all set! What's next?",
                        "Create a new collection to start building requests, or import one you already have.",
                    );
                    ui.columns(2, |columns| {
                        if action_card(
                            &mut columns[0],
                            "Create Collection",
                            "Start fresh with a new API collection",
                        )
                        .clicked()
                        {
                            action = Some(WelcomeAction::Create);
                        }
                        if action_card(
                            &mut columns[1],
                            "Import Collection",
                            "Bring in Postman, OpenAPI/Swagger, or Insomnia",
                        )
                        .clicked()
                        {
                            action = Some(WelcomeAction::Import);
                        }
                    });
                    ui.add_space(6.);
                    if action_card(
                        ui,
                        "Open existing collection",
                        "Open a Bruno collection from your filesystem",
                        )
                    .clicked()
                    {
                        action = Some(WelcomeAction::Open);
                    }
                    if action_card(
                        ui,
                        "Get started with a request",
                        "Jump right in with a new HTTP request",
                        )
                    .clicked()
                    {
                        action = Some(WelcomeAction::Request);
                    }
                }
            }
            ui.add_space(14.);
            ui.horizontal(|ui| {
                for i in 1..=TOTAL_STEPS {
                    let (rect, dot) = ui.allocate_exact_size(vec2(14., 14.), Sense::click());
                    let color = if i == welcome.step {
                        accent()
                    } else if i < welcome.step {
                        accent().gamma_multiply(0.5)
                    } else {
                        edge()
                    };
                    ui.painter().circle_filled(rect.center(), 4., color);
                    if dot.on_hover_text(format!("Go to step {i}")).clicked() {
                        welcome.go(i);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    match welcome.next_label() {
                        Some(label) => {
                            if super::workspace_ui::primary(ui, label).clicked() {
                                welcome.go(welcome.step + 1);
                            }
                        }
                        None => {
                            if ui.button("I'll explore on my own").clicked() {
                                action = Some(WelcomeAction::Dismiss);
                            }
                        }
                    }
                    if welcome.step > 1 && ui.button("Back").clicked() {
                        welcome.go(welcome.step - 1);
                    }
                    if ui.button("Skip").clicked() {
                        action = Some(WelcomeAction::Dismiss);
                    }
                });
            });
        });
        let browse_id = Id::new("welcome-location");
        if browse {
            let dialog = rfd::FileDialog::new();
            crate::picker::open(ctx, browse_id, move || dialog.pick_folder());
        }
        if let Some(dir) = crate::picker::answer::<PathBuf>(ctx, browse_id) {
            welcome.location = dir.to_string_lossy().into_owned();
        }
        if self.prefs.app.theme != theme_before {
            self.save_preferences();
        }
        self.workspace_ui.welcome = Some(welcome);
        if let Some(action) = action {
            self.dismiss_welcome(action);
        }
    }
}

fn step_heading(ui: &mut Ui, label: &str, title: &str, description: &str) {
    ui.label(RichText::new(label).size(11.).color(accent()));
    ui.label(RichText::new(title).font(bold(15.)));
    ui.label(RichText::new(description).size(12.).color(muted()));
    ui.add_space(10.);
}

/// One of the get-started step's cards.
fn action_card(ui: &mut Ui, title: &str, text: &str) -> Response {
    let inner = Frame::new()
        .fill(lift())
        .corner_radius(6)
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).font(bold(13.)));
            ui.label(RichText::new(text).size(11.).color(muted()));
        });
    let response = inner.response.interact(Sense::click());
    if response.hovered() {
        ui.painter().rect_stroke(
            response.rect,
            6,
            Stroke::new(1_f32, accent()),
            StrokeKind::Inside,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
