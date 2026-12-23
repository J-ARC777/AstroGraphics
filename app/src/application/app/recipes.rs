//! Saving selected nodes as a recipe, and adding one to the graph. Also the looks of a single node.
use super::*;
use crate::application::recipes::{Recipe, checked};

/// The dialog that asks for the name of a new recipe.
pub(super) struct Naming {
    text: String,
    nodes: Doc,
    /// Frames that it was open. A new window takes one to find its size, and has no keyboard then.
    frames: u8,
}

impl App {
    pub(super) fn refresh_recipes(&mut self) {
        for e in self.shelf.refresh() {
            self.log(format!("warn  the recipe cannot be read: {e}"), WARN);
        }
    }

    /// The recipes that fit where a wire waits, or all.
    pub(super) fn offered(&mut self, hook: Option<Hook>) -> Vec<Arc<Recipe>> {
        self.refresh_recipes();
        let mask = matches!(hook, Some(Hook::Into(id, i))
            if self.level.nodes.get(&id).is_some_and(|n| n.sockets().get(i) == Some(&Ty::Mask)));
        let fits = |r: &&Arc<Recipe>| {
            let Some(hook) = hook else { return true };
            let makes_mask = || r.doc.nodes.values().any(|n| n.output() == Some(Ty::Mask));
            let edit = Edit::Paste { from: r.doc.clone(), at: egui::Pos2::ZERO, hook: Some(hook) };
            (!mask || makes_mask()) && self.level.allows(&edit)
        };
        self.shelf.all.iter().filter(fits).cloned().collect()
    }

    /// Adds a recipe around a place, after a node, or at the end of a loose wire.
    pub(super) fn add_recipe(&mut self, ctx: &egui::Context, r: &Recipe, at: egui::Pos2, hook: Option<Hook>) {
        self.history.end_gesture();
        self.graph.fit = false; // keep the view still around the cursor
        let area = r.doc.nodes.values().fold(Rect::NOTHING, |a, n| a.union(n.area()));
        let after = match hook {
            Some(Hook::After(id)) if self.graph.loose.is_none() => self.level.nodes.get(&id).map(|n| n.pos),
            _ => None,
        };
        let at = match (after, hook) {
            // Beside it, so that the wire is straight.
            (Some(p), _) => p + vec2(360.0, 0.0),
            (_, Some(Hook::Into(..))) => Graph::on_grid(at - vec2(area.width(), 53.0)),
            (_, Some(_)) => Graph::on_grid(at - vec2(0.0, 53.0)),
            _ => self.free_spot(at - area.size() * 0.5),
        };
        self.close_menu();
        let from = r.doc.clone();
        self.run_edits(ctx, vec![Edit::Paste { from, at, hook }]);
    }

    /// Not where another node begins: a second copy at the same place would hide the first one.
    pub(super) fn free_spot(&self, at: egui::Pos2) -> egui::Pos2 {
        let mut at = Graph::on_grid(at);
        while self.level.nodes.values().any(|n| n.pos.distance(at) < 18.0) {
            at += vec2(36.0, 36.0);
        }
        at
    }

    /// Asks for a name for the selected nodes.
    pub(super) fn name_recipe(&mut self) {
        let ids = self.graph.selection();
        if ids.is_empty() {
            return self.log("error select the nodes for the recipe first".into(), ERROR);
        }
        self.close_menu();
        self.refresh_recipes();
        // One node with a name of its own says what it is.
        let name = match ids[..] {
            [id] => self.level.nodes[&id].name.clone(),
            _ => String::new(),
        };
        let nodes = self.level.recipe(&ids);
        self.naming = Some(Naming { text: name, nodes, frames: 0 });
    }

    /// The selected nodes, under a name that was typed in the console.
    pub(super) fn save_recipe(&mut self, name: &str) {
        let ids = self.graph.selection();
        if ids.is_empty() {
            return self.log("error select the nodes for the recipe first".into(), ERROR);
        }
        self.keep_recipe(name, &self.level.recipe(&ids));
    }

    fn keep_recipe(&mut self, name: &str, nodes: &Doc) {
        match self.shelf.save(name, nodes) {
            Ok(()) => {
                self.refresh_recipes();
                self.log(format!("saved the recipe {}", name.trim()), TEXT);
            }
            Err(e) => self.log(format!("error {e}"), ERROR),
        }
    }

