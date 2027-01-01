use crate::palettes::{Mode, Palette, Theme, THEMES};
use eframe::egui::{self, *};
use std::cell::Cell;

pub const LOGO: &[u8] = include_bytes!("../assets/bruno.rgba");

thread_local! {
    /// The palette the UI thread paints with. Per thread, so egui's thread
    /// and each test see their own theme.
    static PALETTE: Cell<Palette> = const { Cell::new(THEMES[0].palette) };
}

thread_local! {
    static FONTS: Cell<u64> = const { Cell::new(0) };
    /// Counts palette changes, so cached layouts know to colour again.
    static PALETTES: Cell<u64> = const { Cell::new(0) };
}

/// Counts theme changes on this thread: every colour a layout uses comes
/// from the palette, so this stands for all of them in a cache key.
pub fn palette_generation() -> u64 {
    PALETTES.with(Cell::get)
}

/// Counts font changes, so cached text layouts know to lay out again.
pub fn fonts_generation() -> u64 {
    FONTS.with(Cell::get)
}

/// Whether egui's font loader (ab_glyph) can read `data`; it panics on a
/// file it cannot.
pub fn valid_font(data: &[u8]) -> bool {
    ab_glyph::FontRef::try_from_slice_and_index(data, 0).is_ok()
}

/// Replaces the fonts from the next frame on.
pub fn set_fonts(ctx: &Context, code: Option<(String, Vec<u8>)>) {
    FONTS.with(|n| n.set(n.get() + 1));
    ctx.set_fonts(fonts(code));
}

/// The active theme's colours.
pub fn palette() -> Palette {
    PALETTE.with(Cell::get)
}

/// Makes `palette` the one every accessor below returns on this thread.
pub fn set_palette(palette: Palette) {
    PALETTE.with(|cell| {
        if cell.get() != palette {
            PALETTES.with(|n| n.set(n.get() + 1));
        }
        cell.set(palette);
    });
}

macro_rules! tokens {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {
        $( $(#[$doc])* pub fn $name() -> Color32 { PALETTE.with(|p| p.get().$name) } )*
    };
}

tokens!(
    /// The page background.
    bg,
    /// The sidebar, toolbar and status bar.
    rail,
    /// Raised fills and hovers.
    lift,
    /// Hairlines and borders.
    edge,
    /// Body text.
    ink,
    /// Secondary text.
    muted,
    /// Bruno's brand colour.
    accent,
    green,
    red,
    blue,
    warning,
    placeholder,
);

/// The text-on-accent colour of primary buttons
/// (`button2.color.primary.text`).
pub fn on_accent() -> Color32 {
    palette().on_accent
}

/// `color` laid over the page background at `alpha` (0–1).
pub fn tint(color: Color32, alpha: f32) -> Color32 {
    bg().lerp_to_gamma(color, alpha)
}

/// egui's style for a palette: Bruno's spacing and text sizes with the
/// theme's colours, starting from egui's light or dark visuals.
pub fn style_for(palette: &Palette, mode: Mode, code_size: f32) -> Style {
    let mut style = Style {
        visuals: match mode {
            Mode::Light => Visuals::light(),
            Mode::Dark => Visuals::dark(),
        },
        ..Default::default()
    };
    let p = palette;
    let v = &mut style.visuals;
    v.panel_fill = p.bg;
    v.window_fill = p.modal_bg;
    v.window_stroke = Stroke::new(1_f32, p.edge);
    v.override_text_color = Some(p.ink);
    v.hyperlink_color = p.blue;
    v.faint_bg_color = p.rail;
    v.extreme_bg_color = p.input_bg;
    v.code_bg_color = p.lift;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.red;
    v.widgets.noninteractive.fg_stroke.color = p.ink;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, p.edge);
    v.widgets.noninteractive.bg_fill = p.bg;
    v.widgets.noninteractive.weak_bg_fill = p.bg;
    v.widgets.inactive.bg_stroke = Stroke::new(1_f32, p.edge);
    v.widgets.inactive.weak_bg_fill = p.lift;
    v.widgets.inactive.bg_fill = p.lift;
    v.widgets.inactive.fg_stroke.color = p.ink;
    v.widgets.hovered.bg_stroke = Stroke::new(1_f32, p.edge_strong);
    v.widgets.hovered.weak_bg_fill = p.edge;
    v.widgets.hovered.bg_fill = p.surface1;
    v.widgets.hovered.fg_stroke.color = p.ink;
    v.widgets.active.weak_bg_fill = p.surface2;
    v.widgets.active.bg_fill = p.surface2;
    v.widgets.active.fg_stroke.color = p.ink;
    v.widgets.open.weak_bg_fill = p.surface1;
    v.widgets.open.bg_fill = p.surface1;
    v.selection.bg_fill = p.bg.lerp_to_gamma(p.blue, 0.22);
    v.selection.stroke = Stroke::new(1_f32, p.blue);
    style.spacing.item_spacing = vec2(6., 6.);
    style.spacing.button_padding = vec2(8., 4.);
    style.spacing.interact_size.y = 22.;
    style.spacing.combo_width = 94.;
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(13.));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(code_size));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(12.));
    style
}

