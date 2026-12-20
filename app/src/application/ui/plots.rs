//! Controls to grab in the properties: curves over a histogram, color wheels, and frames on a small picture.
//! Like the sliders they return graph commands and change nothing.
use egui::{Align2, Color32, Mesh, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::application::engine::filters::hue_at;
use crate::application::engine::stretch::{Ghs, Mtf, asinh};
use crate::application::engine::{curve_at, slopes};
use crate::application::graph::doc::{Edit, Kind, MAX_POINTS, Node, NodeId, ParamKind};
use crate::application::ui::theme::*;

/// What the node gets as its input.
pub struct Behind {
    /// For each channel, even steps from 0 to 1.
    pub bins: Vec<Vec<u32>>,
    pub picture: egui::TextureHandle,
    /// The whole image, in pixels.
    pub size: [u32; 2],
}

/// Whether a node has a control here that shows its input.
pub fn shows_input(k: Kind) -> bool {
    use Kind::*;
    matches!(k, Curves | Mtf | Ghs | Asinh | Luma | Levels) || framed(k)
}
fn framed(k: Kind) -> bool {
    matches!(k, Kind::Crop | Kind::LinearGradient | Kind::RadialGradient | Kind::Vignette)
}

/// The control above a node's sliders.
pub fn panel(ui: &mut Ui, id: NodeId, n: &Node, behind: Option<&Behind>, edits: &mut Vec<Edit>) {
    let values = match n.kind {
        Kind::Mtf | Kind::Ghs | Kind::Asinh | Kind::Luma | Kind::Levels => tone(ui, n, behind),
        Kind::ColorBalance => wheels(ui, n),
        Kind::Wavelets => layers(ui, n),
        k if framed(k) => frame(ui, n, behind),
        _ => vec![],
    };
    if !values.is_empty() {
        let limit = |(i, v): (usize, f32)| match n.param(i).kind {
            ParamKind::Float { min, max, .. } => (i, v.clamp(min, max)),
            _ => (i, v),
        };
        edits.push(Edit::SetAll { id, values: values.into_iter().map(limit).collect() });
    }
}

/// Room for a plot. Half of a handle at its edge lies outside, and can be grabbed there too.
fn surface(ui: &mut Ui, size: Vec2) -> (Rect, Response) {
    let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
    let resp = ui.interact(r.expand(6.0), resp.id.with("surface"), Sense::click_and_drag());
    (r, resp)
}

/// A plot area: 0 to 1 upwards, and 0 to `wide` across.
struct Area {
    r: Rect,
    resp: Response,
    p: Painter,
    clip: Rect,
    wide: f32,
}

impl Area {
    fn new(ui: &mut Ui, tall: f32, wide: f32) -> Self {
        let w = ui.available_width();
        let (r, resp) = surface(ui, vec2(w, w * tall));
        let clip = ui.clip_rect(); // the panel scrolls
        let p = ui.painter().with_clip_rect(r.intersect(clip));
        p.rect(r, 0.0, BG, Stroke::new(1.0, BORDER), StrokeKind::Inside);
        Self { r, resp, p, clip, wide }
    }
    fn at(&self, [x, y]: [f32; 2]) -> Pos2 {
        pos2(self.r.left() + self.r.width() * x / self.wide, self.r.bottom() - self.r.height() * y)
    }
    fn value(&self, q: Pos2) -> [f32; 2] {
        let x = ((q.x - self.r.left()) / self.r.width()).clamp(0.0, 1.0) * self.wide;
        [x, ((self.r.bottom() - q.y) / self.r.height()).clamp(0.0, 1.0)]
    }
    /// For a handle: at the edge of the plot all of it shows, and past the edge nothing does.
    fn edge(&self, q: Pos2) -> Painter {
        let inside = self.r.expand(0.5).contains(q);
        self.p.with_clip_rect(if inside { self.r.expand(7.0).intersect(self.clip) } else { Rect::NOTHING })
    }
    fn grid(&self) {
        for f in [0.25, 0.5, 0.75] {
            self.p.vline(self.r.left() + self.r.width() * f, self.r.y_range(), Stroke::new(1.0, CHIP));
            self.p.hline(self.r.x_range(), self.r.top() + self.r.height() * f, Stroke::new(1.0, CHIP));
        }
    }
    /// Logarithmic height: linear astro data has nearly every pixel at the dark end.
    fn histogram(&self, bins: &[Vec<u32>]) {
        // One column for each pixel of the screen.
        let px = 1.0 / self.p.pixels_per_point();
        let columns = (self.r.width() / px).round().max(1.0) as usize;
        let log = |v: u32| (v as f32 + 1.0).ln();
        let colors = [hex(0xd06a5e), hex(0x6fae6a), hex(0x6c93d8)];
        for (c, all) in bins.iter().enumerate() {
            let seen = ((all.len() as f32 * self.wide) as usize).clamp(1, all.len());
            let top = log(all[..seen].iter().copied().max().unwrap_or(0)).max(1.0);
            let color = if bins.len() < 3 { BORDER } else { colors[c % 3].gamma_multiply(0.3) };
            for x in 0..columns {
                let [a, b] = [x, x + 1].map(|x| x * seen / columns);
                let v = all[a..b.max(a + 1).min(all.len())].iter().copied().max().unwrap_or(0);
                let left = self.r.left() + x as f32 * px;
                let up = self.r.bottom() - self.r.height() * 0.95 * log(v) / top;
                self.p.rect_filled(Rect::from_min_max(pos2(left, up), pos2(left + px, self.r.bottom())), 0.0, color);
            }
        }
    }
    fn curve(&self, f: &dyn Fn(f32) -> f32) {
        let points = (0..=200).map(|i| i as f32 / 200.0 * self.wide).map(|x| self.at([x, f(x).clamp(-9.0, 9.0)]));
        self.p.line(points.collect(), Stroke::new(1.5, TEXT));
    }
    /// What the curve does to the value below the mouse.
    fn readout(&self, f: &dyn Fn(f32) -> f32) {
        if let Some(q) = self.resp.hover_pos() {
            let x = self.value(q)[0];
            let text = format!("{x:.4} → {:.4}", f(x));
            self.p.text(self.r.left_top() + vec2(6.0, 4.0), Align2::LEFT_TOP, text, regular(13.0), QUIET);
        }
    }
    /// Draws handles with their names. Returns the one being dragged and where it goes.
    fn handles(&self, ui: &Ui, spots: &[([f32; 2], &str)]) -> Option<(usize, [f32; 2])> {
        let at: Vec<Pos2> = spots.iter().map(|s| self.at(s.0)).collect();
        let (held, hot) = grab(ui, &self.resp, &at);
        for (i, q) in at.iter().enumerate() {
            knob(&self.edge(*q), *q, hot == Some(i));
        }
        if let Some(i) = hot {
            // On the side that has room.
            let right = at[i].x < self.r.center().x;
            let side = if right { vec2(9.0, 0.0) } else { vec2(-9.0, 0.0) };
            let align = if right { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER };
            let y = at[i].y.clamp(self.r.top() + 9.0, self.r.bottom() - 9.0);
            self.p.text(pos2(at[i].x, y) + side, align, spots[i].1, regular(13.0), TEXT);
        }
        held.map(|(i, q)| (i, self.value(q)))
    }
}

fn knob(p: &Painter, q: Pos2, hot: bool) {
    let r = Rect::from_center_size(q, Vec2::splat(if hot { 10.0 } else { 8.0 }));
    p.rect(r, 0.0, TEXT, Stroke::new(1.0, BG), StrokeKind::Outside);
}

/// How close to a handle the mouse must be, in points.
const REACH: f32 = 14.0;

/// The spot being dragged with the new place, and the spot that is dragged or below the mouse.
fn grab(ui: &Ui, resp: &Response, spots: &[Pos2]) -> (Option<(usize, Pos2)>, Option<usize>) {
    let near = |q: Pos2| {
        let d = |i: &usize| spots[*i].distance(q);
        (0..spots.len()).min_by(|a, b| d(a).total_cmp(&d(b))).filter(|i| d(i) < REACH)
    };
    let key = resp.id.with("held");
    if resp.drag_started_by(egui::PointerButton::Primary) {
        let from = ui.input(|i| i.pointer.press_origin());
        ui.data_mut(|d| d.insert_temp(key, from.and_then(near)));
    }
    let held = if resp.dragged_by(egui::PointerButton::Primary) {
        ui.data(|d| d.get_temp::<Option<usize>>(key)).flatten().filter(|i| *i < spots.len())
    } else {
        None
    };
    let hot = held.or_else(|| resp.hover_pos().and_then(near));
    if hot.is_some() {
        ui.set_cursor_icon(if held.is_some() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
    }
    (held.zip(resp.interact_pointer_pos()), hot)
}

/// Buttons that spread out the dark end. Returns how much of 0 to 1 is in sight.
fn zoom(ui: &mut Ui) -> f32 {
    let key = ui.scope_id().with("plot zoom");
    let mut z = ui.data(|d| d.get_temp::<u32>(key)).unwrap_or(1);
    ui.horizontal(|ui| {
        ui.label(quiet("DARK END")).on_hover_text("Spreads out the dark end of the plot, where linear data is.");
        for step in [1, 4, 16, 64] {
            if toggle(ui, z == step, &format!("{step}×")).clicked() {
                z = step;
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(key, z));
    1.0 / z as f32
}

/// The curve of a stretch, Levels or Lum Range node, with handles for what its sliders do.
fn tone(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let wide = zoom(ui);
    let a = Area::new(ui, 0.6, wide);
    if let Some(b) = behind {
        a.histogram(&b.bins);
    }
    a.grid();
    let p = |i: usize| n.float(i);
    const GAP: f32 = 0.0005;
    match n.kind {
        Kind::Mtf => {
            let t = Mtf { shadows: p(0) as f64, midtones: p(1) as f64, highlights: p(2) as f64 };
            let f = |x: f32| t.at(x as f64) as f32;
            a.curve(&f);
            a.readout(&f);
            let mid = p(0) + p(1) * (p(2) - p(0));
            let spots = [([mid, 0.5], "midtones"), ([p(0), 0.0], "shadows"), ([p(2), 1.0], "highlights")];
            match a.handles(ui, &spots) {
                Some((0, [x, _])) => vec![(1, (x - p(0)) / (p(2) - p(0)).max(GAP))],
                // The middle of the curve stays at its brightness while an end moves.
                Some((1, [x, _])) => vec![(0, x.min(p(2) - GAP))],
                Some((_, [x, _])) => vec![(2, x.max(p(0) + GAP))],
                None => vec![],
            }
        }
        Kind::Levels => {
            let (black, gamma, white, low, high) = (p(0), p(1), p(2), p(3), p(4));
            let f = move |x: f32| {
                let x = (x - black) / (white - black).max(1e-6);
                x.signum() * x.abs().powf(1.0 / gamma) * (high - low) + low
            };
            a.curve(&f);
            a.readout(&f);
            let mid = black + 0.5f32.powf(gamma) * (white - black);
            let spots = [([mid, (low + high) / 2.0], "gamma"), ([black, low], "black"), ([white, high], "white")];
            match a.handles(ui, &spots) {
                Some((0, [x, _])) => {
                    let x = ((x - black) / (white - black).max(1e-6)).clamp(1e-4, 0.9999);
                    vec![(1, x.ln() / 0.5f32.ln())]
                }
                Some((1, [x, y])) => vec![(0, x.min(white - GAP)), (3, snap(y))],
                Some((_, [x, y])) => vec![(2, x.max(black + GAP)), (4, snap(y))],
                None => vec![],
            }
        }
        Kind::Ghs => {
            let g = Ghs::new(p(0) as f64, p(1) as f64, p(2) as f64, p(3) as f64, p(4) as f64);
            let f = |x: f32| g.at(x as f64) as f32;
            a.curve(&f);
            a.readout(&f);
            // The limits sit in the corners that the curve leaves free.
            let (sp, lp, hp) = (p(2), p(3), p(4));
            for x in [lp, hp] {
                a.p.vline(a.at([x, 0.0]).x, a.r.y_range(), Stroke::new(1.0, BORDER_STRONG));
            }
            let spots = [([sp, f(sp)], "symmetry"), ([lp, 1.0], "shadows"), ([hp, 0.0], "highlights")];
            match a.handles(ui, &spots) {
                Some((0, [x, _])) => vec![(2, x)],
                Some((1, [x, _])) => vec![(3, x.min(sp))],
                Some((_, [x, _])) => vec![(4, x.max(sp))],
                None => vec![],
            }
        }
        Kind::Asinh => {
            let (stretch, black) = (p(0), p(1));
            let of = |stretch: f32, x: f32| asinh(stretch as f64, ((x - black) / (1.0 - black)) as f64) as f32;
            let f = |x: f32| of(stretch, x);
            a.curve(&f);
            a.readout(&f);
            // One place on the curve to pull up and down, always in sight.
            let grip = black + (1.0 - black) * 0.2 * wide;
            match a.handles(ui, &[([grip, f(grip)], "stretch"), ([black, 0.0], "black")]) {
                Some((0, [_, y])) => {
                    let (mut lo, mut hi) = (0.0f32, 10.0f32);
                    for _ in 0..24 {
                        let mid = (lo + hi) / 2.0;
                        if of(mid, grip) < y { lo = mid } else { hi = mid }
                    }
                    vec![(0, lo)]
                }
                Some((_, [x, _])) => vec![(1, x)],
                None => vec![],
            }
        }
        _ => {
            let (low, high, soft, invert) = (p(0), p(1), p(2), n.choice(3) == 1);
            let step = |e: f32, x: f32| {
                let t = ((x - e) / (2.0 * soft.max(1e-6)) + 0.5).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            };
            let f = |x: f32| {
                let m = if low > 0.0 { step(low, x) } else { 1.0 } * if high < 1.0 { 1.0 - step(high, x) } else { 1.0 };
                if invert { 1.0 - m } else { m }
            };
            a.curve(&f);
            a.readout(&f);
            // The softness is pulled on the side that has room for it.
            let (edge, side) = if high < 1.0 - low { (high, 1.0) } else { (low, -1.0) };
            let end = if invert { 1.0 } else { 0.0 };
            let spots = [([low, 0.5], "low"), ([high, 0.5], "high"), ([edge + side * soft, end], "softness")];
            match a.handles(ui, &spots) {
                Some((0, [x, _])) => vec![(0, x.min(high))],
                Some((1, [x, _])) => vec![(1, x.max(low))],
                Some((_, [x, _])) => vec![(2, (x - edge) * side)],
                None => vec![],
            }
        }
    }
}

/// The very ends are hard to hit with the mouse.
fn snap(v: f32) -> f32 {
    if v < 0.02 {
        0.0
    } else if v > 0.98 {
        1.0
    } else {
        v
    }
}

/// Curve editor. Click or drag to add and move points; right-click removes one.
pub fn curve(ui: &mut Ui, points: &[[f32; 2]], behind: Option<&Behind>) -> Option<Vec<[f32; 2]>> {
    let wide = zoom(ui);
    let a = Area::new(ui, 0.8, wide);
    if let Some(b) = behind {
        a.histogram(&b.bins);
    }
    a.grid();
    let m = slopes(points);
    let f = |x: f32| curve_at(points, &m, x);
    a.p.line(vec![a.at([0.0, 0.0]), a.at([1.0, 1.0])], Stroke::new(1.0, BORDER));
    a.curve(&f);
    a.readout(&f);
    edit_points(ui, &a, points, false, &[[0.0, 0.0], [1.0, 1.0]])
}

/// Curve over the hue circle. The middle changes nothing.
pub fn hue_curve(ui: &mut Ui, points: &[[f32; 2]]) -> Option<Vec<[f32; 2]>> {
    let a = Area::new(ui, 0.4, 1.0);
    a.grid();
    let mut strip = Mesh::default();
    for i in 0..=36 {
        let x = i as f32 / 36.0;
        let color = hue_color(x);
        let left = a.at([x, 0.0]);
        strip.colored_vertex(left - vec2(0.0, 8.0), color);
        strip.colored_vertex(left, color);
        if i > 0 {
            let k = i * 2;
            strip.add_triangle(k - 2, k - 1, k);
            strip.add_triangle(k - 1, k, k + 1);
        }
    }
    a.p.add(strip);
    a.p.hline(a.r.x_range(), a.r.center().y, Stroke::new(1.0, BORDER_STRONG));
    a.curve(&|x| hue_at(points, x));
    edit_points(ui, &a, points, true, &[[0.0, 0.5], [1.0, 0.5]])
}

fn hue_color(h: f32) -> Color32 {
    egui::ecolor::Hsva::new(h.fract(), 0.75, 0.8, 1.0).into()
}

const MIN_GAP: f32 = 0.005;

/// The points of a curve. On a circle the first and the last one are the same place, so they move together.
fn edit_points(ui: &mut Ui, a: &Area, points: &[[f32; 2]], circle: bool, reset: &[[f32; 2]]) -> Option<Vec<[f32; 2]>> {
    let spots: Vec<Pos2> = points.iter().map(|q| a.at(*q)).collect();
    let resp = &a.resp;
    let near = |q: Pos2| {
        let d = |i: &usize| spots[*i].distance(q);
        (0..spots.len()).min_by(|a, b| d(a).total_cmp(&d(b))).filter(|i| d(i) < REACH)
    };
    let hot = resp.hover_pos().and_then(near);
    for (i, q) in spots.iter().enumerate() {
        knob(&a.edge(*q), *q, hot == Some(i));
    }
    let mut new = points.to_vec();
    let changed = points != reset;
    if ui.add_enabled(changed, egui::Button::new("RESET CURVE")).clicked() {
        return Some(reset.to_vec());
    }
    let end = |i: usize| circle && (i == 0 || i + 1 == points.len());
    let pointer = resp.interact_pointer_pos();
    if resp.secondary_clicked() {
        new.remove(pointer.and_then(near).filter(|i| points.len() > 2 && !end(*i))?);
        return Some(new);
    }
    let held = resp.id.with("point");
    let started = resp.drag_started_by(egui::PointerButton::Primary);
    if started || resp.clicked() {
        let q = if started { ui.input(|i| i.pointer.press_origin())? } else { pointer? };
        let i = near(q).or_else(|| {
            let v = a.value(q);
            let i = new.partition_point(|p| p[0] < v[0]);
            let room = |p: Option<&[f32; 2]>| p.is_none_or(|p| (p[0] - v[0]).abs() > MIN_GAP);
            let free = new.len() < MAX_POINTS && room(new.get(i)) && room(i.checked_sub(1).and_then(|j| new.get(j)));
            free.then(|| new.insert(i, v)).map(|_| i)
        });
        ui.data_mut(|d| d.insert_temp(held, i));
    }
    if resp.dragged_by(egui::PointerButton::Primary)
        && let Some(i) = ui.data(|d| d.get_temp::<Option<usize>>(held)).flatten().filter(|i| *i < new.len())
    {
        let [x, y] = a.value(pointer?);
        let last = new.len() - 1;
        if circle && (i == 0 || i == last) {
            (new[0][1], new[last][1]) = (y, y);
        } else {
            let lo = if i > 0 { new[i - 1][0] + MIN_GAP } else { 0.0 };
            let hi = new.get(i + 1).map_or(1.0, |n| n[0] - MIN_GAP);
            new[i] = [x.clamp(lo.min(hi), hi), y];
        }
    }
    (new != points).then_some(new)
}

/// Gain of each wavelet layer as bars.
fn layers(ui: &mut Ui, n: &Node) -> Vec<(usize, f32)> {
    let a = Area::new(ui, 0.4, 1.0);
    a.grid();
    let up = |v: f32| (v + 1.0) / 6.0;
    let spots: Vec<_> = (0..5).map(|i| ([(i as f32 + 0.5) / 5.0, up(n.float(i))], n.param(i).name)).collect();
    for ([x, y], _) in &spots {
        let bar = Rect::from_two_pos(a.at([x - 0.07, up(0.0)]), a.at([x + 0.07, *y]));
        a.p.rect_filled(bar, 0.0, BORDER_STRONG);
    }
    a.p.hline(a.r.x_range(), a.at([0.0, up(0.0)]).y, Stroke::new(1.0, QUIET));
    a.handles(ui, &spots).map_or(vec![], |(i, [_, y])| {
        let v = y * 6.0 - 1.0;
        vec![(i, if v.abs() < 0.08 { 0.0 } else { v })]
    })
}

/// What a wheel does to its three numbers: an amount for all of them, and a push towards a color.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wheel {
    all: f32,
    push: Vec2,
}

/// Red points to the right, then counterclockwise over green to blue.
fn axis(c: usize) -> Vec2 {
    Vec2::angled(-(c as f32) * std::f32::consts::TAU / 3.0)
}

impl Wheel {
    fn from(v: [f32; 3]) -> Self {
        let all = v.iter().sum::<f32>() / 3.0;
        let push = (0..3).map(|c| axis(c) * (v[c] - all)).fold(Vec2::ZERO, |a, b| a + b) * (2.0 / 3.0);
        Self { all, push }
    }
    fn values(self) -> [f32; 3] {
        [0, 1, 2].map(|c| self.all + self.push.dot(axis(c)))
    }
}

/// Lift, gamma and gain. Drag a dot to add color, double-click to take it off.
fn wheels(ui: &mut Ui, n: &Node) -> Vec<(usize, f32)> {
    let mut out = vec![];
    let width = (ui.available_width() - 16.0) / 3.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (k, name) in ["SHADOWS", "MIDTONES", "HIGHLIGHTS"].into_iter().enumerate() {
            // Gamma and gain count in stops.
            let stops = k > 0;
            let v = [0, 1, 2].map(|c| n.float(k * 3 + c)).map(|v| if stops { v.max(1e-3).log2() } else { v });
            let before = Wheel::from(v);
            let mut now = before;
            let reach = if stops { 1.0 } else { 0.25 };
            ui.allocate_ui(vec2(width, width + 50.0), |ui| {
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(quiet(name));
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(width), Sense::click_and_drag());
                    let (mid, radius) = (r.center(), width / 2.0 - 4.0);
                    disk(ui.painter(), mid, radius);
                    let dot = mid + now.push / reach * radius;
                    if resp.double_clicked() {
                        now.push = Vec2::ZERO;
                    } else if resp.dragged_by(egui::PointerButton::Primary)
                        && let Some(q) = resp.interact_pointer_pos()
                    {
                        let d = (q - mid) / radius;
                        let d = if d.length() > 1.0 { d.normalized() } else { d };
                        now.push = if d.length() < 0.03 { Vec2::ZERO } else { d * reach };
                    }
                    ui.painter().line_segment([mid, dot], Stroke::new(1.0, TEXT));
                    ui.painter().circle(dot, 5.0, TEXT, Stroke::new(1.0, BG));
                    resp.on_hover_text("Drag to add a color. Double-click to take it off.");
                    let number = egui::DragValue::new(&mut now.all).speed(reach * 0.004).range(-reach..=reach);
                    let tip = if stops { "For all three channels, in stops" } else { "For all three channels" };
                    ui.add_sized(vec2(width, 20.0), number.fixed_decimals(3)).on_hover_text(tip);
                });
            });
            if now != before {
                let v = now.values().map(|v| if stops { v.exp2() } else { v });
                out.extend((0..3).map(|c| (k * 3 + c, v[c])));
            }
        }
    });
    out
}

