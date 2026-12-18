use eframe::egui::{self, *};

pub const BG: Color32 = Color32::WHITE;
pub const RAIL: Color32 = Color32::from_gray(248);
pub const LIFT: Color32 = Color32::from_gray(241);
pub const EDGE: Color32 = Color32::from_gray(230);
pub const INK: Color32 = Color32::from_gray(51);
pub const MUTED: Color32 = Color32::from_gray(123);
pub const ACCENT: Color32 = Color32::from_rgb(217, 126, 18);
pub const GREEN: Color32 = Color32::from_rgb(0, 143, 65);
pub const RED: Color32 = Color32::from_rgb(197, 45, 54);
pub const BLUE: Color32 = Color32::from_rgb(34, 94, 212);
pub const LOGO: &[u8] = include_bytes!("../assets/bruno.rgba");

pub fn install(ctx: &Context) {
    let mut style = Style {
        visuals: Visuals::light(),
        ..Default::default()
    };
    let v = &mut style.visuals;
    v.panel_fill = BG;
    v.window_fill = BG;
    v.override_text_color = Some(INK);
    v.hyperlink_color = BLUE;
    v.faint_bg_color = RAIL;
    v.widgets.inactive.bg_stroke = Stroke::new(1_f32, EDGE);
    v.widgets.hovered.bg_stroke = Stroke::new(1_f32, Color32::from_gray(190));
    v.extreme_bg_color = BG;
    v.widgets.noninteractive.fg_stroke.color = INK;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, EDGE);
    v.widgets.inactive.weak_bg_fill = LIFT;
    v.widgets.hovered.weak_bg_fill = EDGE;
    v.selection.bg_fill = Color32::from_rgb(210, 229, 255);
    v.selection.stroke = Stroke::new(1_f32, BLUE);
    style.spacing.item_spacing = vec2(6., 6.);
    style.spacing.button_padding = vec2(8., 4.);
    style.spacing.interact_size.y = 22.;
    style.spacing.combo_width = 94.;
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(13.));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(13.));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(12.));
    ctx.set_style(style);

    let mut fonts = FontDefinitions::default();
    let inter = "Inter".to_string();
    fonts.font_data.insert(
        inter.clone(),
        FontData::from_static(include_bytes!("../assets/Inter-400.ttf")).into(),
    );
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .insert(0, inter);
    for (name, data) in [
        (
            "Semibold",
            include_bytes!("../assets/Inter-600.ttf").as_slice(),
        ),
        ("Tabler", include_bytes!("../assets/Tabler.ttf").as_slice()),
    ] {
        fonts
            .font_data
            .insert(name.into(), FontData::from_static(data).into());
        let mut list = fonts.families[&FontFamily::Proportional].clone();
        list.insert(0, name.into());
        fonts.families.insert(FontFamily::Name(name.into()), list);
    }
    let paths = [
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        r"C:\Windows\Fonts\msyh.ttc",
    ];
    if let Some(bytes) = paths.iter().find_map(|p| std::fs::read(p).ok()) {
        fonts
            .font_data
            .insert("cjk".into(), FontData::from_owned(bytes).into());
        for family in fonts.families.values_mut() {
            family.push("cjk".into());
        }
    }
    ctx.set_fonts(fonts);
}

pub fn method_color(method: &str) -> Color32 {
    match method {
        "GET" | "HEAD" => GREEN,
        "POST" => ACCENT,
        "PUT" | "PATCH" => BLUE,
        "DELETE" => RED,
        _ => MUTED,
    }
}

pub fn primary(ui: &mut Ui, label: &str) -> Response {
    ui.add_sized(
        [if label.len() > 6 { 94. } else { 66. }, 34.],
        Button::new(RichText::new(label).color(BG))
            .fill(ACCENT)
            .stroke(Stroke::NONE)
            .corner_radius(6),
    )
}

/// A request sub-tab indicator, as Bruno's tab labels show them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    None,
    /// A superscript count of enabled rows.
    Count(usize),
    /// A status dot for a panel with content.
    Dot,
    /// A superscript count in its own colour, as the Tests tab's results.
    Tinted(usize, Color32),
}

pub fn tab(ui: &mut Ui, title: &str, selected: bool) -> Response {
    tab_marked(ui, title, selected, Mark::None)
}

