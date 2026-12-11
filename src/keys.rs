//! Keyboard shortcuts: what each command is bound to, the person's own choices on top of the
//! defaults, and matching key presses against them.
//!
//! A binding the person picks replaces the command's default keys. Giving a key combination to
//! one command takes it away from any other command that had it, so one press never does two
//! things.

use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use std::collections::BTreeMap;

/// The commands that can be given other keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    New,
    Open,
    Save,
    SaveAs,
    Find,
    Shortcuts,
    TextPane,
    Sidebar,
    Properties,
    Back,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Duplicate,
    SelectAll,
    ZoomIn,
    ZoomOut,
    ActualSize,
    Fit,
    /// Save the open diagram as a picture.
    Export,
}

/// The groups the shortcuts window shows, each with its commands in order.
pub const GROUPS: [(&str, &[Action]); 3] = [
    ("File", &[Action::New, Action::Open, Action::Save, Action::SaveAs, Action::Export, Action::Find, Action::Shortcuts]),
    ("View", &[Action::TextPane, Action::Sidebar, Action::Properties, Action::Back, Action::ZoomIn, Action::ZoomOut, Action::ActualSize, Action::Fit]),
    ("Editing", &[Action::Undo, Action::Redo, Action::Cut, Action::Copy, Action::Paste, Action::Duplicate, Action::SelectAll]),
];

/// Keys that can't be changed, shown for reference.
pub const FIXED: [(&str, &str); 5] = [
    ("Delete the selection", "Delete or Backspace"),
    ("Rename", "F2"),
    ("Nudge the selection", "Arrow keys"),
    ("Clear the selection", "Esc"),
    ("Pan while dragging", "Space or middle button"),
];

impl Action {
    pub const ALL: [Action; 22] = [
        Action::New,
        Action::Open,
        Action::Save,
        Action::SaveAs,
        Action::Find,
        Action::Shortcuts,
        Action::TextPane,
        Action::Sidebar,
        Action::Properties,
        Action::Back,
        Action::Undo,
        Action::Redo,
        Action::Cut,
        Action::Copy,
        Action::Paste,
        Action::Duplicate,
        Action::SelectAll,
        Action::ZoomIn,
        Action::ZoomOut,
        Action::ActualSize,
        Action::Fit,
        Action::Export,
    ];

    /// The name saved in the settings file; never changes, unlike the label.
    fn id(self) -> &'static str {
        match self {
            Action::New => "new",
            Action::Open => "open",
            Action::Save => "save",
            Action::SaveAs => "save_as",
            Action::Find => "find",
            Action::Shortcuts => "shortcuts",
            Action::TextPane => "text_pane",
            Action::Sidebar => "sidebar",
            Action::Properties => "properties",
            Action::Back => "back",
            Action::Undo => "undo",
            Action::Redo => "redo",
            Action::Cut => "cut",
            Action::Copy => "copy",
            Action::Paste => "paste",
            Action::Duplicate => "duplicate",
            Action::SelectAll => "select_all",
            Action::ZoomIn => "zoom_in",
            Action::ZoomOut => "zoom_out",
            Action::ActualSize => "actual_size",
            Action::Fit => "fit",
            Action::Export => "export",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::New => "New diagram",
            Action::Open => "Open",
            Action::Save => "Save",
            Action::SaveAs => "Save as",
            Action::Find => "Find in all diagrams",
            Action::Shortcuts => "Keyboard shortcuts",
            Action::TextPane => "Live text editor",
            Action::Sidebar => "Hide or show the sidebar",
            Action::Properties => "Hide or show the properties panel",
            Action::Back => "Back to the previous diagram",
            Action::Undo => "Undo",
            Action::Redo => "Redo",
            Action::Cut => "Cut",
            Action::Copy => "Copy",
            Action::Paste => "Paste",
            Action::Duplicate => "Duplicate",
            Action::SelectAll => "Select all",
            Action::ZoomIn => "Zoom in",
            Action::ZoomOut => "Zoom out",
            Action::ActualSize => "Zoom to 100 %",
            Action::Fit => "Fit the diagram",
            Action::Export => "Export a picture (PNG)",
        }
    }

    /// The keys a command has until the person changes them; a few have a second one.
    fn defaults(self) -> &'static [(Modifiers, Key)] {
        const CMD: Modifiers = Modifiers::COMMAND;
        const CMD_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };
        const CMD_ALT: Modifiers = Modifiers { alt: true, ..Modifiers::COMMAND };
        match self {
            Action::New => &[(CMD, Key::N)],
            Action::Open => &[(CMD, Key::O)],
            Action::Save => &[(CMD, Key::S)],
            Action::SaveAs => &[(CMD_SHIFT, Key::S)],
            Action::Find => &[(CMD, Key::F)],
            Action::Shortcuts => &[(CMD, Key::Slash)],
            Action::TextPane => &[(CMD, Key::T)],
            Action::Sidebar => &[(CMD, Key::B)],
            Action::Properties => &[(CMD_ALT, Key::B)],
            Action::Back => &[(Modifiers::ALT, Key::ArrowLeft)],
            Action::Undo => &[(CMD, Key::Z)],
            Action::Redo => &[(CMD, Key::Y), (CMD_SHIFT, Key::Z)],
            Action::Cut => &[(CMD, Key::X)],
            Action::Copy => &[(CMD, Key::C)],
            Action::Paste => &[(CMD, Key::V)],
            Action::Duplicate => &[(CMD, Key::D)],
            Action::SelectAll => &[(CMD, Key::A)],
            Action::ZoomIn => &[(CMD, Key::Equals), (CMD, Key::Plus)],
            Action::ZoomOut => &[(CMD, Key::Minus)],
            Action::ActualSize => &[(CMD, Key::Num0)],
            Action::Fit => &[(CMD, Key::Num1)],
            Action::Export => &[(CMD, Key::E)],
        }
    }

    /// Works while a text field has the keyboard (the rest would fight with typing).
    pub fn while_typing(self) -> bool {
        matches!(self, Action::New | Action::Open | Action::Save | Action::SaveAs | Action::Find | Action::Shortcuts | Action::TextPane | Action::Sidebar | Action::Properties | Action::Back)
    }

    fn index(self) -> usize {
        Action::ALL.iter().position(|a| *a == self).unwrap_or(0)
    }
}

