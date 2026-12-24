//! Bruno's Generate Code modal (`GenerateCodeItem`): the language
//! dropdown, a button per library, "Interpolate Variables", the snippet and
//! its copy button.

use super::{Prefs, Problem, Source};
use crate::response::highlight::{self, Lang};
use crate::theme::*;
use eframe::egui::*;
use std::collections::BTreeMap;

/// What the modal asks of the app this frame.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Open,
    Closed,
    /// The snippet went to the clipboard.
    Copied,
}

/// A snippet for `(language name, interpolate)`, and its coloured text as
/// last laid out, for the `(pixels per point, dark mode)` it was laid out in.
struct Cached {
    key: (&'static str, bool),
    result: Result<String, Problem>,
    lang: Lang,
    galley: Option<((u32, bool), std::sync::Arc<Galley>)>,
}

pub struct Dialog {
    title: String,
    source: Source,
    vars: BTreeMap<String, String>,
    /// The snippet for `(language name, interpolate)`, made once per choice.
    cache: Option<Cached>,
}

impl Dialog {
    /// `title` is "Generate Code", or Bruno's example title.
    /// The modal's title.
    #[cfg(test)]
    pub fn title(&self) -> &str {
        &self.title
    }
    /// What the code is generated from.
    #[cfg(test)]
    pub fn source(&self) -> &Source {
        &self.source
    }

    pub fn new(title: impl Into<String>, source: Source, vars: BTreeMap<String, String>) -> Self {
        Self {
            title: title.into(),
            source,
            vars,
            cache: None,
        }
    }

    /// The snippet for the current choice.
    pub fn snippet(&mut self, prefs: &Prefs) -> &Result<String, Problem> {
        let language = super::find(&prefs.main, &prefs.library);
        let key = (language.name, prefs.interpolate);
        if self.cache.as_ref().map(|c| c.key) != Some(key) {
            let result = super::generate(&self.source, &self.vars, prefs.interpolate, language)
                .or_else(|problem| match problem {
                    Problem::Failed => Ok("Error generating code snippet".to_owned()),
                    other => Err(other),
                });
            self.cache = Some(Cached {
                key,
                result,
                lang: lang_for(language.target),
                galley: None,
            });
        }
        &self.cache.as_ref().unwrap().result
    }

    /// The snippet laid out, made again only when the choice, the scale or
    /// the theme changes rather than every frame.
    fn galley(&mut self, ui: &Ui) -> Option<std::sync::Arc<Galley>> {
        let cache = self.cache.as_mut()?;
        let Ok(text) = &cache.result else {
            return None;
        };
        let look = (
            ui.ctx().pixels_per_point().to_bits(),
            ui.visuals().dark_mode,
        );
        match &cache.galley {
            Some((made_for, galley)) if *made_for == look => Some(galley.clone()),
            _ => {
                let galley = ui.fonts(|f| f.layout_job(layout(text, cache.lang)));
                cache.galley = Some((look, galley.clone()));
                Some(galley)
            }
        }
    }

    pub fn show(&mut self, ctx: &Context, prefs: &mut Prefs) -> Outcome {
        let mut outcome = Outcome::Open;
        let modal = Modal::new(Id::new("generate-code")).show(ctx, |ui| {
            ui.set_width(760.);
            ui.horizontal(|ui| {
                ui.label(RichText::new(&self.title).size(16.).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if Icon::X.button(ui, "Close").clicked() {
                        outcome = Outcome::Closed;
                    }
                });
            });
            ui.add_space(8.);
            toolbar(ui, prefs);
            ui.add_space(8.);
            self.snippet(prefs);
            let galley = self.galley(ui);
            match &self.cache.as_ref().unwrap().result {
                Ok(text) => {
                    Frame::new()
                        .fill(rail())
                        .stroke(Stroke::new(1_f32, edge()))
                        .corner_radius(6)
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let copy = ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                glyph_button(ui, Glyph::Copy, "Copy to clipboard")
                            });
                            if copy.inner.clicked() {
                                ui.ctx().copy_text(text.clone());
                                outcome = Outcome::Copied;
                            }
                            ScrollArea::both()
                                .max_height(420.)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    if let Some(galley) = galley {
                                        ui.add(Label::new(galley).selectable(true));
                                    }
                                });
                        });
                }
                Err(Problem::InvalidUrl(url)) => {
                    ui.vertical_centered(|ui| {
                        ui.add_space(24.);
                        ui.label(
                            RichText::new(format!("Invalid URL: {url}"))
                                .size(16.)
                                .strong()
                                .color(red()),
                        );
                        ui.label(
                            RichText::new("Please check the URL and try again").color(muted()),
                        );
                        ui.add_space(24.);
                    });
                }
                Err(Problem::Failed) => {}
            }
        });
        if modal.should_close() && outcome == Outcome::Open {
            outcome = Outcome::Closed;
        }
        outcome
    }
}