/// Paints with `theme` from the next frame on, whichever of egui's light
/// and dark styles is current.
pub fn apply(ctx: &Context, theme: &Theme, code_size: f32) {
    let p = theme.palette;
    set_palette(p);
    bruno_git::set_colors(git_colors(&p));
    let style = std::sync::Arc::new(style_for(&p, theme.mode, code_size));
    ctx.set_style_of(egui::Theme::Light, style.clone());
    ctx.set_style_of(egui::Theme::Dark, style);
}

/// The Git panel's colours for a palette.
pub fn git_colors(p: &Palette) -> bruno_git::Colors {
    bruno_git::Colors {
        bg: p.bg,
        sidebar: p.rail,
        line: p.edge,
        muted: p.muted,
        ink: p.ink,
        accent: p.accent,
        on_accent: p.on_accent,
        green: p.green,
        red: p.red,
        blue: p.blue,
    }
}

/// Bruno's light theme and fonts, before preferences are read.
pub fn install(ctx: &Context) {
    apply(ctx, &THEMES[0], 13.);
    ctx.set_fonts(fonts(None));
}

/// Bruno Native's fonts; `code` replaces the monospace face of code editors.
pub fn fonts(code: Option<(String, Vec<u8>)>) -> FontDefinitions {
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
    if let Some(bytes) = paths
        .iter()
        .find_map(|p| std::fs::read(p).ok().filter(|bytes| valid_font(bytes)))
    {
        fonts
            .font_data
            .insert("cjk".into(), FontData::from_owned(bytes).into());
        for family in fonts.families.values_mut() {
            family.push("cjk".into());
        }
    }
    // egui panics on a file it cannot read as a font: such a file keeps
    // the bundled code font.
    if let Some((name, data)) = code.filter(|(_, data)| valid_font(data)) {
        fonts
            .font_data
            .insert(name.clone(), FontData::from_owned(data).into());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, name);
    }
    fonts
}

/// Bruno's request method colours (`request.methods`).
pub fn method_color(method: &str) -> Color32 {
    let p = palette();
    match method.to_ascii_uppercase().as_str() {
        "GET" => p.get,
        "POST" => p.post,
        "PUT" => p.put,
        "DELETE" => p.delete,
        "PATCH" => p.patch,
        "OPTIONS" => p.options,
        "HEAD" => p.head,
        _ => p.muted,
    }
}

/// A dialog's filled primary button (Bruno's `button2` primary): accent
/// fill, the theme's text on it.
pub fn primary_fill(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).color(on_accent()).strong())
        .fill(accent())
        .stroke(Stroke::NONE)
        .corner_radius(4)
}

/// A dialog's filled danger button.
pub fn danger_fill(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).color(on_accent()).strong())
        .fill(red())
        .stroke(Stroke::NONE)
        .corner_radius(4)
}

