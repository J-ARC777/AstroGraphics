//! The Add Node dialog: Tab opens it over the graph.
use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Frame, Id, Key, Layout, Margin, Modifiers, Pos2, Rect, Sense, Stroke, Ui, vec2};

use crate::application::graph::doc::{GROUPS, KINDS, Kind, Node};
use crate::application::ui::graph_view::{Class, Ty};
use crate::application::ui::theme::{self, *};

pub struct Search {
    text: String,
    pick: usize,
    group: Option<&'static str>,
    /// Where in the graph the node goes.
    pub at: Pos2,
    /// The mouse is not over the graph, so there is no cursor to add at.
    away: bool,
    opened: bool,
}

pub enum Did {
    Nothing,
    Close,
    /// Add at the cursor, or after the selected node.
    Add(Kind, bool),
}

/// Nodes that fit the text, best first. Every word must fit the name, the group or a related word.
fn find(text: &str) -> Vec<Kind> {
    let text = text.to_uppercase();
    let fits = |k: Kind| {
        let name = k.name();
        let related = format!("{} {}", k.group(), k.about().1.to_uppercase());
        let whole = text.trim();
        let word = |w: &str| name.contains(w) || related.split(' ').any(|r| r.starts_with(w));
        let rank = [name.starts_with(whole), name.contains(whole)].iter().position(|b| *b).unwrap_or(2);
        text.split_whitespace().all(word).then_some((rank, k))
    };
    let mut found: Vec<_> = KINDS.into_iter().filter_map(fits).collect();
    found.sort_by_key(|(rank, _)| *rank); // stable, so equal ones keep the menu order
    found.into_iter().map(|(_, k)| k).collect()
}

impl Search {
    pub fn new(at: Pos2, away: bool) -> Self {
        Self { text: String::new(), pick: 0, group: None, at, away, opened: false }
    }

    /// `selected` is the name of the node to add after, if any.
    pub fn ui(&mut self, ctx: &egui::Context, graph: Rect, selected: Option<&str>) -> Did {
        let all = find(&self.text);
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
        // Left and Right go through the categories that have something to show.
        if left || right {
            let has = |g: &&str| all.iter().any(|k| k.group() == *g);
            let mut groups = vec![None];
            groups.extend(GROUPS.iter().copied().filter(|g| has(g)).map(Some));
            let at = groups.iter().position(|g| *g == self.group).unwrap_or(0);
            self.group = groups[(at + if right { 1 } else { groups.len() - 1 }) % groups.len()];
            self.pick = 0;
        }
        let shown: Vec<Kind> = all.iter().copied().filter(|k| self.group.is_none_or(|g| g == k.group())).collect();
        let last = shown.len().saturating_sub(1);
        self.pick = self.pick.min(last);
        if up {
            self.pick = self.pick.checked_sub(1).unwrap_or(last);
        }
        if down {
            self.pick = if self.pick == last { 0 } else { self.pick + 1 };
        }
        if close {
            did = Did::Close;
        } else if let Some(k) = shown.get(self.pick).filter(|_| add || after) {
            did = Did::Add(*k, (after || self.away) && selected.is_some());
        }

        let width = (graph.width() - 48.0).clamp(420.0, 680.0);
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
                        badge(ui, "ADD NODE", TEXT);
                        ui.label(quiet(">"));
                        let edit = egui::TextEdit::singleline(&mut self.text)
                            .hint_text("Search nodes")
                            .desired_width(ui.available_width() - 130.0);
                        let edit = ui.add(edit);
                        if edit.changed() {
                            (self.pick, self.group) = (0, None);
                        }
                        edit.request_focus(); // the keyboard belongs to the dialog while it is open
                        let n = all.len();
                        ui.label(quiet(format!("{n} MATCH{}", if n == 1 { "" } else { "ES" })));
                    });
                });
                rule(ui);
                let body = ui.available_rect_before_wrap();
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(170.0);
                        ui.add_space(4.0);
                        let count = |g: Option<&str>| all.iter().filter(|k| g.is_none_or(|g| g == k.group())).count();
                        for g in std::iter::once(None).chain(GROUPS.map(Some)) {
                            let n = count(g);
                            if row(ui, plain_text(g.unwrap_or("ALL"), n > 0), &format!("{n}"), self.group == g, 22.0) {
                                (self.group, self.pick) = (g, 0);
                            }
                        }
                    });
                    ui.vertical(|ui| {
                        ui.set_width(220.0);
                        ui.add_space(4.0);
                        for (i, k) in shown.iter().enumerate() {
                            let on = i == self.pick;
                            let hint = if on { "ENTER" } else { "" };
                            if row(ui, underlined(k.name(), &self.text), hint, on, 28.0) {
                                did = Did::Add(*k, false);
                            }
                        }
                        if shown.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(10.0);
                                ui.label(quiet("No node fits"));
                            });
                        }
                    });
                    Frame::NONE.inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_min_size(vec2(ui.available_width(), 170.0));
                            if let Some(k) = shown.get(self.pick) {
                                detail(ui, *k);
                            }
                        });
                    });
                });
                for x in [170.0, 390.0] {
                    let y = body.top()..=ui.min_rect().bottom();
                    ui.painter().vline(body.left() + x, y, Stroke::new(1.0, BORDER));
                }
                rule(ui);
                Frame::NONE.inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().interact_size.y = 18.0;
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let after = selected.map(|s| format!("ADD AFTER {s}"));
                        let (enter, shift) = match after {
                            Some(a) if self.away => (a, None),
                            a if self.away => ("ADD".into(), a),
                            a => ("ADD AT CURSOR".into(), a),
                        };
                        let keys = [
                            ("ARROWS", Some("MOVE".to_owned())),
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

/// A row that fills the column; inverse video when it is on. True when clicked.
fn row(ui: &mut Ui, mut text: LayoutJob, right: &str, on: bool, height: f32) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let p = ui.painter();
    if on {
        p.rect_filled(r, 0.0, TEXT);
        for s in &mut text.sections {
            s.format.color = BG;
            s.format.underline.color = BG;
        }
    } else if resp.hovered() {
        p.rect_filled(r, 0.0, CHIP);
    }
    let galley = ui.ctx().fonts_mut(|f| f.layout_job(text));
    let y = r.center().y - galley.size().y * 0.5;
    p.galley(egui::pos2(r.left() + 10.0, y), galley, TEXT);
    let ink = if on { BG } else { QUIET };
    p.text(r.right_center() - vec2(10.0, 0.0), egui::Align2::RIGHT_CENTER, right, regular(13.0), ink);
    resp.clicked()
}

