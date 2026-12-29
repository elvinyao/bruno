//! Bruno's RequestHeaders for HTTP requests (RQ-085–087): "Show Additional
//! Headers (N)" lists the headers inherited from the collection and its
//! folders and the runtime defaults above the request's own, each group
//! folding on its header; a default's checkbox writes `settings.omitHeaders`.
use super::*;
use crate::default_headers::{self as defaults, DefaultHeader, Version};
use std::path::PathBuf;

/// One level a request inherits headers from: the collection (`folder`
/// None) or a folder, with its name and its own headers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeaderSource {
    pub folder: Option<PathBuf>,
    pub name: String,
    pub headers: Vec<Field>,
}

/// A header the request takes from a level above it.
#[derive(Clone, Debug, PartialEq)]
pub struct Inherited {
    pub header: Field,
    pub folder: Option<PathBuf>,
    pub source: String,
}

impl Inherited {
    /// Bruno's "Open headers in …" label.
    pub fn link_label(&self) -> String {
        let name = if self.source.is_empty() {
            "Unnamed"
        } else {
            &self.source
        };
        match self.folder {
            Some(_) => format!("Open headers in folder “{name}”"),
            None => format!("Open headers in collection “{name}”"),
        }
    }
}

/// Bruno's `getInheritedHeaders`: the enabled, named headers of each level
/// that neither the request nor a deeper level sets, collection first.
pub fn inherited(sources: &[HeaderSource], request: &[Field]) -> Vec<Inherited> {
    let mut claimed: std::collections::HashSet<String> = request
        .iter()
        .filter(|h| h.enabled && !h.name.is_empty())
        .map(|h| h.name.to_lowercase())
        .collect();
    let mut by_source: Vec<Vec<Inherited>> = vec![Vec::new(); sources.len()];
    for (index, source) in sources.iter().enumerate().rev() {
        let mut found: Vec<Inherited> = Vec::new();
        for header in &source.headers {
            let name = header.name.to_lowercase();
            if !header.enabled || name.is_empty() || claimed.contains(&name) {
                continue;
            }
            let row = Inherited {
                header: header.clone(),
                folder: source.folder.clone(),
                source: source.name.clone(),
            };
            // A Map keyed by name: a later row replaces the earlier in place.
            match found
                .iter_mut()
                .find(|r| r.header.name.to_lowercase() == name)
            {
                Some(earlier) => *earlier = row,
                None => found.push(row),
            }
        }
        for row in &found {
            claimed.insert(row.header.name.to_lowercase());
        }
        by_source[index] = found;
    }
    by_source.into_iter().flatten().collect()
}

/// Bruno's `filterUnclaimedHeaders` over the defaults: those neither the
/// request nor an inherited header sets.
pub fn unclaimed_defaults(
    version: Version,
    request: &[Field],
    inherited: &[Inherited],
) -> Vec<DefaultHeader> {
    let claimed: Vec<String> = request
        .iter()
        .filter(|h| h.enabled && !h.name.is_empty())
        .map(|h| h.name.to_lowercase())
        .chain(inherited.iter().map(|r| r.header.name.to_lowercase()))
        .collect();
    defaults::defaults(version)
        .into_iter()
        .filter(|d| !claimed.contains(&d.name.to_lowercase()))
        .collect()
}

