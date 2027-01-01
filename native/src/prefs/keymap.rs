//! Bruno's keybindings (`providers/Hotkeys/keyMappings.js`): the default
//! bindings per OS, the user's overrides from Preferences > Keybindings,
//! how a binding is shown, the recorder's checks, and the active keymap the
//! app's shortcuts read.
use eframe::egui::{Event, InputState, Key, Modifiers};
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, collections::BTreeMap};

/// Bruno's separator in stored bindings, so `+` can be a key.
pub const SEPARATOR: &str = "+bind+";

pub struct Binding {
    pub action: &'static str,
    pub name: &'static str,
    pub mac: &'static str,
    pub windows: &'static str,
    /// Shown with a lock and never recorded.
    pub read_only: bool,
    /// Kept for matching only, never listed.
    pub hidden: bool,
    /// What the row shows in place of the binding (a range).
    pub display: Option<(&'static str, &'static str)>,
}

pub struct Section {
    pub heading: &'static str,
    pub bindings: &'static [Binding],
}

const fn b(
    action: &'static str,
    name: &'static str,
    mac: &'static str,
    windows: &'static str,
) -> Binding {
    Binding {
        action,
        name,
        mac,
        windows,
        read_only: false,
        hidden: false,
        display: None,
    }
}

const fn hidden(action: &'static str, mac: &'static str, windows: &'static str) -> Binding {
    Binding {
        action,
        name: "Switch to Tab at Position",
        mac,
        windows,
        read_only: true,
        hidden: true,
        display: None,
    }
}

