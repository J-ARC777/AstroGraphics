//! The Add Node dialog: Tab opens it over the graph.
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Frame, Id, Key, Layout, Margin, Modifiers, Pos2, Rect, ScrollArea, Sense, Stroke, Ui, vec2};

use crate::application::graph::doc::{GROUPS, KINDS, Kind, Node};
use crate::application::recipes::Recipe;
use crate::application::spec::{Class, Ty};
use crate::application::ui::theme::*;

const RECIPES: &str = "RECIPES";

/// What one can add.
#[derive(Clone)]
pub enum Item {
    Node(Kind),
    Recipe(Arc<Recipe>),
}

impl Item {
    fn name(&self) -> String {
        match self {
            Item::Node(k) => k.name().into(),
            Item::Recipe(r) => r.name.to_uppercase(),
        }
    }
    fn group(&self) -> &'static str {
        match self {
            Item::Node(k) => k.group(),
            Item::Recipe(_) => RECIPES,
        }
    }
    /// Other words to find it by.
    fn words(&self) -> String {
        match self {
            Item::Node(k) => k.spec().words.to_uppercase(),
            Item::Recipe(r) => r.doc.nodes.values().map(|n| n.kind.name().to_owned() + " ").collect(),
        }
    }
}

pub struct Search {
    text: String,
    pick: usize,
    group: Option<&'static str>,
    /// The arrow keys act on the categories, not on the nodes.
    in_groups: bool,
    /// The nodes to choose from.
    offer: Vec<Item>,
    /// Where in the graph the node goes.
    pub at: Pos2,
    /// The mouse is not over the graph, so there is no cursor to add at.
    away: bool,
    opened: bool,
    /// The node that is to become another kind, and its name.
    pub swap: Option<(crate::application::graph::doc::NodeId, String)>,
}

pub enum Did {
    Nothing,
    Close,
    /// Add it, by itself or after the selected node.
    Add(Item, bool),
}

/// Nodes that fit the text, best first. Every word must fit the name, the group or a related word.
fn find(text: &str, offer: &[Item]) -> Vec<Item> {
    let text = text.to_uppercase();
    let fits = |k: &Item| {
        let name = k.name();
        let related = format!("{} {}", k.group(), k.words());
        let whole = text.trim();
        let word = |w: &str| name.contains(w) || related.split(' ').any(|r| r.starts_with(w));
        let rank = [name.starts_with(whole), name.contains(whole)].iter().position(|b| *b).unwrap_or(2);
        text.split_whitespace().all(word).then(|| (rank, k.clone()))
    };
    let mut found: Vec<_> = offer.iter().filter_map(fits).collect();
    found.sort_by_key(|(rank, _)| *rank); // stable, so equal ones keep the menu order
    found.into_iter().map(|(_, k)| k).collect()
}

impl Search {
    pub fn new(at: Pos2, away: bool, fits: impl Fn(Kind) -> bool) -> Self {
        // A dot is placed with Alt+click on a wire, and a frame goes around the selected nodes: neither is picked
        // from a list.
        let listed = |k: &Kind| !matches!(k, Kind::Dot | Kind::Frame);
        let offer = KINDS.into_iter().filter(|k| listed(k) && fits(*k)).map(Item::Node).collect();
        Self { text: String::new(), pick: 0, group: None, in_groups: false, offer, at, away, opened: false, swap: None }
    }

    /// Puts some nodes before the others.
    pub fn first(mut self, best: impl Fn(Kind) -> bool) -> Self {
        self.offer.sort_by_key(|k| !matches!(k, Item::Node(k) if best(*k)));
        self
    }

    pub fn with(mut self, recipes: Vec<Arc<Recipe>>) -> Self {
        self.offer.extend(recipes.into_iter().map(Item::Recipe));
        self
    }

