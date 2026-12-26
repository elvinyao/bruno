//! B18: OpenAPI sync in the app: the collection's "OpenAPI" tab and its
//! read-only "API Spec" tab, the entries that open them, the header icon
//! with its update dot, and the polling behind it.
use super::*;
use crate::openapi_sync::store::{self, Specs};
use crate::openapi_sync::ui::{workspace_specs, Host, Outbound, SpecTab, SyncTab, WorkspaceSpec};

/// The OpenAPI state the app keeps across collections.
#[derive(Default)]
pub(crate) struct OpenApi {
    /// Where stored specs go (`<app dir>/specs`); tests set their own.
    pub(crate) specs_dir: Option<PathBuf>,
    pub(crate) poller: crate::openapi_sync::ui::Poller,
    /// The workspace's API specs, read once per workspace.
    specs: Option<(PathBuf, Vec<WorkspaceSpec>)>,
}

impl OpenApi {
    pub(crate) fn new() -> Self {
        Self {
            specs_dir: store::default_specs_dir(),
            ..Default::default()
        }
    }
}

impl App {
    fn openapi_store(&self) -> Option<Specs> {
        self.openapi.specs_dir.clone().map(Specs::new)
    }

    /// The workspace's API specs for the source picker.
    fn openapi_workspace_specs(&mut self) -> Vec<WorkspaceSpec> {
        let fresh = self
            .openapi
            .specs
            .as_ref()
            .is_some_and(|(w, _)| *w == self.workspace);
        if !fresh {
            let specs = workspace_specs(&self.workspace);
            self.openapi.specs = Some((self.workspace.clone(), specs));
        }
        self.openapi
            .specs
            .as_ref()
            .map(|(_, s)| s.clone())
            .unwrap_or_default()
    }

    /// Whether the active collection syncs with a spec.
    pub(super) fn openapi_configured(&self) -> bool {
        self.c.root.as_ref().is_some_and(|root| {
            self.openapi
                .poller
                .states
                .get(root)
                .is_some_and(|s| s.configured)
        })
    }

    /// Open the collection's OpenAPI tab (Bruno's `openapi-sync` tab, one
    /// per collection).
    pub(super) fn open_openapi_sync(&mut self) {
        let Some(root) = self.c.root.clone() else {
            return;
        };
        if self.c.openapi.is_none() {
            self.c.openapi = Some(SyncTab::new(root, self.openapi_store()));
        }
        self.c.page = Page::OpenApiSync;
    }

    /// Open the read-only API Spec tab, reading the stored spec again.
    pub(super) fn open_api_spec(&mut self) {
        let Some(root) = self.c.root.clone() else {
            return;
        };
        self.c.api_spec = Some(SpecTab::open(root, self.openapi_store(), &self.runtime));
        self.c.page = Page::ApiSpec;
    }

    fn leave_page(&mut self, page: Page) {
        if self.c.page == page {
            self.c.page = if self.c.tabs[self.c.active].empty() {
                Page::Overview
            } else {
                Page::Requests
            };
        }
    }

    pub(super) fn close_openapi_sync(&mut self) {
        if self.c.openapi.as_ref().is_some_and(SyncTab::busy) {
            return;
        }
        self.c.openapi = None;
        self.leave_page(Page::OpenApiSync);
    }

    pub(super) fn close_api_spec(&mut self) {
        self.c.api_spec = None;
        self.leave_page(Page::ApiSpec);
    }

