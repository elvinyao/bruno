//! App-wide toast notifications, like react-hot-toast in Bruno: a short
//! stack at the top centre of the window, newest first, that dismisses
//! itself after two seconds (Bruno's `ToastProvider` duration).
use crate::theme::*;
use eframe::egui::*;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Success,
    Error,
    Info,
    /// react-hot-toast's warning look (B20: a secret written to a file Git
    /// would track).
    Warning,
}

struct Toast {
    kind: Kind,
    text: String,
    until: Instant,
}

const OUTBOX: &str = "toast-outbox";

#[derive(Clone, Default)]
struct Outbox(Vec<(Kind, String)>);

/// Queue a toast from a panel that has no handle on the app's toasts;
/// the app shows it on its next pass.
pub fn post(ctx: &Context, kind: Kind, text: impl Into<String>) {
    let text = text.into();
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Outbox>(Id::new(OUTBOX))
            .0
            .push((kind, text))
    });
    ctx.request_repaint();
}

/// The toasts queued with [`post`] and not yet shown (tests).
#[cfg(test)]
pub fn posted(ctx: &Context) -> Vec<(Kind, String)> {
    ctx.data(|d| d.get_temp::<Outbox>(Id::new(OUTBOX)).unwrap_or_default().0)
}

#[derive(Default)]
pub struct Toasts {
    items: Vec<Toast>,
}

const LIMIT: usize = 4;
/// Bruno sets one duration for every kind of toast.
const LIFETIME: Duration = Duration::from_secs(2);

impl Toasts {
    pub fn push(&mut self, kind: Kind, text: impl Into<String>) {
        let text = text.into();
        // Repeating an action refreshes its toast instead of stacking copies.
        self.items.retain(|t| !(t.kind == kind && t.text == text));
        self.items.push(Toast {
            kind,
            text,
            until: Instant::now() + LIFETIME,
        });
        if self.items.len() > LIMIT {
            self.items.remove(0);
        }
    }
    pub fn success(&mut self, text: impl Into<String>) {
        self.push(Kind::Success, text)
    }
    pub fn error(&mut self, text: impl Into<String>) {
        self.push(Kind::Error, text)
    }
    pub fn info(&mut self, text: impl Into<String>) {
        self.push(Kind::Info, text)
    }
    pub fn warning(&mut self, text: impl Into<String>) {
        self.push(Kind::Warning, text)
    }
    #[cfg(test)]
    pub fn texts(&self) -> Vec<&str> {
        self.items.iter().map(|t| t.text.as_str()).collect()
    }
    /// Whether a toast with this text is up, for tests elsewhere.
    #[cfg(test)]
    pub fn contains(&self, text: &str) -> bool {
        self.texts().contains(&text)
    }

