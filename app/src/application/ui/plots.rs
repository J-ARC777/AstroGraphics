//! Controls to grab in the properties: curves over a histogram, color wheels, and frames on a small picture.
//! The panels of nodes are made of these. Like sliders they return new values and change nothing.
use egui::{Align2, Color32, Mesh, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::application::graph::doc::Node;
use crate::application::math::{curve_at, hue_at, slopes};
use crate::application::params::MAX_POINTS;
use crate::application::spec::Behind;
use crate::application::ui::theme::*;

/// Room for a plot. Half of a handle at its edge lies outside, and can be grabbed there too.
fn surface(ui: &mut Ui, size: Vec2) -> (Rect, Response) {
    let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
    let resp = ui.interact(r.expand(6.0), resp.id.with("surface"), Sense::click_and_drag());
    (r, resp)
}

/// A plot area: 0 to 1 upwards, and 0 to `wide` across.
pub struct Area {
    r: Rect,
    resp: Response,
    p: Painter,
    clip: Rect,
    /// How much of 0 to 1 is in sight.
    pub wide: f32,
    color: Color32,
}

impl Area {
    pub fn new(ui: &mut Ui, tall: f32, wide: f32) -> Self {
        let w = ui.available_width();
        let (r, resp) = surface(ui, vec2(w, w * tall));
        let clip = ui.clip_rect(); // the panel scrolls
        let p = ui.painter().with_clip_rect(r.intersect(clip));
        p.rect(r, 0.0, BG, Stroke::new(1.0, BORDER), StrokeKind::Inside);
        Self { r, resp, p, clip, wide, color: TEXT }
    }
    /// For a curve over brightness: with the histogram of the input, and buttons that spread out the dark end.
    /// `channel` is 0 for all of them, or 1 to 3.
    pub fn tone(ui: &mut Ui, behind: Option<&Behind>, channel: usize) -> Self {
        Self::tone_of(ui, behind, channel, 0.6)
    }
    fn tone_of(ui: &mut Ui, behind: Option<&Behind>, channel: usize, tall: f32) -> Self {
        let wide = zoom(ui);
        let a = Self { color: color_of(channel), ..Self::new(ui, tall, wide) };
        if let Some(b) = behind {
            a.histogram(&b.bins, channel);
        }
        a.grid();
        a
    }
    /// An upright line.
    pub fn line(&self, x: f32) {
        self.p.vline(self.at([x, 0.0]).x, self.r.y_range(), Stroke::new(1.0, BORDER_STRONG));
    }
    /// A level line.
    pub fn level(&self, y: f32) {
        self.p.hline(self.r.x_range(), self.at([0.0, y]).y, Stroke::new(1.0, QUIET));
    }
    /// A bar around `x`, from one height to another.
    pub fn bar(&self, x: f32, half: f32, from: f32, to: f32) {
        let bar = Rect::from_two_pos(self.at([x - half, from]), self.at([x + half, to]));
        self.p.rect_filled(bar, 0.0, BORDER_STRONG);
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
    /// A bar of the hue circle between two heights. `f` gives hue, saturation and brightness, 1 being as usual.
    pub fn hues(&self, low: f32, high: f32, f: &dyn Fn(f32) -> [f32; 3]) {
        const STEPS: u32 = 120;
        let mut strip = Mesh::default();
        for i in 0..=STEPS {
            let x = i as f32 / STEPS as f32;
            let [h, s, v] = f(x);
            let (s, v) = ((0.75 * s).clamp(0.0, 1.0), (0.8 * v).clamp(0.0, 1.0));
            let color = egui::ecolor::Hsva::new(h.rem_euclid(1.0), s, v, 1.0).into();
            strip.colored_vertex(self.at([x, high]), color);
            strip.colored_vertex(self.at([x, low]), color);
            if i > 0 {
                let k = i * 2;
                strip.add_triangle(k - 2, k - 1, k);
                strip.add_triangle(k - 1, k, k + 1);
            }
        }
        self.p.add(strip);
    }
    pub fn grid(&self) {
        for f in [0.25, 0.5, 0.75] {
            self.p.vline(self.r.left() + self.r.width() * f, self.r.y_range(), Stroke::new(1.0, CHIP));
            self.p.hline(self.r.x_range(), self.r.top() + self.r.height() * f, Stroke::new(1.0, CHIP));
        }
    }
    /// Logarithmic height: linear astro data has nearly every pixel at the dark end.
    fn histogram(&self, bins: &[Vec<u32>], channel: usize) {
        // One column for each pixel of the screen.
        let px = 1.0 / self.p.pixels_per_point();
        let columns = (self.r.width() / px).round().max(1.0) as usize;
        let log = |v: u32| (v as f32 + 1.0).ln();
        // The channel being edited comes last, over the others.
        let mut order: Vec<usize> = (0..bins.len()).collect();
        order.sort_by_key(|c| c + 1 == channel);
        for c in order {
            let all = &bins[c];
            let seen = ((all.len() as f32 * self.wide) as usize).clamp(1, all.len());
            let top = log(all[..seen].iter().copied().max().unwrap_or(0)).max(1.0);
            let color = if bins.len() < 3 {
                BORDER
            } else {
                CHANNELS[c % 3].gamma_multiply(if channel == 0 {
                    0.3
                } else if c + 1 == channel {
                    0.55
                } else {
                    0.12
                })
            };
            for x in 0..columns {
                let [a, b] = [x, x + 1].map(|x| x * seen / columns);
                let v = all[a..b.max(a + 1).min(all.len())].iter().copied().max().unwrap_or(0);
                let left = self.r.left() + x as f32 * px;
                let up = self.r.bottom() - self.r.height() * 0.95 * log(v) / top;
                self.p.rect_filled(Rect::from_min_max(pos2(left, up), pos2(left + px, self.r.bottom())), 0.0, color);
            }
        }
    }
    pub fn curve(&self, f: &dyn Fn(f32) -> f32) {
        self.draw(f, Stroke::new(1.5, self.color));
    }
    /// A curve of another channel, behind the one being edited.
    pub fn faint(&self, f: &dyn Fn(f32) -> f32, channel: usize) {
        self.draw(f, Stroke::new(1.0, color_of(channel).gamma_multiply(0.45)));
    }
    fn draw(&self, f: &dyn Fn(f32) -> f32, line: Stroke) {
        let points = (0..=200).map(|i| i as f32 / 200.0 * self.wide).map(|x| self.at([x, f(x).clamp(-9.0, 9.0)]));
        self.p.line(points.collect(), line);
    }
    /// What the curve does to the value below the mouse.
    pub fn readout(&self, f: &dyn Fn(f32) -> f32) {
        if let Some(q) = self.resp.hover_pos() {
            let x = self.value(q)[0];
            let text = format!("{x:.4} → {:.4}", f(x));
            self.p.text(self.r.left_top() + vec2(6.0, 4.0), Align2::LEFT_TOP, text, regular(13.0), QUIET);
        }
    }
    /// Draws handles with their names. Returns the one being dragged and where it goes.
    pub fn handles(&self, ui: &Ui, spots: &[([f32; 2], &str)]) -> Option<(usize, [f32; 2])> {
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

/// Whether the last handle was double-clicked, which brings back its defaults. Forgets it.
pub fn was_reset(ui: &Ui) -> bool {
    ui.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("handle reset"))).is_some()
}

/// Gives parameters their defaults. The panel returns what this does.
pub fn reset(ui: &Ui, params: std::ops::Range<usize>) -> Vec<(usize, f32)> {
    ui.data_mut(|d| d.insert_temp(egui::Id::unique("handle reset"), true));
    params.map(|i| (i, 0.0)).collect()
}

/// The color of all channels (0), or of one (1 to 3).
pub fn color_of(channel: usize) -> Color32 {
    channel.checked_sub(1).map_or(TEXT, |c| CHANNELS[c])
}

/// The channel that the properties edit: 0 for all, or 1 to 3. All nodes with such a choice share it. It
/// belongs to the window and changes no image.
pub fn channel(ui: &Ui) -> usize {
    ui.data(|d| d.get_temp(egui::Id::unique("channel in use"))).unwrap_or(0)
}

/// Buttons that choose the channel to edit. `changed` ones get a mark. A mono image has no channels.
pub fn channels(ui: &mut Ui, changed: [bool; 4], behind: Option<&Behind>) -> usize {
    let [picked, used] = ["channel picked", "channel in use"].map(egui::Id::unique);
    let mut now = ui.data(|d| d.get_temp::<usize>(picked)).unwrap_or(0);
    if behind.is_some_and(|b| b.bins.len() < 3) {
        now = 0;
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding.x = 8.0;
            for (c, name) in ["RGB", "RED", "GREEN", "BLUE"].into_iter().enumerate() {
                let mark = if changed[c] { "*" } else { "" };
                if toggle(ui, now == c, &format!("{name}{mark}")).clicked() {
                    now = c;
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(picked, now));
    }
    ui.data_mut(|d| d.insert_temp(used, now));
    now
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
    if let Some(i) = hot.filter(|_| resp.double_clicked()) {
        ui.data_mut(|d| d.insert_temp(egui::Id::unique("handle reset"), true));
        return (Some((i, spots[i])), hot);
    }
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

/// The histogram of what a node makes of its input, for nodes that treat each channel by itself. It comes from
/// that of the input, so it follows a drag at once. `f` is the node's work on channel 1 to 3, or 0 of a mono image.
/// Goes below the plot of the node, and spreads out the dark end like it.
pub fn result(ui: &mut Ui, n: &Node, behind: Option<&Behind>, f: &dyn Fn(usize, f32) -> f32) {
    let Some(b) = behind.filter(|b| !b.tones.is_empty()) else { return };
    let wide = 1.0 / ui.data(|d| d.get_temp::<u32>(ui.scope_id().with("plot zoom"))).unwrap_or(1) as f32;
    let color = b.tones.len() >= 3;
    let mixed = |c: usize, v: f32| v + (f(if color { c + 1 } else { 0 }, v) - v) * n.mix;
    let masked = n.inputs.get(1).is_some_and(|i| i.is_some());
    let w = ui.available_width();
    ui.label(small(if masked { "RESULT, WITHOUT THE MASK" } else { "RESULT" })).on_hover_text(
        "The histogram of what this node puts out. Where red, green and blue lie on each other, the image is neutral.",
    );
    let (r, _) = ui.allocate_exact_size(vec2(w, w * 0.3), Sense::hover());
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    p.rect(r, 0.0, BG, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    for x in [0.25, 0.5, 0.75] {
        p.vline(r.left() + r.width() * x, r.y_range(), Stroke::new(1.0, CHIP));
    }
    // Two points wide: steps in the data would show as gaps in narrower ones.
    let count = (r.width() / 2.0).round().max(1.0) as usize;
    let all: Vec<Vec<f32>> =
        b.tones.iter().take(3).enumerate().map(|(c, t)| t.columns(&|v| mixed(c, v), wide, count)).collect();
    // One height for all channels, so that they compare.
    let log = |v: f32| (v + 1.0).ln();
    let top = log(all.iter().flatten().copied().fold(0.0, f32::max)).max(1.0);
    for (c, columns) in all.iter().enumerate() {
        let ink = if color { CHANNELS[c] } else { QUIET };
        // The colors add up like light, to grey where all three are.
        let [red, green, blue, _] = ink.gamma_multiply(0.36).to_array();
        let fill = Color32::from_rgb_additive(red, green, blue);
        let mut mesh = Mesh::default();
        for (i, v) in columns.iter().enumerate() {
            let [left, right] = [i, i + 1].map(|i| r.left() + r.width() * i as f32 / count as f32);
            let up = r.bottom() - r.height() * 0.95 * log(*v) / top;
            mesh.add_colored_rect(Rect::from_min_max(pos2(left, up), pos2(right, r.bottom())), fill);
        }
        p.add(mesh);
    }
    let middles: Vec<_> = b.tones.iter().take(3).enumerate().map(|(c, t)| t.middle(&|v| mixed(c, v))).collect();
    ui.horizontal_wrapped(|ui| {
        ui.label(small("MEDIAN"))
            .on_hover_text("The middle value of each channel. The same numbers mean no color cast.");
        for (c, m) in middles.iter().enumerate() {
            let Some(m) = m else { continue };
            let ink = if color { CHANNELS[c] } else { TEXT };
            p.vline(r.left() + r.width() * m / wide, r.y_range(), Stroke::new(1.0, ink));
            ui.label(small(format!("{m:.4}")).color(ink));
        }
    });
}

/// The least distance of two handles that must not pass each other.
pub const GAP: f32 = 0.0005;

/// The very ends are hard to hit with the mouse.
pub fn snap(v: f32) -> f32 {
    if v < 0.02 {
        0.0
    } else if v > 0.98 {
        1.0
    } else {
        v
    }
}

/// Curve editor. Click or drag to add and move points; right-click removes one.
/// The other curves of the node lie behind it, faint.
pub fn curve(
    ui: &mut Ui,
    points: &[[f32; 2]],
    channel: usize,
    others: &[(&[[f32; 2]], usize)],
    behind: Option<&Behind>,
) -> Option<Vec<[f32; 2]>> {
    let a = Area::tone_of(ui, behind, channel, 0.8);
    let m = slopes(points);
    let f = |x: f32| curve_at(points, &m, x);
    a.p.line(vec![a.at([0.0, 0.0]), a.at([1.0, 1.0])], Stroke::new(1.0, BORDER));
    for (points, channel) in others {
        let m = slopes(points);
        a.faint(&|x| curve_at(points, &m, x), *channel);
    }
    a.curve(&f);
    a.readout(&f);
    edit_points(ui, &a, points, false, &[[0.0, 0.0], [1.0, 1.0]])
}

/// Curve over the hue circle. The middle changes nothing.
pub fn hue_curve(ui: &mut Ui, points: &[[f32; 2]]) -> Option<Vec<[f32; 2]>> {
    let a = Area::new(ui, 0.4, 1.0);
    a.grid();
    a.hues(0.0, 8.0 / a.r.height(), &|h| [h, 1.0, 1.0]);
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

/// A color disk: full colors at the rim, grey in the middle.
pub fn disk(p: &Painter, mid: Pos2, radius: f32) {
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

/// A small picture of the input, to put frames on. 0 to 1 is the whole image, from the top left.
pub struct Picture {
    outer: Rect,
    r: Rect,
    resp: Response,
    p: Painter,
    /// Width by height.
    pub aspect: f32,
}

impl Picture {
    const LINE: Stroke = Stroke { width: 1.5, color: TEXT };

    pub fn new(ui: &mut Ui, behind: Option<&Behind>) -> Self {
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
        Self { outer, r, resp, p, aspect }
    }
    fn at(&self, [x, y]: [f32; 2]) -> Pos2 {
        self.r.min + vec2(x, y) * self.r.size()
    }

    pub fn oval(&self, c: [f32; 2], half: [f32; 2]) {
        let on = |i: i32| Vec2::angled(i as f32 / 64.0 * std::f32::consts::TAU);
        let points = (0..=64).map(|i| self.at([c[0] + on(i).x * half[0], c[1] + on(i).y * half[1]]));
        let points: Vec<Pos2> = points.collect();
        // Dark below the line, so that it shows on a bright image.
        self.p.line(points.clone(), Stroke::new(3.5, BG.gamma_multiply(0.6)));
        self.p.line(points, Self::LINE);
    }

    /// Shades what lies outside a rectangle.
    pub fn cut(&self, from: [f32; 2], to: [f32; 2]) {
        let (r, p) = (self.r, &self.p);
        let cut = Rect::from_min_max(self.at(from), self.at(to));
        for side in [
            Rect::from_min_max(r.min, pos2(r.right(), cut.top())),
            Rect::from_min_max(pos2(r.left(), cut.bottom()), r.max),
            Rect::from_min_max(pos2(r.left(), cut.top()), cut.left_bottom()),
            Rect::from_min_max(cut.right_top(), pos2(r.right(), cut.bottom())),
        ] {
            p.rect_filled(side, 0.0, BG.gamma_multiply(0.7));
        }
        p.rect_stroke(cut, 0.0, Self::LINE, StrokeKind::Middle);
        for f in [1.0 / 3.0, 2.0 / 3.0] {
            let thin = Stroke::new(1.0, TEXT.gamma_multiply(0.35));
            p.vline(cut.left() + cut.width() * f, cut.y_range(), thin);
            p.hline(cut.x_range(), cut.top() + cut.height() * f, thin);
        }
    }

    /// A line from one place to another.
    pub fn link(&self, from: [f32; 2], to: [f32; 2]) {
        let (a, b) = (self.at(from), self.at(to));
        self.p.line_segment([a, b], Stroke::new(3.5, BG.gamma_multiply(0.6)));
        self.p.line_segment([a, b], Self::LINE);
    }

    /// An arrow, with a line across each end.
    pub fn ramp(&self, from: [f32; 2], to: [f32; 2]) {
        let (a, b) = (self.at(from), self.at(to));
        let across = (b - a).normalized().rot90() * self.r.size().length();
        for q in [a, b] {
            self.p.line_segment([q - across, q + across], Stroke::new(1.0, TEXT.gamma_multiply(0.6)));
        }
        self.p.arrow(a, b - a, Self::LINE);
    }

    /// Draws handles. Returns the one being dragged and where it goes, which may be outside the image.
    pub fn handles(&self, ui: &Ui, spots: &[[f32; 2]]) -> Option<(usize, [f32; 2])> {
        // A handle that is outside the picture, such as the size of a large vignette, waits at its edge.
        let spots: Vec<Pos2> = spots.iter().map(|q| self.outer.clamp(self.at(*q))).collect();
        let (held, hot) = grab(ui, &self.resp, &spots);
        spots.iter().enumerate().for_each(|(i, q)| knob(&self.p, *q, hot == Some(i)));
        let to = |q: Pos2| [(q.x - self.r.left()) / self.r.width(), (q.y - self.r.top()) / self.r.height()];
        held.map(|(i, q)| (i, to(q)))
    }
}
