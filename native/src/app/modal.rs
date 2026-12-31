//! Which dialogs hold the keyboard: while one is up, the app's global
//! shortcuts (Preferences > Keybindings) do nothing, as Bruno's modals
//! keep them from the page behind.
use super::*;

impl App {
    /// Whether a dialog or modal is up. Every dialog the app shows takes
    /// part here; a new one adds its state to this list.
    pub(super) fn modal_open(&self) -> bool {
        let c = &self.c;
        // The active collection's own dialogs.
        let collection = c
            .git
            .as_ref()
            .is_some_and(|git| git.switching() || git.dialog_open())
            || c.manager.is_some()
            || c.runner.as_ref().is_some_and(Runner::dialog_open)
            || c.env_dialog.is_some()
            || c.env_io.is_some()
            || c.config_page.dialog_open()
            || c.folder.as_ref().is_some_and(|f| f.leave_open())
            || c.openapi.as_ref().is_some_and(|t| t.modal.is_some())
            || c.ws.discard_open()
            || c.grpc.discard_open();
        // The app's dialogs.
        collection
            || self.network.is_some()
            || self.git_clone.is_some()
            || self.c.tabs.iter().any(|t| t.prompt.is_some())
            || self.confirm.is_some()
            || self.untitled.is_some()
            || self.overlay.transient_summary.is_some()
            || self.removal.is_some()
            || self.migration.is_some()
            || self.api_specs.modal_open()
            || self.dialog.is_some()
            || self.side_state.dialog.is_some()
            || self.example_dialog.is_some()
            || self.create_collection.is_some()
            || self.package_report.is_some()
            || self.stale_save.is_some()
            || self.stale_protocol.is_some()
            || self.mocks.dialog.is_some()
            || self.curl.open
            || self.workspace_ui.dialog.is_some()
            || self.workspace_ui.open_modal
            || self.workspace_ui.welcome.is_some()
            || self.tool_open()
            || self.overlay.global_search.is_some()
            || self.overlay.about
    }

    /// Whether the global shortcuts hold back this frame: a dialog is up,
    /// files are on their way, a mock page is shown or Preferences is
    /// recording a new keybinding.
    pub(super) fn shortcuts_held(&self) -> bool {
        self.modal_open()
            || self.file_pending
            || self.c.scan.is_some()
            || self.mock_page_shown()
            || self.api_specs.page_shown()
            || (self.c.page == Page::Preferences && self.preferences.recording())
            || self.vars.panel.typing()
    }

    /// The app's keybindings, unless [`App::shortcuts_held`].
    pub(super) fn global_shortcuts(&mut self, ctx: &egui::Context) {
        if !self.shortcuts_held() && !crate::secret_popover::keys_held(ctx) {
            self.shortcuts(ctx);
        }
    }
}