    pub fn show(&mut self, ctx: &Context) {
        for (kind, text) in ctx
            .data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Outbox>(Id::new(OUTBOX))))
            .0
        {
            self.push(kind, text);
        }
        let now = Instant::now();
        self.items.retain(|t| t.until > now);
        let Some(next) = self.items.iter().map(|t| t.until).min() else {
            return;
        };
        ctx.request_repaint_after(next - now);
        let mut dismissed = None;
        Area::new(Id::new("toasts"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_TOP, vec2(0., 16.))
            .interactable(true)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 8.;
                // Newest on top, as react-hot-toast stacks a top position.
                for (i, toast) in self.items.iter().enumerate().rev() {
                    let (icon, color) = match toast.kind {
                        Kind::Success => (Icon::Check, green()),
                        Kind::Error => (Icon::AlertTriangle, red()),
                        Kind::Info => (Icon::AlertTriangle, blue()),
                        Kind::Warning => (Icon::AlertTriangle, palette().yellow),
                    };
                    let frame = Frame::new()
                        .fill(bg())
                        .stroke(Stroke::new(1_f32, edge()))
                        .corner_radius(8)
                        .shadow(Shadow {
                            offset: [0, 3],
                            blur: 12,
                            spread: 0,
                            color: Color32::from_black_alpha(28),
                        })
                        .inner_margin(Margin::symmetric(12, 8));
                    let response = frame
                        .show(ui, |ui| {
                            ui.set_max_width(420.);
                            ui.horizontal(|ui| {
                                let pos = ui.allocate_space(vec2(16., 16.)).1.center();
                                icon.paint(ui, pos, 16., color);
                                ui.add(Label::new(RichText::new(&toast.text).size(13.)).wrap());
                            });
                        })
                        .response
                        .interact(Sense::click())
                        .on_hover_text("Dismiss");
                    if response.clicked() {
                        dismissed = Some(i);
                    }
                }
            });
        if let Some(i) = dismissed {
            self.items.remove(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_toasts_replace_and_stack_is_bounded() {
        let mut toasts = Toasts::default();
        toasts.success("Request copied");
        toasts.success("Request copied");
        assert_eq!(toasts.texts(), ["Request copied"]);
        for i in 0..6 {
            toasts.error(format!("e{i}"));
        }
        assert_eq!(toasts.texts(), ["e2", "e3", "e4", "e5"]);
    }
}

#[cfg(test)]
mod qa_tests {
    use super::*;

    fn context() -> Context {
        let ctx = Context::default();
        crate::theme::install(&ctx);
        ctx
    }

    fn frame(toasts: &mut Toasts, ctx: &Context) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| toasts.show(ctx));
    }

    #[test]
    fn every_kind_lasts_two_seconds_like_bruno() {
        let mut toasts = Toasts::default();
        let start = Instant::now();
        toasts.success("ok");
        toasts.info("note");
        toasts.error("bad");
        let left: Vec<_> = toasts.items.iter().map(|t| t.until - start).collect();
        let near = |d: Duration, secs: u64| {
            d >= Duration::from_secs(secs)
                && d < Duration::from_secs(secs)
                    + crate::test_time::scaled(Duration::from_millis(500))
        };
        assert!(left.iter().all(|d| near(*d, 2)), "{left:?}");
    }

    #[test]
    fn expired_toasts_are_dropped_on_the_next_frame() {
        let ctx = context();
        let mut toasts = Toasts::default();
        toasts.success("old");
        toasts.error("fresh");
        frame(&mut toasts, &ctx);
        assert_eq!(toasts.texts(), ["old", "fresh"]);
        toasts.items[0].until = Instant::now() - Duration::from_millis(1);
        frame(&mut toasts, &ctx);
        assert_eq!(toasts.texts(), ["fresh"]);
        toasts.items[0].until = Instant::now() - Duration::from_millis(1);
        frame(&mut toasts, &ctx);
        assert!(toasts.texts().is_empty());
        // An empty queue draws nothing and does not panic.
        frame(&mut toasts, &ctx);
    }

    #[test]
    fn same_text_with_another_kind_is_a_separate_toast() {
        let mut toasts = Toasts::default();
        toasts.success("Saved");
        toasts.error("Saved");
        assert_eq!(toasts.texts(), ["Saved", "Saved"]);
        // Repeating moves the toast to the end with a fresh lifetime.
        toasts.success("a");
        let first = toasts.items.iter().find(|t| t.text == "a").unwrap().until;
        std::thread::sleep(Duration::from_millis(5));
        toasts.success("Saved");
        assert_eq!(toasts.texts(), ["Saved", "a", "Saved"]);
        assert_eq!(toasts.items[2].kind, Kind::Success);
        assert!(toasts.items[2].until > first);
    }

    #[test]
    fn stack_keeps_the_newest_four_in_order() {
        let mut toasts = Toasts::default();
        for i in 0..10 {
            toasts.info(format!("t{i}"));
        }
        assert_eq!(toasts.texts(), ["t6", "t7", "t8", "t9"]);
        toasts.info("t7");
        assert_eq!(toasts.texts(), ["t6", "t8", "t9", "t7"]);
    }

    #[test]
    fn unicode_and_long_text_render_without_panic() {
        let ctx = context();
        let mut toasts = Toasts::default();
        toasts.success("リクエストをコピーしました");
        toasts.error("x".repeat(5000));
        frame(&mut toasts, &ctx);
        frame(&mut toasts, &ctx);
        assert_eq!(toasts.texts().len(), 2);
    }
}
