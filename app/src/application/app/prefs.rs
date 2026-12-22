//! The preferences window. What it changes is kept at once.
use super::*;
use crate::application::settings::{TINTS, USUAL_GRID};

impl App {
    pub(super) fn prefs_window(&mut self, ctx: &egui::Context) {
        if !self.prefs {
            return;
        }
        let mut open = true;
        let size = vec2(520.0, 380.0);
        egui::Window::new(RichText::new("PREFERENCES").font(semibold(13.0)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(size.x)
            .default_pos(ctx.content_rect().center() - size * 0.5)
            .show(ctx, |ui| self.prefs_list(ui));
        self.prefs &= open;
    }

    fn prefs_list(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mut run = None;
        let mut save = false;
        let title = |ui: &mut Ui, text: &str| {
            ui.add_space(6.0);
            ui.label(RichText::new(text).font(semibold(13.0)));
        };
        let line = |ui: &mut Ui, name: &str, add: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal(|ui| {
                ui.set_min_width(500.0);
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(vec2(150.0, 20.0), left, |ui| {
                    ui.set_min_width(150.0);
                    ui.label(quiet(name));
                });
                add(ui);
            });
        };
        title(ui, "INTERFACE");
        line(ui, "Size", &mut |ui| {
            // Buttons: a slider would run away from the mouse, as everything changes its size.
            for (text, by) in [("−", -1), ("+", 1)] {
                if ui.button(text).clicked() {
                    run = Some(Cmd::Scale(by));
                }
            }
            ui.label(format!("{:.0}%", self.settings.scale * 100.0));
            if self.settings.scale != USUAL_SCALE && ui.button("RESET").clicked() {
                run = Some(Cmd::Scale(0));
            }
        });
        line(ui, "Layout", &mut |ui| {
            for (text, graph) in [("IMAGE FIRST", false), ("GRAPH FIRST", true)] {
                let on = self.settings.graph_first == graph;
                if toggle(ui, on, text).clicked() && !on {
                    run = Some(Cmd::Layout(graph));
                }
            }
        });
        line(ui, "Grid", &mut |ui| {
            let grid = egui::Slider::new(&mut self.settings.grid, 0.0..=100.0).step_by(1.0).fixed_decimals(0);
            let r = ui.add(grid).on_hover_text("How strong the dots behind the nodes are");
            save |= r.drag_stopped() || r.changed() && !r.dragged();
            if self.settings.grid != USUAL_GRID && ui.button("RESET").clicked() {
                (self.settings.grid, save) = (USUAL_GRID, true);
            }
        });
        line(ui, "Preview selected", &mut |ui| {
            let on = self.settings.preview_selected;
            let tip = "A node that you select is shown in the viewer, too.";
            if toggle(ui, on, if on { "ON" } else { "OFF" }).on_hover_text(tip).clicked() {
                run = Some(Cmd::PreviewSelected);
            }
        });
        line(ui, "Mask overlay", &mut |ui| {
            for (i, (name, _)) in TINTS.into_iter().enumerate() {
                if toggle(ui, self.settings.tint == i, name).clicked() {
                    (self.settings.tint, save) = (i, true);
                }
            }
        });
        line(ui, "Keys", &mut |ui| {
            if ui.button("KEYBOARD SHORTCUTS…").clicked() && !self.keys.open {
                run = Some(Cmd::Keys);
            }
        });
        title(ui, "STARNET");
        let mut choose = false;
        line(ui, "Program", &mut |ui| {
            choose = ui.button("CHOOSE…").clicked();
            let text = match (&self.starnet, self.starnet_sought) {
                (Some(p), _) => p.path.display().to_string(),
                (None, true) => "not found".into(),
                (None, false) => "looking for it…".into(),
            };
            ui.add(egui::Label::new(&text).truncate()).on_hover_text(text);
        });
        title(ui, "FILES");
        line(ui, "Results folder", &mut |ui| {
            let text = self.settings.results.display().to_string();
            let tip = format!("{text}\nBaked images and StarNet results. Projects link to them, so keep them.");
            ui.add(egui::Label::new(text).truncate()).on_hover_text(tip);
        });
        line(ui, "Open recent", &mut |ui| {
            let n = self.settings.recent.len();
            ui.label(format!("{n} project{}", if n == 1 { "" } else { "s" }));
            if n > 0 && ui.button("CLEAR").clicked() {
                self.settings.recent.clear();
                save = true;
            }
        });
        ui.add_space(4.0);
        if save && let Err(e) = self.settings.save() {
            self.log(format!("error {e}"), ERROR);
        }
        if choose {
            self.pick_file(&ctx, Pick::StarNet(None));
        }
        if let Some(cmd) = run {
            self.run(&ctx, cmd);
        }
    }
}