/// The Headers tab of an HTTP request. True when the request changed (its
/// headers or its omitted defaults).
pub(super) fn http_headers(
    ui: &mut Ui,
    req: &mut Request,
    pane: &mut Pane,
    context: &Context,
) -> bool {
    if pane.bulk_headers.is_some() {
        return headers_inline(ui, &mut req.headers, &mut pane.bulk_headers);
    }
    let inherited = inherited(&context.inherited_headers, &req.headers);
    let defaults = unclaimed_defaults(context.http_version, &req.headers, &inherited);
    let additional = inherited.len() + defaults.len();
    let mut changed = false;
    if pane.show_additional {
        if section(
            ui,
            "inherited",
            "Inherited & Runtime Headers",
            additional,
            !pane.inherited_closed,
        ) {
            pane.inherited_closed = !pane.inherited_closed;
        }
        if !pane.inherited_closed {
            let (open, omit) =
                additional_rows(ui, &inherited, &defaults, &req.settings.omit_headers);
            if let Some(source) = open {
                pane.open_headers = Some(source);
            }
            if let Some((name, enabled)) = omit {
                req.settings.omit_headers =
                    defaults::toggle(&req.settings.omit_headers, name, enabled);
                changed = true;
            }
        }
        if section(
            ui,
            "request",
            "Request Headers",
            req.headers.len(),
            !pane.request_closed,
        ) {
            pane.request_closed = !pane.request_closed;
        }
    }
    if !pane.show_additional || !pane.request_closed {
        changed |= table_with(ui, &mut req.headers, header_columns()).changed();
    }
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 26.),
        Layout::left_to_right(Align::Center),
        |ui| {
            let label = if pane.show_additional {
                "Hide Additional Headers".to_owned()
            } else {
                format!("Show Additional Headers ({additional})")
            };
            ui.spacing_mut().item_spacing.x = 4.;
            let (icon, eye) = ui.allocate_exact_size(vec2(16., 16.), Sense::click());
            let button = ui.add(Button::new(RichText::new(&label).size(12.)).frame(false));
            paint_eye(
                ui,
                icon.center(),
                12.,
                if button.hovered() || eye.hovered() {
                    ink()
                } else {
                    muted()
                },
                !pane.show_additional,
            );
            if button.clicked() || eye.clicked() {
                pane.show_additional = !pane.show_additional;
                if pane.show_additional {
                    pane.inherited_closed = false;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .link(RichText::new("Bulk Edit").size(12.).color(blue()))
                    .clicked()
                {
                    pane.bulk_headers = Some(bulk::Bulk::enter(&req.headers));
                }
            });
        },
    );
    changed
}

/// A group's folding header, "⏷ {label} ({count})"; true when clicked.
fn section(ui: &mut Ui, id: &str, label: &str, count: usize, open: bool) -> bool {
    ui.push_id(("headers-section", id), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let (rect, chevron) = ui.allocate_exact_size(vec2(16., 20.), Sense::click());
            let text = format!("{label} ({count})");
            let response =
                ui.add(Button::new(RichText::new(&text).size(12.).strong()).frame(false));
            let icon = if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            icon.paint(ui, rect.center(), 14., ink());
            response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, open, &text));
            response.clicked() || chevron.clicked()
        })
        .inner
    })
    .inner
}

