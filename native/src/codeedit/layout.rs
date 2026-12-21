//! Coloured layout of editor text: the language's tokens, `{{variables}}`
//! green or red by whether they resolve, URL path parameters and search
//! matches. A galley is cached per editor and laid out again only when the
//! text, the known names, the marks or the width change.
use super::known::Known;
use super::marks::{fingerprint, overlay_placeholders, path_params, Placeholder};
use crate::response::highlight::{spans, Lang, Tok};
use crate::theme::*;
use eframe::egui::text::{LayoutJob, LayoutSection, TextFormat};
use eframe::egui::*;
use std::ops::Range;
use std::sync::Arc;

/// The language an editor colours.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Mode {
    #[default]
    Plain,
    Json,
    Xml,
    JavaScript,
    /// A request URL: `:pathParams` are marked too.
    Url,
    /// A GraphQL query: coloured, folded and commented with `#`.
    GraphQl,
}

/// Above this many bytes only variables and search matches are coloured,
/// as Bruno turns its language modes off for very large text.
pub const SYNTAX_LIMIT: usize = 512 * 1024;

/// The theme's `codemirror.variable.valid` colour.
pub fn valid() -> Color32 {
    palette().valid
}

/// The theme's `codemirror.variable.invalid` colour.
pub fn invalid() -> Color32 {
    palette().invalid
}

/// The theme's `codemirror.tokens` colours.
fn token_color(tok: Tok) -> Color32 {
    let p = palette();
    match tok {
        Tok::Key => p.property,
        Tok::Tag => p.tag,
        Tok::Str => p.string,
        Tok::Number => p.number,
        Tok::Atom => p.atom,
        Tok::Attr => p.purple,
        Tok::Plain => p.ink,
        Tok::Punct => p.operator,
        Tok::Comment => p.comment,
    }
}

/// What besides the text decides its colours.
pub struct Marks<'a> {
    pub known: Option<&'a Known>,
    pub search: &'a [Range<usize>],
    pub current: Option<usize>,
    /// Folded text: laid out without height or colour. Ranges that do
    /// not fit the text laid out are left out.
    pub hidden: &'a [Range<usize>],
}

fn push(job: &mut LayoutJob, range: Range<usize>, format: TextFormat) {
    if range.is_empty() {
        return;
    }
    if let Some(last) = job.sections.last_mut() {
        if last.byte_range.end == range.start && last.format == format {
            last.byte_range.end = range.end;
            return;
        }
    }
    job.sections.push(LayoutSection {
        leading_space: 0.,
        byte_range: range,
        format,
    });
}

fn lang(mode: Mode) -> Option<Lang> {
    match mode {
        Mode::Json => Some(Lang::Json),
        Mode::Xml => Some(Lang::Xml),
        Mode::JavaScript => Some(Lang::JavaScript),
        Mode::GraphQl => Some(Lang::GraphQl),
        Mode::Plain | Mode::Url => None,
    }
}