    /// Each frame: the polling of every open collection, and the results
    /// of the active collection's OpenAPI tab.
    pub(super) fn openapi_frame(&mut self, ctx: &egui::Context) {
        let roots: Vec<PathBuf> = self.collections.iter().map(|o| o.root.clone()).collect();
        for root in &roots {
            self.openapi.poller.probe(root);
        }
        let specs = self.openapi_store();
        self.openapi.poller.tick(
            &self.runtime,
            specs.as_ref(),
            &roots,
            std::time::Instant::now(),
        );
        if self.openapi.poller.inflight() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        } else {
            ctx.request_repaint_after(crate::openapi_sync::ui::FIRST_POLL);
        }
        if let Some(tab) = &mut self.c.openapi {
            if self.c.page != Page::OpenApiSync {
                tab.poll(ctx, &self.runtime);
            }
        }
        self.openapi_outbound(ctx);
    }

    fn openapi_outbound(&mut self, ctx: &egui::Context) {
        let Some(tab) = &mut self.c.openapi else {
            return;
        };
        let root = tab.root.clone();
        for out in tab.take_outbound() {
            match out {
                Outbound::OpenRequest(path) => self.open(ctx, &path),
                Outbound::ViewSpec => self.open_api_spec(),
                Outbound::CloseSpecTab => self.close_api_spec(),
                Outbound::Rescan => {
                    if self.c.root.as_ref() == Some(&root) {
                        self.scan(ctx, root.clone());
                    }
                    // An open spec tab shows the spec as now stored.
                    if self.c.api_spec.is_some() {
                        self.c.api_spec = Some(SpecTab::open(
                            root.clone(),
                            self.openapi_store(),
                            &self.runtime,
                        ));
                    }
                }
                Outbound::Updates { has_updates, error } => {
                    self.openapi.poller.set(&root, has_updates, error);
                }
                Outbound::ConfigChanged => self.openapi.poller.refresh(&root),
            }
        }
    }

    /// The OpenAPI tab's page.
    pub(super) fn openapi_page(&mut self, ui: &mut Ui) {
        let workspace_specs = self.openapi_workspace_specs();
        let request_count = self
            .c
            .sidebar
            .tree
            .rows
            .iter()
            .filter(|r| !r.directory)
            .count();
        let name = self.c.sidebar.tree.title.clone();
        let drafts = self
            .c
            .openapi
            .as_ref()
            .is_some_and(|tab| self.tab_drafts_in(&tab.root));
        if let Some(tab) = &mut self.c.openapi {
            tab.drafts = drafts;
            let host = Host {
                runtime: &self.runtime,
                collection_name: &name,
                request_count,
                workspace_specs: &workspace_specs,
            };
            tab.show(ui, &host);
            tab.dialogs(ui.ctx(), &host);
        }
        self.openapi_outbound(ui.ctx());
    }

    /// The API Spec tab's page.
    pub(super) fn api_spec_page(&mut self, ui: &mut Ui) {
        if let Some(tab) = &mut self.c.api_spec {
            tab.show(ui);
        }
    }

    /// The header's OpenAPI icon, for a collection that syncs: its tooltip
    /// tells of updates or an error, with a dot.
    pub(super) fn openapi_header_icon(&mut self, ui: &mut Ui) {
        let Some(root) = &self.c.root else {
            return;
        };
        let Some((tip, dot)) = self.openapi.poller.indicator(root) else {
            return;
        };
        let (rect, response) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
        if response.hovered() {
            ui.painter().rect_filled(rect, 4, edge());
        }
        let color = if response.hovered() { ink() } else { muted() };
        paint_openapi_icon(ui, rect.center(), 15., color);
        if let Some(dot) = dot {
            ui.painter()
                .circle_filled(rect.right_top() + vec2(-4., 4.), 3., dot);
        }
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "OpenAPI"));
        if response.on_hover_text(tip).clicked() {
            self.open_openapi_sync();
        }
    }

    /// A removed collection's stored specs go too (Bruno's
    /// `cleanupSpecFilesForCollection`).
    pub(super) fn openapi_forget(&mut self, root: &Path) {
        if let Some(specs) = self.openapi_store() {
            let _ = specs.cleanup(root);
        }
        self.openapi.poller.states.remove(root);
    }
}

/// Bruno's OpenAPISync icon: a ring with a gauge needle that ends in a dot
/// at its top right.
pub(crate) fn paint_openapi_icon(ui: &Ui, center: Pos2, size: f32, color: Color32) {
    let s = size / 46.;
    let p = |x: f32, y: f32| center + vec2((x - 23.) * s, (y - 23.) * s);
    let painter = ui.painter();
    painter.circle_stroke(p(20., 26.), 18.5 * s, Stroke::new((3. * s).max(1.), color));
    painter.circle_stroke(p(20., 26.), 10. * s, Stroke::new((2.5 * s).max(1.), color));
    painter.circle_filled(p(19.3, 25.9), 6.5 * s, color);
    painter.line_segment(
        [p(19.3, 25.9), p(40., 6.)],
        Stroke::new((3. * s).max(1.), color),
    );
    painter.circle_filled(p(40., 5.8), 5.8 * s, color);
}