/// `KEY_BINDING_SECTIONS`, in Bruno's order.
pub const SECTIONS: &[Section] = &[
    Section {
        heading: "Tabs",
        bindings: &[
            b("closeTab", "Close Tab", "command+bind+w", "ctrl+bind+w"),
            b(
                "closeAllTabs",
                "Close All Tabs",
                "command+bind+shift+bind+w",
                "ctrl+bind+shift+bind+w",
            ),
            b("save", "Save", "command+bind+s", "ctrl+bind+s"),
            b(
                "saveAllTabs",
                "Save All Tabs",
                "command+bind+shift+bind+s",
                "ctrl+bind+shift+bind+s",
            ),
            b(
                "saveAllWorkspace",
                "Save All in Workspace",
                "alt+bind+shift+bind+s",
                "alt+bind+shift+bind+s",
            ),
            b(
                "reopenLastClosedTab",
                "Reopen Last Closed Tab",
                "command+bind+shift+bind+t",
                "ctrl+bind+shift+bind+t",
            ),
            Binding {
                action: "switchToTabAtPosition",
                name: "Switch to Tab at Position",
                mac: "command+bind+1+bind+command+bind+8",
                windows: "ctrl+bind+1+bind+ctrl+bind+8",
                read_only: true,
                hidden: false,
                display: Some((
                    "command+bind+1 - command+bind+8",
                    "ctrl+bind+1 - ctrl+bind+8",
                )),
            },
            b(
                "switchToLastTab",
                "Switch to Last Tab",
                "command+bind+9",
                "ctrl+bind+9",
            ),
            b(
                "switchToPreviousTab",
                "Switch to Previous Tab",
                "shift+bind+command+bind+[",
                "shift+bind+ctrl+bind+[",
            ),
            b(
                "switchToNextTab",
                "Switch to Next Tab",
                "shift+bind+command+bind+]",
                "shift+bind+ctrl+bind+]",
            ),
            b(
                "moveTabLeft",
                "Move Tab Left",
                "command+bind+[",
                "ctrl+bind+[",
            ),
            b(
                "moveTabRight",
                "Move Tab Right",
                "command+bind+]",
                "ctrl+bind+]",
            ),
            hidden("switchToTab1", "command+bind+1", "ctrl+bind+1"),
            hidden("switchToTab2", "command+bind+2", "ctrl+bind+2"),
            hidden("switchToTab3", "command+bind+3", "ctrl+bind+3"),
            hidden("switchToTab4", "command+bind+4", "ctrl+bind+4"),
            hidden("switchToTab5", "command+bind+5", "ctrl+bind+5"),
            hidden("switchToTab6", "command+bind+6", "ctrl+bind+6"),
            hidden("switchToTab7", "command+bind+7", "ctrl+bind+7"),
            hidden("switchToTab8", "command+bind+8", "ctrl+bind+8"),
        ],
    },
    Section {
        heading: "Sidebar",
        bindings: &[
            b(
                "sidebarSearch",
                "Search Sidebar",
                "command+bind+f",
                "ctrl+bind+f",
            ),
            b("copyItem", "Copy Item", "command+bind+c", "ctrl+bind+c"),
            b("pasteItem", "Paste Item", "command+bind+v", "ctrl+bind+v"),
            b("cloneItem", "Clone Item", "command+bind+d", "ctrl+bind+d"),
            b("renameItem", "Rename Item", "command+bind+r", "ctrl+bind+r"),
            b(
                "collapseSidebar",
                "Collapse Sidebar",
                "command+bind+\\",
                "ctrl+bind+\\",
            ),
        ],
    },
    Section {
        heading: "Requests",
        bindings: &[
            b(
                "sendRequest",
                "Send Request",
                "command+bind+enter",
                "ctrl+bind+enter",
            ),
            b(
                "changeLayout",
                "Change Orientation",
                "command+bind+j",
                "ctrl+bind+j",
            ),
            b(
                "prettify",
                "Prettify",
                "alt+bind+shift+bind+f",
                "alt+bind+shift+bind+f",
            ),
        ],
    },
    Section {
        heading: "Editor",
        bindings: &[b(
            "triggerAutocomplete",
            "Trigger Autocomplete",
            "alt+bind+space",
            "ctrl+bind+space",
        )],
    },
    Section {
        heading: "Collections & Environment",
        bindings: &[
            b(
                "importCollection",
                "Import Collection",
                "command+bind+o",
                "ctrl+bind+o",
            ),
            b(
                "openCollection",
                "Open Collection Folder",
                "command+bind+shift+bind+o",
                "ctrl+bind+shift+bind+o",
            ),
            b(
                "editEnvironment",
                "Edit Environment",
                "command+bind+e",
                "ctrl+bind+e",
            ),
            b("newRequest", "New Request", "command+bind+n", "ctrl+bind+n"),
        ],
    },
    Section {
        heading: "Search",
        bindings: &[b(
            "globalSearch",
            "Global Search",
            "command+bind+k",
            "ctrl+bind+k",
        )],
    },
    Section {
        heading: "View",
        bindings: &[
            b("zoomIn", "Zoom In", "command+bind+=", "ctrl+bind+="),
            b("zoomOut", "Zoom Out", "command+bind+-", "ctrl+bind+-"),
            b("resetZoom", "Reset Zoom", "command+bind+0", "ctrl+bind+0"),
        ],
    },
    Section {
        heading: "Developer Tool",
        bindings: &[b(
            "openTerminal",
            "Open in Terminal",
            "command+bind+t",
            "ctrl+bind+t",
        )],
    },
    Section {
        heading: "Others",
        bindings: &[
            b(
                "openPreferences",
                "Open Preferences",
                "command+bind+,",
                "ctrl+bind+,",
            ),
            b(
                "closeBruno",
                "Close Bruno",
                "command+bind+q",
                "ctrl+bind+shift+bind+q",
            ),
        ],
    },
];

/// Which of Bruno's two binding sets applies; Linux uses `windows`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
}

/// How keys are labelled: Linux names the Meta key Super.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayOs {
    Mac,
    Windows,
    Linux,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Windows
        }
    }
}

impl DisplayOs {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            DisplayOs::Mac
        } else if cfg!(target_os = "windows") {
            DisplayOs::Windows
        } else {
            DisplayOs::Linux
        }
    }

    fn os(self) -> Os {
        match self {
            DisplayOs::Mac => Os::Mac,
            _ => Os::Windows,
        }
    }
}

/// One user override, as Bruno stores it in `preferences.keyBindings`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserBinding {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub windows: Option<String>,
}

impl UserBinding {
    pub fn get(&self, os: Os) -> Option<&str> {
        match os {
            Os::Mac => self.mac.as_deref(),
            Os::Windows => self.windows.as_deref(),
        }
        .filter(|keys| !keys.is_empty())
    }

    pub fn set(&mut self, os: Os, keys: String) {
        match os {
            Os::Mac => self.mac = Some(keys),
            Os::Windows => self.windows = Some(keys),
        }
    }
}

pub type UserBindings = BTreeMap<String, UserBinding>;