pub fn tab_marked(ui: &mut Ui, title: &str, selected: bool, mark: Mark) -> Response {
    let color = if selected { INK } else { MUTED };
    let text = ui
        .painter()
        .layout_no_wrap(title.into(), FontId::proportional(12.), color);
    let count = match mark {
        Mark::Count(n) => Some(ui.painter().layout_no_wrap(
            n.to_string(),
            bold(9.),
            color.gamma_multiply(0.9),
        )),
        Mark::Tinted(n, tint) => Some(ui.painter().layout_no_wrap(n.to_string(), bold(9.), tint)),
        _ => None,
    };
    let extra = match (&count, mark) {
        (Some(galley), _) => galley.size().x + 2.,
        (None, Mark::Dot) => 7.,
        _ => 0.,
    };
    let (rect, response) = ui.allocate_exact_size(vec2(text.size().x + extra, 32.), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 4, LIFT);
    }
    let origin = pos2(rect.left(), rect.center().y - text.size().y / 2.);
    let title_end = origin.x + text.size().x;
    ui.painter().galley(origin, text, INK);
    if let Some(galley) = count {
        ui.painter()
            .galley(pos2(title_end + 2., origin.y - 3.), galley, INK);
    } else if mark == Mark::Dot {
        ui.painter().circle_filled(
            pos2(title_end + 4., origin.y + 2.),
            2.2,
            color.gamma_multiply(0.8),
        );
    }
    if selected {
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(2_f32, ACCENT),
        );
    }
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, title));
    response
}

#[derive(Clone, Copy)]
pub enum Icon {
    Menu = 0xeaeb,
    Home = 0xeac1,
    ChevronDown = 0xea5f,
    LayoutSidebar = 0xeada,
    LayoutRows = 0xead8,
    LayoutColumns = 0xead4,
    Box = 0xea45,
    Plus = 0xeb0b,
    Dots = 0xea95,
    Folder = 0xeaad,
    FolderPlus = 0xeaab,
    Search = 0xeb1c,
    Refresh = 0xeb13,
    ChevronRight = 0xea61,
    X = 0xeb55,
    Run = 0xec82,
    ShieldCheck = 0xeb22,
    ShieldOff = 0xecf8,
    Key = 0xeac7,
    AlertTriangle = 0xea06,
    Settings = 0xeb20,
    GitBranch = 0xeab2,
    DeviceFloppy = 0xeb62,
    ChevronsRight = 0xea65,
    Check = 0xea5e,
    Trash = 0xeb41,
    Send = 0xeb1e,
    World = 0xeb54,
    Terminal = 0xebef,
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Semibold".into()))
}

impl Icon {
    pub fn paint(self, ui: &Ui, center: Pos2, size: f32, color: Color32) {
        ui.painter().text(
            center,
            Align2::CENTER_CENTER,
            char::from_u32(self as u32).unwrap(),
            FontId::new(size, FontFamily::Name("Tabler".into())),
            color,
        );
    }

    pub fn button(self, ui: &mut Ui, tip: &str) -> Response {
        let (r, response) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
        if response.hovered() {
            ui.painter().rect_filled(r, 4, EDGE);
        }
        self.paint(
            ui,
            r.center(),
            16.,
            if response.hovered() { INK } else { MUTED },
        );
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), tip));
        response.on_hover_text(tip)
    }
}

pub fn flat(ui: &mut Ui, label: &str) -> Response {
    ui.add(Button::new(label).frame(false))
}

pub fn rule(ui: &Ui, rect: Rect) {
    ui.painter()
        .hline(rect.x_range(), rect.bottom(), Stroke::new(1_f32, EDGE));
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.label(egui::RichText::new(title).color(MUTED).size(11.).strong());
}

/// Bruno's InfoTip: an info-circle icon whose tooltip explains a field.
pub fn info_tip(ui: &mut Ui, text: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
    let color = if response.hovered() { INK } else { MUTED };
    let center = rect.center();
    ui.painter()
        .circle_stroke(center, 6., Stroke::new(1.2_f32, color));
    ui.painter().text(
        center + vec2(0., 0.5),
        Align2::CENTER_CENTER,
        "i",
        bold(9.),
        color,
    );
    response.on_hover_text(text)
}

