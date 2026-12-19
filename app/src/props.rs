//! Parameter controls, drawn from each node's manifest. They return graph commands and change nothing.
use egui::{DragValue, Frame, Rect, Sense, Slider, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::doc::{Doc, Edit, Kind, MAX_POINTS, MAX_ROWS, NodeId, ParamKind, Value};
use crate::engine::{curve_at, slopes};
use crate::expr::{self, Program};
use crate::theme::{self, *};

/// Things a control asks for that are not graph commands.
pub enum Ask {
    Open(NodeId),
    Save(NodeId),
    Export(NodeId),
    /// Run StarNet.
    Run(NodeId),
    /// Choose the StarNet program.
    Program,
}

pub fn params(ui: &mut Ui, doc: &Doc, id: NodeId, edits: &mut Vec<Edit>) -> Option<Ask> {
    let n = &doc.nodes[&id];
    let mut ask = None;
    if n.kind.has_strip() {
        Frame::NONE.stroke(Stroke::new(1.0, BORDER)).inner_margin(8).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let mut mix = n.mix * 100.0;
            if slider(ui, "MIX", &mut mix, 0.0..=100.0, 0) {
                edits.push(Edit::Mix { id, value: mix / 100.0 });
            }
            mask(ui, doc, n.inputs[1]);
        });
    }
    for (i, value) in n.params.iter().enumerate() {
        let p = n.param(i);
        if n.kind == Kind::Blend && i % 2 == 0 {
            let row = i / 2;
            ui.separator();
            ui.horizontal(|ui| {
                let from = n.inputs[row * 2 + 1].and_then(|f| doc.nodes.get(&f));
                ui.label(small(format!("ROW {}", row + 1)));
                ui.label(quiet(from.map_or("not connected", |f| &f.name)));
                if ui.add_enabled(n.rows() > 1, egui::Button::new("REMOVE")).clicked() {
                    edits.push(Edit::RemoveRow { id, row });
                }
            });
            mask(ui, doc, n.inputs[row * 2 + 2]);
        }
        let mut set = |value| edits.push(Edit::Set { id, param: i, value });
        match (&p.kind, value) {
            (ParamKind::Float { min, max, decimals, .. }, Value::Float(v)) => {
                let mut v = *v;
                if slider(ui, p.name, &mut v, *min..=*max, *decimals) {
                    set(Value::Float(v));
                }
            }
            (ParamKind::Choice(options), Value::Choice(v)) => {
                ui.horizontal(|ui| {
                    ui.label(quiet(format!("{:<10}", p.name)));
                    let mut pick = *v;
                    egui::ComboBox::from_id_salt((id, i)).width(150.0).selected_text(options[*v]).show_ui(ui, |ui| {
                        for (k, o) in options.iter().enumerate() {
                            ui.selectable_value(&mut pick, k, *o);
                        }
                    });
                    if pick != *v {
                        set(Value::Choice(pick));
                    }
                });
            }
            (ParamKind::Open | ParamKind::Save, Value::Path(path)) => {
                let save = matches!(p.kind, ParamKind::Save);
                let text =
                    if path.as_os_str().is_empty() { "no file chosen".into() } else { path.display().to_string() };
                ui.add(egui::Label::new(quiet(&text)).truncate()).on_hover_text(text);
                if ui.button(if save { "CHOOSE FILE…" } else { "OPEN FILE…" }).clicked() {
                    ask = Some(if save { Ask::Save(id) } else { Ask::Open(id) });
                }
            }
            (ParamKind::Curve, Value::Curve(points)) => {
                if let Some(points) = curve(ui, points) {
                    set(Value::Curve(points));
                }
            }
            (ParamKind::Expr, Value::Expr(text)) => {
                if let Some(text) = expression(ui, (id, i), text) {
                    set(Value::Expr(text));
                }
                for (name, input) in [("in1", 0), ("in2", 2), ("in3", 3)] {
                    let from = n.inputs[input].and_then(|f| doc.nodes.get(&f));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().interact_size.y = 18.0;
                        ui.label(small(name));
                        ui.label(quiet(from.map_or("not connected", |f| &f.name)));
                    });
                }
            }
            _ => {}
        }
    }
    if n.kind == Kind::Blend && ui.add_enabled(n.rows() < MAX_ROWS, egui::Button::new("ADD ROW")).clicked() {
        edits.push(Edit::AddRow(id));
    }
    if n.kind == Kind::Write && ui.button("EXPORT").clicked() {
        ask = Some(Ask::Export(id));
    }
    ask
}

fn mask(ui: &mut Ui, doc: &Doc, input: Option<NodeId>) {
    ui.horizontal(|ui| {
        ui.label("MASK");
        match input.and_then(|i| doc.nodes.get(&i)) {
            Some(n) => legend(ui, Glyph::HalfCircle, theme::MASK, &n.name),
            None => _ = ui.label(quiet("none")),
        }
    });
}

fn slider(ui: &mut Ui, name: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, decimals: usize) -> bool {
    ui.horizontal(|ui| {
        ui.label(quiet(format!("{name:<10}")));
        ui.spacing_mut().slider_width = (ui.available_width() - 92.0).max(60.0);
        let speed = (range.end() - range.start()) / 2000.0;
        // Linear data is dark: the useful values of these are close to zero.
        let fine = matches!(name, "midtones" | "symmetry");
        let speed = if fine { speed.min(v.abs() * 0.01 + 1e-4) } else { speed };
        let bar = Slider::new(v, range.clone()).show_value(false).logarithmic(fine).smallest_positive(1e-4);
        let a = ui.add(bar);
        let number = DragValue::new(v).range(range).speed(speed).fixed_decimals(decimals).update_while_editing(false);
        let b = ui.add(number);
        a.changed() || b.changed()
    })
    .inner
}

