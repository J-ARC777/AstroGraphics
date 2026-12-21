//! The window where keys are given to commands: a list of every command and its keys, to search and change.
use egui::{Color32, Key, Modifiers, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use super::App;
use crate::application::keys::{Action, Combo, actions, sign};
use crate::application::menus::{Cmd, MENUS};
use crate::application::ui::theme::{BG, BORDER, CHIP, FOCUS, QUIET, TEXT, WARN, quiet, regular, semibold, small};

#[derive(Default)]
pub struct KeysWindow {
    pub open: bool,
    filter: String,
    /// The command waiting for a key, and the key it will replace.
    listen: Option<(Cmd, Option<Combo>)>,
    /// A key that another command has: it moves only after a yes.
    taken: Option<Taken>,
    /// The modifiers that are clicked in the picture of the keyboard.
    held: Modifiers,
    /// The key that was clicked there. The list shows what it runs.
    pick: Option<Combo>,
    /// What the last change did, and whether that took a key from another command.
    note: Option<(String, bool)>,
}

struct Taken {
    combo: Combo,
    by: Cmd,
    cmd: Cmd,
    instead: Option<Combo>,
}

/// What a command is called in its menu.
fn title(cmd: Cmd) -> &'static str {
    actions().into_iter().find(|a| a.cmd == cmd).map_or("?", |a| a.label.trim_end_matches('…'))
}

/// What the app does with a key by itself.
fn own(combo: Combo) -> Option<&'static str> {
    if combo == Combo::new(Modifiers::NONE, Key::Space) {
        return Some("Image on full window while held");
    }
    actions().into_iter().find(|a| a.fixed.and_then(Combo::read) == Some(combo)).map(|a| a.label)
}

impl KeysWindow {
    /// Asks whether a key may move.
    pub fn asks(&self) -> bool {
        self.open && self.taken.is_some()
    }
    /// The answer is no.
    pub fn keep(&mut self) {
        self.taken = None;
    }
    /// Waits for a key, so that no other command may take it.
    pub fn listening(&self) -> bool {
        self.open && self.listen.is_some()
    }
}