/// A color disk: full colors at the rim, grey in the middle.
fn disk(p: &Painter, mid: Pos2, radius: f32) {
    const STEPS: u32 = 48;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(mid, CHIP);
    for i in 0..STEPS {
        let h = i as f32 / STEPS as f32;
        mesh.colored_vertex(mid + Vec2::angled(-h * std::f32::consts::TAU) * radius, hue_color(h).gamma_multiply(0.7));
        mesh.add_triangle(0, i + 1, (i + 1) % STEPS + 1);
    }
    p.add(mesh);
    p.circle_stroke(mid, radius, Stroke::new(1.0, BORDER_STRONG));
}

/// The frame of a crop, a gradient or a vignette on a small picture of the input.
fn frame(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let aspect = behind.map_or(1.5, |b| b.size[0] as f32 / b.size[1] as f32);
    let w = ui.available_width();
    let (outer, resp) = surface(ui, vec2(w, (w / aspect).clamp(40.0, 260.0)));
    let size = vec2(outer.width().min(outer.height() * aspect), outer.height().min(outer.width() / aspect));
    let r = Rect::from_center_size(outer.center(), size);
    let p = ui.painter().with_clip_rect(outer.expand(7.0).intersect(ui.clip_rect()));
    p.rect_filled(outer, 0.0, SURROUND);
    if let Some(b) = behind {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        p.image(b.picture.id(), r, uv, Color32::WHITE);
    }
    p.rect_stroke(r, 0.0, Stroke::new(1.0, BORDER), StrokeKind::Outside);
    let at = |x: f32, y: f32| r.min + vec2(x, y) * r.size();
    let line = Stroke::new(1.5, TEXT);
    let dark = Stroke::new(3.5, BG.gamma_multiply(0.6)); // below the line, so that it shows on a bright image
    let v = |i: usize| n.float(i);
    let oval = |c: [f32; 2], half: [f32; 2]| {
        let on = |i: i32| Vec2::angled(i as f32 / 64.0 * std::f32::consts::TAU);
        let points: Vec<Pos2> = (0..=64).map(|i| at(c[0] + on(i).x * half[0], c[1] + on(i).y * half[1])).collect();
        p.line(points.clone(), dark);
        p.line(points, line);
    };
    let spots: Vec<Pos2> = match n.kind {
        Kind::Crop => {
            let (x0, y0, x1, y1) = (v(0), v(1), v(2).max(v(0)), v(3).max(v(1)));
            let cut = Rect::from_min_max(at(x0, y0), at(x1, y1));
            let shade = BG.gamma_multiply(0.7);
            for side in [
                Rect::from_min_max(r.min, pos2(r.right(), cut.top())),
                Rect::from_min_max(pos2(r.left(), cut.bottom()), r.max),
                Rect::from_min_max(pos2(r.left(), cut.top()), cut.left_bottom()),
                Rect::from_min_max(cut.right_top(), pos2(r.right(), cut.bottom())),
            ] {
                p.rect_filled(side, 0.0, shade);
            }
            p.rect_stroke(cut, 0.0, line, StrokeKind::Middle);
            for f in [1.0 / 3.0, 2.0 / 3.0] {
                let thin = Stroke::new(1.0, TEXT.gamma_multiply(0.35));
                p.vline(cut.left() + cut.width() * f, cut.y_range(), thin);
                p.hline(cut.x_range(), cut.top() + cut.height() * f, thin);
            }
            let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            [(x0, y0), (x1, y0), (x0, y1), (x1, y1), (x0, cy), (x1, cy), (cx, y0), (cx, y1), (cx, cy)]
                .map(|(x, y)| at(x, y))
                .into()
        }
        Kind::LinearGradient => {
            let (a, b) = (at(v(0), v(1)), at(v(2), v(3)));
            let across = (b - a).normalized().rot90() * r.size().length();
            for q in [a, b] {
                p.line_segment([q - across, q + across], Stroke::new(1.0, TEXT.gamma_multiply(0.6)));
            }
            p.arrow(a, b - a, line);
            vec![a, b]
        }
        Kind::RadialGradient => {
            let half = [v(2) / 2.0 / aspect, v(3) / 2.0];
            oval([v(0), v(1)], half);
            vec![at(v(0), v(1)), at(v(0) + half[0], v(1)), at(v(0), v(1) + half[1])]
        }
        _ => {
            let half = v(1) * aspect.hypot(1.0) / 2.0;
            oval([v(3), v(4)], [half / aspect, half]);
            vec![at(v(3), v(4)), at(v(3), v(4) + half)]
        }
    };
    // A handle that is outside the picture, such as the size of a large vignette, waits at its edge.
    let spots: Vec<Pos2> = spots.into_iter().map(|q| outer.clamp(q)).collect();
    let (held, hot) = grab(ui, &resp, &spots);
    spots.iter().enumerate().for_each(|(i, q)| knob(&p, *q, hot == Some(i)));
    let Some((i, q)) = held else { return vec![] };
    let [x, y] = [(q.x - r.left()) / r.width(), (q.y - r.top()) / r.height()];
    move_frame(n, i, [x, y], aspect)
}