pub fn all() -> impl Iterator<Item = &'static Binding> {
    SECTIONS.iter().flat_map(|section| section.bindings.iter())
}

pub fn find(action: &str) -> Option<&'static Binding> {
    all().find(|binding| binding.action == action)
}

impl Binding {
    pub fn default_for(&self, os: Os) -> &'static str {
        match os {
            Os::Mac => self.mac,
            Os::Windows => self.windows,
        }
    }
}

/// The stored keys of `action` on `os`: the user's, else the default.
pub fn current(action: &str, user: &UserBindings, os: Os) -> String {
    let default = find(action).map_or("", |b| b.default_for(os));
    user.get(action)
        .filter(|_| find(action).is_some())
        .and_then(|binding| binding.get(os))
        .unwrap_or(default)
        .to_owned()
}

/// Whether Preferences > Keybindings lists `action` on `os`: as Bruno's
/// table, a row whose keys for the OS are empty, even by a stored empty
/// override, is left out.
pub fn listed(action: &str, user: &UserBindings, os: Os) -> bool {
    let Some(binding) = find(action) else {
        return false;
    };
    let stored = user.get(action).and_then(|b| match os {
        Os::Mac => b.mac.as_deref(),
        Os::Windows => b.windows.as_deref(),
    });
    !binding.hidden && !stored.unwrap_or(binding.default_for(os)).is_empty()
}

pub fn split(keys: &str) -> Vec<String> {
    keys.split(SEPARATOR)
        .filter(|key| !key.is_empty())
        .map(str::to_owned)
        .collect()
}

pub const MODIFIERS: [&str; 4] = ["ctrl", "command", "alt", "shift"];

fn is_modifier(key: &str) -> bool {
    MODIFIERS.contains(&key)
}

/// Unique keys with the modifiers first in Bruno's storage order.
pub fn normalize(keys: &[String]) -> Vec<String> {
    let mut unique: Vec<String> = Vec::new();
    for key in keys {
        if !unique.contains(key) {
            unique.push(key.clone());
        }
    }
    let rank = |key: &String| {
        MODIFIERS
            .iter()
            .position(|m| m == key)
            .unwrap_or(MODIFIERS.len())
    };
    let (mut modifiers, rest): (Vec<_>, Vec<_>) = unique.into_iter().partition(|k| is_modifier(k));
    modifiers.sort_by_key(rank);
    modifiers.extend(rest);
    modifiers
}

pub fn join(keys: &[String]) -> String {
    normalize(keys).join(SEPARATOR)
}

/// Modifiers in the order each OS shows them; other keys after them.
fn display_order(keys: &[String], os: DisplayOs) -> Vec<String> {
    let order: &[&str] = match os {
        DisplayOs::Mac => &["ctrl", "alt", "shift", "command"],
        _ => &["command", "alt", "ctrl", "shift"],
    };
    let rank = |key: &String| order.iter().position(|m| m == key).unwrap_or(order.len());
    let mut sorted = keys.to_vec();
    sorted.sort_by_key(rank);
    sorted
}