    pub(super) fn naming_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut n) = self.naming.take() else { return };
        let frame = Frame::NONE.fill(PANEL).stroke(Stroke::new(1.0, TEXT)).inner_margin(16);
        let wrong = checked(&n.text).err();
        let old = self.shelf.find(&n.text).filter(|_| wrong.is_none());
        let (mut save, mut cancel) = (false, false);
        let modal = egui::Modal::new(egui::Id::unique("name recipe")).frame(frame).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new("SAVE AS RECIPE").font(semibold(14.0)));
            ui.add_space(4.0);
            let many = n.nodes.nodes.values().filter(|n| n.kind != Kind::Dot).count();
            ui.label(quiet(format!("{many} node{} to add to any project.", if many == 1 { "" } else { "s" })));
            ui.add_space(6.0);
            let id = egui::Id::unique("recipe name");
            let field = egui::TextEdit::singleline(&mut n.text).id(id).hint_text("Name").desired_width(f32::INFINITY);
            let field = ui.add(field);
            if n.frames < 2 {
                field.request_focus();
                let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
                let [from, to] = [0, n.text.chars().count()].map(egui::text::CCursor::new);
                state.cursor.set_char_range(Some(egui::text::CCursorRange::two(from, to)));
                state.store(ctx, id);
            }
            // The line is always there, so that the buttons stay where they are.
            let note = match (&wrong, old) {
                (Some(e), _) if !n.text.trim().is_empty() => (e.as_str(), WARN),
                (_, Some(r)) if r.example => ("Takes the place of the example with this name.", WARN),
                (_, Some(_)) => ("There is a recipe with this name. Saving replaces it.", WARN),
                _ => (" ", QUIET),
            };
            ui.label(small(note.0).color(note.1));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let label = if old.is_some_and(|r| !r.example) { "REPLACE" } else { "SAVE" };
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                save = ui.add_enabled(wrong.is_none(), egui::Button::new(label)).clicked() || enter && wrong.is_none();
                cancel = ui.button("CANCEL").clicked();
            });
            if field.lost_focus() && !save {
                field.request_focus();
            }
        });
        n.frames = n.frames.saturating_add(1);
        if n.frames < 3 {
            ctx.request_repaint();
        }
        if save {
            self.keep_recipe(&n.text, &n.nodes);
        } else if !cancel && !modal.should_close() {
            self.naming = Some(n);
        }
    }

    pub(super) fn recipes_menu(&mut self, ui: &mut Ui) {
        if self.shelf.all.is_empty() {
            self.refresh_recipes();
        }
        let (mut pick, mut open) = (None, false);
        ui.menu_button(RECIPES, |ui| {
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                for (i, r) in self.shelf.all.iter().enumerate() {
                    if r.example && i > 0 && !self.shelf.all[i - 1].example {
                        ui.separator();
                    }
                    if ui.button(&r.name).on_hover_text(&r.about).clicked() {
                        pick = Some(r.clone());
                    }
                }
            });
            ui.separator();
            let tip = "Each recipe is a file with its name. Rename or delete it there.";
            open = ui.button("Open recipe folder").on_hover_text(tip).clicked();
        });
        let ctx = ui.ctx().clone();
        if let Some(r) = pick {
            ui.close();
            let hook = self.graph.selected.map(Hook::After).filter(|h| {
                let edit = Edit::Paste { from: r.doc.clone(), at: egui::Pos2::ZERO, hook: Some(*h) };
                self.level.allows(&edit)
            });
            self.add_recipe(&ctx, &r, self.middle(), hook);
        }
        if open {
            ui.close();
            self.run(&ctx, Cmd::RecipeFolder);
        }
    }

    pub(super) fn open_recipe_folder(&mut self) {
        match std::fs::create_dir_all(&self.shelf.folder) {
            Ok(()) => starnet::show(self.shelf.folder.as_os_str()),
            Err(e) => self.log(format!("error {}: {e}", self.shelf.folder.display()), ERROR),
        }
    }

    pub(super) fn list_recipes(&mut self) {
        self.refresh_recipes();
        let lines: Vec<_> = self.shelf.all.iter().map(|r| format!("- {}: {}", r.name, r.about)).collect();
        lines.into_iter().for_each(|l| self.log(l, QUIET));
    }

    pub(super) fn save_look(&mut self, id: NodeId, name: &str) {
        let Some(n) = self.level.nodes.get(&id) else { return };
        match self.looks.save(n, name) {
            Ok(()) => self.log(format!("saved the look {} of {}", name.trim(), n.kind.name()), TEXT),
            Err(e) => self.log(format!("error {e}"), ERROR),
        }
    }

    pub(super) fn remove_look(&mut self, id: NodeId, name: &str) {
        let Some(kind) = self.level.nodes.get(&id).map(|n| n.kind) else { return };
        match self.looks.remove(kind, name) {
            Ok(()) => self.log(format!("deleted the look {name} of {}", kind.name()), TEXT),
            Err(e) => self.log(format!("error {e}"), ERROR),
        }
    }

    /// `look <node> <name>` in the console.
    pub(super) fn set_look(&mut self, ctx: &egui::Context, id: NodeId, name: &str) {
        let Some(n) = self.level.nodes.get(&id) else { return };
        match self.looks.values(n, name) {
            Some(values) => self.run_edits(ctx, vec![Edit::SetAll { id, values }]),
            None => {
                let names = self.looks.names(n.kind);
                let has =
                    if names.is_empty() { "no looks".into() } else { format!("these looks: {}", names.join(", ")) };
                self.log(format!("error {} has {has}", n.kind.name()), ERROR);
            }
        }
    }

    /// `recipe <name>` in the console.
    pub(super) fn recipe_line(&mut self, ctx: &egui::Context, name: &str, after: Option<NodeId>) {
        self.refresh_recipes();
        match self.shelf.find(name).cloned() {
            Some(r) => self.add_recipe(ctx, &r, self.middle(), after.map(Hook::After)),
            None => self.log(format!("error there is no recipe \"{name}\"; try recipes"), ERROR),
        }
    }
}