/// One choice the person made for a command: a key combination, or no keys at all.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    Keys(Modifiers, Key),
    Nothing,
}

/// The person's choices; a command without one keeps its default keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Keymap {
    chosen: [Option<Choice>; Action::ALL.len()],
}

impl Keymap {
    /// The key combinations a command answers to now.
    pub fn keys(&self, a: Action) -> Vec<(Modifiers, Key)> {
        match self.chosen[a.index()] {
            Some(Choice::Keys(m, k)) => vec![(m, k)],
            Some(Choice::Nothing) => vec![],
            None => a.defaults().to_vec(),
        }
    }

    pub fn is_default(&self, a: Action) -> bool {
        self.chosen[a.index()].is_none()
    }

    /// The text shown in menus and the shortcuts window, like "Ctrl+Shift+S" ("" for none).
    pub fn text(&self, a: Action) -> String {
        self.keys(a).first().map(|&(m, k)| shortcut_text(m, k)).unwrap_or_default()
    }

    /// Every combination, joined: "Ctrl+Y or Ctrl+Shift+Z".
    pub fn all_text(&self, a: Action) -> String {
        self.keys(a).iter().map(|&(m, k)| shortcut_text(m, k)).collect::<Vec<_>>().join(" or ")
    }

    /// Gives `a` these keys. Returns the commands that lost them, which now have none.
    pub fn bind(&mut self, a: Action, m: Modifiers, k: Key) -> Vec<Action> {
        let mut took = vec![];
        for other in Action::ALL {
            if other != a && self.keys(other).iter().any(|&(om, ok)| same(om, m) && ok == k) {
                let rest: Vec<_> = self.keys(other).into_iter().filter(|&(om, ok)| !(same(om, m) && ok == k)).collect();
                self.chosen[other.index()] = Some(rest.first().map_or(Choice::Nothing, |&(m, k)| Choice::Keys(m, k)));
                took.push(other);
            }
        }
        // Picking a command's own default puts it back on its defaults.
        let is_default = a.defaults().first().is_some_and(|&(dm, dk)| same(dm, m) && dk == k);
        self.chosen[a.index()] = if is_default { None } else { Some(Choice::Keys(m, k)) };
        took
    }

    pub fn clear(&mut self, a: Action) {
        self.chosen[a.index()] = Some(Choice::Nothing);
    }

    pub fn reset(&mut self, a: Action) {
        self.chosen[a.index()] = None;
    }

    /// Takes a press of one of the command's combinations out of this frame's input. Commands
    /// with more modifier keys are asked first by `pressed`, so Ctrl+Shift+S isn't taken as Ctrl+S.
    fn consume(&self, ctx: &egui::Context, a: Action) -> bool {
        self.keys(a).iter().any(|&(m, k)| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k))))
    }

    /// The commands pressed this frame, each once, those with more modifiers checked first.
    pub fn pressed(&self, ctx: &egui::Context, typing: bool) -> Vec<Action> {
        let mut order: Vec<(usize, Action)> = Action::ALL
            .iter()
            .filter(|a| !typing || a.while_typing())
            .map(|&a| (self.keys(a).iter().map(|(m, _)| m.shift as usize + m.alt as usize + m.command as usize + m.ctrl as usize).max().unwrap_or(0), a))
            .collect();
        order.sort_by(|x, y| y.0.cmp(&x.0));
        order.into_iter().filter(|&(_, a)| self.consume(ctx, a)).map(|(_, a)| a).collect()
    }
}

