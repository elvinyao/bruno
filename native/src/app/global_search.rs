//! B23: Bruno's GlobalSearchModal (status bar "Search", Cmd/Ctrl+K):
//! search the open collections of the workspace and jump to a
//! collection, folder or request, or open the Bruno documentation.
use super::*;
use crate::globalsearch::{self, Hit, Kind, Source};
use crate::theme::{paint_glyph, Glyph};

/// The search box's id.
const INPUT: &str = "global-search-input";

pub(super) const PLACEHOLDER: &str = "Search collections, requests, or documentation...";

#[derive(Default)]
pub(super) struct GlobalSearch {
    pub(super) query: String,
    pub(super) results: Vec<Hit>,
    pub(super) selected: usize,
    /// The input takes focus on the first frame.
    focused: bool,
    /// The selected row scrolls into view on the next frame.
    scroll: bool,
    /// The result list's scroll offset and height last frame.
    viewport: (f32, f32),
    /// When the query last changed, until Bruno's 300 ms debounce runs
    /// the search.
    pending: Option<std::time::Instant>,
}

/// The height of one result row.
const ROW_HEIGHT: f32 = 44.;

/// Bruno's SEARCH_CONFIG.DEBOUNCE_DELAY.
const DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(300);

impl App {
    /// The open collections, in sidebar order, as search sources: (index,
    /// name, root, tree).
    fn search_sources(&self) -> Vec<(String, PathBuf, &Tree)> {
        self.collections
            .iter()
            .map(|open| {
                let tree = match &open.parked {
                    Some(parked) => &parked.sidebar.tree,
                    None => &self.c.sidebar.tree,
                };
                let name = if tree.title.is_empty() {
                    open.root
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    tree.title.clone()
                };
                (name, open.root.clone(), tree)
            })
            .collect()
    }

    pub(super) fn run_global_search(&self, query: &str) -> Vec<Hit> {
        let owned = self.search_sources();
        let sources: Vec<Source> = owned
            .iter()
            .map(|(name, root, tree)| Source { name, root, tree })
            .collect();
        globalsearch::search(query, &sources)
    }

    /// Open the modal with nothing typed: the documentation entry and the
    /// collections.
    pub(super) fn open_global_search(&mut self) {
        let results = self.run_global_search("");
        self.overlay.global_search = Some(GlobalSearch {
            results,
            ..Default::default()
        });
    }