/// The layout job for `text`.
pub fn job(text: &str, mode: Mode, marks: &Marks<'_>, font: FontId, wrap: f32) -> LayoutJob {
    let mut job = LayoutJob {
        text: text.to_owned(),
        wrap: text::TextWrapping {
            max_width: wrap,
            ..Default::default()
        },
        ..Default::default()
    };
    let syntax = lang(mode).filter(|_| text.len() <= SYNTAX_LIMIT);
    let params = if mode == Mode::Url {
        path_params(text)
    } else {
        Vec::new()
    };
    let format = |color: Color32, background: Color32| TextFormat {
        font_id: font.clone(),
        color,
        background,
        ..Default::default()
    };
    // Matches found for the text before this frame's keystroke may no
    // longer fit it; those are left out until the bar finds them again.
    let mut search = marks
        .search
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            r.start <= r.end
                && r.end <= text.len()
                && text.is_char_boundary(r.start)
                && text.is_char_boundary(r.end)
        })
        .peekable();
    let mut base = 0;
    let mut vars: Vec<(Placeholder, bool)> = Vec::new();
    let mut found: Vec<Placeholder> = Vec::new();
    let mut cuts: Vec<usize> = Vec::new();
    let mut params_from = 0;
    for raw in text.split_inclusive('\n') {
        let line = raw.trim_end_matches('\n');
        let end = base + line.len();
        let tokens = match syntax {
            Some(lang) => spans(line, lang),
            None => vec![(0..line.len(), Tok::Plain)],
        };
        vars.clear();
        if let Some(known) = marks.known.filter(|_| line.contains("{{")) {
            found.clear();
            overlay_placeholders(line, base, &mut found);
            vars.extend(found.drain(..).map(|p| {
                let valid = known.find(&text[p.inner.clone()]).valid();
                (p, valid)
            }));
        }
        while search.peek().is_some_and(|(_, r)| r.end <= base) {
            search.next();
        }
        let hits: Vec<(usize, &Range<usize>)> = search
            .clone()
            .take_while(|(_, r)| r.start < end.max(base + 1))
            .collect();
        while params.get(params_from).is_some_and(|r| r.end <= base) {
            params_from += 1;
        }
        let line_params: &[Range<usize>] = {
            let count = params[params_from..]
                .iter()
                .take_while(|r| r.start < end)
                .count();
            &params[params_from..params_from + count]
        };
        if vars.is_empty() && hits.is_empty() && line_params.is_empty() {
            for (range, tok) in tokens {
                let color = token_color(tok);
                push(
                    &mut job,
                    base + range.start..base + range.end,
                    format(color, Color32::TRANSPARENT),
                );
            }
        } else {
            cuts.clear();
            cuts.extend([base, end]);
            cuts.extend(
                tokens
                    .iter()
                    .flat_map(|(r, _)| [base + r.start, base + r.end]),
            );
            cuts.extend(vars.iter().flat_map(|(p, _)| [p.whole.start, p.whole.end]));
            cuts.extend(line_params.iter().flat_map(|r| [r.start, r.end]));
            cuts.extend(hits.iter().flat_map(|(_, r)| [r.start, r.end]));
            cuts.retain(|c| (base..=end).contains(c));
            cuts.sort_unstable();
            cuts.dedup();
            // Each list is sorted and without overlaps: walk them along
            // the cuts instead of searching them again for every cut.
            let (mut token, mut var, mut param, mut hit) = (0, 0, 0, 0);
            for pair in cuts.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                while token + 1 < tokens.len() && base + tokens[token].0.end <= a {
                    token += 1;
                }
                while vars.get(var).is_some_and(|(p, _)| p.whole.end <= a) {
                    var += 1;
                }
                while line_params.get(param).is_some_and(|r| r.end <= a) {
                    param += 1;
                }
                while hits.get(hit).is_some_and(|(_, r)| r.end <= a) {
                    hit += 1;
                }
                let mut color = tokens
                    .get(token)
                    .map_or(ink(), |(_, tok)| token_color(*tok));
                if let Some((_, defined)) = vars.get(var).filter(|(p, _)| p.whole.contains(&a)) {
                    color = if *defined { valid() } else { invalid() };
                } else if line_params.get(param).is_some_and(|r| r.contains(&a)) {
                    color = valid();
                }
                let background = hits.get(hit).filter(|(_, r)| r.contains(&a)).map_or(
                    Color32::TRANSPARENT,
                    |(i, _)| {
                        if Some(*i) == marks.current {
                            tint(palette().search_current, 0.45)
                        } else {
                            tint(palette().search_match, 0.22)
                        }
                    },
                );
                push(&mut job, a..b, format(color, background));
            }
        }
        if raw.len() > line.len() {
            push(&mut job, end..end + 1, format(ink(), Color32::TRANSPARENT));
        }
        base += raw.len();
    }
    if job.sections.is_empty() {
        job.sections.push(LayoutSection {
            leading_space: 0.,
            byte_range: 0..0,
            format: format(ink(), Color32::TRANSPARENT),
        });
    }
    if !marks.hidden.is_empty() {
        // Ranges found for other text (the text before this frame's
        // keystroke) may cut a character in two or run past the end:
        // only sorted ranges that fit this text are hidden.
        let mut fit: Vec<Range<usize>> = Vec::with_capacity(marks.hidden.len());
        for r in marks.hidden {
            if r.start < r.end
                && r.end <= text.len()
                && text.is_char_boundary(r.start)
                && text.is_char_boundary(r.end)
                && fit.last().is_none_or(|last| last.end <= r.start)
            {
                fit.push(r.clone());
            }
        }
        if !fit.is_empty() {
            hide(&mut job, &fit, &font);
        }
    }
    job
}

/// Lay the hidden ranges out with no height, width to speak of or colour,
/// so a folded block's lines take no room.
fn hide(job: &mut LayoutJob, hidden: &[Range<usize>], font: &FontId) {
    let format = TextFormat {
        font_id: FontId::new(1., font.family.clone()),
        line_height: Some(0.),
        color: Color32::TRANSPARENT,
        ..Default::default()
    };
    let mut sections = Vec::with_capacity(job.sections.len() + hidden.len() * 2);
    let mut h = 0;
    for section in std::mem::take(&mut job.sections) {
        let mut at = section.byte_range.start;
        let end = section.byte_range.end;
        while at < end {
            while hidden.get(h).is_some_and(|r| r.end <= at) {
                h += 1;
            }
            match hidden.get(h) {
                Some(r) if r.start <= at => {
                    let to = r.end.min(end);
                    sections.push(LayoutSection {
                        leading_space: 0.,
                        byte_range: at..to,
                        format: format.clone(),
                    });
                    at = to;
                }
                next => {
                    let to = next.map_or(end, |r| r.start.min(end));
                    sections.push(LayoutSection {
                        leading_space: section.leading_space,
                        byte_range: at..to,
                        format: section.format.clone(),
                    });
                    at = to;
                }
            }
        }
        if section.byte_range.is_empty() {
            sections.push(section);
        }
    }
    job.sections = sections;
}

#[derive(Clone)]
pub(super) struct Cached(pub(super) u64, pub(super) Arc<Galley>);

/// The galley for `text`, laid out again only when something it shows
/// changed. A fingerprint of the text is the only per-frame cost.
pub fn galley(
    ui: &Ui,
    id: Id,
    text: &str,
    mode: Mode,
    marks: &Marks<'_>,
    font: FontId,
    wrap: f32,
) -> Arc<Galley> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    fingerprint(text.as_bytes()).hash(&mut hasher);
    text.len().hash(&mut hasher);
    mode.hash(&mut hasher);
    marks.known.map(Known::stamp).hash(&mut hasher);
    marks.search.hash(&mut hasher);
    marks.current.hash(&mut hasher);
    marks.hidden.hash(&mut hasher);
    wrap.to_bits().hash(&mut hasher);
    font.size.to_bits().hash(&mut hasher);
    // The theme's colours and the code font are part of the layout.
    palette_generation().hash(&mut hasher);
    fonts_generation().hash(&mut hasher);
    let key = hasher.finish();
    let cache = id.with("galley");
    if let Some(Cached(at, galley)) = ui.data(|d| d.get_temp::<Cached>(cache)) {
        if at == key {
            return galley;
        }
    }
    let galley = ui.fonts(|f| f.layout_job(job(text, mode, marks, font, wrap)));
    ui.data_mut(|d| d.insert_temp(cache, Cached(key, galley.clone())));
    galley
}
