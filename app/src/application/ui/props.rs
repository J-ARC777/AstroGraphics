//! Parameter controls, drawn from each node's manifest. They return graph commands and change nothing.
use egui::{DragValue, Frame, Rect, Sense, Slider, SliderClamping, Stroke, Ui, pos2, vec2};

use crate::application::graph::doc::{Doc, Edit, Kind, MAX_ROWS, Node, NodeId, ParamKind, Value};
use crate::application::graph::expr::{self, Program};
use crate::application::params::Scale;
use crate::application::spec::Behind;
use crate::application::ui::plots;
use crate::application::ui::theme::{self, *};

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

/// `behind` is what is known about the node's input.
pub fn params(ui: &mut Ui, doc: &Doc, id: NodeId, behind: Option<&Behind>, edits: &mut Vec<Edit>) -> Option<Ask> {
    let n = &doc.nodes[&id];
    let mut ask = None;
    if n.kind.has_strip() {
        Frame::NONE.stroke(Stroke::new(1.0, BORDER)).inner_margin(8).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let mut mix = n.mix * 100.0;
            if slider(ui, "MIX", &mut mix, 0.0..=100.0, 0, Scale::Even) {
                edits.push(Edit::Mix { id, value: mix / 100.0 });
            }
            mask(ui, doc, n.inputs[1]);
        });
    }
    if let Some(panel) = n.kind.spec().panel {
        let limit = |(i, v): (usize, f32)| match n.param(i).kind {
            ParamKind::Float { min, max, .. } => (i, v.clamp(min, max)),
            _ => (i, v),
        };
        let values: Vec<_> = (panel.draw)(ui, n, behind).into_iter().map(limit).collect();
        if !values.is_empty() {
            edits.push(Edit::SetAll { id, values });
        }
    }
    let shown = n.kind.spec().panel.and_then(|p| p.sliders).map(|f| f(ui, n));
    for (i, value) in n.params.iter().enumerate() {
        if shown.as_ref().is_some_and(|s| !s.contains(&i)) {
            continue;
        }
        let p = n.param(i);
        if n.rows() > 0 && i % 2 == 0 {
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
            (ParamKind::Float { min, max, decimals, scale, .. }, Value::Float(v)) => {
                let mut v = *v;
                // The panel says which group of sliders this is, so the names need not.
                let name = p.name.split_once('_').filter(|_| shown.is_some()).map_or(p.name, |s| s.1);
                if slider(ui, name, &mut v, *min..=*max, *decimals, *scale) {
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
            // All the curves of a node share one plot.
            (ParamKind::Curve, _) => {
                if n.params[..i].iter().all(|v| !matches!(v, Value::Curve(_))) {
                    edits.extend(curves(ui, n, id, behind));
                }
            }
            (ParamKind::Hue, Value::Curve(points)) => {
                ui.label(quiet(p.name));
                if let Some(points) = ui.push_id(i, |ui| plots::hue_curve(ui, points)).inner {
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
    if n.rows() > 0 && ui.add_enabled(n.rows() < MAX_ROWS, egui::Button::new("ADD ROW")).clicked() {
        edits.push(Edit::AddRow(id));
    }
    if n.kind == Kind::Write && ui.button("EXPORT").clicked() {
        ask = Some(Ask::Export(id));
    }
    ask
}

/// One curve to edit, over the others. Which one it is belongs to the window, not to the graph.
fn curves(ui: &mut Ui, n: &Node, id: NodeId, behind: Option<&Behind>) -> Option<Edit> {
    let all: Vec<(usize, &[[f32; 2]])> = (n.params.iter().enumerate())
        .filter_map(|(i, v)| if let Value::Curve(c) = v { Some((i, &c[..])) } else { None })
        .collect();
    let changed = |i: usize| n.params[i] != n.param(i).default();
    let key = egui::Id::unique("curve");
    let mut now = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(0).min(all.len() - 1);
    let mut edit = None;
    if all.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding.x = 8.0;
            for (k, (i, _)) in all.iter().enumerate() {
                let mark = if changed(*i) { "*" } else { "" };
                if toggle(ui, now == k, &format!("{}{mark}", n.param(*i).name.to_uppercase())).clicked() {
                    now = k;
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(key, now));
    }
    let color = |i: usize| match n.param(i).name {
        "red" => CHANNELS[0],
        "green" => CHANNELS[1],
        "blue" => CHANNELS[2],
        _ => TEXT,
    };
    let (active, points) = all[now];
    let others: Vec<_> =
        all.iter().filter(|(i, _)| *i != active && changed(*i)).map(|(i, c)| (*c, color(*i))).collect();
    if let Some(points) = plots::curve(ui, points, color(active), &others, behind) {
        edit = Some(Edit::Set { id, param: active, value: Value::Curve(points) });
    }
    if all.len() > 1 && ui.add_enabled(all.iter().any(|(i, _)| changed(*i)), egui::Button::new("RESET ALL")).clicked() {
        edit = Some(Edit::Reset { id, params: all.iter().map(|a| a.0).collect() });
    }
    edit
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

fn slider(
    ui: &mut Ui,
    name: &str,
    v: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    decimals: usize,
    scale: Scale,
) -> bool {
    ui.horizontal(|ui| {
        ui.label(quiet(format!("{name:<10}")));
        ui.spacing_mut().slider_width = (ui.available_width() - 92.0).max(60.0);
        let dark = scale == Scale::Dark;
        let speed = (range.end() - range.start()) / 2000.0;
        let speed = if dark { speed.min(v.abs() * 0.01 + 1e-4) } else { speed };
        let (min, max) = range.clone().into_inner();
        let before = *v;
        let a = if scale == Scale::Wide {
            let mut t = scale.place(*v, min, max);
            let a = ui.add(Slider::new(&mut t, 0.0..=1.0).show_value(false));
            if a.changed() {
                let round = 10f32.powi(decimals as i32);
                *v = (scale.value(t, min, max) * round).round() / round;
            }
            a
        } else {
            // A value from an older project can lie outside, and stays until somebody moves it.
            let bar = Slider::new(v, range.clone()).show_value(false).clamping(SliderClamping::Edits);
            ui.add(bar.logarithmic(dark).smallest_positive(1e-4))
        };
        let speed = if scale == Scale::Wide { before * 0.01 + 0.01 } else { speed };
        let number = DragValue::new(v).range(range).speed(speed).fixed_decimals(decimals).update_while_editing(false);
        let b = ui.add(number.clamp_existing_to_range(false));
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
    let ppp = ui.pixels_per_point();
    for (i, &v) in bins.iter().enumerate() {
        let [x, next] = [i, i + 1].map(|k| ((r.left() + k as f32 * w) * ppp).round() / ppp); // whole pixels, so bars touch
        let bar = Rect::from_min_max(pos2(x, r.bottom() - r.height() * log(v) / top), pos2(next, r.bottom()));
        ui.painter().rect_filled(bar, 0.0, BORDER_STRONG);
    }
}