pub fn primary(ui: &mut Ui, label: &str) -> Response {
    ui.add_sized(
        [if label.len() > 6 { 94. } else { 66. }, 34.],
        Button::new(RichText::new(label).color(on_accent()))
            .fill(accent())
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
    let color = if selected { ink() } else { muted() };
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
        ui.painter().rect_filled(rect, 4, lift());
    }
    let origin = pos2(rect.left(), rect.center().y - text.size().y / 2.);
    let title_end = origin.x + text.size().x;
    ui.painter().galley(origin, text, ink());
    if let Some(galley) = count {
        ui.painter()
            .galley(pos2(title_end + 2., origin.y - 3.), galley, ink());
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
            Stroke::new(2_f32, accent()),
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
    File = 0xeaa4,
    FolderPlus = 0xeaab,
    Search = 0xeb1c,
    Refresh = 0xeb13,
    ChevronRight = 0xea61,
    ChevronLeft = 0xea60,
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
            ui.painter().rect_filled(r, 4, edge());
        }
        self.paint(
            ui,
            r.center(),
            16.,
            if response.hovered() { ink() } else { muted() },
        );
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), tip));
        response.on_hover_text(tip)
    }
}

/// The head of Bruno's unsaved-changes modals: the warning triangle
/// (`icon` px in a box 2 px larger) and "Hold on..".
pub fn hold_on(ui: &mut Ui, icon: f32, color: Color32) {
    ui.horizontal(|ui| {
        let pos = ui.allocate_space(vec2(icon + 2., icon + 2.)).1.center();
        Icon::AlertTriangle.paint(ui, pos, icon, color);
        ui.label(RichText::new("Hold on..").size(17.).strong());
    });
}

/// How a keycap looks where it is shown: Bruno's `.keycap` boxes differ
/// in size and colour between the menus, Preferences and the search
/// footer.
#[derive(Clone, Copy)]
pub struct KeycapStyle {
    pub font: f32,
    /// Added to the label's width.
    pub pad: f32,
    /// The box's height, and its least width.
    pub size: f32,
    pub radius: u8,
    pub fill: fn() -> Color32,
    pub text: fn() -> Color32,
}

impl KeycapStyle {
    /// Menus and hints (Bruno's `.keycap`).
    pub const SMALL: Self = Self {
        font: 10.,
        pad: 4.,
        size: 20.,
        radius: 3,
        fill: bg,
        text: ink,
    };
    /// Preferences > Keybindings.
    pub const TABLE: Self = Self {
        font: 12.,
        pad: 12.,
        size: 22.,
        radius: 4,
        fill: rail,
        text: ink,
    };
    /// The global search's footer hints.
    pub const HINT: Self = Self {
        font: 11.,
        pad: 8.,
        size: 18.,
        radius: 4,
        fill: transparent,
        text: muted,
    };
}

fn transparent() -> Color32 {
    Color32::TRANSPARENT
}

/// One keycap's box for `label` at `rect`'s size: [`keycap_size`] gives
/// it; `label` None leaves the box empty (the caller draws a glyph).
pub fn paint_keycap(ui: &Ui, rect: Rect, label: Option<&str>, style: KeycapStyle) {
    let painter = ui.painter();
    painter.rect(
        rect,
        style.radius,
        (style.fill)(),
        Stroke::new(1_f32, edge()),
        StrokeKind::Inside,
    );
    if let Some(label) = label {
        let galley = painter.layout_no_wrap(
            label.to_owned(),
            FontId::proportional(style.font),
            (style.text)(),
        );
        painter.galley(rect.center() - galley.size() / 2., galley, (style.text)());
    }
}

/// The size of a keycap for `label`.
pub fn keycap_size(ui: &Ui, label: &str, style: KeycapStyle) -> Vec2 {
    let width = ui
        .painter()
        .layout_no_wrap(
            label.to_owned(),
            FontId::proportional(style.font),
            (style.text)(),
        )
        .size()
        .x;
    vec2((width + style.pad).max(style.size), style.size)
}

/// One keycap laid out in `ui`.
pub fn keycap(ui: &mut Ui, label: &str, style: KeycapStyle) -> Response {
    let size = keycap_size(ui, label, style);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    paint_keycap(ui, rect, Some(label), style);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, label));
    response
}

/// Bruno's `.keycap`: each key in a small bordered box, 3 px apart.
pub fn keycaps(ui: &mut Ui, keys: &[String]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.;
        for key in keys {
            keycap(ui, key, KeycapStyle::SMALL);
        }
    });
}

pub fn flat(ui: &mut Ui, label: &str) -> Response {
    ui.add(Button::new(label).frame(false))
}

pub fn rule(ui: &Ui, rect: Rect) {
    ui.painter()
        .hline(rect.x_range(), rect.bottom(), Stroke::new(1_f32, edge()));
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.label(egui::RichText::new(title).color(muted()).size(11.).strong());
}