    /// `selected` is the name of the node to add after, if any. `wire` says that a wire waits for the node.
    pub fn ui(&mut self, ctx: &egui::Context, graph: Rect, selected: Option<&str>, wire: bool) -> Did {
        let all = find(&self.text, &self.offer);
        let selected = selected.filter(|_| self.swap.is_none());
        // The category of the recipes comes last, and only when there are any.
        let recipes = self.offer.iter().any(|k| k.group() == RECIPES).then_some(RECIPES);
        let categories: Vec<&'static str> = GROUPS.into_iter().chain(recipes).collect();
        let mut did = Did::Nothing;
        let (up, down, left, right, after, add, close) = ctx.input_mut(|i| {
            let mut key = |m, k| i.consume_key(m, k);
            (
                key(Modifiers::NONE, Key::ArrowUp),
                key(Modifiers::NONE, Key::ArrowDown),
                key(Modifiers::NONE, Key::ArrowLeft),
                key(Modifiers::NONE, Key::ArrowRight),
                key(Modifiers::SHIFT, Key::Enter),
                key(Modifiers::NONE, Key::Enter),
                key(Modifiers::NONE, Key::Escape),
            )
        });
        // Left and Right change the column, Up and Down go through it.
        let enter = self.in_groups && (add || after);
        let add = add && !self.in_groups;
        if left {
            self.in_groups = true;
        } else if self.in_groups && (right || enter) {
            (self.in_groups, self.pick) = (false, 0);
        }
        let mut moved = left || right || enter;
        if self.in_groups && (up || down) {
            let has = |g: &&str| all.iter().any(|k| k.group() == *g);
            let mut groups = vec![None];
            groups.extend(categories.iter().copied().filter(|g| has(g)).map(Some));
            let at = groups.iter().position(|g| *g == self.group).unwrap_or(0);
            self.group = groups[(at + if down { 1 } else { groups.len() - 1 }) % groups.len()];
            (self.pick, moved) = (0, true);
        }
        let shown: Vec<Item> = all.iter().filter(|k| self.group.is_none_or(|g| g == k.group())).cloned().collect();
        let last = shown.len().saturating_sub(1);
        self.pick = self.pick.min(last);
        let (up, down) = (up && !self.in_groups, down && !self.in_groups);
        moved |= up || down;
        if up {
            self.pick = self.pick.checked_sub(1).unwrap_or(last);
        }
        if down {
            self.pick = if self.pick == last { 0 } else { self.pick + 1 };
        }
        if close {
            did = Did::Close;
        } else if let Some(k) = shown.get(self.pick).filter(|_| add || after && !enter) {
            did = Did::Add(k.clone(), (after || self.away) && selected.is_some());
        }

        let window = ctx.content_rect();
        let width = (window.width() - 64.0).min(680.0);
        // Without the line to type in and the one with the keys.
        let height = (window.height() * 0.5).min(400.0) - 72.0;
        let area = egui::Area::new(Id::unique("add node"))
            .order(egui::Order::Foreground)
            .fixed_pos(graph.left_top() + vec2(32.0, 8.0))
            .constrain_to(ctx.content_rect());
        let shown_area = area.show(ctx, |ui| {
            Frame::NONE.fill(PANEL).stroke(Stroke::new(1.0, TEXT)).show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                Frame::NONE.inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let title = match &self.swap {
                            Some((_, name)) => format!("SWAP {name} FOR"),
                            None if wire => "CONNECT TO".into(),
                            None => "ADD NODE".into(),
                        };
                        badge(ui, &title, TEXT);
                        ui.label(quiet(">"));
                        let edit = egui::TextEdit::singleline(&mut self.text)
                            .hint_text("Search nodes")
                            .desired_width(ui.available_width() - 130.0);
                        let edit = ui.add(edit);
                        if edit.changed() {
                            (self.pick, self.group, self.in_groups) = (0, None, false);
                        }
                        edit.request_focus(); // the keyboard belongs to the dialog while it is open
                        let n = all.len();
                        ui.label(quiet(format!("{n} MATCH{}", if n == 1 { "" } else { "ES" })));
                    });
                });
                rule(ui);
                let body = ui.available_rect_before_wrap();
                ui.horizontal_top(|ui| {
                    let column = |ui: &mut Ui, id: &str, width: f32, add: &mut dyn FnMut(&mut Ui)| {
                        ui.allocate_ui_with_layout(vec2(width, height), Layout::top_down(Align::Min), |ui| {
                            ui.set_min_size(vec2(width, height));
                            let area = ScrollArea::vertical().id_salt(id).auto_shrink([false, false]);
                            area.max_height(height).show(ui, |ui| {
                                ui.add_space(4.0);
                                add(ui);
                            });
                        });
                    };
                    column(ui, "groups", 170.0, &mut |ui| {
                        let count = |g: Option<&str>| all.iter().filter(|k| g.is_none_or(|g| g == k.group())).count();
                        for g in std::iter::once(None).chain(categories.iter().copied().map(Some)) {
                            let n = count(g);
                            let on = Pick::of(self.group == g, self.in_groups);
                            let r = row(ui, plain_text(g.unwrap_or("ALL"), n > 0), &format!("{n}"), on, 22.0);
                            if r.clicked() {
                                (self.group, self.pick) = (g, 0);
                            }
                            if moved && on != Pick::Off {
                                r.scroll_to_me(None);
                            }
                        }
                    });
                    column(ui, "nodes", 220.0, &mut |ui| {
                        for (i, k) in shown.iter().enumerate() {
                            let on = Pick::of(i == self.pick, !self.in_groups);
                            let r = row(ui, underlined(&k.name(), &self.text), "", on, 28.0);
                            if r.clicked() {
                                did = Did::Add(k.clone(), self.away && selected.is_some());
                            }
                            if moved && on != Pick::Off {
                                r.scroll_to_me(None);
                            }
                        }
                        if shown.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(10.0);
                                ui.label(quiet("No node fits"));
                            });
                        }
                    });
                    let rest = ui.available_width();
                    column(ui, "detail", rest, &mut |ui| {
                        Frame::NONE.inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| match shown.get(self.pick) {
                            Some(Item::Node(k)) => detail(ui, *k),
                            Some(Item::Recipe(r)) => about(ui, r),
                            None => {}
                        });
                    });
                });
                for x in [170.0, 390.0] {
                    let y = body.top()..=body.top() + height;
                    ui.painter().vline(body.left() + x, y, Stroke::new(1.0, BORDER));
                }
                rule(ui);
                Frame::NONE.inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().interact_size.y = 18.0;
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let after = selected.filter(|_| !wire).map(|s| format!("PLACE AFTER {s}"));
                        let (enter, shift) = match after {
                            _ if self.in_groups => ("OPEN".into(), None),
                            _ if self.swap.is_some() => ("SWAP".into(), None),
                            _ if wire => ("CONNECT".into(), None),
                            Some(a) if self.away => (a, None),
                            a => ("PLACE".into(), a),
                        };
                        let keys = [
                            ("←→", Some("COLUMN".to_owned())),
                            ("ENTER", Some(enter)),
                            ("SHIFT+ENTER", shift),
                            ("ESC", Some("CLOSE".into())),
                        ];
                        for (key, what) in keys {
                            let Some(what) = what else { continue };
                            ui.label(egui::RichText::new(key).font(semibold(13.0)).color(TEXT));
                            ui.label(quiet(what));
                            ui.add_space(8.0);
                        }
                    });
                });
            });
        });
        let outside = ctx.input(|i| {
            i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !shown_area.response.rect.contains(p))
        });
        if outside && self.opened && matches!(did, Did::Nothing) {
            did = Did::Close;
        }
        self.opened = true;
        did
    }
}