    pub(super) fn global_search_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.overlay.global_search.take() else {
            return;
        };
        let mut close = false;
        let mut pick = None;
        // The list keys work while the input has focus (Bruno's
        // handleKeyNavigation), so they are taken before the input sees them.
        // Like Bruno's onKeyDown on the input, they work only while it has
        // the keyboard (Escape closes the modal wherever the focus is).
        let count = state.results.len();
        let key = |key: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if key(Key::Escape) {
            close = true;
        }
        let typing = !state.focused || ctx.memory(|m| m.has_focus(Id::new(INPUT)));
        let enter = typing && key(Key::Enter);
        if count > 0 && typing {
            let before = state.selected;
            if key(Key::ArrowDown) {
                state.selected = if state.selected + 1 < count {
                    state.selected + 1
                } else {
                    0
                };
            }
            if key(Key::ArrowUp) {
                state.selected = state.selected.checked_sub(1).unwrap_or(count - 1);
            }
            if key(Key::PageDown) {
                state.selected = (state.selected + 5).min(count - 1);
            }
            if key(Key::PageUp) {
                state.selected = state.selected.saturating_sub(5);
            }
            if key(Key::Home) {
                state.selected = 0;
            }
            if key(Key::End) {
                state.selected = count - 1;
            }
            if before != state.selected {
                state.scroll = true;
            }
            if enter {
                pick = state.results.get(state.selected).cloned();
            }
        }
        let modal = Modal::new(Id::new("global-search")).show(ctx, |ui| {
            ui.set_width(600.);
            ui.spacing_mut().item_spacing.y = 6.;
            let mut changed = false;
            ui.horizontal(|ui| {
                let rect = ui.allocate_space(vec2(22., 26.)).1;
                Icon::Search.paint(ui, rect.center(), 18., muted());
                let clear = !state.query.is_empty();
                let width = ui.available_width() - if clear { 30. } else { 0. };
                let input = ui.add(
                    TextEdit::singleline(&mut state.query)
                        .id(Id::new(INPUT))
                        .hint_text(PLACEHOLDER)
                        .frame(false)
                        .font(FontId::proportional(15.))
                        .desired_width(width),
                );
                if !state.focused {
                    input.request_focus();
                    state.focused = true;
                }
                changed = input.changed();
                if clear && Icon::X.button(ui, "Clear search query").clicked() {
                    // Bruno's clearSearch empties the list too, until the
                    // next keystroke.
                    state.query.clear();
                    state.results.clear();
                    state.selected = 0;
                    state.pending = None;
                    // The button goes with the text, and the keyboard
                    // with it: the box no longer has it (as in Bruno).
                    input.surrender_focus();
                }
            });
            // Bruno searches 300 ms after the last keystroke; an emptied
            // box lists the collections at once.
            if changed {
                if state.query.trim().is_empty() {
                    state.pending = None;
                    state.results = self.run_global_search(&state.query);
                    state.selected = 0;
                } else {
                    state.pending = Some(std::time::Instant::now());
                }
            }
            if let Some(since) = state.pending {
                if since.elapsed() >= DEBOUNCE {
                    state.pending = None;
                    state.results = self.run_global_search(&state.query);
                    state.selected = 0;
                } else {
                    ui.ctx().request_repaint_after(DEBOUNCE - since.elapsed());
                }
            }
            ui.separator();
            if state.results.is_empty() {
                let text = if state.query.is_empty() {
                    "No collections are currently mounted or visible.\n\nMount a collection via the sidebar or this search modal, then try again.".to_owned()
                } else {
                    format!(
                        "No results found for \"{}\".\n\nThe item might not exist yet, or its collection isn’t mounted. Press Enter here (or open it from the sidebar) to mount the collection automatically.",
                        state.query
                    )
                };
                ui.add_space(16.);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(text).color(muted()));
                });
                ui.add_space(16.);
            } else {
                // Only the rows in view are laid out (a workspace may hold
                // thousands of requests); keys scroll the selected one in.
                let spacing = ui.spacing().item_spacing.y;
                let mut area = ScrollArea::vertical()
                    .id_salt("global-search-results")
                    .max_height(380.)
                    .auto_shrink([false, true]);
                if std::mem::take(&mut state.scroll) {
                    let top = state.selected as f32 * (ROW_HEIGHT + spacing);
                    let (offset, view) = state.viewport;
                    let offset = if top < offset {
                        top
                    } else if top + ROW_HEIGHT > offset + view {
                        top + ROW_HEIGHT - view
                    } else {
                        offset
                    };
                    area = area.vertical_scroll_offset(offset.max(0.));
                }
                let output = area.show_rows(ui, ROW_HEIGHT, state.results.len(), |ui, range| {
                    for index in range {
                        let hit = &state.results[index];
                        let selected = index == state.selected;
                        if result_row(ui, hit, &state.query, selected).clicked() {
                            pick = Some(hit.clone());
                        }
                    }
                });
                state.viewport = (output.state.offset.y, output.inner_rect.height());
            }
            ui.separator();
            ui.horizontal(|ui| {
                for (keys, hint) in [
                    (&["↑", "↓"][..], "to navigate"),
                    (&["\u{21b5}"][..], "to select"),
                    (&["esc"][..], "to close"),
                ] {
                    for k in keys {
                        keycap(ui, k);
                    }
                    ui.label(RichText::new(hint).size(11.).color(muted()));
                    ui.add_space(10.);
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if let Some(hit) = pick {
            self.pick_search_result(ctx, &hit);
            return;
        }
        if !close {
            self.overlay.global_search = Some(state);
        }
    }

    /// Bruno's handleResultSelection.
    fn pick_search_result(&mut self, ctx: &egui::Context, hit: &Hit) {
        if hit.kind == Kind::Documentation {
            crate::links::open(crate::links::Link::SearchDocs);
            return;
        }
        let Some(i) = hit.collection.filter(|&i| i < self.collections.len()) else {
            return;
        };
        if self.collections[i].root != hit.path && !hit.path.starts_with(&self.collections[i].root)
        {
            return;
        }
        self.workspace_ui.home = None;
        self.workspace_ui.manage = false;
        self.mocks.shown = false;
        self.activate(i);
        self.c.sidebar.expand_collection();
        match hit.kind {
            Kind::Collection => self.root_command(ctx, crate::sidebar::Command::Settings),
            Kind::Folder => {
                self.c.sidebar.expand(&hit.path);
                self.item_command(
                    ctx,
                    crate::sidebar::Command::Settings,
                    hit.path.clone(),
                    true,
                );
            }
            Kind::Request => {
                self.c.sidebar.reveal(&hit.path);
                self.open(ctx, &hit.path);
            }
            Kind::Documentation => {}
        }
    }
}

/// A key in the footer's hints. ↵ is drawn (the app's fonts have no
/// glyph for it).
fn keycap(ui: &mut Ui, text: &str) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(11.), muted());
    let size = vec2((galley.size().x + 8.).max(18.), 18.);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_stroke(rect, 4, Stroke::new(1_f32, edge()), StrokeKind::Inside);
    if text == "\u{21b5}" {
        let c = rect.center();
        let stroke = Stroke::new(1.2_f32, muted());
        let corner = c + vec2(3.5, 2.);
        painter.line_segment([c + vec2(3.5, -4.), corner], stroke);
        painter.line_segment([corner, c + vec2(-4., 2.)], stroke);
        painter.line_segment([c + vec2(-4., 2.), c + vec2(-1.5, -0.5)], stroke);
        painter.line_segment([c + vec2(-4., 2.), c + vec2(-1.5, 4.5)], stroke);
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    } else {
        painter.galley(rect.center() - galley.size() / 2., galley, muted());
    }
}

