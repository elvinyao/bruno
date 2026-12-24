//! Bruno's CodeEditor `StatusBar` and long-line mode: text with a line
//! longer than [`LONG_LINE_LIMIT`] turns the editor's language features
//! off (plain text) until "enable full editor" turns them back on.
use super::layout::Mode;
use crate::theme::{accent, muted};
use eframe::egui::{Button, Id, RichText, Ui};

/// `LONG_LINE_LIMIT`, in UTF-16 code units as JavaScript counts them.
pub const LONG_LINE_LIMIT: usize = 20_000;

/// `hasLongLine`: some line (split at `\n` or `\r`) is longer than the limit.
pub fn has_long_line(text: &str) -> bool {
    let mut length = 0;
    for c in text.chars() {
        if c == '\n' || c == '\r' {
            length = 0;
        } else {
            length += c.len_utf16();
            if length > LONG_LINE_LIMIT {
                return true;
            }
        }
    }
    false
}

/// [`has_long_line`], remembered per editor for the text's length and
/// hash, so an unchanged text is not scanned again each frame.
fn cached_long_line(ui: &Ui, id: Id, text: &str) -> bool {
    let key = (text.len(), eframe::egui::util::hash(text));
    let cache = id.with("long-line-cache");
    if let Some((k, long)) = ui.data(|d| d.get_temp::<((usize, u64), bool)>(cache)) {
        if k == key {
            return long;
        }
    }
    let long = has_long_line(text);
    ui.data_mut(|d| d.insert_temp(cache, (key, long)));
    long
}

/// `getModeLabel` for the editor's CodeMirror mode.
pub fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Plain | Mode::Url => "plain text",
        Mode::Json => "json",
        Mode::Xml => "xml",
        Mode::JavaScript => "javascript",
        Mode::GraphQl => "graphql",
    }
}

/// The status bar's left text: `{size} · {mode} mode`, and the note when
/// long-line mode is on.
pub fn status_text(text: &str, mode: Mode, long_line_mode: bool) -> String {
    let size = crate::response::format_size(text.len() as u64, 1);
    if long_line_mode {
        format!("{size} · plain text mode · editor features turned off for performance")
    } else {
        format!("{size} · {} mode", mode_label(mode))
    }
}

/// The toggle's label.
pub fn toggle_label(long_line_mode: bool) -> &'static str {
    if long_line_mode {
        "enable full editor"
    } else {
        "disable full editor"
    }
}

/// Whether this editor runs in long-line mode now: a long line is there
/// and "enable full editor" was not pressed for it.
pub fn long_line_mode(ui: &Ui, id: Id, text: &str) -> (bool, bool) {
    let long = cached_long_line(ui, id, text);
    let full_id = id.with("full-editor");
    if !long {
        // A new long line turns the features off again (`longLineOverride`).
        ui.data_mut(|d| d.remove::<bool>(full_id));
        return (false, false);
    }
    let full = ui.data(|d| d.get_temp::<bool>(full_id)).unwrap_or(false);
    (true, !full)
}

/// The status bar under an editor with a long line.
pub fn show(ui: &mut Ui, id: Id, text: &str, mode: Mode, long_line_mode: bool) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(status_text(text, mode, long_line_mode))
                .size(11.)
                .color(muted()),
        );
        if ui
            .add(
                Button::new(
                    RichText::new(toggle_label(long_line_mode))
                        .size(11.)
                        .color(accent()),
                )
                .frame(false),
            )
            .clicked()
        {
            ui.data_mut(|d| d.insert_temp(id.with("full-editor"), long_line_mode));
        }
    });
}
