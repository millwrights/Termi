//! Rebindable shortcuts. Defaults live here; settings store only overrides, as
//! `shortcut.<id>=<spec>[;<spec>]` lines, e.g. `shortcut.split_right=cmd+d;cmd+backslash`.

use std::collections::BTreeMap;

use eframe::egui::{self, Event, Key, Modifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    NewTab,
    CloseTab,
    RenameTab,
    SplitRight,
    SplitDown,
    /// The active pane fills the screen, or goes back to its split.
    ZoomPane,
    ToggleTree,
    ToggleBoard,
    ToggleAgents,
    /// System-wide, see `hotkey`.
    AgentsAnywhere,
    /// System-wide: the command bar.
    RunCommand,
    ToggleAwake,
    Settings,
    NewNote,
    FitBoard,
    SaveFile,
    ToggleMarkdown,
    AddNote,
    SendNotes,
}

pub const ACTIONS: [Action; 19] = [
    Action::NewTab,
    Action::CloseTab,
    Action::RenameTab,
    Action::SplitRight,
    Action::SplitDown,
    Action::ZoomPane,
    Action::ToggleTree,
    Action::ToggleBoard,
    Action::ToggleAgents,
    Action::AgentsAnywhere,
    Action::RunCommand,
    Action::ToggleAwake,
    Action::Settings,
    Action::NewNote,
    Action::FitBoard,
    Action::SaveFile,
    Action::ToggleMarkdown,
    Action::AddNote,
    Action::SendNotes,
];