/// Bruno's InfoTip: an info-circle icon whose tooltip explains a field.
pub fn info_tip(ui: &mut Ui, text: &str) -> Response {
    info_icon(ui, Sense::hover()).on_hover_text(text)
}

/// The circled "i" of Bruno's info tips, without its text.
pub fn info_icon(ui: &mut Ui, sense: Sense) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(16., 16.), sense);
    let color = if response.hovered() { ink() } else { muted() };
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
    response
}

/// Bruno's ExampleIcon: a rounded square holding an "E".
pub fn paint_example_icon(ui: &Ui, center: Pos2, size: f32, color: Color32) {
    let s = size / 16.;
    let p = |x: f32, y: f32| center + vec2((x - 8.) * s, (y - 8.) * s);
    let stroke = Stroke::new(1_f32, color);
    let painter = ui.painter();
    painter.rect_stroke(
        Rect::from_min_max(p(2.67, 2.67), p(13.33, 13.33)),
        1.,
        stroke,
        StrokeKind::Middle,
    );
    painter.line(
        vec![p(9.33, 5.33), p(6.67, 5.33), p(6.67, 10.67), p(9.33, 10.67)],
        stroke,
    );
    painter.line_segment([p(9.33, 8.), p(6.67, 8.)], stroke);
}

/// Tabler's bookmark: Bruno's "Save current response as example".
pub fn paint_bookmark(ui: &Ui, center: Pos2, size: f32, color: Color32) {
    let s = size / 24.;
    let p = |x: f32, y: f32| center + vec2((x - 12.) * s, (y - 12.) * s);
    ui.painter().add(Shape::closed_line(
        vec![p(7., 4.), p(17., 4.), p(17., 20.), p(12., 17.), p(7., 20.)],
        Stroke::new(1.6_f32, color),
    ));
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
    secret_field(ui, id, value, hint, width, revealable, true)
}

/// Draws the sensitive field warning after a secret field's value.
static SENSITIVE_HINT: std::sync::OnceLock<fn(&mut Ui, &mut String) -> bool> =
    std::sync::OnceLock::new();

/// Set what secret fields draw after their value (once, at start).
pub fn set_sensitive_hint(hint: fn(&mut Ui, &mut String) -> bool) {
    let _ = SENSITIVE_HINT.set(hint);
}

/// A masked field that Bruno does not count as sensitive (no warning).
pub fn masked_edit(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    value: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    secret_field(ui, id, value, hint, width, true, false)
}

