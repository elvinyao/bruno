//! B23: what Bruno puts in its application menu and around the window,
//! without native menus: the Menu button's View and Help entries (Full
//! Screen, Developer Tools, zoom, About Bruno, Documentation), Quit and
//! Force Quit, the status bar's GitHub Repository button, the Rosetta
//! warning banner and the "Oops! Something went wrong" page shown when a
//! frame panics.
use super::*;
use crate::theme::{paint_glyph, Glyph};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

use crate::links::Link;

pub(super) const ROSETTA_TEXT: &str = "It looks like Bruno was launched as the Intel (x64) build under Rosetta on your Apple Silicon Mac. This can cause reduced performance and unexpected behavior.";

/// The B23 windows over the app and its edges, and one-shot requests
/// for them.
pub(super) struct Overlays {
    /// Help › About Bruno, while open.
    pub(super) about: bool,
    /// Set when this is the Intel build under Rosetta.
    pub(super) rosetta: Arc<AtomicBool>,
    pub(super) rosetta_dismissed: bool,
    /// The frame that panicked, while the error page shows.
    pub(super) crash: Option<Crash>,
    /// Tests: the next frame panics.
    #[cfg(test)]
    pub(super) panic_next_frame: bool,
    /// Tests: the next frame panics inside a parked collection's swap.
    #[cfg(test)]
    pub(super) panic_in_parked: bool,
    /// Bruno's GlobalSearchModal, while open.
    pub(super) global_search: Option<super::global_search::GlobalSearch>,
    /// Bruno's "Unsaved Transient Requests" list.
    pub(super) transient_summary: Option<super::untitled_save::Summary>,
    /// The Overview scrolls "Following requests were not loaded" to the
    /// top (an InvalidFilesBadge's "See here"), once; not kept with the
    /// collection.
    pub(super) scroll_to_not_loaded: bool,
    /// Where that scroll goes, found in the frame before.
    pub(super) not_loaded_offset: Option<f32>,
}

impl Overlays {
    pub(super) fn new() -> Self {
        Self {
            about: false,
            rosetta: check_rosetta(),
            rosetta_dismissed: false,
            crash: None,
            #[cfg(test)]
            panic_next_frame: false,
            #[cfg(test)]
            panic_in_parked: false,
            global_search: None,
            transient_summary: None,
            scroll_to_not_loaded: false,
            not_loaded_offset: None,
        }
    }
}

/// A frame that panicked: the error page shows it until "Return to App".
pub(super) struct Crash {
    pub(super) message: String,
    pub(super) trace: String,
}

/// The last panic's location and backtrace, kept by the hook [`install_panic_hook`]
/// sets in the real app.
static LAST_PANIC: Mutex<Option<String>> = Mutex::new(None);

/// Keep each panic's location and backtrace for the error page, then
/// report it as the default hook does.
pub fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let trace = format!("{info}\n\n{}", std::backtrace::Backtrace::force_capture());
        *LAST_PANIC.lock().unwrap_or_else(|e| e.into_inner()) = Some(trace);
        default(info);
    }));
}

impl Crash {
    pub(super) fn new(payload: &(dyn std::any::Any + Send)) -> Self {
        let message = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "Unknown error".into());
        let trace = LAST_PANIC
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .unwrap_or_else(|| "No stack trace available".into());
        Self { message, trace }
    }
}

/// Whether this process is the Intel build running under Rosetta on an
/// Apple Silicon Mac (`sysctl.proc_translated` is 1); always false
/// elsewhere. Run off the UI thread: it starts `sysctl`.
pub(super) fn running_in_rosetta() -> bool {
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        std::process::Command::new("/usr/sbin/sysctl")
            .args(["-n", "sysctl.proc_translated"])
            .output()
            .ok()
            .filter(|out| out.status.success())
            .is_some_and(|out| String::from_utf8_lossy(&out.stdout).trim() == "1")
    }
    #[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
    {
        false
    }
}

/// Start the Rosetta check; the flag turns true when it is.
pub(super) fn check_rosetta() -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        let set = flag.clone();
        std::thread::spawn(move || set.store(running_in_rosetta(), Ordering::Relaxed));
    }
    flag
}