/// The eye (shown) and eye-off (masked) icons of Bruno's secret toggle.
pub fn paint_eye(ui: &Ui, center: Pos2, size: f32, color: Color32, open: bool) {
    let stroke = Stroke::new(1.4_f32, color);
    let half = size * 0.45;
    let lift = size * 0.42;
    for dy in [-lift, lift] {
        ui.painter()
            .add(epaint::QuadraticBezierShape::from_points_stroke(
                [
                    center - vec2(half, 0.),
                    center + vec2(0., dy),
                    center + vec2(half, 0.),
                ],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
    }
    ui.painter().circle_stroke(center, size * 0.13, stroke);
    if !open {
        let reach = size * 0.4;
        ui.painter().line_segment(
            [center - vec2(reach, reach), center + vec2(reach, reach)],
            stroke,
        );
    }
}

/// A single-line secret input that starts masked, with Bruno's eye button
/// to show or hide the value. `id` names the field within the surrounding
/// ui, whose id already carries the tab or document being edited, so each
/// field instance keeps its own shown state and text cursor.
pub fn secret_edit(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    value: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    secret_edit_with(ui, id, value, hint, width, true)
}

/// A secret input whose value can be shown only while `revealable`; a
/// value that must never be echoed stays masked, with no eye button.
pub fn secret_edit_with(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    value: &mut String,
    hint: &str,
    width: f32,
    revealable: bool,
) -> Response {
    let id = ui.id().with(("secret", id));
    let mut shown = revealable && ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let response = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            let response = ui.add(
                TextEdit::singleline(value)
                    .id(id.with("input"))
                    .password(!shown)
                    .hint_text(hint)
                    .desired_width((width - 26.).max(60.)),
            );
            if revealable {
                let (rect, eye) = ui.allocate_exact_size(vec2(24., 22.), Sense::click());
                let color = if eye.hovered() { INK } else { MUTED };
                paint_eye(ui, rect.center(), 16., color, shown);
                let tip = if shown { "Hide secret" } else { "Show secret" };
                eye.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), tip));
                if eye.on_hover_text(tip).clicked() {
                    shown = !shown;
                }
            } else {
                ui.add_space(24.);
            }
            response
        })
        .inner;
    ui.data_mut(|d| d.insert_temp(id, shown));
    response
}

/// Icons that the bundled Tabler subset lacks, drawn with strokes in the
/// same weight as the font icons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyph {
    /// A database cylinder: collection environments.
    Database,
    Pencil,
    Copy,
    Brush,
    /// A circle with a slash: no color.
    Ban,
    /// A small tree: inherit variables from.
    Tree,
    ArrowUp,
    ArrowDown,
    /// An arrow out of a corner: open the source.
    External,
    /// An arrow down into a tray.
    Import,
    /// An arrow up out of a tray.
    Export,
    /// A page with a folded corner: a file.
    File,
    /// A circled check: passed.
    CircleCheck,
    /// A circled cross: failed.
    CircleX,
    /// Six dots: a drag handle.
    Grip,
    /// A pointed label with a punched hole: a tag.
    Tag,
    /// A filled square: stop.
    Stop,
}