impl Action {
    pub fn id(self) -> &'static str {
        match self {
            Action::NewTab => "new_tab",
            Action::CloseTab => "close_tab",
            Action::RenameTab => "rename_tab",
            Action::SplitRight => "split_right",
            Action::SplitDown => "split_down",
            Action::ZoomPane => "zoom_pane",
            Action::ToggleTree => "toggle_tree",
            Action::ToggleBoard => "toggle_board",
            Action::ToggleAgents => "toggle_agents",
            Action::AgentsAnywhere => "agents_anywhere",
            Action::RunCommand => "run_command",
            Action::ToggleAwake => "toggle_awake",
            Action::Settings => "settings",
            Action::NewNote => "new_note",
            Action::FitBoard => "fit_board",
            Action::SaveFile => "save_file",
            Action::ToggleMarkdown => "toggle_markdown",
            Action::AddNote => "add_note",
            Action::SendNotes => "send_notes",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::NewTab => "new tab",
            Action::CloseTab => "close tab",
            Action::RenameTab => "rename tab",
            Action::SplitRight => "split right",
            Action::SplitDown => "split down",
            Action::ZoomPane => "enlarge / restore pane",
            Action::ToggleTree => "toggle file tree",
            Action::ToggleBoard => "toggle terminal board",
            Action::ToggleAgents => "toggle agent sessions",
            Action::AgentsAnywhere => "agent sessions, any app",
            Action::RunCommand => "run a command, any app",
            Action::ToggleAwake => "toggle keep awake",
            Action::Settings => "settings",
            Action::NewNote => "new board note",
            Action::FitBoard => "fit board",
            Action::SaveFile => "save file",
            Action::ToggleMarkdown => "toggle markdown source",
            Action::AddNote => "add note to line",
            Action::SendNotes => "send notes to agent",
        }
    }

    /// The first binding is the primary one shown in the menu bar.
    fn defaults(self) -> Vec<Binding> {
        let cmd = |key| Binding::new(key, Mods::CMD);
        let cmd_shift = |key| Binding::new(key, Mods::CMD_SHIFT);
        match self {
            Action::NewTab => vec![cmd(Key::T)],
            Action::CloseTab => vec![cmd(Key::W)],
            Action::RenameTab => vec![cmd(Key::R)],
            Action::SplitRight => vec![cmd(Key::D), cmd(Key::Backslash)],
            Action::SplitDown => vec![cmd_shift(Key::D), cmd_shift(Key::Backslash)],
            Action::ZoomPane => vec![cmd_shift(Key::Enter)],
            Action::ToggleTree => vec![cmd(Key::B)],
            Action::ToggleBoard => vec![cmd(Key::G)],
            Action::ToggleAgents => vec![cmd(Key::J)],
            Action::AgentsAnywhere => vec![Binding::new(Key::J, Mods { ctrl: true, alt: true, ..Mods::CMD })],
            Action::RunCommand => vec![Binding::new(Key::Space, Mods { ctrl: true, alt: true, ..Mods::CMD })],
            Action::ToggleAwake => vec![cmd_shift(Key::K)],
            Action::Settings => vec![cmd(Key::Comma)],
            Action::NewNote => vec![cmd(Key::N)],
            Action::FitBoard => vec![cmd(Key::Num0)],
            Action::SaveFile => vec![cmd(Key::S)],
            Action::ToggleMarkdown => vec![cmd(Key::E)],
            Action::AddNote => vec![cmd(Key::Quote)],
            Action::SendNotes => vec![cmd(Key::Enter)],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mods {
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Mods {
    const NONE: Mods = Mods { command: false, shift: false, alt: false, ctrl: false };
    const CMD: Mods = Mods { command: true, ..Mods::NONE };
    const CMD_SHIFT: Mods = Mods { shift: true, ..Mods::CMD };

    fn of(m: Modifiers) -> Mods {
        Mods { command: m.command, shift: m.shift, alt: m.alt, ctrl: m.ctrl }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub key: Key,
    pub mods: Mods,
}

impl Binding {
    fn new(key: Key, mods: Mods) -> Binding {
        Binding { key, mods }
    }

    /// Exact match: extra shift or alt does not count, unlike `consume_key`.
    fn matches(&self, key: Key, m: Modifiers) -> bool {
        self.key == key && self.mods == Mods::of(m)
    }

    pub fn from_event(key: Key, m: Modifiers) -> Binding {
        Binding::new(key, Mods::of(m))
    }

    pub fn modifiers(&self) -> Modifiers {
        Modifiers {
            command: self.mods.command,
            mac_cmd: self.mods.command,
            shift: self.mods.shift,
            alt: self.mods.alt,
            ctrl: self.mods.ctrl,
            ..Modifiers::NONE
        }
    }

    /// Why a recorded key cannot be a shortcut, if it cannot.
    pub fn check(&self) -> Result<(), String> {
        if !self.mods.command {
            return Err("hold ⌘ with the key, plain keys belong to the terminal".into());
        }
        let numbered = matches!(
            self.key,
            Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4 | Key::Num5 | Key::Num6 | Key::Num7 | Key::Num8 | Key::Num9
        );
        let copy_paste_quit = self.mods == Mods::CMD && matches!(self.key, Key::C | Key::V | Key::Q | Key::H | Key::M);
        if numbered || copy_paste_quit {
            return Err(format!("{} is reserved", self.symbols()));
        }
        if key_info(self.key).is_none() {
            return Err("that key can't be a shortcut".into());
        }
        Ok(())
    }

    /// `cmd+shift+d`
    pub fn spec(&self) -> String {
        let mut parts = Vec::new();
        if self.mods.command {
            parts.push("cmd".to_string());
        }
        if self.mods.ctrl {
            parts.push("ctrl".into());
        }
        if self.mods.alt {
            parts.push("alt".into());
        }
        if self.mods.shift {
            parts.push("shift".into());
        }
        parts.push(key_info(self.key).map_or_else(String::new, |i| i.name));
        parts.join("+")
    }

    pub fn parse(spec: &str) -> Option<Binding> {
        let mut parts: Vec<&str> = spec.split('+').map(str::trim).collect();
        let key = key_from_name(parts.pop()?)?;
        let mut mods = Mods::NONE;
        for m in parts {
            match m {
                "cmd" => mods.command = true,
                "shift" => mods.shift = true,
                "alt" => mods.alt = true,
                "ctrl" => mods.ctrl = true,
                _ => return None,
            }
        }
        Some(Binding::new(key, mods))
    }

    /// `⇧⌘D`, as shown in the settings and the menu bar.
    pub fn symbols(&self) -> String {
        // macOS order: ⌃ ⌥ ⇧ ⌘
        let mut s = String::new();
        if self.mods.ctrl {
            s.push('⌃');
        }
        if self.mods.alt {
            s.push('⌥');
        }
        if self.mods.shift {
            s.push('⇧');
        }
        if self.mods.command {
            s.push('⌘');
        }
        s.push_str(&key_info(self.key).map_or_else(String::new, |i| i.label));
        s
    }

    /// Menu key equivalent and AppKit modifier bits (⌘ 1<<20, ⌃ 1<<18, ⌥ 1<<19, ⇧ 1<<17).
    /// A shifted letter or symbol uses its shifted character, so shift is only in the mask for keys without one.
    pub fn equivalent(&self) -> (String, usize) {
        const CMD: usize = 1 << 20;
        const CTRL: usize = 1 << 18;
        const ALT: usize = 1 << 19;
        const SHIFT: usize = 1 << 17;
        let Some(info) = key_info(self.key) else { return (String::new(), 0) };
        let mut mask = 0;
        if self.mods.command {
            mask |= CMD;
        }
        if self.mods.ctrl {
            mask |= CTRL;
        }
        if self.mods.alt {
            mask |= ALT;
        }
        let ch = match (self.mods.shift, info.shifted) {
            (true, Some(shifted)) => shifted,
            (true, None) => {
                mask |= SHIFT;
                info.eq
            }
            (false, _) => info.eq,
        };
        (ch, mask)
    }
}

/// The binding as an AppKit key event reports it: possible characters, and modifier bits including shift.
#[cfg(target_os = "macos")]
pub fn event_match(binding: &Binding) -> (Vec<String>, usize) {
    let Some(info) = key_info(binding.key) else { return (Vec::new(), 0) };
    let mut chars = vec![info.eq];
    chars.extend(info.shifted);
    // The delete key types DEL, but its menu equivalent is backspace.
    if binding.key == Key::Backspace {
        chars.push("\u{7f}".into());
    }
    let shift = if binding.mods.shift { 1 << 17 } else { 0 };
    (chars, binding.equivalent().1 | shift)
}

struct KeyInfo {
    name: String,
    label: String,
    /// Key equivalent character, unshifted.
    eq: String,
    /// Key equivalent character with shift held, when the key has one.
    shifted: Option<String>,
}

const LETTERS: [Key; 26] = [
    Key::A, Key::B, Key::C, Key::D, Key::E, Key::F, Key::G, Key::H, Key::I, Key::J, Key::K, Key::L, Key::M,
    Key::N, Key::O, Key::P, Key::Q, Key::R, Key::S, Key::T, Key::U, Key::V, Key::W, Key::X, Key::Y, Key::Z,
];
const DIGITS: [Key; 10] = [
    Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9,
];

/// (name, key, label, key equivalent, shifted key equivalent).
/// Arrow and delete keys use AppKit's private-use function-key characters.
const SYMBOLS: &[(&str, Key, &str, &str, Option<&str>)] = &[
    ("backslash", Key::Backslash, "\\", "\\", Some("|")),
    ("comma", Key::Comma, ",", ",", Some("<")),
    ("period", Key::Period, ".", ".", Some(">")),
    ("slash", Key::Slash, "/", "/", Some("?")),
    ("semicolon", Key::Semicolon, ";", ";", Some(":")),
    ("quote", Key::Quote, "'", "'", Some("\"")),
    ("minus", Key::Minus, "-", "-", Some("_")),
    ("equals", Key::Equals, "=", "=", Some("+")),
    ("bracketleft", Key::OpenBracket, "[", "[", Some("{")),
    ("bracketright", Key::CloseBracket, "]", "]", Some("}")),
    ("backtick", Key::Backtick, "`", "`", Some("~")),
    ("enter", Key::Enter, "↵", "\r", None),
    ("tab", Key::Tab, "⇥", "\t", None),
    ("space", Key::Space, "␣", " ", None),
    ("backspace", Key::Backspace, "⌫", "\u{8}", None),
    ("delete", Key::Delete, "⌦", "\u{f728}", None),
    ("up", Key::ArrowUp, "↑", "\u{f700}", None),
    ("down", Key::ArrowDown, "↓", "\u{f701}", None),
    ("left", Key::ArrowLeft, "←", "\u{f702}", None),
    ("right", Key::ArrowRight, "→", "\u{f703}", None),
];

fn key_info(key: Key) -> Option<KeyInfo> {
    if let Some(i) = LETTERS.iter().position(|k| *k == key) {
        let c = (b'a' + i as u8) as char;
        return Some(KeyInfo {
            name: c.to_string(),
            label: c.to_ascii_uppercase().to_string(),
            eq: c.to_string(),
            shifted: Some(c.to_ascii_uppercase().to_string()),
        });
    }
    if let Some(i) = DIGITS.iter().position(|k| *k == key) {
        let c = (b'0' + i as u8) as char;
        return Some(KeyInfo { name: c.to_string(), label: c.to_string(), eq: c.to_string(), shifted: None });
    }
    SYMBOLS.iter().find(|s| s.1 == key).map(|&(name, _, label, eq, shifted)| KeyInfo {
        name: name.into(),
        label: label.into(),
        eq: eq.into(),
        shifted: shifted.map(String::from),
    })
}

fn key_from_name(name: &str) -> Option<Key> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_lowercase() {
            return Some(LETTERS[(c as u8 - b'a') as usize]);
        }
        if c.is_ascii_digit() {
            return Some(DIGITS[(c as u8 - b'0') as usize]);
        }
    }
    SYMBOLS.iter().find(|s| s.0 == name).map(|s| s.1)
}

/// The keys with a binding that differs from the default. Every other action uses its default.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Keymap {
    overrides: BTreeMap<Action, Vec<Binding>>,
}

impl Keymap {
    pub fn bindings(&self, action: Action) -> Vec<Binding> {
        self.overrides.get(&action).cloned().unwrap_or_else(|| action.defaults())
    }

    pub fn primary(&self, action: Action) -> Binding {
        self.bindings(action)[0]
    }

    pub fn is_default(&self, action: Action) -> bool {
        !self.overrides.contains_key(&action)
    }

    /// Replaces the action's bindings. Equal to the default means no override is stored.
    pub fn set(&mut self, action: Action, bindings: Vec<Binding>) {
        if bindings.is_empty() || bindings == action.defaults() {
            self.overrides.remove(&action);
        } else {
            self.overrides.insert(action, bindings);
        }
    }

    pub fn reset(&mut self, action: Action) {
        self.overrides.remove(&action);
    }

    /// Another action already using `binding`.
    pub fn owner(&self, binding: Binding, except: Action) -> Option<Action> {
        ACTIONS
            .into_iter()
            .filter(|a| *a != except)
            .find(|a| self.bindings(*a).contains(&binding))
    }

    /// Takes the key press for `action` from this frame's input. Exact modifier match.
    pub fn take(&self, ctx: &egui::Context, action: Action) -> bool {
        let bindings = self.bindings(action);
        ctx.input_mut(|i| {
            let at = i.events.iter().position(|e| {
                matches!(e, Event::Key { key, pressed: true, modifiers, .. }
                    if bindings.iter().any(|b| b.matches(*key, *modifiers)))
            });
            at.map(|at| i.events.remove(at)).is_some()
        })
    }

    pub fn serialize(&self) -> String {
        self.overrides
            .iter()
            .map(|(a, bs)| {
                let specs: Vec<String> = bs.iter().map(Binding::spec).collect();
                format!("shortcut.{}={}\n", a.id(), specs.join(";"))
            })
            .collect()
    }

    /// Reads one `shortcut.<id>=<specs>` line. Unknown or invalid values keep the default.
    pub fn load(&mut self, key: &str, value: &str) {
        let Some(id) = key.strip_prefix("shortcut.") else { return };
        let Some(action) = ACTIONS.into_iter().find(|a| a.id() == id) else { return };
        let bindings: Option<Vec<Binding>> = value
            .split(';')
            .map(|s| Binding::parse(s.trim()).filter(|b| b.check().is_ok()))
            .collect();
        if let Some(bindings) = bindings {
            self.set(action, bindings);
        }
    }
}

/// Settings screen state: which row is selected and whether a new key is being recorded.
#[derive(Default)]
pub struct View {
    pub cursor: usize,
    pub recording: bool,
    pub message: String,
}

/// Draws the shortcut list and handles its keys. Returns false when closed.
/// Tab (switching back to settings) is handled by the caller.
pub fn show(ui: &mut egui::Ui, font: &egui::FontId, keys: &mut Keymap, view: &mut View) -> bool {
    use egui::{Color32, RichText};

    let ctx = ui.ctx().clone();
    let n = ACTIONS.len();
    view.cursor = view.cursor.min(n - 1);
    let action = ACTIONS[view.cursor];
    if view.recording {
        let press = ctx.input_mut(|i| {
            let at = i.events.iter().position(|e| matches!(e, Event::Key { pressed: true, .. }));
            at.map(|at| i.events.remove(at))
        });
        if let Some(Event::Key { key, modifiers, .. }) = press {
            let bare_escape = key == Key::Escape && modifiers == Modifiers::NONE;
            if bare_escape {
                view.recording = false;
                view.message = "cancelled".into();
            } else {
                let binding = Binding::from_event(key, modifiers);
                match binding.check() {
                    Err(why) => view.message = why,
                    Ok(()) => match keys.owner(binding, action) {
                        Some(other) => {
                            view.message = format!("{} is used by {}", binding.symbols(), other.label());
                        }
                        None => {
                            keys.set(action, vec![binding]);
                            view.recording = false;
                            view.message = format!("{} set to {}", action.label(), binding.symbols());
                        }
                    },
                }
            }
        }
    } else {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            return false;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
            view.cursor = (view.cursor + n - 1) % n;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
            view.cursor = (view.cursor + 1) % n;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            view.recording = true;
            view.message = "press the new shortcut · esc cancels".into();
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace) | i.consume_key(Modifiers::NONE, Key::Delete)) {
            keys.reset(action);
            view.message = format!("{} reset to {}", action.label(), default_symbols(action));
        }
    }
    // a terminal clips long lines, it doesn't wrap them
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    let t = |s: String| RichText::new(s).font(font.clone());
    ui.label(t("── shortcuts ── ↑↓ move · ⏎ record · ⌫ reset · tab settings · esc close".into()).color(Color32::from_gray(127)));
    ui.label(t(String::new()));
    let w = ACTIONS.iter().map(|a| a.label().chars().count()).max().unwrap_or(0);
    for (i, a) in ACTIONS.iter().enumerate() {
        let shown = if i == view.cursor && view.recording {
            "…".to_string()
        } else {
            let names: Vec<String> = keys.bindings(*a).iter().map(Binding::symbols).collect();
            let mark = if keys.is_default(*a) { "" } else { "  (custom)" };
            format!("{}{mark}", names.join("  "))
        };
        let line = t(format!(" {} {:<w$}  {shown} ", if i == view.cursor { '>' } else { ' ' }, a.label()));
        ui.label(if i == view.cursor {
            line.color(crate::term::background()).background_color(crate::term::foreground())
        } else {
            line.color(crate::term::foreground())
        });
    }
    ui.label(t(String::new()));
    ui.label(t(format!("   {}", view.message)).color(Color32::from_gray(127)));
    true
}