/// The language dropdown, the library buttons and the interpolation toggle.
fn toolbar(ui: &mut Ui, prefs: &mut Prefs) {
    ui.horizontal(|ui| {
        ComboBox::from_id_salt("generate-code-language")
            .selected_text(prefs.main.as_str())
            .width(160.)
            .height(360.)
            .show_ui(ui, |ui| {
                for main in super::main_languages() {
                    if ui.selectable_label(prefs.main == main, main).clicked() && prefs.main != main
                    {
                        prefs.main = main.to_owned();
                        prefs.library = super::libraries(main)
                            .first()
                            .map_or("default", |l| l.library())
                            .to_owned();
                    }
                }
            });
        let libraries = super::libraries(&prefs.main);
        if libraries.len() > 1 {
            ui.add_space(6.);
            for library in libraries {
                let active = prefs.library == library.library();
                let text = RichText::new(library.library()).color(if active {
                    on_accent()
                } else {
                    ink()
                });
                let mut button = Button::new(text).corner_radius(4);
                if active {
                    button = button.fill(accent()).stroke(Stroke::NONE);
                }
                if ui.add(button).clicked() {
                    prefs.library = library.library().to_owned();
                }
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.checkbox(&mut prefs.interpolate, "Interpolate Variables");
        });
    });
}

fn lang_for(target: &str) -> Lang {
    match target {
        "shell" | "http" | "r" | "clojure" | "ocaml" => Lang::Plain,
        _ => Lang::JavaScript,
    }
}

/// The snippet coloured line by line. CRLF line ends show as one break.
fn layout(text: &str, lang: Lang) -> text::LayoutJob {
    let mut job = text::LayoutJob::default();
    let font = FontId::monospace(13.);
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            job.append("\n", 0., TextFormat::simple(font.clone(), ink()));
        }
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.len() > 4096 {
            job.append(line, 0., TextFormat::simple(font.clone(), ink()));
            continue;
        }
        for (range, tok) in highlight::spans(line, lang) {
            job.append(
                &line[range],
                0.,
                TextFormat::simple(font.clone(), token(tok)),
            );
        }
    }
    job
}

fn token(tok: highlight::Tok) -> Color32 {
    use highlight::Tok;
    let p = palette();
    match tok {
        Tok::Plain => ink(),
        Tok::Key => p.property,
        Tok::Str => p.string,
        Tok::Number => p.number,
        Tok::Atom => p.atom,
        Tok::Tag => p.tag,
        Tok::Attr => p.definition,
        Tok::Punct => p.operator,
        Tok::Comment => p.comment,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_snippet_is_laid_out_once_not_every_frame() {
        let source = Source {
            method: "GET".into(),
            url: "https://a.test/x".into(),
            body_type: "none".into(),
            auth_type: "none".into(),
            ..Default::default()
        };
        let mut dialog = Dialog::new("Generate Code", source, BTreeMap::new());
        let mut prefs = Prefs::default();
        let ctx = Context::default();
        crate::theme::install(&ctx);
        let frame = |dialog: &mut Dialog, prefs: &mut Prefs| {
            let _ = ctx.run(RawInput::default(), |ctx| {
                dialog.show(ctx, prefs);
            });
            dialog.cache.as_ref().unwrap().galley.clone().unwrap().1
        };
        let first = frame(&mut dialog, &mut prefs);
        let second = frame(&mut dialog, &mut prefs);
        assert!(std::sync::Arc::ptr_eq(&first, &second));
        assert!(first.text().starts_with("curl"));
        prefs.interpolate = false;
        let third = frame(&mut dialog, &mut prefs);
        assert!(!std::sync::Arc::ptr_eq(&first, &third));
    }
}
