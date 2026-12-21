//! Which keys run which commands. Starts from `SHORTCUTS`; the changes are kept with the settings.
use egui::{Key, Modifiers};

use crate::application::menus::{Cmd, MENUS, SHORTCUTS};

/// A key as shown, in signs that the font has.
pub fn sign(key: Key) -> &'static str {
    match key {
        Key::ArrowLeft => "←",
        Key::ArrowRight => "→",
        Key::ArrowUp => "↑",
        Key::ArrowDown => "↓",
        Key::Escape => "Esc",
        Key::Quote => "'",
        k => k.symbol_or_name(),
    }
}

/// A key with the modifiers held.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Combo {
    pub mods: Modifiers,
    pub key: Key,
}

impl Combo {
    /// Ctrl and Cmd are one key here, so that a key is equal however it was made.
    pub fn new(mut mods: Modifiers, key: Key) -> Self {
        let ctrl = mods.ctrl || mods.command;
        (mods.ctrl, mods.command, mods.mac_cmd) = (ctrl, ctrl, false);
        Self { mods, key }
    }
    /// As shown: `Ctrl+Shift+S`.
    pub fn text(self) -> String {
        self.parts(sign(self.key))
    }
    /// As stored: key names that `Key::from_name` reads.
    fn stored(self) -> String {
        self.parts(self.key.name())
    }
    fn parts(self, key: &str) -> String {
        let m = self.mods;
        let names = [(m.ctrl || m.command, "Ctrl"), (m.shift, "Shift"), (m.alt, "Alt")];
        let mut out: Vec<&str> = names.iter().filter(|n| n.0).map(|n| n.1).collect();
        out.push(key);
        out.join("+")
    }
    pub fn read(text: &str) -> Option<Self> {
        let mut mods = Modifiers::NONE;
        let words: Vec<&str> = text.trim().split('+').collect();
        // `Ctrl++` ends in an empty word: the key is Plus.
        let (key, held) = match words.as_slice() {
            [held @ .., "", ""] => ("Plus", held),
            [held @ .., key] => (*key, held),
            [] => return None,
        };
        for w in held {
            mods |= match w.to_lowercase().as_str() {
                "ctrl" => Modifiers::CTRL | Modifiers::COMMAND,
                "shift" => Modifiers::SHIFT,
                "alt" => Modifiers::ALT,
                _ => return None,
            };
        }
        Some(Self::new(mods, Key::from_name(key)?))
    }
    fn held(self) -> usize {
        [self.mods.ctrl || self.mods.command, self.mods.shift, self.mods.alt].iter().filter(|b| **b).count()
    }
}

/// A command that a key can run.
pub struct Action {
    /// Its name in the settings file.
    pub id: String,
    pub label: &'static str,
    /// The menu it is in.
    pub group: &'static str,
    pub cmd: Cmd,
    /// Its key is part of how the app works, and cannot be changed here.
    pub fixed: Option<&'static str>,
}

/// Keys that the app reads in its own way.
pub fn fixed(cmd: Cmd) -> Option<&'static str> {
    match cmd {
        Cmd::AddNode => Some("Tab"),
        Cmd::Exit => Some("Alt+F4"),
        _ => None,
    }
}

/// Every command of the menus once, and the arrow keys.
pub fn actions() -> Vec<Action> {
    let mut out: Vec<Action> = vec![];
    for (group, items) in MENUS {
        for &(label, _, cmd) in items {
            let Some(cmd) = cmd.filter(|c| !matches!(c, Cmd::Add(_))) else { continue };
            if out.iter().any(|a| a.cmd == cmd) {
                continue;
            }
            let id: String = label
                .to_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect::<String>()
                .split('_')
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
                .join("_");
            out.push(Action { id, label, group, cmd, fixed: fixed(cmd) });
        }
    }
    let arrows = [("Select left", -1, 0), ("Select right", 1, 0), ("Select up", 0, -1), ("Select down", 0, 1)];
    for (label, x, y) in arrows {
        let id = label.to_lowercase().replace(' ', "_");
        out.push(Action { id, label, group: "Graph", cmd: Cmd::Arrow(x, y), fixed: None });
    }
    out
}

#[derive(Clone, PartialEq, Debug)]
pub struct Keymap {
    binds: Vec<(Combo, Cmd)>,
}

impl Default for Keymap {
    fn default() -> Self {
        Self { binds: SHORTCUTS.iter().map(|&(mods, key, cmd)| (Combo::new(mods, key), cmd)).collect() }
    }
}

const LINE: &str = "key ";