fn rule(ui: &mut Ui) {
    let y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, BORDER));
    ui.add_space(1.0);
}

fn plain_text(s: &str, lit: bool) -> LayoutJob {
    let color = if lit { TEXT } else { BORDER_STRONG };
    LayoutJob::single_section(s.into(), TextFormat::simple(regular(13.0), color))
}

/// The name with the part that fits the search underlined.
fn underlined(name: &str, text: &str) -> LayoutJob {
    let text = text.to_uppercase();
    let found = text.split_whitespace().find_map(|w| name.find(w).map(|i| i..i + w.len())).unwrap_or(0..0);
    let format = TextFormat::simple(regular(14.0), TEXT);
    let mut job = LayoutJob::default();
    job.append(&name[..found.start], 0.0, format.clone());
    job.append(&name[found.clone()], 0.0, TextFormat { underline: Stroke::new(1.0, TEXT), ..format.clone() });
    job.append(&name[found.end..], 0.0, format);
    job
}

#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Off,
    /// Chosen, but the arrow keys act on the other column.
    Kept,
    On,
}

impl Pick {
    fn of(chosen: bool, active: bool) -> Self {
        if !chosen {
            Pick::Off
        } else if active {
            Pick::On
        } else {
            Pick::Kept
        }
    }
}

/// A row that fills the column; inverse video when it is on.
fn row(ui: &mut Ui, mut text: LayoutJob, right: &str, on: Pick, height: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let p = ui.painter();
    if on == Pick::On {
        p.rect_filled(r, 0.0, TEXT);
        for s in &mut text.sections {
            s.format.color = BG;
            s.format.underline.color = BG;
        }
    } else if on == Pick::Kept || resp.hovered() {
        p.rect_filled(r, 0.0, CHIP);
    }
    let galley = ui.ctx().fonts_mut(|f| f.layout_job(text));
    let y = r.center().y - galley.size().y * 0.5;
    p.galley(egui::pos2(r.left() + 10.0, y), galley, TEXT);
    let ink = if on == Pick::On { BG } else { QUIET };
    p.text(r.right_center() - vec2(10.0, 0.0), egui::Align2::RIGHT_CENTER, right, regular(13.0), ink);
    resp
}