fn default_symbols(action: Action) -> String {
    action.defaults().iter().map(Binding::symbols).collect::<Vec<_>>().join("  ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_shipped_keys() {
        let keys = Keymap::default();
        assert_eq!(keys.primary(Action::SplitRight).symbols(), "⌘D");
        assert_eq!(keys.primary(Action::SplitDown).symbols(), "⇧⌘D");
        assert_eq!(keys.bindings(Action::SplitDown)[1].symbols(), "⇧⌘\\");
        assert_eq!(keys.primary(Action::SendNotes).symbols(), "⌘↵");
        assert!(keys.is_default(Action::NewTab));
        assert_eq!(keys.serialize(), "");
    }

    #[test]
    fn spec_roundtrip_and_overrides_only() {
        let mut keys = Keymap::default();
        keys.load("shortcut.split_down", "cmd+shift+x;cmd+backslash");
        assert_eq!(keys.serialize(), "shortcut.split_down=cmd+shift+x;cmd+backslash\n");
        let mut again = Keymap::default();
        for line in keys.serialize().lines() {
            let (k, v) = line.split_once('=').unwrap();
            again.load(k, v);
        }
        assert_eq!(again, keys);
        // back to default stores nothing
        keys.set(Action::SplitDown, Action::SplitDown.defaults());
        assert_eq!(keys.serialize(), "");
    }

    #[test]
    fn bad_values_keep_the_default() {
        let mut keys = Keymap::default();
        keys.load("shortcut.new_tab", "d");          // no ⌘
        keys.load("shortcut.new_tab", "cmd+nope");   // unknown key
        keys.load("shortcut.new_tab", "cmd+1");      // reserved
        keys.load("shortcut.bogus", "cmd+x");        // unknown action
        keys.load("shortcut.new_tab", "");           // empty
        assert_eq!(keys, Keymap::default());
    }

    #[test]
    fn reserved_and_plain_keys_are_refused() {
        assert!(Binding::from_event(Key::A, Modifiers::NONE).check().is_err());
        assert!(Binding::from_event(Key::Num3, Modifiers::COMMAND).check().is_err());
        assert!(Binding::from_event(Key::C, Modifiers::COMMAND).check().is_err());
        assert!(Binding::from_event(Key::C, Modifiers::COMMAND | Modifiers::SHIFT).check().is_ok());
        assert!(Binding::from_event(Key::X, Modifiers::COMMAND | Modifiers::SHIFT).check().is_ok());
        assert!(Binding::from_event(Key::Escape, Modifiers::COMMAND).check().is_err());
    }

    #[test]
    fn owner_finds_conflicts() {
        let keys = Keymap::default();
        let cmd_d = Binding::from_event(Key::D, Modifiers::COMMAND);
        assert_eq!(keys.owner(cmd_d, Action::SplitDown), Some(Action::SplitRight));
        assert_eq!(keys.owner(cmd_d, Action::SplitRight), None);
    }

    #[test]
    fn menu_equivalents() {
        const CMD: usize = 1 << 20;
        const SHIFT: usize = 1 << 17;
        let keys = Keymap::default();
        assert_eq!(keys.primary(Action::NewTab).equivalent(), ("t".into(), CMD));
        assert_eq!(keys.primary(Action::SplitDown).equivalent(), ("D".into(), CMD));
        assert_eq!(keys.bindings(Action::SplitDown)[1].equivalent(), ("|".into(), CMD));
        assert_eq!(keys.primary(Action::Settings).equivalent(), (",".into(), CMD));
        assert_eq!(keys.primary(Action::SendNotes).equivalent(), ("\r".into(), CMD));
        let digit = Binding::new(Key::Num5, Mods::CMD_SHIFT);
        assert_eq!(digit.equivalent(), ("5".into(), CMD | SHIFT));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn event_match_keeps_shift_and_both_characters() {
        let keys = Keymap::default();
        assert_eq!(event_match(&keys.primary(Action::ToggleAgents)), (vec!["j".into(), "J".into()], 1 << 20));
        assert_eq!(event_match(&keys.primary(Action::ToggleAwake)), (vec!["k".into(), "K".into()], (1 << 20) | (1 << 17)));
        let delete = Binding::new(Key::Backspace, Mods::CMD);
        assert_eq!(event_match(&delete).0, ["\u{8}", "\u{7f}"]);
    }

    #[test]
    fn every_action_default_is_valid_and_unique() {
        let keys = Keymap::default();
        let mut seen = Vec::new();
        for a in ACTIONS {
            for b in keys.bindings(a) {
                assert!(b.check().is_ok(), "{:?} default {} is invalid", a, b.symbols());
                assert!(!seen.contains(&b), "{} is bound twice", b.symbols());
                seen.push(b);
            }
        }
    }

    #[test]
    fn recording_sets_a_binding_and_refuses_taken_ones() {
        let mut h = egui_kittest::Harness::builder().build_ui_state(
            |ui, state: &mut (Keymap, View)| {
                show(ui, &egui::FontId::monospace(14.0), &mut state.0, &mut state.1);
            },
            (Keymap::default(), View::default()),
        );
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert!(h.state().1.recording);
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::X);
        h.run();
        assert!(!h.state().1.recording);
        assert_eq!(h.state().0.primary(Action::NewTab).symbols(), "⇧⌘X");
        assert_eq!(h.state().1.message, "new tab set to ⇧⌘X");

        // close tab is row 1; ⌘D already belongs to split right
        h.key_press(Key::ArrowDown);
        h.key_press(Key::Enter);
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::D);
        h.run();
        assert!(h.state().1.recording);
        assert_eq!(h.state().1.message, "⌘D is used by split right");
        assert!(h.state().0.is_default(Action::CloseTab));

        h.key_press(Key::Escape);
        h.run();
        assert!(!h.state().1.recording);
        assert_eq!(h.state().1.message, "cancelled");
    }

    #[test]
    fn shortcuts_page_snapshot() {
        let _theme = crate::term::THEME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(720.0, 420.0)).build_ui_state(
            |ui, state: &mut (Keymap, View)| {
                show(ui, &egui::FontId::monospace(14.0), &mut state.0, &mut state.1);
            },
            (Keymap::default(), View::default()),
        );
        crate::apply(&h.ctx, &crate::settings::Settings::default());
        h.run();
        h.snapshot("shortcuts_page");
    }
}