/// The calendar year of the system clock in local time, for About's
/// copyright (Bruno's `new Date().getFullYear()`).
pub(super) fn current_year() -> i64 {
    let now = std::time::SystemTime::now();
    let secs = now
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let local = secs + bruno_http::clock::local_offset(now);
    year_of_day(local.div_euclid(86_400))
}

/// The year of day `days` since 1970-01-01 (Howard Hinnant's
/// civil_from_days).
pub(super) fn year_of_day(days: i64) -> i64 {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    yoe + era * 400 + i64::from(month <= 2)
}

/// Take a press of `key` with exactly `modifiers` held (an accelerator:
/// Shift+F11 is not F11).
fn consume_exact(i: &mut egui::InputState, modifiers: Modifiers, key: Key) -> bool {
    let at = i.events.iter().position(|e| {
        matches!(e, egui::Event::Key { key: k, pressed: true, modifiers: m, .. }
            if *k == key && m.matches_exact(modifiers))
    });
    if let Some(at) = at {
        i.events.remove(at);
    }
    at.is_some()
}

/// The key that toggles Full Screen: F11, as Bruno's menu shows it, and
/// Ctrl+Cmd+F on macOS (Electron's togglefullscreen role there).
fn fullscreen_pressed(i: &mut egui::InputState) -> bool {
    consume_exact(i, Modifiers::NONE, Key::F11)
        || (cfg!(target_os = "macos")
            && consume_exact(i, Modifiers::CTRL | Modifiers::MAC_CMD, Key::F))
}

/// Developer Tools: Ctrl+Shift+I, or Alt+Cmd+I on macOS.
fn devtools_pressed(i: &mut egui::InputState) -> bool {
    if cfg!(target_os = "macos") {
        consume_exact(i, Modifiers::ALT | Modifiers::MAC_CMD, Key::I)
    } else {
        consume_exact(i, Modifiers::CTRL | Modifiers::SHIFT, Key::I)
    }
}

/// Window › Close Window: Cmd+Shift+Q on macOS (Bruno's accelerator,
/// CommandOrControl+Shift+Q). Elsewhere Ctrl+Shift+Q is already Close
/// Bruno in Preferences › Keybindings.
fn close_window_pressed(i: &mut egui::InputState) -> bool {
    cfg!(target_os = "macos") && consume_exact(i, Modifiers::MAC_CMD | Modifiers::SHIFT, Key::Q)
}

fn shortcut_label(windows: &'static str, mac: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        mac
    } else {
        windows
    }
}

impl App {
    pub(super) fn toggle_fullscreen(&self, ctx: &egui::Context) {
        let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
    }

    /// Bruno's Force Quit: leave without asking about unsaved changes.
    /// Writes already on their way still finish first.
    pub(super) fn force_quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        self.confirm = None;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Tell links that failed to open.
    fn link_failures(&mut self) {
        for message in crate::links::take_failures() {
            self.toasts.push(crate::toast::Kind::Error, message);
        }
    }