/// The numbers of a frame after handle `i` went to a place. 0 to 1 is the whole image.
fn move_frame(n: &Node, i: usize, [x, y]: [f32; 2], aspect: f32) -> Vec<(usize, f32)> {
    let v = |i: usize| n.float(i);
    let (cx, cy) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
    match (n.kind, i) {
        (Kind::Crop, 8) => {
            let (w, h) = (v(2) - v(0), v(3) - v(1));
            let (x, y) = ((x - w / 2.0).clamp(0.0, 1.0 - w), (y - h / 2.0).clamp(0.0, 1.0 - h));
            vec![(0, x), (1, y), (2, x + w), (3, y + h)]
        }
        (Kind::Crop, _) => {
            const LEAST: f32 = 0.01;
            let mut out = vec![];
            if [0, 2, 4].contains(&i) {
                out.push((0, cx.min(v(2) - LEAST)));
            }
            if [1, 3, 5].contains(&i) {
                out.push((2, cx.max(v(0) + LEAST)));
            }
            if [0, 1, 6].contains(&i) {
                out.push((1, cy.min(v(3) - LEAST)));
            }
            if [2, 3, 7].contains(&i) {
                out.push((3, cy.max(v(1) + LEAST)));
            }
            out
        }
        (Kind::LinearGradient, _) => vec![(i * 2, cx), (i * 2 + 1, cy)],
        (Kind::RadialGradient, 0) => vec![(0, cx), (1, cy)],
        (Kind::RadialGradient, 1) => vec![(2, (x - v(0)).abs() * 2.0 * aspect)],
        (Kind::RadialGradient, _) => vec![(3, (y - v(1)).abs() * 2.0)],
        (_, 0) => vec![(3, cx), (4, cy)],
        _ => vec![(1, (y - v(4)).abs() * 2.0 / aspect.hypot(1.0))],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::graph::doc::Value;

    #[test]
    fn wheels_keep_all_three_numbers() {
        for v in [[0.0, 0.0, 0.0], [0.3, -0.1, 0.2], [-0.5, 0.4, 0.4]] {
            let back = Wheel::from(v).values();
            assert!(v.iter().zip(back).all(|(a, b)| (a - b).abs() < 1e-6), "{v:?} became {back:?}");
        }
        // Towards red: more red, less of the others.
        let [r, g, b] = Wheel { all: 0.0, push: vec2(0.2, 0.0) }.values();
        assert!(r > 0.19 && g < 0.0 && (g - b).abs() < 1e-6);
    }

    #[test]
    fn frames_stay_in_the_image() {
        let mut n = Node::new(Kind::Crop, "C".into(), Default::default());
        for (i, v) in [0.2, 0.3, 0.6, 0.9].into_iter().enumerate() {
            n.params[i] = Value::Float(v);
        }
        let near = |a: Vec<(usize, f32)>, b: &[(usize, f32)]| {
            assert!(
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() < 1e-5),
                "{a:?}"
            );
        };
        near(move_frame(&n, 0, [0.1, 0.1], 1.0), &[(0, 0.1), (1, 0.1)]);
        near(move_frame(&n, 0, [0.8, -0.5], 1.0), &[(0, 0.59), (1, 0.0)]);
        near(move_frame(&n, 5, [3.0, 0.5], 1.0), &[(2, 1.0)]);
        near(move_frame(&n, 8, [1.0, 1.0], 1.0), &[(0, 0.6), (1, 0.4), (2, 1.0), (3, 1.0)]);
    }
}