/// The text being typed, and the last valid text from the graph.
type Typed = (String, String);

/// Expression field. Every valid change takes effect at once; mistakes are explained below the field.
fn expression(ui: &mut Ui, key: (NodeId, usize), text: &str) -> Option<String> {
    let id = egui::Id::unique(("expression", key));
    let mut typed = ui.data(|d| d.get_temp::<Typed>(id)).filter(|t| t.1 == text);
    let (mut now, _) = typed.take().unwrap_or((text.to_owned(), String::new()));
    let field = egui::TextEdit::multiline(&mut now).desired_rows(3).desired_width(f32::INFINITY);
    ui.label(quiet("expression"));
    ui.add(field).on_hover_text(expr::syntax().join("\n"));
    now = now.replace(['\n', '\r', '\t'], " ");
    let new = match Program::parse(&now) {
        Ok(_) => (now != text).then(|| now.clone()),
        Err(e) => {
            ui.label(small(e).color(ERROR));
            None
        }
    };
    let valid = new.clone().unwrap_or(text.to_owned());
    ui.data_mut(|d| d.insert_temp::<Typed>(id, (now, valid)));
    new
}

/// Curve editor. Click or drag to add and move points; right-click removes one.
fn curve(ui: &mut Ui, points: &[[f32; 2]]) -> Option<Vec<[f32; 2]>> {
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, w * 0.7), Sense::click_and_drag());
    let p = ui.painter().with_clip_rect(r);
    p.rect(r, 0.0, BG, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    for f in [0.25, 0.5, 0.75] {
        p.vline(r.left() + r.width() * f, r.y_range(), Stroke::new(1.0, CHIP));
        p.hline(r.x_range(), r.top() + r.height() * f, Stroke::new(1.0, CHIP));
    }
    let at = |[x, y]: [f32; 2]| pos2(r.left() + r.width() * x, r.bottom() - r.height() * y);
    let value =
        |q: egui::Pos2| [(q.x - r.left()) / r.width(), (r.bottom() - q.y) / r.height()].map(|v| v.clamp(0.0, 1.0));
    let m = slopes(points);
    let line = (0..=120).map(|i| i as f32 / 120.0).map(|x| at([x, curve_at(points, &m, x)])).collect();
    p.line(line, Stroke::new(1.5, TEXT));
    for q in points {
        p.rect_filled(Rect::from_center_size(at(*q), Vec2::splat(7.0)), 0.0, TEXT);
    }

    let grabbed = resp.id.with("point");
    let near = |q: egui::Pos2| {
        let d = |i: usize| at(points[i]).distance(q);
        (0..points.len()).min_by(|a, b| d(*a).total_cmp(&d(*b))).filter(|i| d(*i) < 12.0)
    };
    let mut new = points.to_vec();
    let pointer = resp.interact_pointer_pos();
    if resp.secondary_clicked() {
        let i = pointer.and_then(near).filter(|_| points.len() > 2)?;
        new.remove(i);
        return Some(new);
    }
    let press = ui.input(|i| i.pointer.press_origin());
    let started = resp.drag_started_by(egui::PointerButton::Primary);
    if started || resp.clicked() {
        let q = if started { press? } else { pointer? };
        let i = near(q).or_else(|| {
            let v = value(q);
            let i = new.partition_point(|p| p[0] < v[0]);
            let room = |p: Option<&[f32; 2]>| p.is_none_or(|p| (p[0] - v[0]).abs() > MIN_GAP);
            let free = new.len() < MAX_POINTS && room(new.get(i)) && room(i.checked_sub(1).and_then(|j| new.get(j)));
            free.then(|| new.insert(i, v)).map(|_| i)
        });
        ui.data_mut(|d| d.insert_temp(grabbed, i));
    }
    if resp.dragged_by(egui::PointerButton::Primary)
        && let Some(i) = ui.data(|d| d.get_temp::<Option<usize>>(grabbed)).flatten().filter(|i| *i < new.len())
    {
        let [x, y] = value(pointer?);
        let lo = if i > 0 { new[i - 1][0] + MIN_GAP } else { 0.0 };
        let hi = new.get(i + 1).map_or(1.0, |n| n[0] - MIN_GAP);
        new[i] = [x.clamp(lo.min(hi), hi), y];
    }
    (new != points).then_some(new)
}
const MIN_GAP: f32 = 0.005;

pub fn histogram(ui: &mut Ui, bins: Option<&[u32]>) {
    let Some(bins) = bins else {
        ui.label(quiet("No image"));
        return;
    };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 80.0), Sense::hover());
    // Logarithmic height: linear astro data has nearly every pixel in the first few bins.
    let log = |v: u32| (v as f32 + 1.0).ln();
    let top = log(*bins.iter().max().unwrap_or(&1)).max(1.0);
    let w = r.width() / bins.len() as f32;
    for (i, &v) in bins.iter().enumerate() {
        let [x, next] = [i, i + 1].map(|k| (r.left() + k as f32 * w).round()); // whole pixels, so bars touch
        let bar = Rect::from_min_max(pos2(x, r.bottom() - r.height() * log(v) / top), pos2(next, r.bottom()));
        ui.painter().rect_filled(bar, 0.0, BORDER_STRONG);
    }
}