    /// Full Screen and Developer Tools keys, unless a dialog holds the
    /// shortcuts (they type nothing, so a focused field does not).
    pub(super) fn window_shortcuts(&mut self, ctx: &egui::Context) {
        self.link_failures();
        if self.shortcuts_held() {
            return;
        }
        if ctx.input_mut(fullscreen_pressed) {
            self.toggle_fullscreen(ctx);
        }
        if ctx.input_mut(devtools_pressed) {
            self.devtools.toggle();
        }
        if ctx.input_mut(close_window_pressed) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    /// The Menu button's entries after the app's own: Bruno's View, Window
    /// and Help menus (Electron's role labels), Quit and Force Quit.
    pub(super) fn app_menu(&mut self, ui: &mut Ui) {
        ui.separator();
        ui.menu_button("View", |ui| {
            let devtools = shortcut_label("Ctrl+Shift+I", "Alt+Cmd+I");
            if ui
                .add(Button::new("Toggle Developer Tools").shortcut_text(devtools))
                .clicked()
            {
                self.devtools.toggle();
                ui.close();
            }
            ui.separator();
            let zoom = [
                ("Actual Size", "resetZoom", None),
                ("Zoom In", "zoomIn", Some(10)),
                ("Zoom Out", "zoomOut", Some(-10)),
            ];
            for (label, action, step) in zoom {
                let keys = crate::prefs::keymap::shortcut_text(action);
                if ui.add(Button::new(label).shortcut_text(keys)).clicked() {
                    self.zoom(step);
                    ui.close();
                }
            }
            ui.separator();
            let full = shortcut_label("F11", "Ctrl+Cmd+F");
            if ui
                .add(Button::new("Toggle Full Screen").shortcut_text(full))
                .clicked()
            {
                self.toggle_fullscreen(ui.ctx());
                ui.close();
            }
        });
        ui.menu_button("Window", |ui| {
            if ui.button("Minimize").clicked() {
                ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
                ui.close();
            }
            let close = shortcut_label("Ctrl+Shift+Q", "Cmd+Shift+Q");
            if ui
                .add(Button::new("Close Window").shortcut_text(close))
                .clicked()
            {
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                ui.close();
            }
        });
        ui.menu_button("Help", |ui| {
            if ui.button("About Bruno").clicked() {
                self.overlay.about = true;
                ui.close();
            }
            if ui.button("Documentation").clicked() {
                crate::links::open(Link::Docs);
                ui.close();
            }
        });
        ui.separator();
        let quit = crate::prefs::keymap::shortcut_text("closeBruno");
        if ui.add(Button::new("Quit").shortcut_text(quit)).clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            ui.close();
        }
        if ui.button("Force Quit").clicked() {
            self.force_quit(ui.ctx());
            ui.close();
        }
    }