pub fn paint_glyph(ui: &Ui, glyph: Glyph, center: Pos2, size: f32, color: Color32) {
    let painter = ui.painter();
    let stroke = Stroke::new((size / 11.).max(1.2), color);
    let s = size / 2.;
    match glyph {
        Glyph::Database => {
            let rx = s * 0.72;
            let ry = s * 0.28;
            let top = center.y - s * 0.62;
            let bottom = center.y + s * 0.62;
            painter.add(Shape::ellipse_stroke(
                pos2(center.x, top),
                vec2(rx, ry),
                stroke,
            ));
            for y in [center.y, bottom] {
                painter.add(epaint::QuadraticBezierShape::from_points_stroke(
                    [
                        pos2(center.x - rx, y),
                        pos2(center.x, y + ry * 2.),
                        pos2(center.x + rx, y),
                    ],
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ));
            }
            for x in [center.x - rx, center.x + rx] {
                painter.line_segment([pos2(x, top), pos2(x, bottom)], stroke);
            }
        }
        Glyph::Pencil => {
            let a = center + vec2(-s * 0.7, s * 0.7);
            let b = center + vec2(s * 0.45, -s * 0.45);
            let n = vec2(s * 0.2, s * 0.2);
            painter.line_segment([a + vec2(n.x, 0.), b + vec2(n.x, 0.)], stroke);
            painter.line_segment([a - vec2(0., n.y), b - vec2(0., n.y)], stroke);
            painter.line_segment([b + vec2(n.x, 0.), b - vec2(0., n.y)], stroke);
            painter.line_segment([a + vec2(n.x, 0.), a - vec2(0., n.y)], stroke);
            painter.line_segment(
                [b - vec2(s * 0.12, s * 0.33), b + vec2(s * 0.33, s * 0.12)],
                stroke,
            );
        }
        Glyph::Copy => {
            let r = s * 0.55;
            let back =
                Rect::from_center_size(center + vec2(s * 0.18, -s * 0.18), vec2(r * 2., r * 2.));
            let front = back.translate(vec2(-s * 0.36, s * 0.36));
            painter.rect_stroke(back, 2, stroke, StrokeKind::Middle);
            painter.rect_filled(front.expand(stroke.width), 2, ui.visuals().panel_fill);
            painter.rect_stroke(front, 2, stroke, StrokeKind::Middle);
        }
        Glyph::Brush => {
            let tip = center + vec2(-s * 0.55, s * 0.55);
            painter.line_segment(
                [
                    center + vec2(s * 0.75, -s * 0.75),
                    center + vec2(-s * 0.05, s * 0.05),
                ],
                stroke,
            );
            painter.circle_stroke(tip + vec2(s * 0.2, -s * 0.2), s * 0.3, stroke);
        }
        Glyph::Ban => {
            painter.circle_stroke(center, s * 0.8, stroke);
            let d = s * 0.8 * std::f32::consts::FRAC_1_SQRT_2;
            painter.line_segment([center + vec2(-d, -d), center + vec2(d, d)], stroke);
        }
        Glyph::Tree => {
            let root = center + vec2(0., -s * 0.6);
            let left = center + vec2(-s * 0.55, s * 0.55);
            let right = center + vec2(s * 0.55, s * 0.55);
            for p in [root, left, right] {
                painter.circle_stroke(p, s * 0.22, stroke);
            }
            let fork = center + vec2(0., 0.);
            painter.line_segment([root + vec2(0., s * 0.22), fork], stroke);
            painter.line_segment([fork, left - vec2(0., s * 0.22)], stroke);
            painter.line_segment([fork, right - vec2(0., s * 0.22)], stroke);
        }
        Glyph::ArrowUp | Glyph::ArrowDown => {
            let dir = if glyph == Glyph::ArrowUp { -1. } else { 1. };
            let tip = center + vec2(0., s * 0.6 * dir);
            painter.line_segment([center - vec2(0., s * 0.6 * dir), tip], stroke);
            painter.line_segment([tip, tip + vec2(-s * 0.45, -s * 0.45 * dir)], stroke);
            painter.line_segment([tip, tip + vec2(s * 0.45, -s * 0.45 * dir)], stroke);
        }
        Glyph::Import | Glyph::Export => {
            let dir = if glyph == Glyph::Import { 1. } else { -1. };
            let top = center.y - s * 0.75;
            let mid = center.y + s * 0.2;
            let (from, tip) = if dir > 0. { (top, mid) } else { (mid, top) };
            let x = center.x;
            painter.line_segment([pos2(x, from), pos2(x, tip)], stroke);
            let back = -s * 0.4 * dir;
            painter.line_segment([pos2(x, tip), pos2(x - s * 0.4, tip + back)], stroke);
            painter.line_segment([pos2(x, tip), pos2(x + s * 0.4, tip + back)], stroke);
            let base = center.y + s * 0.75;
            painter.line(
                vec![
                    pos2(center.x - s * 0.8, center.y + s * 0.3),
                    pos2(center.x - s * 0.8, base),
                    pos2(center.x + s * 0.8, base),
                    pos2(center.x + s * 0.8, center.y + s * 0.3),
                ],
                stroke,
            );
        }
        Glyph::File => {
            let (l, r) = (center.x - s * 0.6, center.x + s * 0.6);
            let (t, b) = (center.y - s * 0.8, center.y + s * 0.8);
            let fold = s * 0.45;
            painter.line(
                vec![
                    pos2(r - fold, t),
                    pos2(l, t),
                    pos2(l, b),
                    pos2(r, b),
                    pos2(r, t + fold),
                    pos2(r - fold, t),
                    pos2(r - fold, t + fold),
                    pos2(r, t + fold),
                ],
                stroke,
            );
        }
        Glyph::External => {
            let a = center + vec2(-s * 0.5, s * 0.5);
            let b = center + vec2(s * 0.55, -s * 0.55);
            painter.line_segment([a, b], stroke);
            painter.line_segment([b, b + vec2(-s * 0.6, 0.)], stroke);
            painter.line_segment([b, b + vec2(0., s * 0.6)], stroke);
        }
        Glyph::CircleCheck => {
            painter.circle_stroke(center, s * 0.8, stroke);
            let d = s * 0.34;
            painter.line(
                vec![
                    center + vec2(-d, 0.),
                    center + vec2(-d * 0.25, d * 0.75),
                    center + vec2(d, -d * 0.7),
                ],
                stroke,
            );
        }
        Glyph::CircleX => {
            painter.circle_stroke(center, s * 0.8, stroke);
            let d = s * 0.32;
            painter.line_segment([center + vec2(-d, -d), center + vec2(d, d)], stroke);
            painter.line_segment([center + vec2(-d, d), center + vec2(d, -d)], stroke);
        }
        Glyph::Grip => {
            for dx in [-0.25, 0.25] {
                for dy in [-0.45, 0., 0.45] {
                    painter.circle_filled(center + vec2(s * dx, s * dy), s * 0.12, color);
                }
            }
        }
        Glyph::Tag => {
            let stroke = Stroke::new((size / 11.).max(1.1), color);
            painter.add(Shape::closed_line(
                vec![
                    center + vec2(-s * 0.8, -s * 0.8),
                    center + vec2(s * 0.1, -s * 0.8),
                    center + vec2(s * 0.9, 0.),
                    center + vec2(s * 0.1, s * 0.8),
                    center + vec2(-s * 0.8, s * 0.8),
                ],
                stroke,
            ));
            painter.circle_stroke(center + vec2(-s * 0.35, -s * 0.35), s * 0.15, stroke);
        }
        Glyph::Stop => {
            let side = size * 0.9;
            painter.rect_filled(
                Rect::from_center_size(center, vec2(side, side)),
                size / 6.,
                color,
            );
        }
    }
}

