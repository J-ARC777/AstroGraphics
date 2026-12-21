//! Parameter controls, drawn from each node's manifest. They return graph commands and change nothing.
use egui::{Frame, Id, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::application::graph::data::{MIX, parts};
use crate::application::graph::doc::{Doc, Edit, Kind, MAX_ROWS, Node, NodeId, ParamKind, Value};
use crate::application::graph::expr::{self, Program};
use crate::application::params::{OFF_ON, Scale, in_name};
use crate::application::spec::Behind;
use crate::application::ui::plots;
use crate::application::ui::slider::{Change, Slide, slider};
use crate::application::ui::theme::{self, *};

/// Things a control asks for that are not graph commands.
pub enum Ask {
    Open(NodeId),
    /// Choose where a Write node puts its files.
    Folder(NodeId),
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
            let range = Slide { min: 0.0, max: 100.0, default: 100.0, decimals: 0, scale: Scale::Even };
            let free = n.bound(MIX).is_none();
            let mix = |ui: &mut Ui| slider(ui, Id::unique(("mix", id)), "MIX       ", n.mix * 100.0, range);
            match ui.add_enabled_ui(free, mix).inner {
                Some(Change::To(v)) => edits.push(Edit::Mix { id, value: v / 100.0 }),
                Some(Change::Reset) => edits.push(Edit::Mix { id, value: 1.0 }),
                None => {}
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
        let reset = plots::was_reset(ui);
        if !values.is_empty() {
            // A double-click on a handle: what it would move goes back to how it came.
            let params = values.iter().map(|v| v.0).collect();
            edits.push(if reset { Edit::Reset { id, params } } else { Edit::SetAll { id, values } });
        }
    }
    let shown = n.kind.spec().panel.and_then(|p| p.sliders).map(|f| f(ui, n));
    for (i, value) in n.params.iter().enumerate() {
        // A dot takes what it gets, and a frame has its size from its corner.
        let own = n.kind == Kind::Dot || n.kind == Kind::Frame && i < 2;
        if own || shown.as_ref().is_some_and(|s| !s.contains(&i)) {
            continue;
        }
        let p = n.param(i);
        if n.rows() > 0 && i % 2 == 0 {
            let row = i / 2;
            ui.separator();
            ui.horizontal(|ui| {
                let from = n.inputs[row * 2 + 1].and_then(|f| doc.nodes.get(&f));
                // The base is A, as on the node.
                ui.label(small(format!("LAYER {}", crate::application::ui::graph_view::LETTERS[row + 1])));
                ui.label(quiet(from.map_or("not connected", |f| &f.name)));
                if ui.add_enabled(n.rows() > 1, egui::Button::new("REMOVE")).clicked() {
                    edits.push(Edit::RemoveRow { id, row });
                }
            });
            mask(ui, doc, n.inputs[row * 2 + 2]);
        }
        if let Some(b) = n.bound(i) {
            driven(ui, doc, id, b.param, edits);
            continue;
        }
        if n.is_limit(i) {
            // Both ends of the range share a row.
            if !n.is_limit(i - 1) {
                limits(ui, n, id, i, edits);
            }
            continue;
        }
        let mut set = |value| edits.push(Edit::Set { id, param: i, value });
        match (&p.kind, value) {
            (&ParamKind::Float { min, max, default, decimals, scale, .. }, Value::Float(v)) => {
                let mut range = Slide { min, max, default, decimals, scale };
                if let Some([min, max]) = n.limits() {
                    range = Slide { min, max, ..range };
                }
                // A number has the range of what it drives, as far as its own goes.
                let user = if n.is_data() { doc.users(id).into_iter().find(|u| u.1.part == i) } else { None };
                let user = user.and_then(|(u, b)| Some(doc.nodes.get(&u)?.slot(b.param)?.0));
                if let Some(ParamKind::Float { min, max, decimals, scale, .. }) = user.map(|p| &p.kind) {
                    let own = n.limits().unwrap_or([*min, *max]);
                    let both = [min.max(own[0]), max.min(own[1])];
                    let [min, max] = if both[0] < both[1] { both } else { own };
                    range = Slide { min, max, decimals: (*decimals).min(range.decimals), scale: *scale, ..range };
                }
                // The panel says which group of sliders this is, so the names need not.
                let name = p.name.split_once('_').filter(|s| shown.is_some() && s.0 != "out").map_or(p.name, |s| s.1);
                match slider(ui, Id::unique(("slider", id, i)), &format!("{name:<10}"), *v, range) {
                    Some(Change::To(v)) => set(Value::Float(v)),
                    Some(Change::Reset) => edits.push(Edit::Reset { id, params: vec![i] }),
                    None => {}
                }
            }
            (ParamKind::Choice(options), Value::Choice(v)) if *options == OFF_ON => {
                ui.horizontal(|ui| {
                    ui.label(quiet(format!("{:<10}", p.name)));
                    if toggle(ui, *v == 1, options[*v]).clicked() {
                        set(Value::Choice(1 - v));
                    }
                });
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
            (ParamKind::Open | ParamKind::Folder, Value::Path(path)) => {
                let folder = matches!(p.kind, ParamKind::Folder);
                let text = if path.as_os_str().is_empty() {
                    if folder { "no folder chosen" } else { "no file chosen" }.into()
                } else {
                    path.display().to_string()
                };
                ui.add(egui::Label::new(quiet(&text)).truncate()).on_hover_text(text);
                if ui.button(if folder { "CHOOSE FOLDER…" } else { "OPEN FILE…" }).clicked() {
                    ask = Some(if folder { Ask::Folder(id) } else { Ask::Open(id) });
                }
            }
            (ParamKind::Option, Value::Expr(text)) => {
                // The options are those of the choice that it drives.
                let user = doc.users(id).into_iter().find_map(|(u, b)| Some(doc.nodes.get(&u)?.slot(b.param)?.0));
                let Some(ParamKind::Choice(options)) = user.map(|p| &p.kind) else {
                    ui.label(quiet(if text.is_empty() {
                        "Its options show here when it drives a choice."
                    } else {
                        text
                    }));
                    continue;
                };
                let now = options.iter().position(|o| o.eq_ignore_ascii_case(text));
                egui::ComboBox::from_id_salt((id, i)).width(180.0).selected_text(text).show_ui(ui, |ui| {
                    for (k, o) in options.iter().enumerate() {
                        if ui.selectable_label(now == Some(k), *o).clicked() {
                            set(Value::Expr((*o).into()));
                        }
                    }
                });
            }
            (ParamKind::Numbers, Value::Expr(text)) => {
                ui.label(quiet(format!("{:<10}", p.name)));
                let key = Id::unique(("numbers", id, i));
                let mut now = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| text.clone());
                let field = egui::TextEdit::multiline(&mut now).desired_rows(3).font(egui::TextStyle::Monospace);
                let r = ui.add(field.desired_width(f32::INFINITY));
                let error = crate::application::params::grid(&now).err();
                // Only a square that works goes into the graph.
                if r.changed() && error.is_none() && now != *text {
                    set(Value::Expr(now.clone()));
                }
                if r.has_focus() || error.is_some() {
                    ui.data_mut(|d| d.insert_temp(key, now));
                } else {
                    ui.data_mut(|d| d.remove::<String>(key));
                }
                if let Some(e) = error {
                    ui.label(small(&e).color(crate::application::ui::theme::WARN));
                }
            }
            (ParamKind::Name, Value::Expr(text)) => {
                ui.horizontal(|ui| {
                    ui.label(quiet(format!("{:<10}", p.name)));
                    let mut now = text.clone();
                    let field = egui::TextEdit::singleline(&mut now).hint_text("after the image");
                    let tip = "Without an ending it becomes a TIFF. Or end it with .fits, .png or .jpg.";
                    ui.add(field.desired_width(f32::INFINITY)).on_hover_text(tip);
                    now.retain(in_name);
                    if now != *text {
                        set(Value::Expr(now));
                    }
                });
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
    if n.bound(MIX).is_some() {
        driven(ui, doc, id, MIX, edits);
    }
    if n.is_data() {
        used_by(ui, doc, id, edits);
    } else {
        offer(ui, doc, id, edits);
    }
    if n.rows() > 0 && ui.add_enabled(n.rows() < MAX_ROWS, egui::Button::new("ADD ROW")).clicked() {
        edits.push(Edit::AddRow(id));
    }
    if n.kind == Kind::Write && ui.button("EXPORT").clicked() {
        ask = Some(Ask::Export(id));
    }
    ask
}

/// The range of a number node: two fields, as any numbers can be in them.
fn limits(ui: &mut Ui, n: &Node, id: NodeId, first: usize, edits: &mut Vec<Edit>) {
    ui.horizontal(|ui| {
        for i in [first, first + 1] {
            let p = n.param(i);
            let ParamKind::Float { min, max, decimals, .. } = p.kind else { continue };
            let changed = n.params[i] != p.default();
            let tip = "The least and the most that the number can be. Double-click: back to the default";
            let name = egui::Label::new(quiet(p.name).color(if changed { TEXT } else { QUIET }));
            let label = ui.add(name.selectable(false).sense(Sense::click())).on_hover_text(tip);
            let mut v = n.float(i);
            let field = egui::DragValue::new(&mut v).range(min..=max).max_decimals(decimals);
            let r = ui.add(field.speed(n.float(i).abs() * 0.01 + 0.01).update_while_editing(false));
            if label.double_clicked() || r.double_clicked() {
                ui.memory_mut(|m| m.surrender_focus(r.id));
                if changed {
                    edits.push(Edit::Reset { id, params: vec![i] });
                }
            } else if v != n.float(i) {
                edits.push(Edit::Set { id, param: i, value: Value::Float(v) });
            }
        }
    });
}

/// A parameter that a data node drives: where its value comes from, and the way to take it back.
fn driven(ui: &mut Ui, doc: &Doc, id: NodeId, param: usize, edits: &mut Vec<Edit>) {
    let n = &doc.nodes[&id];
    let Some((b, (p, v))) = n.bound(param).zip(n.slot(param)) else { return };
    ui.horizontal(|ui| {
        ui.label(quiet(format!("{:<10}", p.name)));
        let Some(from) = doc.nodes.get(&b.from) else { return };
        let part = if parts(from.kind) > 1 { format!(" {}", from.param(b.part).name) } else { String::new() };
        legend(ui, Glyph::Diamond, ANALYSIS, &format!("{}{part}", from.name));
        if let (Value::Float(v), ParamKind::Float { decimals, .. }) = (&v, &p.kind) {
            ui.label(quiet(format!("{v:.decimals$}")));
        } else if let Value::Choice(_) = v {
            ui.label(quiet(p.show(&v)));
        }
        if ui.button("UNBIND").on_hover_text("The value stays, and you can change it here again.").clicked() {
            edits.push(Edit::Unbind { to: id, param });
        }
    });
}

/// What a data node drives.
fn used_by(ui: &mut Ui, doc: &Doc, id: NodeId, edits: &mut Vec<Edit>) {
    let users = doc.users(id);
    if users.is_empty() {
        ui.label(quiet("Drives nothing yet. Drag its wire onto a node."));
    }
    for (to, b) in users {
        ui.horizontal(|ui| {
            let n = &doc.nodes[&to];
            ui.label(quiet(format!("{} · {}", n.name, n.slot_name(b.param))));
            if ui.button("UNBIND").clicked() {
                edits.push(Edit::Unbind { to, param: b.param });
            }
        });
    }
}

/// A menu with the data nodes of this graph that can drive something here.
fn offer(ui: &mut Ui, doc: &Doc, id: NodeId, edits: &mut Vec<Edit>) {
    let data: Vec<NodeId> = doc.nodes.keys().copied().filter(|d| !doc.slots(*d, id).is_empty()).collect();
    if data.is_empty() {
        return;
    }
    ui.menu_button("BIND TO DATA", |ui| {
        for from in data {
            ui.menu_button(&doc.nodes[&from].name, |ui| edits.extend(slots_menu(ui, doc, from, id)));
        }
    });
}

/// The parameters that a data node can drive. Returns the command for the one that was picked.
pub fn slots_menu(ui: &mut Ui, doc: &Doc, from: NodeId, to: NodeId) -> Option<Edit> {
    let (data, n) = (&doc.nodes[&from], &doc.nodes[&to]);
    let mut pick = None;
    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        for s in doc.slots(from, to) {
            let part = if parts(data.kind) > 1 { format!("{} → ", data.param(s.part).name) } else { String::new() };
            if ui.button(format!("{part}{}", n.slot_name(s.param))).clicked() {
                pick = Some(Edit::Bind { from, part: s.part, to, param: s.param });
                ui.close();
            }
        }
    });
    pick
}

/// One curve to edit, over the others. Which one it is belongs to the window, not to the graph.
fn curves(ui: &mut Ui, n: &Node, id: NodeId, behind: Option<&Behind>) -> Option<Edit> {
    let all: Vec<(usize, &[[f32; 2]])> = (n.params.iter().enumerate())
        .filter_map(|(i, v)| if let Value::Curve(c) = v { Some((i, &c[..])) } else { None })
        .collect();
    let changed = |i: usize| n.params[i] != n.param(i).default();
    let mut edit = None;
    let now = if all.len() == 4 { plots::channels(ui, [0, 1, 2, 3].map(|c| changed(all[c].0)), behind) } else { 0 };
    let (active, points) = all[now];
    let others: Vec<_> = (all.iter().enumerate())
        .filter(|(_, (i, _))| *i != active && changed(*i))
        .map(|(channel, (_, points))| (*points, channel))
        .collect();
    if let Some(points) = plots::curve(ui, points, now, &others, behind) {
        edit = Some(Edit::Set { id, param: active, value: Value::Curve(points) });
    }
    if all.len() == 4 {
        let slopes: Vec<_> = all.iter().map(|(_, c)| crate::application::math::slopes(c)).collect();
        let one = |c: usize, v| crate::application::math::curve_at(all[c].1, &slopes[c], v);
        plots::result(ui, n, behind, &|c, v| if c == 0 { one(0, v) } else { one(c, one(0, v)) });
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
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 80.0), Sense::hover());
    let Some(bins) = bins else {
        ui.painter().text(r.left_top(), egui::Align2::LEFT_TOP, "No image", regular(13.0), QUIET);
        return;
    };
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
