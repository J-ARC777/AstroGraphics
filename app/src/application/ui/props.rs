//! Parameter controls, drawn from each node's manifest. They return graph commands and change nothing.
use egui::{Frame, Id, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::application::engine::Histogram;
use crate::application::graph::data::{MIX, parts};
use crate::application::graph::doc::{Doc, Edit, Kind, MAX_ROWS, Node, NodeId, ParamKind, Value};
use crate::application::graph::expr::{self, Program};
use crate::application::looks::{self, Looks};
use crate::application::params::{Colors, OFF_ON, Scale, in_name};
use crate::application::spec::Behind;
use crate::application::ui::plots;
use crate::application::ui::slider::{Bar, Change, Slide, slider};
use crate::application::ui::theme::{self, *};

/// Things a control asks for that are not graph commands.
pub enum Ask {
    Open(NodeId),
    /// Choose where a Write node puts its files.
    Folder(NodeId),
    Export(NodeId),
    /// Export every image of a sequence.
    ExportAll(NodeId),
    /// Run StarNet.
    Run(NodeId),
    /// Choose the StarNet program.
    Program,
    /// Keep the numbers of a node as a look with this name, or delete that.
    SaveLook(NodeId, String),
    RemoveLook(NodeId, String),
}

/// The list of looks, and a row to save one or delete it.
fn looks(ui: &mut Ui, n: &Node, id: NodeId, all: &Looks, edits: &mut Vec<Edit>) -> Option<Ask> {
    let mut ask = None;
    let now = all.of(n);
    let own = |name: &str| all.saved(n.kind).iter().any(|s| s.name.to_lowercase() == name.trim().to_lowercase());
    ui.horizontal(|ui| {
        ui.label(quiet(format!("{:<10}", "look"))).on_hover_text("Sets all sliders below at once.");
        let mut pick = None;
        egui::ComboBox::from_id_salt(("look", id))
            .width(ui.available_width().min(200.0))
            .height(420.0)
            .truncate()
            .selected_text(now.unwrap_or(looks::CUSTOM))
            .show_ui(ui, |ui| {
                for (i, name) in all.names(n.kind).into_iter().enumerate() {
                    if i == n.kind.spec().looks.len() {
                        ui.separator();
                    }
                    if ui.selectable_label(now == Some(name), name).clicked() {
                        pick = all.values(n, name);
                    }
                }
            });
        edits.extend(pick.map(|values| Edit::SetAll { id, values }));
    });
    let key = Id::unique(("look name", n.kind.name()));
    let mut name = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_default();
    ui.horizontal(|ui| {
        let old = own(&name);
        let wrong = looks::checked(n.kind, &name).err();
        // The buttons keep their width, so that nothing moves while one types.
        let field = egui::TextEdit::singleline(&mut name).hint_text("new look");
        let field = ui.add(field.desired_width((ui.available_width() - 158.0).max(60.0)));
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let label = if old { "REPLACE" } else { "SAVE" };
        let button = egui::Button::new(label).min_size(vec2(76.0, 0.0));
        let tip = "Saves the sliders as they are, for every project.";
        let save = ui.add_enabled(wrong.is_none(), button).on_hover_text(tip);
        let save = if let Some(e) = wrong.as_ref() { save.on_disabled_hover_text(e) } else { save };
        if save.clicked() || enter && wrong.is_none() {
            ask = Some(Ask::SaveLook(id, name.trim().into()));
            name.clear();
        }
        let mine = now.filter(|l| own(l));
        let tip = "Deletes the saved look that is chosen. Nodes that have it stay as they are.";
        if ui.add_enabled(mine.is_some(), egui::Button::new("DELETE")).on_hover_text(tip).clicked() {
            ask = mine.map(|l| Ask::RemoveLook(id, l.into()));
        }
    });
    ui.data_mut(|d| d.insert_temp(key, name));
    ask
}

/// `behind` is what is known about the node's input.
pub fn params(
    ui: &mut Ui,
    doc: &Doc,
    id: NodeId,
    behind: Option<&Behind>,
    all_looks: &Looks,
    edits: &mut Vec<Edit>,
) -> Option<Ask> {
    let n = &doc.nodes[&id];
    let mut ask = None;
    if n.kind.has_strip() {
        Frame::NONE.stroke(Stroke::new(1.0, BORDER)).inner_margin(8).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let range = Slide {
                min: 0.0,
                max: 100.0,
                default: 100.0,
                decimals: 0,
                scale: Scale::Even,
                bar: Bar::None,
                tip: "",
            };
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
    if !n.kind.spec().looks.is_empty() {
        ask = looks(ui, n, id, all_looks, edits);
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
        let offers = |option| n.kind.spec().offers.is_none_or(|f| f(n, i, option));
        if own || !offers(None) || shown.as_ref().is_some_and(|s| !s.contains(&i)) {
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
                cut(ui, 70.0, quiet(from.map_or("not connected", |f| &f.name)));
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
                let bar = match p.colors {
                    Colors::None => Bar::None,
                    Colors::Hue | Colors::Shift(None) => Bar::Hue(0.0),
                    // Halfway from start to end, around the circle.
                    Colors::Shift(Some(k)) => {
                        let (a, b) = (n.float(i + k), n.float(i + k + 1));
                        Bar::Hue(a + (b - a).rem_euclid(360.0) / 2.0)
                    }
                    Colors::Ends(a, b) => Bar::Ends(hex(a), hex(b)),
                };
                let mut range = Slide { min, max, default, decimals, scale, bar, tip: p.tip };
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
                    let name = ui.label(quiet(format!("{:<10}", p.name)));
                    if !p.tip.is_empty() {
                        name.on_hover_text(p.tip);
                    }
                    if toggle(ui, *v == 1, options[*v]).clicked() {
                        set(Value::Choice(1 - v));
                    }
                });
            }
            (ParamKind::Choice(options), Value::Choice(v)) => {
                ui.horizontal(|ui| {
                    let name = ui.label(quiet(format!("{:<10}", p.name)));
                    if !p.tip.is_empty() {
                        name.on_hover_text(p.tip);
                    }
                    let mut pick = *v;
                    egui::ComboBox::from_id_salt((id, i))
                        .width(ui.available_width().min(150.0))
                        .truncate()
                        .selected_text(options[*v])
                        .show_ui(ui, |ui| {
                            for (k, o) in options.iter().enumerate().filter(|(k, _)| offers(Some(*k))) {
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
                egui::ComboBox::from_id_salt((id, i))
                    .width(ui.available_width().min(180.0))
                    .truncate()
                    .selected_text(text)
                    .show_ui(ui, |ui| {
                        for (k, o) in options.iter().enumerate() {
                            if ui.selectable_label(now == Some(k), *o).clicked() {
                                set(Value::Expr((*o).into()));
                            }
                        }
                    });
            }
            (ParamKind::Numbers, Value::Expr(text)) => {
                let name = ui.label(quiet(format!("{:<10}", p.name)));
                if !p.tip.is_empty() {
                    name.on_hover_text(p.tip);
                }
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
                    let name = ui.label(quiet(format!("{:<10}", p.name)));
                    if !p.tip.is_empty() {
                        name.on_hover_text(p.tip);
                    }
                    let mut now = text.clone();
                    let (hint, tip) = match n.kind {
                        Kind::Sequence => (
                            "all images",
                            "Only images with this in their name, such as ha or .fits. Of several words each must be in it.",
                        ),
                        _ => {
                            ("after the image", "The app adds the ending of the format. An ending that you type, such as .png, chooses the format.")
                        }
                    };
                    let field = egui::TextEdit::singleline(&mut now).hint_text(hint);
                    ui.add(field.desired_width(f32::INFINITY)).on_hover_text(tip);
                    now.retain(in_name);
                    if now != *text {
                        set(Value::Expr(now));
                    }
                });
            }
            (ParamKind::Text, Value::Expr(text)) => {
                ui.horizontal(|ui| {
                    ui.label(quiet(format!("{:<10}", p.name)));
                    let mut now = text.clone();
                    let from = i.checked_sub(crate::nodes::io::reel::TEXTS);
                    let hint = from.and_then(|k| crate::application::reel::source_name(doc, n, k));
                    let field = egui::TextEdit::singleline(&mut now).hint_text(hint.unwrap_or_default());
                    let tip = "Without a text of yours, the name of the node that comes in";
                    ui.add(field.desired_width(f32::INFINITY)).on_hover_text(tip);
                    now.retain(|c| c != '"' && !c.is_control());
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
                        cut(ui, 0.0, quiet(from.map_or("not connected", |f| &f.name)));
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
    if n.kind.writes() && ui.button("EXPORT").clicked() {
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
        let name = ui.label(quiet(format!("{:<10}", p.name)));
        if !p.tip.is_empty() {
            name.on_hover_text(p.tip);
        }
        let Some(from) = doc.nodes.get(&b.from) else { return };
        let part = if parts(from.kind) > 1 { format!(" {}", from.param(b.part).name) } else { String::new() };
        let value = match (&v, &p.kind) {
            (Value::Float(v), ParamKind::Float { decimals, .. }) => format!("{v:.decimals$}"),
            (Value::Choice(_), _) => p.show(&v),
            _ => String::new(),
        };
        // The name gives way to the value and the button.
        let long = |t: &str| ui.painter().layout_no_wrap(t.into(), regular(13.0), TEXT).size().x;
        let leave = long(&value) + long("UNBIND") + 2.0 * (ui.spacing().button_padding.x + ui.spacing().item_spacing.x);
        short_legend(ui, leave + 10.0, Glyph::Diamond, ANALYSIS, &format!("{}{part}", from.name));
        if !value.is_empty() {
            ui.label(quiet(value));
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
            cut(ui, 74.0, quiet(format!("{} · {}", n.name, n.slot_name(b.param))));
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
    let slopes: Vec<_> = all.iter().map(|(_, c)| crate::application::math::slopes(c)).collect();
    let one = |c: usize, v| crate::application::math::curve_at(all[c].1, &slopes[c], v);
    let live = |c: usize, v| if c == 0 || all.len() < 4 { one(0, v) } else { one(c, one(0, v)) };
    if let Some(points) = plots::curve(ui, n, points, now, &others, behind, plots::Live::Each(&live)) {
        edit = Some(Edit::Set { id, param: active, value: Value::Curve(points) });
    }
    if all.len() > 1 && ui.add_enabled(all.iter().any(|(i, _)| changed(*i)), egui::Button::new("RESET ALL")).clicked() {
        edit = Some(Edit::Reset { id, params: all.iter().map(|a| a.0).collect() });
    }
    edit
}

/// A legend whose name is cut off where it would not leave this much room.
fn short_legend(ui: &mut Ui, leave: f32, glyph: Glyph, color: egui::Color32, name: &str) {
    ui.scope(|ui| {
        ui.set_max_width((ui.available_width() - leave - 16.0).max(40.0));
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        legend(ui, glyph, color, name);
    });
}

fn mask(ui: &mut Ui, doc: &Doc, input: Option<NodeId>) {
    ui.horizontal(|ui| {
        ui.label("MASK");
        match input.and_then(|i| doc.nodes.get(&i)) {
            Some(n) => short_legend(ui, 0.0, Glyph::HalfCircle, theme::MASK, &n.name),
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

pub fn histogram(ui: &mut Ui, all: Option<&Histogram>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 80.0), Sense::hover());
    let Some(Histogram { bins }) = all else {
        ui.painter().text(r.left_top(), egui::Align2::LEFT_TOP, "No image", regular(13.0), QUIET);
        return;
    };
    crate::application::ui::plots::marks(ui.painter(), r, 1.0, 0.0);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::graph::doc::{KINDS, Kind};

    /// How far the properties of a node reach, and their height.
    fn reach(ctx: &egui::Context, room: f32, doc: &Doc, id: NodeId, behind: Option<&Behind>) -> egui::Vec2 {
        let mut size = egui::Vec2::ZERO;
        let _ = ctx.run_ui(Default::default(), |ui| {
            let to = Rect::from_min_size(pos2(0.0, 0.0), vec2(room, 2000.0));
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(to));
            params(&mut ui, doc, id, behind, &Looks::new(Default::default()), &mut vec![]);
            size = ui.min_rect().size();
        });
        size
    }

    #[test]
    fn nothing_in_the_properties_is_wider_than_they_are() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let picture = ctx.load_texture("test", egui::ColorImage::example(), Default::default());
        let of = |v: &[f32]| crate::application::math::Tones::of(v);
        let behind = |v: &[f32]| Behind {
            tones: vec![of(v); 3],
            some: v.iter().map(|v| [*v; 3]).collect(),
            picture: picture.clone(),
            size: [300, 200],
        };
        let (dark, bright) = (behind(&[0.001, 0.002, 0.01]), behind(&[-0.9, 0.5, 7.0, 7.5]));
        let name = "A NODE WITH A NAME THAT IS LONGER THAN ANY PANEL IS WIDE, OR SHOULD BE";
        for kind in KINDS {
            let mut doc = Doc::default();
            let from = doc.add(Kind::Read, pos2(0.0, 0.0));
            let id = doc.add(kind, pos2(400.0, 0.0));
            doc.node_mut(from).unwrap().name = name.into();
            doc.node_mut(id).unwrap().inputs.fill(Some(from));
            // Every slider at an end, as in a drag.
            let ends = |high: bool| {
                let mut doc = doc.clone();
                let n = doc.node_mut(id).unwrap();
                n.mix = if high { 1.0 } else { 0.0 };
                for i in 0..n.params.len() {
                    let ParamKind::Float { min, max, .. } = n.param(i).kind else { continue };
                    // The range itself is no slider, and a count of things adds rows.
                    if !n.is_limit(i) && n.param(i).name != "count" {
                        let [min, max] = n.limits().unwrap_or([min, max]);
                        n.params[i] = Value::Float(if high { max } else { min });
                    }
                }
                doc
            };
            for room in [230.0, 300.0, 540.0] {
                let mut sizes = vec![];
                for (doc, b) in
                    [(&doc, None), (&doc, Some(&dark)), (&ends(false), Some(&dark)), (&ends(true), Some(&bright))]
                {
                    reach(&ctx, room, doc, id, b);
                    sizes.push(reach(&ctx, room, doc, id, b));
                }
                assert!(sizes.iter().all(|s| s.x <= room + 0.5), "{} in {room}: {sizes:?}", kind.name());
                assert!(
                    sizes.iter().all(|s| (s.y - sizes[0].y).abs() < 0.5),
                    "{} in {room} moves: {sizes:?}",
                    kind.name()
                );
            }
        }
    }

    #[test]
    fn a_panel_keeps_its_width_whatever_is_in_it() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut widths = vec![];
        for wide in [100.0, 3000.0, 100.0, 900.0, 100.0] {
            for _ in 0..3 {
                let _ = ctx.run_ui(Default::default(), |ui| {
                    let panel = egui::Panel::right("test").resizable(true).size_range(250.0..=560.0);
                    let r = panel.show(ui, |ui| {
                        theme::fixed(ui, |ui| {
                            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                                ui.allocate_exact_size(vec2(wide, 5.0 * wide), Sense::hover());
                            });
                        });
                    });
                    widths.push(r.response.rect.width());
                });
            }
        }
        assert!(widths.iter().all(|w| (w - widths[0]).abs() < 0.1), "{widths:?}");
    }
}