/// Ctrl and Command count as the same key, so a file made on a Mac works elsewhere.
fn same(a: Modifiers, b: Modifiers) -> bool {
    a.shift == b.shift && a.alt == b.alt && (a.command || a.ctrl || a.mac_cmd) == (b.command || b.ctrl || b.mac_cmd)
}

/// "Ctrl+Shift+S", with the platform's name for the command key.
pub fn shortcut_text(m: Modifiers, k: Key) -> String {
    let mut parts: Vec<&str> = vec![];
    if m.command || m.ctrl || m.mac_cmd {
        parts.push(if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" });
    }
    if m.alt {
        parts.push(if cfg!(target_os = "macos") { "Option" } else { "Alt" });
    }
    if m.shift {
        parts.push("Shift");
    }
    let key = match k {
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        Key::Equals => "=",
        Key::Plus => "+",
        Key::Minus => "-",
        Key::Slash => "/",
        k => k.symbol_or_name(),
    };
    parts.push(key);
    parts.join("+")
}

/// A key press the shortcuts window can use for a command: it needs Ctrl, Alt or a function key,
/// so plain letters stay free for typing names.
pub fn usable(m: Modifiers, k: Key) -> bool {
    let modifier = m.command || m.ctrl || m.mac_cmd || m.alt;
    let function = matches!(k, Key::F1 | Key::F3 | Key::F4 | Key::F5 | Key::F6 | Key::F7 | Key::F8 | Key::F9 | Key::F10 | Key::F11 | Key::F12);
    modifier || function
}

// Saved as {"save_as": "cmd+shift+S", "copy": "none"}: readable, and new commands or keys in later
// versions don't break older files.
impl serde::Serialize for Keymap {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = BTreeMap::new();
        for a in Action::ALL {
            match self.chosen[a.index()] {
                Some(Choice::Keys(m, k)) => {
                    let mut t = String::new();
                    for (on, name) in [(m.command || m.ctrl || m.mac_cmd, "cmd+"), (m.alt, "alt+"), (m.shift, "shift+")] {
                        if on {
                            t.push_str(name);
                        }
                    }
                    t.push_str(k.name());
                    map.insert(a.id(), t);
                }
                Some(Choice::Nothing) => {
                    map.insert(a.id(), "none".into());
                }
                None => {}
            }
        }
        map.serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Keymap {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let map = BTreeMap::<String, String>::deserialize(d)?;
        let mut keymap = Keymap::default();
        for a in Action::ALL {
            let Some(t) = map.get(a.id()) else { continue };
            if t == "none" {
                keymap.chosen[a.index()] = Some(Choice::Nothing);
                continue;
            }
            let mut m = Modifiers::NONE;
            let mut parts: Vec<&str> = t.split('+').collect();
            let Some(name) = parts.pop() else { continue };
            for p in parts {
                match p {
                    "cmd" => m = m | Modifiers::COMMAND,
                    "alt" => m.alt = true,
                    "shift" => m.shift = true,
                    _ => {}
                }
            }
            // A key this version doesn't know leaves the command on its default.
            if let Some(k) = Key::from_name(name) {
                keymap.chosen[a.index()] = Some(Choice::Keys(m, k));
            }
        }
        Ok(keymap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_given_to_one_command_leaves_the_other() {
        let mut keys = Keymap::default();
        assert_eq!(keys.text(Action::Save), shortcut_text(Modifiers::COMMAND, Key::S));
        let took = keys.bind(Action::Find, Modifiers::COMMAND, Key::S);
        assert_eq!(took, vec![Action::Save]);
        assert_eq!(keys.text(Action::Find), shortcut_text(Modifiers::COMMAND, Key::S));
        assert_eq!(keys.text(Action::Save), "");
        // Redo keeps its second combination when its first goes elsewhere.
        keys.bind(Action::Duplicate, Modifiers::COMMAND, Key::Y);
        assert_eq!(keys.keys(Action::Redo), vec![(Modifiers { shift: true, ..Modifiers::COMMAND }, Key::Z)]);
        keys.reset(Action::Save);
        assert!(keys.is_default(Action::Save));
    }

    #[test]
    fn choices_survive_saving() {
        let mut keys = Keymap::default();
        keys.bind(Action::Fit, Modifiers { alt: true, ..Modifiers::COMMAND }, Key::F);
        keys.clear(Action::Paste);
        let text = serde_json::to_string(&keys).unwrap();
        let back: Keymap = serde_json::from_str(&text).unwrap();
        assert_eq!(back.keys(Action::Fit).len(), 1);
        assert!(same(back.keys(Action::Fit)[0].0, Modifiers { alt: true, ..Modifiers::COMMAND }));
        assert!(back.keys(Action::Paste).is_empty());
        assert!(back.is_default(Action::Save));
        assert!(serde_json::from_str::<Keymap>(r#"{"save":"cmd+NoSuchKey","old":"cmd+Q"}"#).unwrap().is_default(Action::Save));
    }
}