fn about(ui: &mut Ui, r: &Recipe) {
    ui.spacing_mut().item_spacing.y = 8.0;
    ui.label(egui::RichText::new(r.name.to_uppercase()).font(semibold(14.0)));
    ui.label(quiet(if r.example { "RECIPE · EXAMPLE" } else { "RECIPE" }));
    ui.add(egui::Label::new(&r.about).wrap());
}

fn detail(ui: &mut Ui, k: Kind) {
    ui.spacing_mut().item_spacing.y = 8.0;
    ui.spacing_mut().interact_size.y = 18.0;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(k.name()).font(semibold(14.0)));
        crate::application::help::mark(ui, k);
    });
    let class = match k.class() {
        Class::Buffer => "BUFFER / I/O",
        Class::Live => "LIVE OP",
        Class::Analysis => "ANALYSIS",
        Class::Mask => "MASK",
        Class::Data => "DATA",
    };
    ui.label(quiet(format!("{} · {class}", k.group())));
    ui.add(egui::Label::new(k.spec().about).wrap());
    let node = Node::new(k, String::new(), Pos2::ZERO);
    let line = |ui: &mut Ui, name: &str, add: &mut dyn FnMut(&mut Ui)| {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 18.0), Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(quiet(format!("{name:<8}")));
            add(ui);
        });
    };
    let sockets = node.sockets();
    line(ui, "IN", &mut |ui| {
        for (ty, name) in [(Ty::Image, "IMAGE"), (Ty::Mask, "MASK"), (Ty::Points, "POINT")] {
            let (glyph, color) = ty.socket(None);
            match sockets.iter().filter(|s| **s == ty).count() {
                0 => {}
                1 if ty == Ty::Points => legend(ui, glyph, color, "STARS"),
                1 => legend(ui, glyph, color, name),
                n => legend(ui, glyph, color, &format!("{n} {name}S")),
            }
        }
        if sockets.is_empty() {
            ui.label(quiet("none"));
        }
    });
    line(ui, "OUT", &mut |ui| match node.output() {
        None if node.is_data() => {
            legend(ui, Glyph::Diamond, ANALYSIS, "DATA");
        }
        Some(ty) => {
            let (channels, name) = match (ty, k.spec().channels.of_new(k)) {
                (Ty::Mask, _) => (None, "MASK"),
                (Ty::Points, _) => (None, "STARS"),
                (_, Some(1)) => (Some(1), "MONO"),
                (_, Some(_)) => (Some(3), "RGB"),
                _ => (None, "IMAGE"),
            };
            let (glyph, color) = ty.socket(channels);
            legend(ui, glyph, color, name);
        }
        None => _ = ui.label(quiet("none")),
    });
    line(ui, "PREVIEW", &mut |ui| {
        _ = ui.label(small(if node.is_data() {
            "none"
        } else if k.previews() {
            "AOI · A/B"
        } else {
            "A/B"
        }))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_names_first_then_related_words() {
        let kinds = |all: Vec<Item>| -> Vec<Kind> {
            all.iter().map(|i| if let Item::Node(k) = i { *k } else { panic!() }).collect()
        };
        let find = |text: &str| kinds(find(text, &KINDS.map(Item::Node)));
        assert_eq!(find("").len(), KINDS.len());
        assert_eq!(
            find("blur"),
            [
                Kind::Blur,
                Kind::BoxBlur,
                Kind::MotionBlur,
                Kind::RadialBlur,
                Kind::LensBlur,
                Kind::SurfaceBlur,
                Kind::MaskRefine
            ]
        );
        assert_eq!(find("gaussian"), [Kind::Blur]);
        assert_eq!(find("bl")[..3], [Kind::BlackWhite, Kind::Blur, Kind::BoxBlur]);
        assert_eq!(find("adjust")[..3], [Kind::Exposure, Kind::Curves, Kind::Math]);
        assert_eq!(find("stretch"), [Kind::MaskedStretch, Kind::Mtf, Kind::Ghs, Kind::Asinh]);
        assert_eq!(find("star")[..4], [Kind::StarReduction, Kind::StarNet, Kind::StarMask, Kind::Stars]);
        assert_eq!(find("layer screen"), [Kind::Blend]);
        assert_eq!(find("mask merge")[..1], [Kind::MaskMerge]);
        assert!(find("teapot").is_empty());
        assert!(KINDS.iter().all(|k| GROUPS.contains(&k.group())));
        // Dots come from Alt+click on a wire.
        let s = Search::new(Pos2::ZERO, false, |_| true);
        assert!(
            ["", "dot", "DOT"]
                .iter()
                .all(|t| super::find(t, &s.offer).iter().all(|i| !matches!(i, Item::Node(Kind::Dot))))
        );
    }

    /// Presses keys in the menu, one per frame, and returns what it answers to the last one.
    fn press(menu: &mut Search, keys: &[Key]) -> Did {
        let ctx = egui::Context::default();
        crate::application::ui::theme::apply(&ctx);
        let mut did = Did::Nothing;
        for k in keys {
            let modifiers = Modifiers::NONE;
            let event = egui::Event::Key { key: *k, physical_key: None, pressed: true, repeat: false, modifiers };
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 640.0));
            let input = egui::RawInput { screen_rect: Some(rect), events: vec![event], ..Default::default() };
            let _ = ctx.run_ui(input, |ui| did = menu.ui(ui.ctx(), rect, None, false));
        }
        did
    }

    #[test]
    fn the_arrow_keys_go_through_two_columns() {
        use Key::*;
        let menu = || Search::new(Pos2::ZERO, false, |_| true);
        let Did::Add(Item::Node(k), false) = press(&mut menu(), &[ArrowDown, Enter]) else { panic!() };
        assert_eq!(k, KINDS[1]);
        // The first category, and its first node. Enter goes into a category as Right does.
        let first = |g: &str| KINDS.into_iter().find(|k| k.group() == g).unwrap();
        for into in [ArrowRight, Enter] {
            let mut m = menu();
            assert!(matches!(press(&mut m, &[ArrowDown, ArrowLeft, ArrowDown, ArrowDown, into]), Did::Nothing));
            let Did::Add(Item::Node(k), false) = press(&mut m, &[Enter]) else { panic!() };
            assert_eq!(k, first(GROUPS[1]));
        }
        assert!(matches!(press(&mut menu(), &[ArrowLeft, Escape]), Did::Close));
        let all = Search::new(Pos2::ZERO, false, |_| true);
        assert!(!all.offer.iter().any(|i| i.name() == "FRAME" || i.name() == "DOT"));
        let masks = Search::new(Pos2::ZERO, false, |k| k.takes(Ty::Points).is_some());
        assert!(
            Search::new(Pos2::ZERO, false, |_| true).first(|k| k == Kind::Luma).offer[0].name() == Kind::Luma.name()
        );
        let has = |k: Kind| masks.offer.iter().any(|i| i.name() == k.name());
        assert!(has(Kind::StarMask) && !has(Kind::Blur));
    }
}
