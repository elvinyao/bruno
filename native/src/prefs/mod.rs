//! Bruno's Preferences (`components/Preferences`): the app-wide settings
//! kept in `preferences.json` under Bruno's keys and defaults, the checks
//! Preferences > General runs, the theme choice, and the page itself.
//! Request settings (`request.*`) live with the network settings, which the
//! request engine reads (see `crate::network::general`).
#[cfg(test)]
mod b9_qa_tests;
pub mod keymap;
mod page;
#[cfg(test)]
mod tests;

use crate::palettes::{Mode, Theme, THEMES};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub use page::{theme_picker, Action, Page, Tab};

/// `DEFAULT_MAX_PREVIEW_SIZE_MB` and `MAX_PREVIEW_SIZE_LIMIT_MB`.
pub const DEFAULT_MAX_PREVIEW_MB: f64 = 10.;
pub const MAX_PREVIEW_LIMIT_MB: f64 = 500.;
/// Preferences > Display > Interface Zoom: 50% to 150% in steps of 10.
pub const ZOOM_OPTIONS: [u32; 11] = [50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150];
pub const DEFAULT_ZOOM: u32 = 100;
/// Bruno's default code font size.
pub const DEFAULT_CODE_FONT_SIZE: f32 = 13.;

/// The preferences Bruno Native keeps beside its own state, under the
/// keys of Bruno's `preferences.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AppPrefs {
    pub font: Font,
    pub layout: Layout,
    pub auto_save: AutoSave,
    pub display: Display,
    pub response: ResponsePrefs,
    pub general: General,
    pub keybindings_enabled: bool,
    pub key_bindings: keymap::UserBindings,
    pub beta: BTreeMap<String, bool>,
    /// Bruno keeps these in local storage (`bruno.theme`,
    /// `bruno.themeVariantLight`, `bruno.themeVariantDark`).
    pub theme: ThemePrefs,
    /// Bruno's `onboarding` (B15b): the welcome modal's flags.
    pub onboarding: Onboarding,
    /// Bruno's `openCollection` (B15c): My computer's search folders.
    pub open_collection: OpenCollectionPrefs,
    /// The sidebar's width and whether it is collapsed (B19). Bruno keeps
    /// these in local storage (`bruno.leftSidebarWidth`,
    /// `bruno.sidebarCollapsed`).
    pub sidebar: SidebarPrefs,
    /// The hosts an access token was saved for in the Git panel (D43):
    /// host names only. The tokens are kept by the user's Git credential
    /// helper, never here.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub git_token_hosts: Vec<String>,
}

/// Bruno's sidebar width limits and collapse threshold (Sidebar/index.js).
pub const SIDEBAR_MIN_WIDTH: u32 = 220;
pub const SIDEBAR_MAX_WIDTH: u32 = 600;
pub const SIDEBAR_DEFAULT_WIDTH: u32 = 250;
/// Dragging the sidebar narrower than this collapses it.
pub const SIDEBAR_COLLAPSE_THRESHOLD: f32 = 150.;

/// The sidebar's width and collapsed state (B19).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarPrefs {
    pub width: u32,
    pub collapsed: bool,
}

impl Default for SidebarPrefs {
    fn default() -> Self {
        Self {
            width: SIDEBAR_DEFAULT_WIDTH,
            collapsed: false,
        }
    }
}

impl SidebarPrefs {
    /// The stored width, kept within Bruno's limits.
    pub fn width(&self) -> f32 {
        self.width.clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH) as f32
    }
}

/// Bruno's `preferences.openCollection`. `myComputerBannerDismissed` is
/// in local storage in Bruno (`bruno.openCollection.myComputerBannerDismissed`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OpenCollectionPrefs {
    pub search_folders: Vec<String>,
    pub search_whole_computer: bool,
    pub my_computer_banner_dismissed: bool,
}