/// A square icon button with a drawn glyph, like `Icon::button`.
pub fn glyph_button(ui: &mut Ui, glyph: Glyph, tip: &str) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(r, 4, EDGE);
    }
    let color = if !ui.is_enabled() {
        EDGE
    } else if response.hovered() {
        INK
    } else {
        MUTED
    };
    paint_glyph(ui, glyph, r.center(), 15., color);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), tip));
    response.on_hover_text(tip)
}

/// Bruno's ColorBadge: a filled dot, or nothing for no color.
pub fn color_dot(ui: &Ui, center: Pos2, size: f32, color: Option<Color32>) {
    if let Some(color) = color {
        ui.painter().circle_filled(center, size / 2., color);
    }
}

/// An environment color as an egui color, if it is a usable hex color.
pub fn env_color(color: Option<&str>) -> Option<Color32> {
    let [r, g, b] = parse_hex(color?)?;
    Some(Color32::from_rgb(r, g, b))
}

/// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` as red, green and blue.
pub fn parse_hex(color: &str) -> Option<[u8; 3]> {
    let hex = color.trim().strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok();
    let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    match hex.len() {
        3 | 4 => Some([digit(0)? * 17, digit(1)? * 17, digit(2)? * 17]),
        6 | 8 => Some([pair(0)?, pair(2)?, pair(4)?]),
        _ => None,
    }
}

/// Bruno's dropdown trigger: the current choice with a chevron. A framed
/// trigger looks like a text box; an unframed one is accent text.
pub fn dropdown(ui: &mut Ui, label: &str, width: f32, framed: bool) -> Response {
    let color = if framed { INK } else { ACCENT };
    let galley = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::proportional(13.), color);
    let width = width.max(galley.size().x + if framed { 34. } else { 18. });
    let (rect, response) = ui.allocate_exact_size(vec2(width, 28.), Sense::click());
    if framed {
        ui.painter().rect(
            rect,
            5,
            if response.hovered() { RAIL } else { BG },
            Stroke::new(1_f32, EDGE),
            StrokeKind::Inside,
        );
    }
    let left = if framed {
        rect.left() + 9.
    } else {
        rect.left()
    };
    ui.painter().galley(
        pos2(left, rect.center().y - galley.size().y / 2.),
        galley.clone(),
        color,
    );
    let chevron = if framed {
        pos2(rect.right() - 13., rect.center().y)
    } else {
        pos2(left + galley.size().x + 9., rect.center().y)
    };
    Icon::ChevronDown.paint(ui, chevron, 13., if framed { MUTED } else { color });
    response.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, ui.is_enabled(), label));
    response
}