/// Bruno's label for one key.
pub fn key_label(key: &str, os: DisplayOs) -> String {
    let mac = os == DisplayOs::Mac;
    let symbol = match (key, os) {
        ("command", DisplayOs::Mac) => Some("⌘"),
        ("ctrl", DisplayOs::Mac) => Some("⌃"),
        ("alt", DisplayOs::Mac) => Some("⌥"),
        ("shift", DisplayOs::Mac) => Some("⇧"),
        ("ctrl", _) => Some("Ctrl"),
        ("alt", _) => Some("Alt"),
        ("shift", _) => Some("Shift"),
        ("command", DisplayOs::Windows) => Some("Win"),
        ("command", DisplayOs::Linux) => Some("Super"),
        _ => None,
    };
    if let Some(symbol) = symbol {
        return symbol.into();
    }
    if key.chars().count() == 1 {
        return key.to_uppercase();
    }
    let special = match key {
        "enter" => Some(if mac { "↩" } else { "Enter" }),
        "backspace" => Some(if mac { "⌫" } else { "Backspace" }),
        "tab" => Some(if mac { "⇥" } else { "Tab" }),
        "delete" => Some(if mac { "⌦" } else { "Delete" }),
        "esc" => Some(if mac { "⎋" } else { "Esc" }),
        "space" => Some(if mac { "␣" } else { "Space" }),
        "arrowup" => Some("↑"),
        "arrowdown" => Some("↓"),
        "arrowleft" => Some("←"),
        "arrowright" => Some("→"),
        "pageup" => Some("PageUp"),
        "pagedown" => Some("PageDown"),
        "home" => Some("Home"),
        "end" => Some("End"),
        _ => None,
    };
    match special {
        Some(label) => label.into(),
        None => {
            let mut chars = key.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    }
}

/// Each key's label in display order, as Bruno draws keycaps.
pub fn keycaps(keys: &[String], os: DisplayOs) -> Vec<String> {
    display_order(keys, os)
        .iter()
        .map(|key| key_label(key, os))
        .collect()
}

/// The keys of `action`, one label each (Bruno's getKeybindingDisplayKeys).
pub fn display_keys(action: &str, user: &UserBindings, os: DisplayOs) -> Vec<String> {
    keycaps(&split(&current(action, user, os.os())), os)
}

/// The keys of `action` as text, like "⌘ + S" or "Ctrl + Shift + T".
pub fn display_text(action: &str, user: &UserBindings, os: DisplayOs) -> String {
    keycaps(&split(&current(action, user, os.os())), os).join(" + ")
}

/// Why a recorded combination cannot be saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyError {
    Empty,
    OnlyModifiers,
    MissingModifier,
    MultipleKeys,
    Reserved,
    /// Bruno Native only: a combination its text boxes and code editors
    /// use (select all, moving and selecting by arrow, Home/End, Page
    /// Up/Down, deleting back); a binding would take it from every field.
    TextEditing,
    Duplicate,
}

impl KeyError {
    pub fn message(self, os: Os) -> &'static str {
        match self {
            KeyError::Empty => "Shortcut can\u{2019}t be empty.",
            KeyError::OnlyModifiers => "Add a non-modifier key (e.g. Ctrl + K).",
            KeyError::MissingModifier => match os {
                Os::Mac => {
                    "macOS shortcuts must include at least one modifier (command/alt/shift/ctrl)."
                }
                Os::Windows => {
                    "Windows shortcuts must include at least one modifier (ctrl/alt/shift)."
                }
            },
            KeyError::MultipleKeys => "Only one non-modifier key allowed (e.g. Cmd + Shift + K).",
            KeyError::Reserved => "This shortcut is reserved by the OS.",
            KeyError::TextEditing => "This shortcut is reserved for text editing.",
            KeyError::Duplicate => "This shortcut is already in use.",
        }
    }
}

const RESERVED_MAC: &[&[&str]] = &[
    &["command", "h"],
    &["command", "alt", "h"],
    &["ctrl", "command", "f"],
    &["command", "shift", "q"],
    &["command", "alt", "d"],
    &["command", "m"],
    &["command", "tab"],
    &["command", "space"],
    &["ctrl", "command", "q"],
    &["command", "shift", "3"],
    &["command", "shift", "4"],
    &["command", "shift", "5"],
    &["command", "alt", "esc"],
    &["command", "z"],
    &["command", "shift", "z"],
    &["command", "alt", "z"],
    &["command", "alt", "i"],
    &["f11"],
    &["f12"],
];

const RESERVED_WINDOWS: &[&[&str]] = &[
    &["alt", "tab"],
    &["alt", "shift", "tab"],
    &["alt", "f4"],
    &["alt", "esc"],
    &["alt", "space"],
    &["ctrl", "alt", "delete"],
    &["ctrl", "shift", "esc"],
    &["f1"],
    &["f11"],
    &["f12"],
    &["ctrl", "z"],
    &["ctrl", "y"],
    &["ctrl", "shift", "z"],
    &["ctrl", "shift", "i"],
];

fn signature(keys: &[String]) -> String {
    join(keys)
}

/// See [`KeyError::TextEditing`]. Copy, cut and paste stay free, since
/// Bruno's defaults bind them to Copy Item and Paste Item.
fn text_editing(keys: &[String], os: Os) -> bool {
    let primary = match os {
        Os::Mac => "command",
        Os::Windows => "ctrl",
    };
    match keys.iter().find(|k| !is_modifier(k)).map(String::as_str) {
        Some(
            "arrowup" | "arrowdown" | "arrowleft" | "arrowright" | "home" | "end" | "pageup"
            | "pagedown" | "backspace",
        ) => true,
        Some("a") => keys.len() == 2 && keys.iter().any(|k| k == primary),
        _ => false,
    }
}

fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=12).contains(&n))
}

/// Bruno's `validateCombo` for `action`'s recorded `keys`.
pub fn validate(action: &str, keys: &[String], user: &UserBindings, os: Os) -> Option<KeyError> {
    let keys = normalize(keys);
    if keys.is_empty() {
        return Some(KeyError::Empty);
    }
    if keys.iter().all(|k| is_modifier(k)) {
        return Some(KeyError::OnlyModifiers);
    }
    let required: &[&str] = match os {
        Os::Mac => &["command", "alt", "shift", "ctrl"],
        Os::Windows => &["ctrl", "alt", "shift"],
    };
    if !keys.iter().any(|k| is_function_key(k))
        && !keys.iter().any(|k| required.contains(&k.as_str()))
    {
        return Some(KeyError::MissingModifier);
    }
    if keys.iter().filter(|k| !is_modifier(k)).count() > 1 {
        return Some(KeyError::MultipleKeys);
    }
    let sig = signature(&keys);
    let reserved = match os {
        Os::Mac => RESERVED_MAC,
        Os::Windows => RESERVED_WINDOWS,
    };
    if reserved
        .iter()
        .any(|combo| signature(&combo.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>()) == sig)
    {
        return Some(KeyError::Reserved);
    }
    if text_editing(&keys, os) {
        return Some(KeyError::TextEditing);
    }
    let used = all().filter(|b| b.action != action).any(|b| {
        let other = current(b.action, user, os);
        !other.is_empty() && signature(&split(&other)) == sig
    });
    used.then_some(KeyError::Duplicate)
}

/// The stored token for a key event, as Bruno's recorder names keys.
pub fn token(key: Key) -> Option<String> {
    let name = match key {
        Key::Enter => "enter",
        Key::Escape => "esc",
        Key::Tab => "tab",
        Key::Backspace => "backspace",
        Key::Delete => "delete",
        Key::Space => "space",
        Key::ArrowUp => "arrowup",
        Key::ArrowDown => "arrowdown",
        Key::ArrowLeft => "arrowleft",
        Key::ArrowRight => "arrowright",
        Key::PageUp => "pageup",
        Key::PageDown => "pagedown",
        Key::Home => "home",
        Key::End => "end",
        Key::Insert => "insert",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::Backslash => "\\",
        Key::Slash => "/",
        Key::Comma => ",",
        Key::Period => ".",
        Key::Semicolon => ";",
        Key::Quote => "'",
        Key::Backtick => "`",
        Key::Minus => "-",
        Key::Equals | Key::Plus => "=",
        other => {
            let name = other.name();
            return (name.chars().count() == 1 || is_function_key(&name.to_lowercase()))
                .then(|| name.to_lowercase());
        }
    };
    Some(name.into())
}

/// The egui key for a stored token.
pub fn egui_key(token: &str) -> Option<Key> {
    let key = match token {
        "enter" => Key::Enter,
        "esc" => Key::Escape,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "space" => Key::Space,
        "arrowup" => Key::ArrowUp,
        "arrowdown" => Key::ArrowDown,
        "arrowleft" => Key::ArrowLeft,
        "arrowright" => Key::ArrowRight,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "home" => Key::Home,
        "end" => Key::End,
        "insert" => Key::Insert,
        "[" => Key::OpenBracket,
        "]" => Key::CloseBracket,
        "\\" => Key::Backslash,
        "/" => Key::Slash,
        "," => Key::Comma,
        "." => Key::Period,
        ";" => Key::Semicolon,
        "'" => Key::Quote,
        "`" => Key::Backtick,
        "-" => Key::Minus,
        "=" | "+" => Key::Equals,
        other => return Key::from_name(&other.to_uppercase()),
    };
    Some(key)
}

/// The modifiers a stored modifier token sets on `os`. `command` is the
/// Command key on macOS; egui cannot see the Windows or Super key.
fn modifier(token: &str, os: Os) -> Option<Modifiers> {
    match (token, os) {
        ("command", Os::Mac) => Some(Modifiers::MAC_CMD | Modifiers::COMMAND),
        ("command", Os::Windows) => None,
        ("ctrl", _) => Some(Modifiers::CTRL),
        ("alt", _) => Some(Modifiers::ALT),
        ("shift", _) => Some(Modifiers::SHIFT),
        _ => None,
    }
}

