//! B17: mock servers in the app: the sidebar's Mock Servers section, the
//! dashboard and mock response page in the main area, their dialogs, and
//! the running servers, which stop when the app quits.
use super::*;
use crate::mock::ui::{CollectionRef, Host, Outbound};

impl App {
    /// The open collections of the workspace, by name (read once per set
    /// of roots).
    pub(super) fn mock_collections(&mut self) -> Vec<CollectionRef> {
        let roots: Vec<PathBuf> = self.collections.iter().map(|o| o.root.clone()).collect();
        if self.mock_refs.0 != roots {
            let refs = roots
                .iter()
                .map(|root| CollectionRef {
                    name: workspace_ui::collection_name(root),
                    root: root.clone(),
                })
                .collect();
            self.mock_refs = (roots, refs);
        }
        self.mock_refs.1.clone()
    }

    /// Each frame: the workspace's mock files, toasts and requests the
    /// mock UI made.
    pub(super) fn mock_frame(&mut self, ctx: &egui::Context) {
        if self.mocks.notify.is_none() {
            let ctx = ctx.clone();
            self.mocks.notify = Some(std::sync::Arc::new(move || ctx.request_repaint()));
        }
        self.mocks.tick(&self.workspace);
        if self.mocks.trying() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if self.mocks.shown && (self.workspace_ui.manage || self.workspace_ui.home.is_some()) {
            self.mocks.shown = false;
        }
        for (kind, text) in std::mem::take(&mut self.mocks.toasts) {
            self.toasts.push(kind, text);
        }
        for out in std::mem::take(&mut self.mocks.outbox) {
            match out {
                Outbound::OpenRequest(request) => {
                    self.mocks.shown = false;
                    self.new_tab_with(*request);
                }
            }
        }
    }

    /// The Mock Servers section at the bottom of the sidebar.
    pub(super) fn mock_section(&mut self, ui: &mut Ui) {
        let refs = self.mock_collections();
        let specs = self.api_specs.specs.clone();
        let Some(command) = self.mocks.sidebar(ui) else {
            return;
        };
        let opens_page = matches!(
            command,
            crate::mock::ui::SideCommand::Open(_) | crate::mock::ui::SideCommand::OpenResponse(..)
        );
        let host = Host {
            workspace: &self.workspace,
            runtime: &self.runtime,
            collections: &refs,
            specs: &specs,
        };
        self.mocks.side_command(&host, command);
        if opens_page {
            self.api_specs.shown = false;
            self.workspace_ui.home = None;
            self.workspace_ui.manage = false;
        }
    }

    /// The dashboard or mock response page, in the main area.
    pub(super) fn mock_page(&mut self, ui: &mut Ui) {
        let refs = self.mock_collections();
        let specs = self.api_specs.specs.clone();
        let host = Host {
            workspace: &self.workspace,
            runtime: &self.runtime,
            collections: &refs,
            specs: &specs,
        };
        self.mocks.page_ui(ui, &host);
    }

    pub(super) fn mock_dialogs(&mut self, ctx: &egui::Context) {
        let refs = self.mock_collections();
        let specs = self.api_specs.specs.clone();
        let host = Host {
            workspace: &self.workspace,
            runtime: &self.runtime,
            collections: &refs,
            specs: &specs,
        };
        self.mocks.dialogs(ctx, &host);
    }

    /// The collection menu's "Create Mock server": Create Mock Server with
    /// the collection chosen.
    pub(super) fn create_mock_for(&mut self, root: PathBuf) {
        let refs = self.mock_collections();
        let specs = self.api_specs.specs.clone();
        let host = Host {
            workspace: &self.workspace,
            runtime: &self.runtime,
            collections: &refs,
            specs: &specs,
        };
        self.mocks.open_create(&host);
        if let Some(crate::mock::ui::Dialog::Server(form)) = &mut self.mocks.dialog {
            if refs.iter().any(|c| c.root == root) {
                form.source = crate::mock::store::SourceType::Collection;
                form.collection = Some(root);
            }
        }
    }

    /// The API spec row menu's "Create Mock Server" (B24).
    pub(super) fn create_mock_for_spec(&mut self, spec: PathBuf) {
        let refs = self.mock_collections();
        let specs = self.api_specs.specs.clone();
        let host = Host {
            workspace: &self.workspace,
            runtime: &self.runtime,
            collections: &refs,
            specs: &specs,
        };
        self.mocks.open_create_for_spec(&host, &spec);
    }

    /// The main area shows a mock page.
    pub(super) fn mock_page_shown(&self) -> bool {
        self.mocks.shown && self.mocks.page.is_some()
    }
}