fn secret_field(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    value: &mut String,
    hint: &str,
    width: f32,
    revealable: bool,
    sensitive: bool,
) -> Response {
    let id = ui.id().with(("secret", id));
    let mut shown = revealable && ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let response = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            let mut response = ui.add(
                TextEdit::singleline(value)
                    .id(id.with("input"))
                    .password(!shown)
                    .hint_text(hint)
                    .desired_width((width - 26.).max(60.)),
            );
            if revealable {
                let (rect, eye) = ui.allocate_exact_size(vec2(24., 22.), Sense::click());
                let color = if eye.hovered() { ink() } else { muted() };
                paint_eye(ui, rect.center(), 16., color, shown);
                let tip = if shown { "Hide secret" } else { "Show secret" };
                eye.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), tip));
                if eye.on_hover_text(tip).clicked() {
                    shown = !shown;
                }
            } else {
                ui.add_space(24.);
            }
            // Bruno's SensitiveFieldWarning beside a secret field.
            if let Some(hint) = SENSITIVE_HINT.get().filter(|_| sensitive) {
                if hint(ui, value) {
                    response.mark_changed();
                }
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
    /// A painter's palette: themes.
    Palette,
    /// A screen on a stand: display, or follow the system.
    Monitor,
    /// A person in a circle.
    User,
    /// A certificate with a seal.
    Certificate,
    Keyboard,
    /// A circled question mark: support.
    Help,
    /// A boxed B: beta features.
    Beta,
    Sun,
    Moon,
    /// A circular arrow: reset.
    Reload,
    Lock,
    /// An open book: documentation.
    Book,
    /// An arrow up onto a line: choose a file.
    Upload,
    /// A megaphone: report issues.
    Speaker,
    /// A to Z beside a down arrow: Sort A-Z.
    SortAscending,
    /// Z to A beside a down arrow: Sort Z-A.
    SortDescending,
    /// An up and a down arrow: clear the sort.
    ArrowsSort,
    /// A circled exclamation mark: not defined.
    AlertCircle,
    /// A lightning bolt: runtime variables.
    Bolt,
    /// `(x)`: variables.
    Variable,
    /// Two arrows out to opposite corners: expand.
    ArrowsDiagonal,
    /// An arrow pointing left: back.
    ChevronLeft,
    /// A round head with two ears: GitHub.
    Github,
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
        Glyph::SortAscending | Glyph::SortDescending => {
            let (top, bottom) = if glyph == Glyph::SortAscending {
                ("A", "Z")
            } else {
                ("Z", "A")
            };
            let font = FontId::proportional(size * 0.5);
            let x = center.x - s * 0.35;
            painter.text(
                pos2(x, center.y - s * 0.45),
                Align2::CENTER_CENTER,
                top,
                font.clone(),
                color,
            );
            painter.text(
                pos2(x, center.y + s * 0.45),
                Align2::CENTER_CENTER,
                bottom,
                font,
                color,
            );
            let ax = center.x + s * 0.45;
            let tip = pos2(ax, center.y + s * 0.8);
            painter.line_segment([pos2(ax, center.y - s * 0.8), tip], stroke);
            painter.line_segment([tip, tip + vec2(-s * 0.3, -s * 0.3)], stroke);
            painter.line_segment([tip, tip + vec2(s * 0.3, -s * 0.3)], stroke);
        }
        Glyph::ArrowsSort => {
            for (x, dir) in [(center.x - s * 0.35, -1.), (center.x + s * 0.35, 1.)] {
                let tip = pos2(x, center.y + s * 0.7 * dir);
                painter.line_segment([pos2(x, center.y - s * 0.7 * dir), tip], stroke);
                painter.line_segment([tip, tip + vec2(-s * 0.3, -s * 0.3 * dir)], stroke);
                painter.line_segment([tip, tip + vec2(s * 0.3, -s * 0.3 * dir)], stroke);
            }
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
        Glyph::Palette => {
            painter.circle_stroke(center, s * 0.8, stroke);
            for (dx, dy) in [(-0.35, -0.2), (0.0, -0.45), (0.35, -0.2)] {
                painter.circle_filled(center + vec2(s * dx, s * dy), s * 0.11, color);
            }
            painter.circle_filled(center + vec2(s * 0.25, s * 0.35), s * 0.17, color);
        }
        Glyph::Monitor => {
            let screen =
                Rect::from_center_size(center - vec2(0., s * 0.15), vec2(s * 1.7, s * 1.15));
            painter.rect_stroke(screen, 2, stroke, StrokeKind::Middle);
            let base = center.y + s * 0.8;
            painter.line_segment(
                [pos2(center.x, screen.bottom()), pos2(center.x, base)],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(center.x - s * 0.45, base),
                    pos2(center.x + s * 0.45, base),
                ],
                stroke,
            );
        }
        Glyph::User => {
            painter.circle_stroke(center, s * 0.85, stroke);
            painter.circle_stroke(center - vec2(0., s * 0.22), s * 0.28, stroke);
            painter.add(epaint::QuadraticBezierShape::from_points_stroke(
                [
                    center + vec2(-s * 0.5, s * 0.62),
                    center + vec2(0., s * 0.05),
                    center + vec2(s * 0.5, s * 0.62),
                ],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
        }
        Glyph::Certificate => {
            let page =
                Rect::from_center_size(center - vec2(s * 0.12, s * 0.1), vec2(s * 1.4, s * 1.4));
            painter.rect_stroke(page, 2, stroke, StrokeKind::Middle);
            painter.line_segment(
                [
                    page.left_top() + vec2(s * 0.3, s * 0.35),
                    page.right_top() + vec2(-s * 0.3, s * 0.35),
                ],
                stroke,
            );
            let seal = page.right_bottom() - vec2(s * 0.05, s * 0.05);
            painter.circle_filled(seal, s * 0.34, ui.visuals().panel_fill);
            painter.circle_stroke(seal, s * 0.26, stroke);
        }
        Glyph::Keyboard => {
            let body = Rect::from_center_size(center, vec2(s * 1.8, s * 1.15));
            painter.rect_stroke(body, 2, stroke, StrokeKind::Middle);
            for row in [-0.2, 0.08] {
                for col in [-0.55, -0.18, 0.18, 0.55] {
                    painter.circle_filled(center + vec2(s * col, s * row), s * 0.07, color);
                }
            }
            painter.line_segment(
                [
                    center + vec2(-s * 0.4, s * 0.35),
                    center + vec2(s * 0.4, s * 0.35),
                ],
                stroke,
            );
        }
        Glyph::Help => {
            painter.circle_stroke(center, s * 0.8, stroke);
            painter.text(
                center + vec2(0., s * 0.02),
                Align2::CENTER_CENTER,
                "?",
                bold(size * 0.62),
                color,
            );
        }
        Glyph::Beta => {
            painter.rect_stroke(
                Rect::from_center_size(center, vec2(s * 1.6, s * 1.6)),
                3,
                stroke,
                StrokeKind::Middle,
            );
            painter.text(
                center + vec2(0., s * 0.02),
                Align2::CENTER_CENTER,
                "B",
                bold(size * 0.6),
                color,
            );
        }
        Glyph::Sun => {
            painter.circle_stroke(center, s * 0.35, stroke);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let d = vec2(a.cos(), a.sin());
                painter.line_segment([center + d * s * 0.58, center + d * s * 0.85], stroke);
            }
        }
        Glyph::Moon => {
            painter.circle_filled(center, s * 0.72, color);
            painter.circle_filled(
                center + vec2(s * 0.38, -s * 0.3),
                s * 0.62,
                ui.visuals().panel_fill,
            );
        }
        Glyph::Reload => {
            let r = s * 0.7;
            let points: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let a = -0.6 + i as f32 / 20. * 5.2;
                    center + vec2(a.cos(), a.sin()) * r
                })
                .collect();
            let end = *points.last().unwrap();
            painter.line(points, stroke);
            painter.line_segment([end, end + vec2(s * 0.35, -s * 0.05)], stroke);
            painter.line_segment([end, end + vec2(s * 0.05, s * 0.35)], stroke);
        }
        Glyph::Lock => {
            let body = Rect::from_center_size(center + vec2(0., s * 0.3), vec2(s * 1.3, s * 0.95));
            painter.rect_stroke(body, 2, stroke, StrokeKind::Middle);
            painter.add(epaint::CubicBezierShape::from_points_stroke(
                [
                    pos2(center.x - s * 0.4, body.top()),
                    pos2(center.x - s * 0.4, center.y - s * 0.9),
                    pos2(center.x + s * 0.4, center.y - s * 0.9),
                    pos2(center.x + s * 0.4, body.top()),
                ],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
        }
        Glyph::Book => {
            let (t, b) = (center.y - s * 0.6, center.y + s * 0.65);
            for side in [-1., 1.] {
                painter.line(
                    vec![
                        pos2(center.x, t + s * 0.1),
                        pos2(center.x + side * s * 0.8, t),
                        pos2(center.x + side * s * 0.8, b - s * 0.1),
                        pos2(center.x, b),
                    ],
                    stroke,
                );
            }
            painter.line_segment([pos2(center.x, t + s * 0.1), pos2(center.x, b)], stroke);
        }
        Glyph::Upload => {
            let tip = center - vec2(0., s * 0.7);
            painter.line_segment([tip, center + vec2(0., s * 0.35)], stroke);
            painter.line_segment([tip, tip + vec2(-s * 0.4, s * 0.4)], stroke);
            painter.line_segment([tip, tip + vec2(s * 0.4, s * 0.4)], stroke);
            painter.line_segment(
                [
                    center + vec2(-s * 0.75, s * 0.75),
                    center + vec2(s * 0.75, s * 0.75),
                ],
                stroke,
            );
        }
        Glyph::Speaker => {
            painter.add(Shape::closed_line(
                vec![
                    center + vec2(-s * 0.8, -s * 0.25),
                    center + vec2(-s * 0.3, -s * 0.25),
                    center + vec2(s * 0.6, -s * 0.75),
                    center + vec2(s * 0.6, s * 0.75),
                    center + vec2(-s * 0.3, s * 0.25),
                    center + vec2(-s * 0.8, s * 0.25),
                ],
                stroke,
            ));
            painter.line_segment(
                [
                    center + vec2(-s * 0.5, s * 0.25),
                    center + vec2(-s * 0.35, s * 0.8),
                ],
                stroke,
            );
        }
        Glyph::AlertCircle => {
            painter.circle_stroke(center, s * 0.8, stroke);
            painter.line_segment(
                [center - vec2(0., s * 0.4), center + vec2(0., s * 0.08)],
                stroke,
            );
            painter.circle_filled(center + vec2(0., s * 0.38), stroke.width * 0.7, color);
        }
        Glyph::Bolt => {
            painter.add(Shape::closed_line(
                vec![
                    center + vec2(s * 0.15, -s * 0.85),
                    center + vec2(-s * 0.55, s * 0.1),
                    center + vec2(-s * 0.02, s * 0.1),
                    center + vec2(-s * 0.15, s * 0.85),
                    center + vec2(s * 0.55, -s * 0.1),
                    center + vec2(s * 0.02, -s * 0.1),
                ],
                stroke,
            ));
        }
        Glyph::Variable => {
            for side in [-1., 1.] {
                painter.add(epaint::QuadraticBezierShape::from_points_stroke(
                    [
                        center + vec2(side * s * 0.55, -s * 0.8),
                        center + vec2(side * s * 0.95, 0.),
                        center + vec2(side * s * 0.55, s * 0.8),
                    ],
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ));
            }
            let r = s * 0.28;
            painter.line_segment([center + vec2(-r, -r), center + vec2(r, r)], stroke);
            painter.line_segment([center + vec2(-r, r), center + vec2(r, -r)], stroke);
        }
        Glyph::ArrowsDiagonal => {
            let a = center + vec2(-s * 0.7, s * 0.7);
            let b = center + vec2(s * 0.7, -s * 0.7);
            painter.line_segment([a, b], stroke);
            let h = s * 0.45;
            painter.line_segment([b, b + vec2(-h, 0.)], stroke);
            painter.line_segment([b, b + vec2(0., h)], stroke);
            painter.line_segment([a, a + vec2(h, 0.)], stroke);
            painter.line_segment([a, a + vec2(0., -h)], stroke);
        }
        Glyph::Github => {
            let r = s * 0.62;
            let head = center + vec2(0., s * 0.08);
            painter.circle_stroke(head, r, stroke);
            for side in [-1., 1.] {
                painter.line(
                    vec![
                        head + vec2(side * r * 0.75, -r * 0.6),
                        head + vec2(side * r * 0.8, -r * 1.25),
                        head + vec2(side * r * 0.25, -r * 0.95),
                    ],
                    stroke,
                );
            }
            painter.line_segment(
                [head + vec2(-r * 0.2, r), head + vec2(-r * 0.2, r * 1.35)],
                stroke,
            );
        }
        Glyph::ChevronLeft => {
            painter.line(
                vec![
                    center + vec2(s * 0.25, -s * 0.5),
                    center + vec2(-s * 0.25, 0.),
                    center + vec2(s * 0.25, s * 0.5),
                ],
                stroke,
            );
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

impl Glyph {
    pub fn paint_in(self, ui: &Ui, center: Pos2, size: f32, color: Color32) {
        paint_glyph(ui, self, center, size, color);
    }
}

/// A square icon button with a drawn glyph, like `Icon::button`.
pub fn glyph_button(ui: &mut Ui, glyph: Glyph, tip: &str) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(22., 22.), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(r, 4, edge());
    }
    let color = if !ui.is_enabled() {
        edge()
    } else if response.hovered() {
        ink()
    } else {
        muted()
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
    let color = if framed { ink() } else { accent() };
    let galley = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::proportional(13.), color);
    let width = width.max(galley.size().x + if framed { 34. } else { 18. });
    let (rect, response) = ui.allocate_exact_size(vec2(width, 28.), Sense::click());
    if framed {
        ui.painter().rect(
            rect,
            5,
            if response.hovered() { rail() } else { bg() },
            Stroke::new(1_f32, edge()),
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
    Icon::ChevronDown.paint(ui, chevron, 13., if framed { muted() } else { color });
    response.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, ui.is_enabled(), label));
    response
}
