//! B19: the sidebar's width, its drag handle and its collapsed state, as
//! Bruno's Sidebar/index.js: dragging narrower than the collapse threshold
//! collapses it, dragging back out opens it, a plain click on the handle
//! of a collapsed sidebar opens it, and the width and the collapsed state
//! are kept in the preferences.
use super::*;
use crate::prefs::{SIDEBAR_COLLAPSE_THRESHOLD, SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH};

/// Pointer travel before a press on the handle counts as a drag.
const MIN_DRAG_DISTANCE: f32 = 3.;

/// A drag of the handle in progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SidebarDrag {
    /// Where the press started, from the window's left edge.
    start: f32,
    moved: bool,
    pub(super) width: f32,
    pub(super) collapsed: bool,
}

impl SidebarDrag {
    pub(super) fn new(start: f32, width: f32, collapsed: bool) -> Self {
        Self {
            start,
            moved: false,
            width,
            collapsed,
        }
    }

    /// The pointer is at `x` (from the window's left edge).
    pub(super) fn moved_to(&mut self, x: f32) {
        if !self.moved {
            if (x - self.start).abs() < MIN_DRAG_DISTANCE {
                return;
            }
            self.moved = true;
        }
        let raw = x + 2.;
        if raw < SIDEBAR_COLLAPSE_THRESHOLD {
            self.collapsed = true;
            return;
        }
        self.collapsed = false;
        self.width = raw.clamp(SIDEBAR_MIN_WIDTH as f32, SIDEBAR_MAX_WIDTH as f32);
    }

    /// The press ended at `x`: whether the sidebar is collapsed now, and
    /// the width to keep when it is not.
    pub(super) fn released(self, x: f32) -> (bool, Option<f32>) {
        let collapse = self.moved && x + 2. < SIDEBAR_COLLAPSE_THRESHOLD;
        (collapse, (!collapse).then_some(self.width))
    }
}

impl App {
    /// The sidebar with its drag handle (or the handle alone, collapsed).
    pub(super) fn sidebar_panel(&mut self, ctx: &egui::Context) {
        if self.c.page == Page::Git {
            return;
        }
        let area = ctx.available_rect();
        let stored = self.prefs.app.sidebar.width();
        let (width, collapsed) = match &self.side_state.drag {
            Some(drag) => (drag.width, drag.collapsed),
            None => (stored, self.hide_sidebar),
        };
        if !collapsed {
            SidePanel::left("files")
                .resizable(false)
                .exact_width(width)
                .frame(Frame::new().fill(rail()))
                .show(ctx, |ui| self.side(ui));
        }
        let edge = if collapsed {
            area.left()
        } else {
            area.left() + width
        };
        let rect = Rect::from_min_max(pos2(edge - 3., area.top()), pos2(edge + 3., area.bottom()));
        let dragging = self.side_state.drag.is_some();
        let response = Area::new(Id::new("sidebar-drag-handle"))
            .fixed_pos(rect.min)
            .order(Order::Middle)
            .show(ctx, |ui| {
                let (rect, response) = ui.allocate_exact_size(rect.size(), Sense::click_and_drag());
                if response.hovered() || response.dragged() {
                    ui.painter().vline(
                        rect.center().x,
                        rect.y_range(),
                        Stroke::new(2_f32, accent()),
                    );
                }
                response.on_hover_cursor(CursorIcon::ResizeHorizontal)
            })
            .inner;
        let response = if collapsed && !dragging {
            response.on_hover_ui(|ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Show sidebar").strong());
                        ui.label(RichText::new("Drag to resize").color(muted()).size(11.));
                    });
                    let keys = crate::prefs::keymap::shortcut_text("collapseSidebar");
                    if !keys.is_empty() {
                        ui.add_space(12.);
                        ui.label(RichText::new(keys).monospace().size(11.));
                    }
                });
            })
        } else {
            response
        };
        let pointer = |r: &Response| r.interact_pointer_pos().map(|p| p.x - area.left());
        if response.drag_started() {
            let start = response
                .ctx
                .input(|i| i.pointer.press_origin())
                .map_or(edge, |p| p.x)
                - area.left();
            self.side_state.drag = Some(SidebarDrag::new(start, stored, self.hide_sidebar));
        }
        if let (Some(drag), Some(x)) = (self.side_state.drag.as_mut(), pointer(&response)) {
            if response.dragged() {
                drag.moved_to(x);
            }
        }
        if response.drag_stopped() {
            if let Some(drag) = self.side_state.drag.take() {
                let x = pointer(&response)
                    .or_else(|| {
                        ctx.input(|i| i.pointer.latest_pos())
                            .map(|p| p.x - area.left())
                    })
                    .unwrap_or(drag.width);
                let (collapse, width) = drag.released(x);
                self.hide_sidebar = collapse;
                if let Some(width) = width {
                    self.set_sidebar_width(width);
                }
            }
        } else if response.clicked() {
            // A plain click on the handle opens a collapsed sidebar.
            self.hide_sidebar = false;
        }
        if self.side_state.drag.is_some() && !ctx.input(|i| i.pointer.any_down()) {
            self.side_state.drag = None;
        }
    }

    fn set_sidebar_width(&mut self, width: f32) {
        let width = width.round() as u32;
        if self.prefs.app.sidebar.width != width {
            self.prefs.app.sidebar.width = width;
            let _ = self.prefs.save();
        }
    }

    /// Keep the collapsed state in the preferences, whoever changed it
    /// (the handle, the title bar button, the shortcut).
    pub(super) fn remember_sidebar(&mut self) {
        if self.prefs.app.sidebar.collapsed != self.hide_sidebar {
            self.prefs.app.sidebar.collapsed = self.hide_sidebar;
            let _ = self.prefs.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_press_is_a_click_and_narrow_drags_collapse() {
        // Within 3 px of the press nothing changes.
        let mut drag = SidebarDrag::new(250., 250., false);
        drag.moved_to(252.);
        assert_eq!(drag, SidebarDrag::new(250., 250., false));
        assert_eq!(drag.released(252.), (false, Some(250.)));
        // Wider and narrower are clamped to 220–600.
        drag.moved_to(900.);
        assert_eq!((drag.width, drag.collapsed), (600., false));
        drag.moved_to(160.);
        assert_eq!((drag.width, drag.collapsed), (220., false));
        // Below the threshold the sidebar collapses, keeping its width.
        drag.moved_to(100.);
        assert!(drag.collapsed);
        assert_eq!(drag.width, 220.);
        assert_eq!(drag.released(100.), (true, None));
        // Dragged back out of a collapsed sidebar, it opens.
        let mut drag = SidebarDrag::new(0., 300., true);
        drag.moved_to(320.);
        assert_eq!(drag.released(320.), (false, Some(322.)));
        // A click on a collapsed handle opens it too.
        assert_eq!(
            SidebarDrag::new(0., 300., true).released(1.),
            (false, Some(300.))
        );
    }
}