/// The inherited and default rows: a disabled checkbox for inherited ones
/// and Host, read-only name and value, the inherited one's description,
/// and the action: "Open headers in …" or the default's hint. Returns the
/// source to open and a default checkbox change.
#[allow(clippy::type_complexity)]
fn additional_rows<'a>(
    ui: &mut Ui,
    inherited: &[Inherited],
    defaults: &'a [DefaultHeader],
    omit: &[String],
) -> (Option<Option<PathBuf>>, Option<(&'a str, bool)>) {
    let mut open = None;
    let mut toggled = None;
    let width = ui.available_width().max(324.);
    let row = |ui: &mut Ui,
               id: usize,
               enabled: bool,
               can_toggle: bool,
               name: &str,
               value: &str,
               description: &str,
               action: &mut dyn FnMut(&mut Ui)|
     -> bool {
        let mut checked = enabled;
        ui.push_id(("additional-header", id), |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(28.);
                ui.add_enabled(can_toggle, Checkbox::without_text(&mut checked));
                let cell = |ui: &mut Ui, text: &str, w: f32| {
                    ui.add_sized(
                        vec2(w, 22.),
                        Label::new(RichText::new(text).monospace().size(12.).color(if enabled {
                            ink()
                        } else {
                            muted()
                        }))
                        .truncate(),
                    );
                };
                let inner = width - 30. - 34.;
                cell(ui, name, inner * 0.23);
                cell(ui, value, inner * 0.32);
                cell(ui, description, (inner * 0.45 - 12.).max(40.));
                action(ui);
            });
        });
        rule(ui, ui.min_rect());
        checked != enabled
    };
    for (i, item) in inherited.iter().enumerate() {
        let label = item.link_label();
        let mut action = |ui: &mut Ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
            paint_glyph(
                ui,
                Glyph::External,
                rect.center(),
                14.,
                if response.hovered() { ink() } else { muted() },
            );
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
            if response.on_hover_text(&label).clicked() {
                open = Some(item.folder.clone());
            }
        };
        let header = &item.header;
        row(
            ui,
            i,
            true,
            false,
            &header.name,
            &header.value,
            &header.description,
            &mut action,
        );
    }
    for (i, header) in defaults.iter().enumerate() {
        let hint = defaults::hint(header);
        let mut action = |ui: &mut Ui| {
            let response = info_icon(ui, Sense::hover());
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &hint));
            response.on_hover_text(&hint);
        };
        let enabled = !defaults::omitted(omit, header.name);
        if row(
            ui,
            1000 + i,
            enabled,
            header.omittable,
            header.name,
            &header.value,
            "",
            &mut action,
        ) {
            toggled = Some((header.name, !enabled));
        }
    }
    (open, toggled)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, value: &str, enabled: bool) -> Field {
        Field {
            name: name.into(),
            value: value.into(),
            enabled,
            ..Default::default()
        }
    }

    #[test]
    fn inherited_headers_follow_bruno() {
        let sources = [
            HeaderSource {
                folder: None,
                name: "api".into(),
                headers: vec![
                    field("X-A", "c", true),
                    field("X-B", "c", true),
                    field("X-Off", "c", false),
                    field("", "nameless", true),
                ],
            },
            HeaderSource {
                folder: Some("f".into()),
                name: "F".into(),
                headers: vec![field("x-b", "f1", true), field("X-B", "f2", true)],
            },
        ];
        let request = [field("x-a", "r", true), field("X-Gone", "r", false)];
        let rows = inherited(&sources, &request);
        let shown: Vec<_> = rows
            .iter()
            .map(|r| {
                (
                    r.header.name.as_str(),
                    r.header.value.as_str(),
                    r.source.as_str(),
                )
            })
            .collect();
        // The request claims X-A; the folder's last X-B wins and keeps its
        // first place; the collection's X-B is claimed.
        assert_eq!(shown, [("X-B", "f2", "F")]);
        assert_eq!(rows[0].link_label(), "Open headers in folder “F”");
        let collection = Inherited {
            header: field("X", "", true),
            folder: None,
            source: String::new(),
        };
        assert_eq!(
            collection.link_label(),
            "Open headers in collection “Unnamed”"
        );
        let defaults = unclaimed_defaults(
            Version::Http1,
            &[field("user-agent", "me", true), field("Accept", "x", false)],
            &rows,
        );
        let names: Vec<_> = defaults.iter().map(|d| d.name).collect();
        assert_eq!(names, ["Accept", "Accept-Encoding", "Connection", "Host"]);
    }
}

#[cfg(test)]
mod resize_tests {
    #[test]
    fn column_resize_keeps_80_px_like_editable_table() {
        let inner = 1000.;
        // Name 230 px, description 320 px, value 450 px.
        let widths = [0.23, 0.32];
        let grown = super::super::resize_columns(widths, 0, 100., inner, true);
        assert!((grown[0] - 0.33).abs() < 1e-4 && grown[1] == 0.32);
        // The value column cannot drop below 80 px.
        let capped = super::super::resize_columns(widths, 0, 1000., inner, true);
        assert!(
            (capped[0] * inner - (230. + 370.)).abs() < 0.01,
            "{capped:?}"
        );
        // Nor the name column.
        let shrunk = super::super::resize_columns(widths, 0, -1000., inner, true);
        assert!((shrunk[0] * inner - 80.).abs() < 0.01);
        // The second divider moves width between value and description.
        let moved = super::super::resize_columns(widths, 1, -50., inner, true);
        assert!((moved[1] * inner - 370.).abs() < 0.01 && moved[0] == 0.23);
        let floor = super::super::resize_columns(widths, 1, 1000., inner, true);
        assert!((floor[1] * inner - 80.).abs() < 0.01);
    }
}
