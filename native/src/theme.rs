use eframe::egui::{self, *};

pub const BG: Color32 = Color32::from_rgb(24, 26, 31);
pub const RAIL: Color32 = Color32::from_rgb(19, 21, 25);
pub const LIFT: Color32 = Color32::from_rgb(36, 40, 47);
pub const EDGE: Color32 = Color32::from_rgb(49, 53, 62);
pub const INK: Color32 = Color32::from_rgb(230, 233, 238);
pub const MUTED: Color32 = Color32::from_rgb(157, 166, 181);
pub const ACCENT: Color32 = Color32::from_rgb(255, 161, 83);
pub const GREEN: Color32 = Color32::from_rgb(108, 214, 174);
pub const RED: Color32 = Color32::from_rgb(255, 131, 132);
pub const BLUE: Color32 = Color32::from_rgb(131, 186, 255);

pub fn install(ctx: &Context) {
    let mut style = Style {
        visuals: Visuals::dark(),
        ..Default::default()
    };
    let v = &mut style.visuals;
    v.panel_fill = BG;
    v.window_fill = LIFT;
    v.extreme_bg_color = RAIL;
    v.widgets.noninteractive.fg_stroke.color = INK;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, EDGE);
    v.widgets.inactive.weak_bg_fill = LIFT;
    v.widgets.hovered.weak_bg_fill = EDGE;
    v.selection.bg_fill = Color32::from_rgb(62, 78, 101);
    v.selection.stroke = Stroke::new(1_f32, ACCENT);
    style.spacing.item_spacing = vec2(6., 6.);
    style.spacing.button_padding = vec2(10., 6.);
    style.spacing.interact_size.y = 26.;
    style.spacing.combo_width = 94.;
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(14.));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(13.));
    ctx.set_style(style);

    let mut fonts = FontDefinitions::default();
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
        ctx.set_fonts(fonts);
    }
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
        [82., 31.],
        Button::new(RichText::new(label).strong().color(RAIL))
            .fill(ACCENT)
            .corner_radius(5),
    )
}

pub fn tab(ui: &mut Ui, title: &str, selected: bool) -> Response {
    let text = ui.painter().layout_no_wrap(
        title.into(),
        FontId::proportional(13.),
        if selected { INK } else { MUTED },
    );
    let (rect, response) = ui.allocate_exact_size(vec2(text.size().x + 18., 32.), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 4, LIFT);
    }
    ui.painter()
        .galley(rect.center() - text.size() / 2., text, INK);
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

pub fn mark(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(26., 26.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(r, 7, ACCENT);
    for y in [8., 16.] {
        painter.circle_filled(r.min + vec2(14., y + 1.), 5.2, RAIL);
        painter.circle_filled(r.min + vec2(14., y + 1.), 2.1, ACCENT);
    }
    painter.rect_filled(
        Rect::from_min_size(r.min + vec2(7., 5.), vec2(4., 16.)),
        1,
        RAIL,
    );
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.label(egui::RichText::new(title).color(MUTED).size(11.).strong());
}