/// Bruno's `preferences.onboarding`. `hasSeenWelcomeModal` is written
/// `false` for a new user only; absent means seen, as Bruno reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Onboarding {
    pub has_launched_before: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_seen_welcome_modal: Option<bool>,
}

impl Onboarding {
    /// Whether the welcome modal shows (Bruno's
    /// `get(preferences, 'onboarding.hasSeenWelcomeModal', true)` false).
    pub fn show_welcome(&self) -> bool {
        self.has_seen_welcome_modal == Some(false)
    }

    /// Bruno's `onboardUser` on the first start: a user who already has
    /// collections is only marked as launched; a new one also gets the
    /// welcome modal. Returns whether anything changed. (The sample
    /// collection for a new user is imported by the app, B15c.)
    pub fn first_start(&mut self, existing_user: bool) -> bool {
        if self.has_launched_before {
            return false;
        }
        self.has_launched_before = true;
        if !existing_user {
            self.has_seen_welcome_modal = Some(false);
        }
        true
    }
}

impl Default for AppPrefs {
    fn default() -> Self {
        Self {
            font: Font::default(),
            layout: Layout::default(),
            auto_save: AutoSave::default(),
            display: Display::default(),
            response: ResponsePrefs::default(),
            general: General::default(),
            keybindings_enabled: true,
            key_bindings: BTreeMap::new(),
            beta: BTreeMap::new(),
            theme: ThemePrefs::default(),
            onboarding: Onboarding::default(),
            open_collection: OpenCollectionPrefs::default(),
            sidebar: SidebarPrefs::default(),
            git_token_hosts: Vec::new(),
        }
    }
}

impl AppPrefs {
    /// Reads Bruno's keys value by value, the way its store merges the
    /// file over the defaults: a value of the wrong type or out of range
    /// keeps that one default and every other value is still read.
    pub fn lenient(value: &serde_json::Value) -> Self {
        let mut merged = serde_json::to_value(Self::default()).unwrap_or_default();
        let fits =
            |value: &serde_json::Value| serde_json::from_value::<Self>(value.clone()).is_ok();
        merge_leniently(&mut merged, &mut Vec::new(), value, &fits);
        serde_json::from_value(merged).unwrap_or_default()
    }
}

/// Lays `input` over `root` at `path`, one leaf at a time, keeping a leaf
/// only while `fits` still accepts the whole of `root`.
fn merge_leniently(
    root: &mut serde_json::Value,
    path: &mut Vec<String>,
    input: &serde_json::Value,
    fits: &dyn Fn(&serde_json::Value) -> bool,
) {
    let serde_json::Value::Object(input) = input else {
        return;
    };
    for (key, value) in input {
        let Some(serde_json::Value::Object(parent)) = at(root, path) else {
            return;
        };
        if value.is_object() && parent.get(key).is_some_and(serde_json::Value::is_object) {
            path.push(key.clone());
            merge_leniently(root, path, value, fits);
            path.pop();
            continue;
        }
        let old = parent.insert(key.clone(), value.clone());
        if !fits(root) {
            let Some(serde_json::Value::Object(parent)) = at(root, path) else {
                return;
            };
            match old {
                Some(old) => parent.insert(key.clone(), old),
                None => parent.remove(key),
            };
        }
    }
}

fn at<'a>(root: &'a mut serde_json::Value, path: &[String]) -> Option<&'a mut serde_json::Value> {
    path.iter().try_fold(root, |value, key| value.get_mut(key))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Font {
    /// A font family name, or `default`.
    pub code_font: String,
    pub code_font_size: f32,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            code_font: "default".into(),
            code_font_size: DEFAULT_CODE_FONT_SIZE,
        }
    }
}

impl Font {
    /// The family to load, if one other than the bundled font is named.
    pub fn family(&self) -> Option<&str> {
        let name = self.code_font.trim();
        (!name.is_empty() && !name.eq_ignore_ascii_case("default")).then_some(name)
    }