/// A binding egui can match: exact modifiers and one key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combo {
    pub modifiers: Modifiers,
    pub key: Key,
}

impl Combo {
    pub fn parse(keys: &str, os: Os) -> Option<Self> {
        let mut modifiers = Modifiers::NONE;
        let mut key = None;
        for token in split(keys) {
            if is_modifier(&token) {
                modifiers |= modifier(&token, os)?;
            } else if key.replace(egui_key(&token)?).is_some() {
                return None;
            }
        }
        // egui's `command` is Ctrl off macOS.
        if os == Os::Windows && modifiers.ctrl {
            modifiers.command = true;
        }
        Some(Self {
            modifiers,
            key: key?,
        })
    }

    fn matches(&self, key: Key, modifiers: Modifiers) -> bool {
        let same_key = key == self.key || self.key == Key::Equals && key == Key::Plus;
        same_key
            && modifiers.alt == self.modifiers.alt
            && modifiers.shift == self.modifiers.shift
            && modifiers.ctrl == self.modifiers.ctrl
            && modifiers.mac_cmd == self.modifiers.mac_cmd
    }
}

/// The bindings the app's shortcuts fire, built from the preferences.
#[derive(Clone, Debug, Default)]
pub struct Keymap {
    pub enabled: bool,
    combos: BTreeMap<&'static str, Combo>,
    user: UserBindings,
}

impl Keymap {
    pub fn new(enabled: bool, user: &UserBindings, os: Os) -> Self {
        let mut combos = BTreeMap::new();
        for binding in all() {
            if binding.action == "switchToTabAtPosition" || yields(binding.action, user, os) {
                continue;
            }
            if let Some(combo) = Combo::parse(&current(binding.action, user, os), os) {
                combos.insert(binding.action, combo);
            }
        }
        Self {
            enabled,
            combos,
            user: user.clone(),
        }
    }

    pub fn combo(&self, action: &str) -> Option<Combo> {
        self.enabled
            .then(|| self.combos.get(action).copied())
            .flatten()
    }

    /// Takes `action`'s key press from this frame's input, if it came.
    pub fn consume(&self, input: &mut InputState, action: &str) -> bool {
        let Some(combo) = self.combo(action) else {
            return false;
        };
        let mut found = false;
        input.events.retain(|event| match event {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !found && combo.matches(*key, *modifiers) => {
                found = true;
                false
            }
            _ => true,
        });
        found
    }

    pub fn display(&self, action: &str) -> String {
        display_text(action, &self.user, DisplayOs::current())
    }

    pub fn keys(&self, action: &str) -> Vec<String> {
        display_keys(action, &self.user, DisplayOs::current())
    }
}

/// Bruno's `defaultComboYieldsToUserCombo`: a default binding that a user
/// override of another action took over does not fire.
fn yields(action: &str, user: &UserBindings, os: Os) -> bool {
    if user.get(action).and_then(|b| b.get(os)).is_some() {
        return false;
    }
    let Some(binding) = find(action) else {
        return false;
    };
    let mut own: Vec<String> = split(binding.default_for(os));
    own.sort();
    if own.is_empty() {
        return false;
    }
    user.iter().any(|(other, keys)| {
        other != action
            && find(other).is_some()
            && keys.get(os).is_some_and(|keys| {
                let mut theirs = split(keys);
                theirs.sort();
                theirs == own
            })
    })
}

thread_local! {
    static ACTIVE: RefCell<Keymap> = RefCell::new(Keymap::new(true, &UserBindings::new(), Os::current()));
}

/// Makes `keymap` the one shortcuts on this thread read.
pub fn set_active(keymap: Keymap) {
    ACTIVE.with(|active| *active.borrow_mut() = keymap);
}

/// Takes `action`'s key press from `input` under the active keymap.
pub fn consume(input: &mut InputState, action: &str) -> bool {
    ACTIVE.with(|active| active.borrow().consume(input, action))
}

/// `action`'s keys under the active keymap, as menus and hints show them.
pub fn shortcut_text(action: &str) -> String {
    ACTIVE.with(|active| active.borrow().display(action))
}

/// The active keymap's keys for `action`, one label each.
pub fn shortcut_keys(action: &str) -> Vec<String> {
    ACTIVE.with(|active| active.borrow().keys(action))
}
