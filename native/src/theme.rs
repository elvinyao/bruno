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

pub fn tab(ui: &mut Ui, title: &str, selected: bool) -> Response {
    let text = ui.painter().layout_no_wrap(
        title.into(),
        FontId::proportional(12.),
        if selected { INK } else { MUTED },
    );
    let (rect, response) = ui.allocate_exact_size(vec2(text.size().x, 32.), Sense::click());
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