    /// The size code editors use: 1 to 32, as the Font Size box clamps it.
    pub fn size(&self) -> f32 {
        clamp_font_size(self.code_font_size)
    }
}

/// Preferences > Display > Font Size: `Math.max(1, Math.min(value, 32))`.
pub fn clamp_font_size(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(1., 32.)
    } else {
        DEFAULT_CODE_FONT_SIZE
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Layout {
    /// `horizontal` (side by side) or `vertical` (stacked).
    pub response_pane_orientation: String,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            response_pane_orientation: "horizontal".into(),
        }
    }
}

impl Layout {
    pub fn stacked(&self) -> bool {
        self.response_pane_orientation == "vertical"
    }

    pub fn set_stacked(&mut self, stacked: bool) {
        self.response_pane_orientation = if stacked { "vertical" } else { "horizontal" }.into();
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoSave {
    pub enabled: bool,
    /// Milliseconds after the last edit.
    pub interval: u64,
}

impl Default for AutoSave {
    fn default() -> Self {
        Self {
            enabled: false,
            interval: 1000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Display {
    pub zoom_percentage: u32,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            zoom_percentage: DEFAULT_ZOOM,
        }
    }
}

impl Display {
    /// The zoom applied: 50% to 150%, as Bruno's store accepts.
    pub fn zoom(&self) -> u32 {
        self.zoom_percentage.clamp(50, 150)
    }
}

/// Bruno's zoom shortcuts: ten points per step, within 50% to 150%.
pub fn step_zoom(current: u32, step: i32) -> u32 {
    (current as i32 + step).clamp(50, 150) as u32
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ResponsePrefs {
    #[serde(rename = "maxPreviewSizeMB")]
    pub max_preview_size_mb: f64,
}

impl Default for ResponsePrefs {
    fn default() -> Self {
        Self {
            max_preview_size_mb: DEFAULT_MAX_PREVIEW_MB,
        }
    }
}

impl ResponsePrefs {
    /// The limit in force, as Bruno's store reads it back: a positive
    /// number up to the limit, else the default.
    pub fn max_preview_mb(&self) -> f64 {
        let value = self.max_preview_size_mb;
        if value.is_finite() && value > 0. {
            value.min(MAX_PREVIEW_LIMIT_MB)
        } else {
            DEFAULT_MAX_PREVIEW_MB
        }
    }

    pub fn max_preview_bytes(&self) -> usize {
        (self.max_preview_mb() * 1024. * 1024.) as usize
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct General {
    pub default_location: String,
}

/// Light, Dark or follow the system (`bruno.theme`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Light,
    Dark,
    #[default]
    System,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemePrefs {
    pub mode: ThemeMode,
    /// The light theme's id (`bruno.themeVariantLight`).
    pub light: String,
    /// The dark theme's id (`bruno.themeVariantDark`).
    pub dark: String,
}

impl Default for ThemePrefs {
    fn default() -> Self {
        Self {
            mode: ThemeMode::System,
            light: "light".into(),
            dark: "dark".into(),
        }
    }
}

impl ThemePrefs {
    /// The theme to paint with; `system_dark` is the OS appearance. As
    /// Bruno's provider (`themes[variantName]`), any known theme id is used,
    /// even one of the other mode; an unknown one falls back to Bruno's
    /// light or dark theme.
    pub fn active(&self, system_dark: bool) -> &'static Theme {
        let dark = match self.mode {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => system_dark,
        };
        let (id, fallback) = if dark {
            (&self.dark, "dark")
        } else {
            (&self.light, "light")
        };
        THEMES
            .iter()
            .find(|theme| theme.id == id)
            .or_else(|| THEMES.iter().find(|theme| theme.id == fallback))
            .unwrap_or(&THEMES[0])
    }
}

/// Asks the app to open Preferences on `tab` at its next frame, from a
/// place that cannot reach the app, such as the request timeout's
/// "Inherited from Preferences" link.
pub fn request_open(ctx: &eframe::egui::Context, tab: Tab) {
    ctx.data_mut(|d| d.insert_temp(open_request_id(), tab));
    ctx.request_repaint();
}

/// The tab [`request_open`] asked for, once.
pub fn take_open_request(ctx: &eframe::egui::Context) -> Option<Tab> {
    ctx.data_mut(|d| d.remove_temp::<Tab>(open_request_id()))
}

fn open_request_id() -> eframe::egui::Id {
    eframe::egui::Id::new("open-preferences-request")
}

/// The themes of one mode, in Bruno's registry order.
pub fn themes(mode: Mode) -> impl Iterator<Item = &'static Theme> {
    THEMES.iter().filter(move |theme| theme.mode == mode)
}

/// Preferences > General's HTTP version ids; an unknown one reads as
/// `http1`.
pub fn http_version_id(id: &str) -> &str {
    match id {
        "auto" | "http2" => id,
        _ => "http1",
    }
}

/// A number typed into a General field, as Yup reads it: blank is no
/// value; anything else must parse.
fn number(text: &str) -> Result<Option<f64>, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .map(Some)
        .ok_or(())
}

/// "Request Timeout (ms)": blank is 0.
pub fn check_timeout(text: &str) -> Result<u64, &'static str> {
    match number(text) {
        Err(()) => Err("Request Timeout must be a number"),
        Ok(None) => Ok(0),
        Ok(Some(n)) if n < 0. => Err("Request Timeout must be greater than or equal to 0"),
        Ok(Some(n)) => Ok(n as u64),
    }
}

/// "Auto Save Delay (ms)": blank keeps Bruno's 1000 unless Auto Save is on.
pub fn check_interval(text: &str, enabled: bool) -> Result<u64, &'static str> {
    match number(text) {
        Err(()) => Err("Save Delay must be a number"),
        Ok(None) if enabled => Err("Save Delay is required when Auto Save is enabled"),
        Ok(None) => Ok(AutoSave::default().interval),
        Ok(Some(n)) if n < 500. => Err("Save Delay must be at least 500ms"),
        Ok(Some(n)) => Ok(n as u64),
    }
}

/// "Max Preview Size (in MB)": blank keeps the saved value.
pub fn check_max_preview(text: &str) -> Result<Option<f64>, String> {
    match number(text) {
        Err(()) => Err("Max response size must be a number".into()),
        Ok(None) => Ok(None),
        Ok(Some(n)) if n <= 0. => Err("Number must be greater than 0".into()),
        Ok(Some(n)) if n > MAX_PREVIEW_LIMIT_MB => Err(format!(
            "Max response size must be {MAX_PREVIEW_LIMIT_MB} MB or less"
        )),
        Ok(Some(n)) => Ok(Some(n)),
    }
}

/// A whole number as Bruno shows it in a text box.
pub fn number_text(value: f64) -> String {
    if value.fract() == 0. && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        value.to_string()
    }
}

