//! B21 part 2 (RQ-042): Bruno's File Mode. Request tabs show their file as
//! plain text; Save writes the text as typed, once it reads as a request.
use super::*;

impl App {
    /// Bruno's `toggleCollectionFileMode`. Leaving File Mode with text that
    /// does not read as a request keeps File Mode, so nothing typed is lost.
    pub(super) fn toggle_file_mode(&mut self) {
        if self.c.file_mode {
            for tab in &mut self.c.tabs {
                let (Some(raw), Some((path, _))) = (&tab.raw, &tab.file) else {
                    continue;
                };
                if bruno_files::parse_request(path, raw).is_err() {
                    self.error = Some(
                        "Fix the file's text (or save it) before switching to Code Mode".into(),
                    );
                    return;
                }
            }
            // The tabs' requests already hold what their text reads as.
            for tab in &mut self.c.tabs {
                tab.raw = None;
            }
        }
        self.c.file_mode = !self.c.file_mode;
    }

    /// Bruno's FileEditor for the active tab: the file's text (with the
    /// tab's unsaved edits) and a save icon, lit while there are changes.
    /// Returns whether Save was pressed.
    pub(super) fn file_editor(&mut self, ui: &mut Ui) -> bool {
        let tab = &mut self.c.tabs[self.c.active];
        let Some((path, doc)) = &tab.file else {
            return false;
        };
        let path = path.clone();
        let mut text = match &tab.raw {
            Some(raw) => raw.clone(),
            None => doc
                .render()
                .unwrap_or_else(|_| doc.source_text().to_owned()),
        };
        let changes = tab.raw.is_some() || tab.dirty;
        let mut save = false;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(path.file_name().unwrap_or_default().to_string_lossy()).strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = ui
                    .add_enabled(changes, Button::new("Save"))
                    .on_hover_text("Save the file");
                save = button.clicked();
            });
        });
        ui.add_space(6.);
        let edited = ScrollArea::both()
            .id_salt(("file-mode", tab.id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(
                    TextEdit::multiline(&mut text)
                        .code_editor()
                        .desired_width(f32::INFINITY)
                        .desired_rows(30),
                )
                .changed()
            })
            .inner;
        if edited {
            // The request follows the text while it reads as one, so a
            // save through the request editor keeps the edits too.
            if let Ok(request) = bruno_files::parse_request(&path, &text) {
                tab.request = request;
                crate::query::on_open(&mut tab.request);
            }
            tab.raw = Some(text);
            tab.dirty = true;
        }
        save
    }
}