/// A key on a little plate. Lit while it waits for a key.
fn plate(ui: &mut Ui, text: &str, lit: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.into(), regular(12.0), TEXT);
    let size = vec2(galley.size().x + 14.0, 20.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let edge = if lit {
        FOCUS
    } else if resp.hovered() {
        TEXT
    } else {
        BORDER
    };
    ui.painter().rect(
        rect,
        3.0,
        if lit { Color32::TRANSPARENT } else { CHIP },
        Stroke::new(1.0, edge),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(rect.center() - galley.size() * 0.5, galley, TEXT);
    resp
}

impl App {
    pub(super) fn keys_window(&mut self, ctx: &egui::Context) {
        if !self.keys.open {
            (self.keys.listen, self.keys.taken, self.keys.pick) = (None, None, None);
            return;
        }
        if let Some((cmd, instead)) = self.keys.listen {
            self.take_key(ctx, cmd, instead);
        }
        let mut open = true;
        egui::Window::new(RichText::new("KEYBOARD SHORTCUTS").font(semibold(13.0)))
            .open(&mut open)
            .collapsible(false)
            .default_size(SIZE)
            .default_pos(ctx.content_rect().center() - SIZE * 0.5)
            .min_width(560.0)
            .show(ctx, |ui| self.keys_list(ui));
        self.keys.open &= open;
    }

    /// The next key pressed goes to the command. Esc stops waiting.
    fn take_key(&mut self, ctx: &egui::Context, cmd: Cmd, instead: Option<Combo>) {
        let pressed = ctx.input_mut(|i| {
            let found = i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => Some(Combo::new(*modifiers, *key)),
                _ => None,
            });
            // Nothing else may see it: not a field, not a shortcut.
            i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
            found
        });
        let Some(combo) = pressed else { return };
        self.keys.listen = None;
        if combo.key == Key::Escape && combo.mods.is_none() {
            return;
        }
        if own(combo).is_some() {
            let text = format!("{} is part of how the app works and cannot be given to a command", combo.text());
            self.keys.note = Some((text, true));
            return;
        }
        match self.settings.keys.who(combo).filter(|by| *by != cmd) {
            Some(by) => self.keys.taken = Some(Taken { combo, by, cmd, instead }),
            None => self.give_key(combo, cmd, instead),
        }
    }

    fn give_key(&mut self, combo: Combo, cmd: Cmd, instead: Option<Combo>) {
        let had = self.settings.keys.bind(combo, cmd, instead);
        self.keys.note = Some(match had {
            Some(other) => (format!("{} now runs {}; {} has lost it", combo.text(), title(cmd), title(other)), true),
            None => (format!("{} now runs {}", combo.text(), title(cmd)), false),
        });
        self.save_keys();
    }

    /// Asks whether a key may move from one command to another.
    fn ask_taken(&mut self, ui: &mut Ui) {
        let Some(t) = self.keys.taken.take() else { return };
        let mut answer = None;
        ui.horizontal(|ui| {
            let text = format!("{} runs {}. Give it to {}?", t.combo.text(), title(t.by), title(t.cmd));
            ui.label(RichText::new(text).font(regular(13.0)).color(WARN));
            if ui.button("REASSIGN").clicked() {
                answer = Some(true);
            }
            if ui.button("CANCEL").clicked() {
                answer = Some(false);
            }
        });
        match answer {
            Some(true) => self.give_key(t.combo, t.cmd, t.instead),
            Some(false) => {}
            None => self.keys.taken = Some(t),
        }
    }

    /// The keyboard. Light keys run something with the modifiers that are held or clicked.
    fn keyboard(&mut self, ui: &mut Ui) {
        let unit = ui.available_width() / 15.0;
        let (all, _) = ui.allocate_exact_size(vec2(unit * 15.0, 6.0 * CAP), Sense::hover());
        let mods = self.keys.held | ui.input(|i| i.modifiers);
        let map = &self.settings.keys;
        let mut clicked = None;
        for (row, caps) in ROWS.iter().enumerate() {
            let mut x = all.left();
            for (n, &(cap, wide)) in caps.iter().enumerate() {
                let spot = Rect::from_min_size(pos2(x, all.top() + row as f32 * CAP), vec2(wide * unit, CAP));
                x += wide * unit;
                let (label, modifier) = match cap {
                    Cap::Gap => continue,
                    Cap::Mod(label, m) => (label, Some(m)),
                    Cap::Key(key) => (sign(key), None),
                };
                let r = ui.interact(spot.shrink(1.5), ui.scope_id().with(("cap", row, n)), Sense::click());
                let combo = match cap {
                    // Shift and = type a plus, which is a key of its own here.
                    Cap::Key(Key::Equals) if mods.shift => {
                        Some(Combo::new(Modifiers { shift: false, ..mods }, Key::Plus))
                    }
                    Cap::Key(key) => Some(Combo::new(mods, key)),
                    _ => None,
                };
                let runs = combo.and_then(|c| map.who(c).map(title).or_else(|| own(c)));
                let on = modifier.is_some_and(|m| mods.contains(m));
                let (fill, ink) = match (on, runs) {
                    (true, _) => (FOCUS, BG),
                    (_, Some(_)) => (TEXT, BG),
                    _ => (CHIP, QUIET),
                };
                let picked = combo.is_some() && self.keys.pick == combo;
                let edge = if picked || r.hovered() { FOCUS } else { BORDER };
                let edge = Stroke::new(if picked { 2.0 } else { 1.0 }, edge);
                ui.painter().rect(spot.shrink(1.5), 3.0, fill, edge, egui::StrokeKind::Inside);
                ui.painter().text(spot.center(), egui::Align2::CENTER_CENTER, label, regular(11.0), ink);
                if r.clicked() {
                    clicked = Some((modifier, combo));
                }
                if let Some(c) = combo {
                    r.on_hover_text(format!("{}: {}", c.text(), runs.unwrap_or("nothing")));
                }
            }
        }
        match clicked {
            Some((Some(m), _)) if self.keys.held.contains(m) => {
                let h = self.keys.held;
                self.keys.held = Modifiers {
                    ctrl: h.ctrl && !m.ctrl,
                    shift: h.shift && !m.shift,
                    alt: h.alt && !m.alt,
                    ..Modifiers::NONE
                };
            }
            Some((Some(m), _)) => self.keys.held |= m,
            Some((None, combo)) => {
                self.keys.pick = combo.filter(|_| self.keys.pick != combo);
                self.keys.filter.clear();
            }
            None => {}
        }
    }

    /// A hint with the key that a command has now, if it has one.
    pub(super) fn with_key(&self, text: &str, cmd: Cmd) -> String {
        match self.settings.keys.text(cmd) {
            key if key.is_empty() => text.into(),
            key => format!("{text} ({key})"),
        }
    }

    fn save_keys(&mut self) {
        if let Err(e) = self.settings.save() {
            self.log(format!("error the keys are not saved: {e}"), crate::application::ui::theme::ERROR);
        }
    }

    fn keys_list(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        ui.horizontal(|ui| {
            let field = egui::TextEdit::singleline(&mut self.keys.filter)
                .hint_text("Search commands or keys")
                .desired_width(300.0);
            if ui.add(field).changed() {
                self.keys.pick = None;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("RESET ALL").on_hover_text("Every command gets the keys of a new app again.").clicked() {
                    self.settings.keys = Default::default();
                    (self.keys.listen, self.keys.taken) = (None, None);
                    self.keys.note = Some(("Every key is as in a new app again".into(), false));
                    self.save_keys();
                }
            });
        });
        self.keyboard(ui);
        match &self.keys.note {
            _ if self.keys.taken.is_some() => self.ask_taken(ui),
            Some((text, true)) => _ = ui.label(RichText::new(text).font(regular(13.0)).color(WARN)),
            Some((text, false)) => _ = ui.label(small(text)),
            None => _ = ui.label(quiet("Click a key to change it, + to add one, right-click a key to remove it.")),
        }
        ui.separator();
        let find = self.keys.filter.to_lowercase();
        let all = actions();
        let pick = self.keys.pick;
        let fits = |a: &Action| {
            if let Some(p) = pick {
                return self.settings.keys.who(p) == Some(a.cmd) || a.fixed.and_then(Combo::read) == Some(p);
            }
            let keys: Vec<String> = self.settings.keys.of(a.cmd).iter().map(|c| c.text().to_lowercase()).collect();
            find.is_empty()
                || a.label.to_lowercase().contains(&find)
                || a.group.to_lowercase().contains(&find)
                || keys.iter().any(|k| k.contains(&find))
                || a.fixed.is_some_and(|f| f.to_lowercase().contains(&find))
        };
        let shown: Vec<&Action> = all.iter().filter(|a| fits(a)).collect();
        let mut todo: Option<Change> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if let Some(p) = pick {
                ui.horizontal(|ui| {
                    let text = match (own(p), shown.is_empty()) {
                        (Some(does), true) => format!("{}: {does}", p.text()),
                        (_, true) => format!("{} runs nothing", p.text()),
                        _ => format!("{} runs", p.text()),
                    };
                    ui.label(small(text));
                    if ui.small_button("SHOW ALL").clicked() {
                        self.keys.pick = None;
                    }
                });
            } else if shown.is_empty() {
                ui.label(quiet("No command fits"));
            }
            for (group, _) in MENUS {
                let mine: Vec<&&Action> = shown.iter().filter(|a| a.group == group).collect();
                if mine.is_empty() {
                    continue;
                }
                ui.add_space(4.0);
                ui.label(RichText::new(group.to_uppercase()).font(semibold(12.0)).color(QUIET));
                for a in mine {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(220.0, 20.0), Sense::hover());
                        let label = a.label.trim_end_matches('…');
                        ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, label, regular(13.0), TEXT);
                        if let Some(f) = a.fixed {
                            ui.label(quiet(f)).on_hover_text("This key is part of how the app works.");
                            return;
                        }
                        let listen = self.keys.listen;
                        for combo in self.settings.keys.of(a.cmd) {
                            let lit = listen == Some((a.cmd, Some(combo)));
                            let text = if lit { "PRESS A KEY…".to_string() } else { combo.text() };
                            let r = plate(ui, &text, lit).on_hover_text("Click to change, right-click to remove.");
                            if r.clicked() {
                                todo = Some(Change::Listen(a.cmd, Some(combo)));
                            }
                            if r.secondary_clicked() {
                                todo = Some(Change::Remove(combo));
                            }
                        }
                        if listen == Some((a.cmd, None)) {
                            plate(ui, "PRESS A KEY…", true);
                        } else if plate(ui, "+", false).on_hover_text("Add a key").clicked() {
                            todo = Some(Change::Listen(a.cmd, None));
                        }
                        if self.settings.keys.changed(a.cmd)
                            && ui.small_button("RESET").on_hover_text("The keys of a new app").clicked()
                        {
                            todo = Some(Change::Reset(a.cmd));
                        }
                    });
                }
            }
        });
        match todo {
            Some(Change::Listen(cmd, combo)) => {
                // A second click on the lit key stops waiting.
                (self.keys.taken, self.keys.note) = (None, None);
                self.keys.listen = if self.keys.listen == Some((cmd, combo)) { None } else { Some((cmd, combo)) };
            }
            Some(Change::Remove(combo)) => {
                (self.keys.listen, self.keys.taken) = (None, None);
                self.settings.keys.unbind(combo);
                self.keys.note = Some((format!("{} runs nothing now", combo.text()), false));
                self.save_keys();
            }
            Some(Change::Reset(cmd)) => {
                self.settings.keys.reset(cmd);
                (self.keys.note, self.keys.listen, self.keys.taken) = (None, None, None);
                if self.settings.keys.changed(cmd) {
                    let text = format!("Another command has a usual key of {}, and keeps it", title(cmd));
                    self.keys.note = Some((text, true));
                }
                self.save_keys();
            }
            None => {}
        }
        // Waiting for a key while the window is not used would be a trap.
        if self.keys.listen.is_some() && ui.input(|i| i.pointer.any_pressed()) && !ui.ui_contains_pointer() {
            self.keys.listen = None;
        }
    }
}