/// The code font family's file, read and checked so egui can load it.
/// Where each family's file is is remembered, since finding it reads the
/// font folders.
pub fn load_font(family: &str) -> Option<Vec<u8>> {
    static FOUND: std::sync::Mutex<BTreeMap<String, Option<std::path::PathBuf>>> =
        std::sync::Mutex::new(BTreeMap::new());
    let cached = FOUND
        .lock()
        .ok()
        .and_then(|found| found.get(family).cloned());
    let path = match cached {
        Some(path) => path,
        None => {
            let path = find_font(family);
            if let Ok(mut found) = FOUND.lock() {
                found.insert(family.to_owned(), path.clone());
            }
            path
        }
    }?;
    let data = std::fs::read(path).ok()?;
    crate::theme::valid_font(&data).then_some(data)
}

/// The font file for a code font family, from the usual font folders:
/// a file whose name is the family, alone or followed by "Regular".
pub fn find_font(family: &str) -> Option<std::path::PathBuf> {
    let wanted = squash(family);
    if wanted.is_empty() {
        return None;
    }
    let mut dirs: Vec<std::path::PathBuf> = [
        "/usr/share/fonts",
        "/usr/local/share/fonts",
        "/System/Library/Fonts",
        "/Library/Fonts",
        r"C:\Windows\Fonts",
    ]
    .iter()
    .map(Into::into)
    .collect();
    if let Some(home) = directories::BaseDirs::new() {
        let home = home.home_dir();
        for sub in [".fonts", ".local/share/fonts", "Library/Fonts"] {
            dirs.push(home.join(sub));
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(std::path::Path::new(&local).join(r"Microsoft\Windows\Fonts"));
    }
    let mut best: Option<(u8, std::path::PathBuf)> = None;
    for dir in dirs {
        scan_fonts(&dir, 0, &wanted, &mut best);
    }
    best.map(|(_, path)| path)
}

fn squash(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// How well a font file's stem names `wanted`: 2 exact, 1 Regular.
pub fn font_match(stem: &str, wanted: &str) -> Option<u8> {
    let stem = squash(stem);
    let rest = stem.strip_prefix(wanted)?;
    match rest {
        "" => Some(2),
        "regular" | "book" => Some(1),
        _ => None,
    }
}

fn scan_fonts(
    dir: &std::path::Path,
    depth: usize,
    wanted: &str,
    best: &mut Option<(u8, std::path::PathBuf)>,
) {
    if depth > 4 || best.as_ref().is_some_and(|(rank, _)| *rank == 2) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_fonts(&path, depth + 1, wanted, best);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        if !matches!(ext.as_deref(), Some("ttf" | "otf" | "ttc")) {
            continue;
        }
        let Some(rank) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|stem| font_match(stem, wanted))
        else {
            continue;
        };
        if best.as_ref().is_none_or(|(have, _)| rank > *have) {
            *best = Some((rank, path));
        }
    }
}