/// One result: icon, name and second line (both with the query marked),
/// then a request's method badge and the type label.
fn result_row(ui: &mut Ui, hit: &Hit, query: &str, selected: bool) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if selected || response.hovered() {
        ui.painter().rect_filled(
            rect,
            6,
            if selected {
                tint(accent(), 0.14)
            } else {
                lift()
            },
        );
    }
    let icon = rect.left_center() + vec2(18., 0.);
    match hit.kind {
        Kind::Documentation => paint_glyph(ui, Glyph::Book, icon, 17., muted()),
        Kind::Collection => Icon::Box.paint(ui, icon, 17., muted()),
        Kind::Folder => Icon::Folder.paint(ui, icon, 17., muted()),
        Kind::Request => paint_glyph(ui, Glyph::File, icon, 16., muted()),
    }
    let painter = ui.painter_at(rect);
    // The badges, right to left.
    let mut right = rect.right() - 10.;
    let label = hit.kind.label();
    if !label.is_empty() {
        let galley = painter.layout_no_wrap(label.to_owned(), FontId::proportional(11.), muted());
        right -= galley.size().x;
        painter.galley(
            pos2(right, rect.center().y - galley.size().y / 2.),
            galley,
            muted(),
        );
        right -= 10.;
    }
    if hit.kind == Kind::Request && !hit.method.is_empty() {
        let color = method_color(&hit.method);
        let galley = painter.layout_no_wrap(hit.method.clone(), bold(10.), color);
        let badge = Rect::from_min_size(
            pos2(right - galley.size().x - 10., rect.center().y - 9.),
            vec2(galley.size().x + 10., 18.),
        );
        painter.rect_filled(badge, 4, color.gamma_multiply(0.12));
        painter.galley(badge.center() - galley.size() / 2., galley, color);
        right = badge.left() - 10.;
    }
    let text = Rect::from_min_max(
        pos2(rect.left() + 38., rect.top()),
        pos2(right, rect.bottom()),
    );
    let text_painter = ui.painter_at(text);
    let name = crate::sidebar::highlight_job(&hit.name, query, FontId::proportional(13.), ink());
    let name = ui.fonts(|f| f.layout_job(name));
    text_painter.galley(pos2(text.left(), rect.top() + 6.), name, ink());
    let detail = if hit.kind == Kind::Documentation {
        crate::sidebar::highlight_job(&hit.detail, "", FontId::proportional(11.), muted())
    } else {
        crate::sidebar::highlight_job(&hit.detail, query, FontId::proportional(11.), muted())
    };
    let detail = ui.fonts(|f| f.layout_job(detail));
    text_painter.galley(pos2(text.left(), rect.top() + 25.), detail, muted());
    let method = if hit.method.is_empty() {
        String::new()
    } else {
        format!(", {}", hit.method)
    };
    let type_label = if label.is_empty() { "request" } else { label };
    response.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            true,
            format!("{}, {type_label}{method}", hit.name),
        )
    });
    response
}