enum Change {
    Listen(Cmd, Option<Combo>),
    Remove(Combo),
    Reset(Cmd),
}

const SIZE: egui::Vec2 = vec2(660.0, 760.0);

/// Height of a key in the picture.
const CAP: f32 = 30.0;

#[derive(Clone, Copy)]
enum Cap {
    Key(Key),
    Mod(&'static str, Modifiers),
    Gap,
}

const fn k(key: Key) -> (Cap, f32) {
    (Cap::Key(key), 1.0)
}
const GAP: (Cap, f32) = (Cap::Gap, 2.0 / 3.0);

/// The keys with their widths; each row is 15 wide.
#[rustfmt::skip]
const ROWS: [&[(Cap, f32)]; 6] = [
    &[k(Key::Escape), GAP, k(Key::F1), k(Key::F2), k(Key::F3), k(Key::F4), GAP, k(Key::F5), k(Key::F6), k(Key::F7), k(Key::F8),
        GAP, k(Key::F9), k(Key::F10), k(Key::F11), k(Key::F12)],
    &[k(Key::Backtick), k(Key::Num1), k(Key::Num2), k(Key::Num3), k(Key::Num4), k(Key::Num5), k(Key::Num6), k(Key::Num7), k(Key::Num8),
        k(Key::Num9), k(Key::Num0), k(Key::Minus), k(Key::Equals), (Cap::Key(Key::Backspace), 2.0)],
    &[(Cap::Key(Key::Tab), 1.5), k(Key::Q), k(Key::W), k(Key::E), k(Key::R), k(Key::T), k(Key::Y), k(Key::U), k(Key::I), k(Key::O),
        k(Key::P), k(Key::OpenBracket), k(Key::CloseBracket), (Cap::Key(Key::Backslash), 1.5)],
    &[(Cap::Gap, 1.75), k(Key::A), k(Key::S), k(Key::D), k(Key::F), k(Key::G), k(Key::H), k(Key::J), k(Key::K), k(Key::L),
        k(Key::Semicolon), k(Key::Quote), (Cap::Key(Key::Enter), 2.25)],
    &[(Cap::Mod("Shift", Modifiers::SHIFT), 2.25), k(Key::Z), k(Key::X), k(Key::C), k(Key::V), k(Key::B), k(Key::N), k(Key::M),
        k(Key::Comma), k(Key::Period), k(Key::Slash), (Cap::Mod("Shift", Modifiers::SHIFT), 2.75)],
    &[(Cap::Mod("Ctrl", Modifiers::CTRL), 1.5), (Cap::Mod("Alt", Modifiers::ALT), 1.5), (Cap::Key(Key::Space), 4.5),
        (Cap::Key(Key::Delete), 1.5), k(Key::PageUp), k(Key::PageDown), k(Key::ArrowLeft), k(Key::ArrowUp), k(Key::ArrowDown), k(Key::ArrowRight)],
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::menus::SHORTCUTS;

    #[test]
    fn the_picture_has_every_key_in_use() {
        let has = |key| ROWS.iter().any(|r| r.iter().any(|c| matches!(c.0, Cap::Key(k) if k == key)));
        for (_, key, cmd) in SHORTCUTS {
            assert!(has(*key) || *key == Key::Plus, "{cmd:?}");
        }
        for row in ROWS {
            assert!((row.iter().map(|c| c.1).sum::<f32>() - 15.0).abs() < 1e-3);
        }
    }

    #[test]
    fn keys_of_the_app_itself_are_known() {
        for a in actions().iter().filter(|a| a.fixed.is_some()) {
            assert_eq!(own(Combo::read(a.fixed.unwrap()).unwrap()), Some(a.label));
        }
        assert!(own(Combo::new(Modifiers::NONE, Key::Space)).is_some());
        assert_eq!(own(Combo::new(Modifiers::NONE, Key::V)), None);
    }
}
