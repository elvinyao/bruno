//! B22: API Specs in the app: the sidebar section above Mock Servers, the
//! API Spec page in the main area, its dialogs, and the flows that belong
//! to the app (Generate Collection goes through Import).
use super::*;
use crate::apispec::Outbound;

impl App {
    /// Each frame: the workspace's specs, toasts and requests of the UI.
    pub(super) fn spec_frame(&mut self, ctx: &egui::Context) {
        self.api_specs.tick(ctx, &self.workspace.clone());
        if self.api_specs.shown && (self.workspace_ui.manage || self.workspace_ui.home.is_some()) {
            self.api_specs.shown = false;
        }
        for (kind, text) in std::mem::take(&mut self.api_specs.toasts) {
            if !text.is_empty() {
                self.toasts.push(kind, text);
            }
        }
        for out in std::mem::take(&mut self.api_specs.outbox) {
            match out {
                // Bruno's GenerateCollectionFromSpec: ImportCollectionLocation
                // with the spec, then the import.
                Outbound::GenerateCollection(path) => {
                    self.transfer.import_files(&self.runtime, ctx, vec![path]);
                }
                Outbound::CreateMock(_) => self
                    .toasts
                    .error("Mock servers from an API spec are not available in Bruno Native yet"),
            }
        }
        if self.api_specs.jobs > 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    /// The API Specs section of the sidebar.
    pub(super) fn spec_section(&mut self, ui: &mut Ui) {
        let default = self.default_active();
        let preferred = self.prefs.app.general.default_location.clone();
        if self.api_specs.sidebar(ui, default, &preferred) {
            self.workspace_ui.home = None;
            self.workspace_ui.manage = false;
            self.mocks.shown = false;
        }
    }

    /// The API Spec page, in the main area.
    pub(super) fn spec_page(&mut self, ui: &mut Ui) {
        let modal = self.modal_open();
        self.api_specs.page_ui(ui, modal);
    }

    pub(super) fn spec_dialogs(&mut self, ctx: &egui::Context) {
        self.api_specs.dialogs(ctx);
    }
}