impl Keymap {
    /// The keys of a command.
    pub fn of(&self, cmd: Cmd) -> Vec<Combo> {
        self.binds.iter().filter(|b| b.1 == cmd).map(|b| b.0).collect()
    }
    /// What a key runs now.
    pub fn who(&self, combo: Combo) -> Option<Cmd> {
        self.binds.iter().find(|b| b.0 == combo).map(|b| b.1)
    }
    /// The keys of a command, for a menu.
    pub fn text(&self, cmd: Cmd) -> String {
        self.of(cmd).first().map(|c| c.text()).unwrap_or_default()
    }
    /// Gives a key to a command. Returns the command that had it.
    pub fn bind(&mut self, combo: Combo, cmd: Cmd, instead_of: Option<Combo>) -> Option<Cmd> {
        let had = self.who(combo).filter(|c| *c != cmd);
        self.binds.retain(|b| b.0 != combo && !(b.1 == cmd && Some(b.0) == instead_of));
        self.binds.push((combo, cmd));
        had
    }
    pub fn unbind(&mut self, combo: Combo) {
        self.binds.retain(|b| b.0 != combo);
    }
    /// Gives a command its keys of a new app again, unless another command has taken one since.
    pub fn reset(&mut self, cmd: Cmd) {
        self.binds.retain(|b| b.1 != cmd);
        for (combo, c) in Self::default().binds.into_iter().filter(|b| b.1 == cmd) {
            if self.who(combo).is_none() {
                self.binds.push((combo, c));
            }
        }
    }
    pub fn changed(&self, cmd: Cmd) -> bool {
        let mut a = self.of(cmd);
        let mut b = Self::default().of(cmd);
        let key = |c: &Combo| c.stored();
        a.sort_by_key(key);
        b.sort_by_key(key);
        a != b
    }
    /// In the order to check them: a key with more modifiers before the same key with fewer.
    pub fn ordered(&self) -> Vec<(Modifiers, Key, Cmd)> {
        let mut out: Vec<_> = self.binds.iter().map(|b| (b.0.held(), b.0.mods, b.0.key, b.1)).collect();
        out.sort_by_key(|b| std::cmp::Reverse(b.0));
        out.into_iter().map(|(_, m, k, c)| (m, k, c)).collect()
    }

    /// Settings lines for what differs from a new app: `key save Ctrl+S, F2`. No keys: `key save`.
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![];
        for a in actions().iter().filter(|a| self.changed(a.cmd)) {
            let keys: Vec<String> = self.of(a.cmd).iter().map(|c| c.stored()).collect();
            out.push(format!("{LINE}{} {}", a.id, keys.join(", ")).trim_end().to_string());
        }
        out
    }
    /// Reads such lines, and leaves out what it does not know.
    pub fn read(text: &str) -> Self {
        let mut map = Self::default();
        let all = actions();
        for line in text.lines().filter_map(|l| l.strip_prefix(LINE)) {
            let (id, keys) = line.split_once(' ').unwrap_or((line, ""));
            let Some(a) = all.iter().find(|a| a.id == id.trim() && a.fixed.is_none()) else { continue };
            map.binds.retain(|b| b.1 != a.cmd);
            for combo in keys.split(", ").filter_map(Combo::read) {
                map.bind(combo, a.cmd, None);
            }
        }
        map
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_written_and_read_back() {
        for (m, k, _) in SHORTCUTS {
            let c = Combo::new(*m, *k);
            assert_eq!(Combo::read(&c.stored()), Some(c), "{}", c.stored());
        }
        assert_eq!(Combo::read("Ctrl++").map(|c| c.key), Some(Key::Plus));
        assert_eq!(Combo::read("Hyper+S"), None);
    }

    #[test]
    fn changes_are_kept_and_a_taken_key_moves() {
        let mut map = Keymap::default();
        assert!(map.lines().is_empty());
        let f2 = Combo::new(Modifiers::NONE, Key::F8);
        let ctrl_s = Combo::read("Ctrl+S").unwrap();
        assert_eq!(map.bind(f2, Cmd::Save, None), None);
        // Ctrl+S goes from Save to Export, so Save keeps F2 only.
        assert_eq!(map.bind(ctrl_s, Cmd::Export, None), Some(Cmd::Save));
        assert_eq!(map.of(Cmd::Save), [f2]);
        let read = Keymap::read(&map.lines().join("\n"));
        assert_eq!((read.of(Cmd::Save), read.who(ctrl_s)), (vec![f2], Some(Cmd::Export)));
        map.reset(Cmd::Save);
        assert!(map.of(Cmd::Save).is_empty(), "Ctrl+S is taken, and F8 was not Save's at first");
        // A key with Shift is checked before the same key without.
        let order = Keymap::default().ordered();
        let at = |cmd| order.iter().position(|o| o.2 == cmd).unwrap();
        assert!(at(Cmd::SaveAs) < at(Cmd::Save));
    }

    #[test]
    fn every_action_has_its_own_name() {
        let all = actions();
        for a in &all {
            assert_eq!(all.iter().filter(|b| b.id == a.id).count(), 1, "{}", a.id);
        }
        for (_, _, cmd) in SHORTCUTS {
            assert!(all.iter().any(|a| a.cmd == *cmd), "{cmd:?} has a key but no name");
        }
    }
}