fn detail(ui: &mut Ui, k: Kind) {
    ui.spacing_mut().item_spacing.y = 8.0;
    ui.spacing_mut().interact_size.y = 18.0;
    ui.label(egui::RichText::new(k.name()).font(semibold(14.0)));
    let class = match k.class() {
        Class::Buffer => "BUFFER / I/O",
        Class::Live => "LIVE OP",
        Class::Analysis => "ANALYSIS",
        Class::Mask => "MASK",
    };
    ui.label(quiet(format!("{} · {class}", k.group())));
    ui.add(egui::Label::new(k.about().0).wrap());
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
        for (ty, glyph, color, name) in [
            (Ty::Image, Glyph::Square, TEXT, "IMAGE"),
            (Ty::Mask, Glyph::Circle, theme::MASK, "MASK"),
            (Ty::Points, Glyph::Triangle, TEXT, "POINT"),
        ] {
            match sockets.iter().filter(|s| **s == ty).count() {
                0 => {}
                1 if ty == Ty::Points => legend(ui, glyph, color, "POINTS"),
                1 => legend(ui, glyph, color, name),
                n => legend(ui, glyph, color, &format!("{n} {name}S")),
            }
        }
        if sockets.is_empty() {
            ui.label(quiet("none"));
        }
    });
    line(ui, "OUT", &mut |ui| match node.output() {
        Some(Ty::Mask) => legend(ui, Glyph::Circle, theme::MASK, "MASK"),
        Some(Ty::Points) => legend(ui, Glyph::Triangle, TEXT, "POINTS"),
        Some(_) => legend(ui, Glyph::Square, TEXT, "IMAGE"),
        None => _ = ui.label(quiet("none")),
    });
    line(ui, "PREVIEW", &mut |ui| _ = ui.label(small(if k.previews() { "AOI · A/B" } else { "A/B" })));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_names_first_then_related_words() {
        assert_eq!(find("").len(), KINDS.len());
        assert_eq!(find("blur"), [Kind::Blur, Kind::BoxBlur, Kind::MotionBlur, Kind::SurfaceBlur, Kind::MaskRefine]);
        assert_eq!(find("gaussian"), [Kind::Blur]);
        assert_eq!(find("bl")[..3], [Kind::BlackWhite, Kind::Blur, Kind::Blend]);
        assert_eq!(find("adjust")[..3], [Kind::Exposure, Kind::Curves, Kind::Math]);
        assert_eq!(find("stretch"), [Kind::Mtf, Kind::Ghs, Kind::Asinh]);
        assert_eq!(find("star")[..3], [Kind::StarNet, Kind::StarMask, Kind::Stars]);
        assert_eq!(find("layer screen"), [Kind::Blend]);
        assert_eq!(find("mask merge"), [Kind::MaskMerge]);
        assert!(find("teapot").is_empty());
        assert!(KINDS.iter().all(|k| GROUPS.contains(&k.group())));
    }
}