    /// The status bar's "GitHub Repository" button.
    pub(super) fn github_button(&mut self, ui: &mut Ui) {
        let rect = ui.allocate_space(vec2(22., 22.)).1;
        let response = ui.interact(rect, Id::new("github-repository"), Sense::click());
        if response.hovered() {
            ui.painter().rect_filled(rect, 4, edge());
        }
        let color = if response.hovered() { ink() } else { muted() };
        paint_glyph(ui, Glyph::Github, rect.center(), 16., color);
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, true, "Open GitHub Repository")
        });
        if response.on_hover_text("GitHub Repository").clicked() {
            crate::links::open(Link::Github);
        }
    }

    /// Help › About Bruno: the logo, the version and the copyright line.
    pub(super) fn about_dialog(&mut self, ctx: &egui::Context) {
        if !self.overlay.about {
            return;
        }
        let modal = Modal::new(Id::new("about-bruno")).show(ctx, |ui| {
            ui.set_width(320.);
            ui.vertical_centered(|ui| {
                ui.add_space(6.);
                ui.add(egui::Image::new(&self.logo).fit_to_exact_size(vec2(80., 80.)));
                ui.add_space(4.);
                ui.label(
                    RichText::new(concat!("Bruno ", env!("CARGO_PKG_VERSION"))).font(bold(22.)),
                );
                ui.add_space(4.);
                ui.label(
                    RichText::new(format!("©{} Bruno Software Inc", current_year()))
                        .size(13.)
                        .color(muted()),
                );
                ui.add_space(10.);
                if ui.button("Close").clicked() {
                    self.overlay.about = false;
                }
            });
        });
        if modal.should_close() {
            self.overlay.about = false;
        }
    }

    /// Bruno's Rosetta warning along the bottom of the window, until its
    /// × is pressed.
    pub(super) fn rosetta_banner(&mut self, ctx: &egui::Context) {
        if self.overlay.rosetta_dismissed || !self.overlay.rosetta.load(Ordering::Relaxed) {
            return;
        }
        let amber = Color32::from_rgb(180, 83, 9);
        TopBottomPanel::bottom("rosetta")
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(254, 243, 199))
                    .stroke(Stroke::new(1_f32, Color32::from_rgb(251, 191, 36)))
                    .inner_margin(Margin::symmetric(16, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 30.);
                        ui.label(RichText::new("WARNING:").strong().color(amber));
                        ui.label(RichText::new(ROSETTA_TEXT).color(amber));
                    });
                    let close =
                        ui.add(Button::new(RichText::new("×").size(18.).color(amber)).frame(false));
                    if close.clicked() {
                        self.overlay.rosetta_dismissed = true;
                    }
                });
            });
    }

    /// Bruno's ErrorBoundary page, in place of the app after a frame
    /// panicked.
    pub(super) fn error_page(&mut self, ctx: &egui::Context) {
        let Some(crash) = &self.overlay.crash else {
            return;
        };
        let (message, trace) = (crash.message.clone(), crash.trace.clone());
        let mut back = false;
        let mut quit = false;
        let mut report = false;
        CentralPanel::default()
            .frame(Frame::new().fill(bg()).inner_margin(Margin::same(40)))
            .show(ctx, |ui| {
                ui.columns(2, |cols| {
                    cols[0].vertical_centered(|ui| {
                        ui.add(egui::Image::new(&self.logo).fit_to_exact_size(vec2(120., 120.)));
                        ui.add_space(8.);
                        ui.label(
                            RichText::new("Oops! Something went wrong")
                                .font(bold(22.))
                                .color(red()),
                        );
                        ui.add_space(6.);
                        ui.label(
                            "If you are using an official production build: the above error is most likely a bug!",
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Please report this under:");
                            report = ui.link(Link::Issues.url()).clicked();
                        });
                        ui.add_space(14.);
                        back = ui
                            .add(primary_fill("Return to App").fill(red()))
                            .clicked();
                        ui.add_space(8.);
                        ui.label(RichText::new("or").size(12.).color(muted()));
                        ui.add_space(8.);
                        quit = ui
                            .add(Button::new(RichText::new("Force Quit").color(red())))
                            .clicked();
                    });
                    let ui = &mut cols[1];
                    ui.label(RichText::new("Stack Trace").font(bold(17.)).color(red()));
                    ui.add_space(6.);
                    if !message.is_empty() {
                        ui.label(RichText::new(&message).strong().color(red()));
                    }
                    ScrollArea::vertical()
                        .id_salt("crash-trace")
                        .show(ui, |ui| {
                            Frame::new()
                                .fill(lift())
                                .inner_margin(Margin::same(12))
                                .corner_radius(4)
                                .show(ui, |ui| {
                                    ui.label(RichText::new(&trace).monospace().size(12.));
                                });
                        });
                });
            });
        if report {
            crate::links::open(Link::Issues);
        }
        if back {
            self.overlay.crash = None;
        }
        if quit {
            self.force_quit(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn years_follow_the_calendar() {
        assert_eq!(year_of_day(0), 1970);
        assert_eq!(year_of_day(364), 1970);
        assert_eq!(year_of_day(365), 1971);
        // 2026-12-31 and 2027-01-01.
        assert_eq!(year_of_day(20_818), 2026);
        assert_eq!(year_of_day(20_819), 2027);
        // 2024-02-29.
        assert_eq!(year_of_day(19_782), 2024);
        assert!(current_year() >= 2026);
    }

    #[test]
    fn crash_messages_come_from_the_panic() {
        let payload: Box<dyn std::any::Any + Send> = Box::new("boom");
        assert_eq!(Crash::new(payload.as_ref()).message, "boom");
        let payload: Box<dyn std::any::Any + Send> = Box::new(String::from("owned"));
        assert_eq!(Crash::new(payload.as_ref()).message, "owned");
        let payload: Box<dyn std::any::Any + Send> = Box::new(3_u8);
        assert_eq!(Crash::new(payload.as_ref()).message, "Unknown error");
    }

    #[test]
    fn rosetta_is_only_checked_on_intel_macs() {
        if !cfg!(all(target_os = "macos", target_arch = "x86_64")) {
            assert!(!running_in_rosetta());
            assert!(!check_rosetta().load(Ordering::Relaxed));
        }
    }
}