/// Preferences > Support's links, in Bruno's groups.
/// A link's label, description and address.
pub type SupportLink = (&'static str, &'static str, &'static str);

pub const SUPPORT: [(&str, &[SupportLink]); 2] = [
    (
        "Help",
        &[
            (
                "Documentation",
                "Guides, references and examples",
                "https://docs.usebruno.com",
            ),
            (
                "Report Issues",
                "File a bug or request a feature",
                "https://github.com/usebruno/bruno/issues",
            ),
        ],
    ),
    (
        "Community",
        &[
            (
                "GitHub",
                "Source, releases and discussions",
                "https://github.com/usebruno/bruno",
            ),
            (
                "Discord",
                "Ask questions, talk to the team",
                "https://discord.com/invite/KgcZUncpjq",
            ),
            (
                "Twitter",
                "Release notes and announcements",
                "https://twitter.com/use_bruno",
            ),
            (
                "LinkedIn",
                "Company news and updates",
                "https://in.linkedin.com/company/usebruno",
            ),
        ],
    ),
];

/// One Preferences > Beta entry: label, description, the tab its action
/// opens with the action's label, and its docs.
pub struct BetaFeature {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub action: Option<(&'static str, Tab)>,
    pub docs: Option<&'static str>,
}

/// Bruno's Beta list without AI Assistant and File cache, which Bruno
/// Native does not have.
pub const BETA_FEATURES: [BetaFeature; 2] = [
    BetaFeature {
        id: "akamai-edgegrid",
        label: "Akamai EdgeGrid",
        description: "Sign requests with the Akamai EdgeGrid authentication scheme. Select it from the Auth type dropdown on any request, folder, or collection.",
        action: None,
        docs: Some("https://link.usebruno.com/docs/auth"),
    },
    BetaFeature {
        id: "http2",
        label: "HTTP/2",
        description: "Send requests over HTTP/2. Choose the HTTP version for the whole app in Preferences, or for a collection in its settings.",
        action: Some(("Go to General settings", Tab::General)),
        docs: None,
    },
];
