//! The node reference: every node with what it does, its sockets and its parameters. Made from the same
//! text as the pages in `docs/nodes`, so that the two cannot differ.
use egui::{RichText, Ui, vec2};

use super::App;
use crate::application::graph::doc::{GROUPS, KINDS, Kind};
use crate::application::help;
use crate::application::ui::theme::{ERROR, FOCUS, QUIET, TEXT, quiet, semibold, small};

#[derive(Default)]
pub struct Reference {
    pub open: bool,
    /// The node on the page.
    pub at: Option<Kind>,
    find: String,
    /// The list scrolls to the node once, after it was chosen elsewhere.
    scroll: bool,
}

impl Reference {
    /// Opens the reference at a node.
    pub fn show(&mut self, kind: Kind) {
        (self.open, self.at, self.scroll) = (true, Some(kind), true);
        self.find.clear();
    }
}

/// The nodes that the reference lists: those one can add.
fn listed() -> impl Iterator<Item = Kind> {
    KINDS.into_iter().filter(|k| *k != Kind::Dot)
}

impl App {
    /// Opens a page of the HTML docs in the browser, or says why not.
    pub(super) fn open_docs(&mut self, page: &std::path::Path) {
        match crate::application::docs::open(page) {
            Ok(()) => self.log(format!("opened {}", page.display()), QUIET),
            Err(e) => self.log(format!("error {e}"), ERROR),
        }
    }

    pub(super) fn reference_window(&mut self, ctx: &egui::Context) {
        if let Some(kind) = help::asked(ctx) {
            self.node_help.show(kind);
        }
        if let Some(kind) =
            ctx.data_mut(|d| d.remove_temp::<Option<Kind>>(egui::Id::unique("open docs page"))).flatten()
        {
            self.open_docs(&crate::application::docs::node_page(kind));
        }
        if !self.node_help.open {
            return;
        }
        let size = vec2(760.0, 520.0);
        let mut open = true;
        egui::Window::new(RichText::new("NODE REFERENCE").font(semibold(13.0)))
            .open(&mut open)
            .collapsible(false)
            .default_size(size)
            .max_width(1000.0)
            .default_pos(ctx.content_rect().center() - size * 0.5)
            .show(ctx, |ui| page(ui, &mut self.node_help));
        self.node_help.open &= open;
    }
}

fn page(ui: &mut Ui, r: &mut Reference) {
    let at = *r.at.get_or_insert(KINDS[0]);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(220.0);
            ui.add(egui::TextEdit::singleline(&mut r.find).hint_text("Search nodes").desired_width(210.0));
            let find = r.find.trim().to_uppercase();
            let fits = |k: Kind| {
                let s = k.spec();
                find.is_empty() || s.name.contains(&find) || s.words.to_uppercase().contains(&find)
            };
            egui::ScrollArea::vertical().id_salt("reference list").auto_shrink([false; 2]).show(ui, |ui| {
                for g in GROUPS {
                    let kinds: Vec<Kind> = listed().filter(|k| k.group() == g && fits(*k)).collect();
                    if kinds.is_empty() {
                        continue;
                    }
                    ui.add_space(4.0);
                    ui.label(small(g));
                    for k in kinds {
                        let resp = ui.selectable_label(k == at, k.name());
                        if resp.clicked() {
                            r.at = Some(k);
                        }
                        if k == at && std::mem::take(&mut r.scroll) {
                            resp.scroll_to_me(Some(egui::Align::Center));
                        }
                    }
                }
            });
        });
        ui.separator();
        ui.vertical(|ui| {
            egui::ScrollArea::vertical().id_salt("reference page").auto_shrink([false; 2]).show(ui, |ui| {
                ui.set_max_width(ui.available_width());
                text(ui, at, &mut r.at);
            });
        });
    });
}

/// The page of one node. A click on another node's name in its text goes there.
fn text(ui: &mut Ui, kind: Kind, go: &mut Option<Kind>) {
    let s = kind.spec();
    ui.spacing_mut().item_spacing.y = 6.0;
    ui.label(RichText::new(s.name).font(semibold(16.0)));
    ui.horizontal_wrapped(|ui| {
        ui.label(quiet(format!("{} · console name {}", s.group, kind.id())));
        if ui.small_button("OPEN IN BROWSER").on_hover_text("Opens this node's page of the HTML docs.").clicked() {
            ui.data_mut(|d| d.insert_temp(egui::Id::unique("open docs page"), Some(kind)));
        }
    });
    ui.add(egui::Label::new(s.about).wrap());
    // Other nodes it names, to go to.
    let named: Vec<Kind> = listed().filter(|k| *k != kind && s.about.contains(k.name())).collect();
    if !named.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(quiet("See"));
            for k in named {
                if ui.link(RichText::new(k.name()).color(FOCUS)).clicked() {
                    *go = Some(k);
                }
            }
        });
    }
    ui.add_space(4.0);
    egui::Grid::new(("reference facts", kind as usize)).num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
        let mut row = |name: &str, value: String| {
            ui.label(small(name));
            ui.add(egui::Label::new(value).wrap());
            ui.end_row();
        };
        row("IN", help::inputs(kind));
        row("OUT", help::output(kind));
        if s.only_color {
            row("COLORS", "Works on colors: a mono image goes through unchanged.".into());
        }
        if s.rows {
            row("ROWS", "The parameters repeat for every row; ADD ROW adds one.".into());
        }
        if !s.words.is_empty() {
            row("SEARCH", s.words.into());
        }
    });
    let params = help::listed(s.params);
    if !params.is_empty() {
        ui.add_space(6.0);
        ui.label(small("PARAMETERS"));
        egui::Grid::new(("reference params", kind as usize)).num_columns(2).spacing([16.0, 4.0]).striped(true).show(
            ui,
            |ui| {
                for (name, p) in params {
                    ui.label(RichText::new(name).color(TEXT));
                    ui.add(egui::Label::new(help::values(p)).wrap());
                    ui.end_row();
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every node that can be added has a page, and the reference opens at the node it is asked for.
    #[test]
    fn every_node_has_a_page_and_it_opens_there() {
        let ctx = egui::Context::default();
        for k in listed() {
            let mut r = Reference::default();
            r.show(k);
            let mut went = None;
            let _ = ctx.run_ui(Default::default(), |ui| {
                page(ui, &mut r);
                went = r.at;
            });
            assert_eq!(went, Some(k), "{}", k.name());
            assert!(!help::inputs(k).is_empty() && !help::output(k).is_empty());
        }
    }
}
