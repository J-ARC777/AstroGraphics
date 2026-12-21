//! The window where keys are given to commands: a list of every command and its keys, to search and change.
use egui::{Color32, Key, RichText, Sense, Stroke, Ui, vec2};

use super::App;
use crate::application::keys::{Action, Combo, actions};
use crate::application::menus::{Cmd, MENUS};
use crate::application::ui::theme::{BORDER, CHIP, FOCUS, QUIET, TEXT, WARN, quiet, regular, semibold, small};

#[derive(Default)]
pub struct KeysWindow {
    pub open: bool,
    filter: String,
    /// The command waiting for a key, and the key it will replace.
    listen: Option<(Cmd, Option<Combo>)>,
    /// What the last change did, and whether that took a key from another command.
    note: Option<(String, bool)>,
}

impl KeysWindow {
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
            self.keys.listen = None;
            return;
        }
        if let Some((cmd, instead)) = self.keys.listen {
            self.take_key(ctx, cmd, instead);
        }
        let mut open = true;
        egui::Window::new(RichText::new("KEYBOARD SHORTCUTS").font(semibold(13.0)))
            .open(&mut open)
            .collapsible(false)
            .default_size([600.0, 640.0])
            .min_width(480.0)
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
        let name = |c: Cmd| actions().into_iter().find(|a| a.cmd == c).map_or("?", |a| a.label);
        // Space shows the image on the whole window while it is held.
        let own = actions().iter().filter_map(|a| a.fixed).chain(["Space"]).find(|f| *f == combo.text());
        if let Some(f) = own {
            self.keys.note = Some((format!("{f} is part of how the app works and cannot be given to a command"), true));
            return;
        }
        let had = self.settings.keys.bind(combo, cmd, instead);
        self.keys.note = Some(match had {
            Some(other) => (format!("{} now runs {}; {} has lost it", combo.text(), name(cmd), name(other)), true),
            None => (format!("{} now runs {}", combo.text(), name(cmd)), false),
        });
        self.save_keys();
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
            ui.add(field);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("RESET ALL").on_hover_text("Every command gets the keys of a new app again.").clicked() {
                    self.settings.keys = Default::default();
                    self.keys.note = Some(("Every key is as in a new app again".into(), false));
                    self.save_keys();
                }
            });
        });
        match &self.keys.note {
            Some((text, true)) => _ = ui.label(RichText::new(text).font(regular(13.0)).color(WARN)),
            Some((text, false)) => _ = ui.label(small(text)),
            None => _ = ui.label(quiet("Click a key to change it, + to add one, right-click a key to remove it.")),
        }
        ui.separator();
        let find = self.keys.filter.to_lowercase();
        let all = actions();
        let fits = |a: &Action| {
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
            if shown.is_empty() {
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
                self.keys.listen = if self.keys.listen == Some((cmd, combo)) { None } else { Some((cmd, combo)) };
            }
            Some(Change::Remove(combo)) => {
                self.settings.keys.unbind(combo);
                self.keys.note = Some((format!("{} runs nothing now", combo.text()), false));
                self.save_keys();
            }
            Some(Change::Reset(cmd)) => {
                self.settings.keys.reset(cmd);
                self.keys.note = None;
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
