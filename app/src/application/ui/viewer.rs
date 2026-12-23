//! Image viewer: pan, zoom and the view stretch, drawn by a shader inside egui's render pass.
use std::sync::Arc;
use std::time::Instant;

use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor};
use eframe::wgpu;
use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::application::engine::Img;
use crate::application::engine::stars::Stars;
use crate::application::io::image_io::Stats;
use crate::application::metrics::Latency;
use crate::application::ui::theme::*;
use crate::nodes::adjust::retouch::Change as SpotChange;

/// The spots of a selected Retouch node, to place and move on the image. Places are fractions of the image,
/// sizes are pixels of the full image.
pub struct Spots {
    /// Where each spot is, where its pixels come from, and its radius.
    pub list: Vec<([f32; 2], [f32; 2], f32)>,
    /// The radius of the next spot.
    pub brush: f32,
}

/// What a press on the image holds on to while the tool works.
#[derive(Clone, Copy)]
enum Painting {
    /// A spot, or its source.
    Spot(usize, bool),
    /// A row of spots that the drag paints: the number of its first spot, the last place, and how far away
    /// their pixels come from. That is across the row once it has a direction, so that a trail is not its own source.
    Stroke(usize, [f32; 2], Option<[f32; 2]>),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Linear,
    Autostretch,
}

/// View stretch settings. They affect the display only.
pub struct Stretch {
    pub mode: Mode,
    pub lo: f32,
    pub hi: f32,
    /// Statistics the stretch was set from. They stay put while parameters change, so an edit shows.
    pub stats: Vec<Stats>,
    /// Whether the image and its reference are masks. Those always show as they are.
    pub masks: [bool; 2],
    /// The image was stretched before, so autostretch has nothing to do.
    pub normalized: bool,
}

const TARGET: f32 = 0.25; // where autostretch puts the background median
const SHADOW_CLIP: f32 = 2.8; // black point, in deviations below the median

/// Midtones transfer function. `mtf(mtf(t, x), x) == t`, which solves for the balance directly.
fn mtf(m: f32, x: f32) -> f32 {
    ((m - 1.0) * x / ((2.0 * m - 1.0) * x - m)).clamp(0.0, 1.0)
}

fn black_point(s: &Stats) -> f32 {
    (s.median - SHADOW_CLIP * s.madn).max(0.0)
}

fn average(stats: &[Stats]) -> Stats {
    let n = stats.len() as f32;
    Stats {
        median: stats.iter().map(|s| s.median).sum::<f32>() / n,
        madn: stats.iter().map(|s| s.madn).sum::<f32>() / n,
        max: stats.iter().fold(0.0, |a, s| s.max.max(a)),
    }
}

impl Stretch {
    pub fn start() -> Self {
        Self { mode: Mode::Linear, lo: 0.0, hi: 1.0, stats: vec![], masks: [false; 2], normalized: false }
    }

    /// Whether autostretch is on and has something to do.
    pub fn auto(&self) -> bool {
        self.mode == Mode::Autostretch && !self.normalized
    }

    /// An image with these numbers is nearly black as it is shown.
    pub fn dark(&self, stats: &[Stats]) -> bool {
        self.mode == Mode::Linear && !self.masks[0] && !stats.is_empty() && {
            let all = average(stats);
            (all.median - self.lo) / (self.hi - self.lo).max(1e-6) < 0.03
        }
    }

    /// Sets LO and HI to the mode's starting values for this image.
    pub fn reset(&mut self, stats: &[Stats]) {
        self.stats = stats.to_vec();
        [self.lo, self.hi] = self.defaults();
    }

    /// Brings HI down to an image that has become darker, unless somebody has set LO or HI by hand.
    pub fn lower(&mut self, stats: &[Stats]) {
        let untouched = [self.lo, self.hi] == self.defaults();
        let new = Self { stats: stats.to_vec(), ..*self };
        if untouched && new.defaults()[1] < self.hi {
            self.reset(stats);
        }
    }

    /// How far LO and HI go for an image with these numbers. 1 is the white of one that was stretched.
    pub fn top(&self, stats: &[Stats]) -> f32 {
        if self.normalized { 1.0 } else { stats.iter().fold(1.0, |a, s| s.max.max(a)) }
    }

    /// What LO and HI start with.
    pub fn defaults(&self) -> [f32; 2] {
        if self.stats.is_empty() {
            return [0.0, 1.0];
        }
        let all = average(&self.stats);
        let lo = if self.auto() { black_point(&all) } else { 0.0 };
        [lo, self.top(&self.stats)]
    }

    /// Shows values from 0 to 1 as they are, which is right for the result of [`Self::as_node`].
    pub fn plain(&mut self) {
        (self.lo, self.hi, self.stats) = (0.0, 1.0, vec![]);
    }

    /// Shadows, midtones and highlights of a node that shows what the view shows now.
    /// A node has one curve for all channels. Highlights are above 1 only without a curve.
    pub fn as_node(&self) -> [f32; 3] {
        // Nobody sees a hundredth, and MTF has the more useful handles.
        let hi = if self.auto() || self.hi <= 1.01 { self.hi.min(1.0) } else { self.hi };
        let one = Self { hi, stats: self.stats.clone(), ..*self };
        let [lo, hi, mid] = one.params();
        [lo[0].clamp(0.0, 1.0), mid[0].clamp(1e-4, 0.9999), hi[0]]
    }

    /// Lower end, upper end and midtones of what the view does to an image, or nothing if it is a mask.
    pub fn curve(&self) -> Option<[f32; 3]> {
        let [lo, hi, mid] = self.params();
        (!self.masks[0]).then_some([lo[0], hi[0], mid[0]])
    }

    /// A value as such a view shows it.
    pub fn shade([lo, hi, mid]: [f32; 3], v: f32) -> f32 {
        mtf(mid, ((v - lo) / (hi - lo).max(1e-7)).clamp(0.0, 1.0))
    }

    /// [lo, hi, midtones] for the shader. All channels get the same, so colors stay.
    fn params(&self) -> [[f32; 4]; 3] {
        let stats = if self.stats.is_empty() { &[Stats::default()][..] } else { &self.stats };
        let all = average(stats);
        let mut mid = 0.5;
        if self.auto() {
            let x = ((all.median - self.lo) / (self.hi - self.lo).max(1e-7)).clamp(1e-5, 1.0);
            mid = mtf(TARGET, x).clamp(1e-5, 1.0 - 1e-5);
        }
        [[self.lo; 4], [self.hi; 4], [mid; 4]]
    }
}

/// A small picture of some data: as autostretch shows it, or as it is when it is not
/// linear.
pub fn picture(data: &[Vec<f32>], size: [u32; 2], linear: Option<bool>) -> egui::ColorImage {
    let mut s = Stretch { mode: Mode::Autostretch, normalized: linear == Some(false), ..Stretch::start() };
    let stats: Vec<Stats> = data.iter().map(|p| crate::application::io::image_io::stats(p)).collect();
    s.reset(&stats);
    let [lo, hi, mid] = s.params();
    let shade = |c: usize, v: f32| {
        if v.is_finite() { (Stretch::shade([lo[c], hi[c], mid[c]], v) * 255.0).round() as u8 } else { 0 }
    };
    let pixel = |i: usize| {
        let [r, g, b] = [0, 1, 2].map(|c| c.min(data.len() - 1)).map(|c| shade(c, data[c][i]));
        Color32::from_rgb(r, g, b)
    };
    egui::ColorImage::new(size.map(|v| v as usize), (0..data[0].len()).map(pixel).collect())
}

pub const WHOLE: Rect = Rect { min: Pos2::ZERO, max: pos2(1.0, 1.0) };

/// A newer image that is done only in a part. It covers the older whole one there.
pub struct Part {
    pub img: Arc<Img>,
    pub reference: Option<Arc<Img>>,
    pub mask: Option<Arc<Img>>,
    /// As fractions of the image.
    pub rect: Rect,
}

/// A mask that lies over the image in a color.
pub struct Cover {
    pub mask: Option<Arc<Img>>,
    /// The color, and how strong it is where the mask is 1.
    pub tint: [f32; 4],
    /// Its name, or why there is none.
    pub label: String,
}

pub struct View {
    pub zoom: f32,    // physical pixels per image pixel
    pub center: Vec2, // image center relative to the viewer center, physical pixels
    pub fit: bool,
    /// The part of the image in sight, as fractions of it.
    pub seen: Rect,
    /// Of a second viewer that shows the same image.
    pub copy: bool,
}

impl View {
    pub fn start() -> Self {
        Self { zoom: 1.0, center: Vec2::ZERO, fit: true, seen: WHOLE, copy: false }
    }

    pub fn set_zoom(&mut self, zoom: f32, about: Vec2) {
        let z = zoom.clamp(0.01, 32.0);
        self.center = about - (about - self.center) * (z / self.zoom);
        self.zoom = z;
        self.fit = false;
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Compare {
    Off,
    /// Reference left of a line, image right of it.
    Wipe,
    /// Both whole, side by side.
    Halves,
    /// The image inside a region, the reference around it.
    Region,
}

/// How the viewer shows an image and its reference.
pub struct Layout {
    pub compare: Compare,
    /// Position of the wipe line, from 0 to 1 across the image. It stays there while one zooms and pans.
    pub split: f32,
    /// As fractions of the image, so it keeps its place when another image loads.
    pub region: Rect,
    /// Bring the region into view if it is out of sight.
    pub find_region: bool,
    /// Shows only this channel, counted from 1. 0 shows all.
    pub channel: usize,
    /// The image never gets smaller than the viewer.
    pub tight: bool,
}

impl Default for Layout {
    fn default() -> Self {
        let region = Rect::from_center_size(pos2(0.5, 0.5), Vec2::splat(0.35));
        Self { compare: Compare::Off, split: 0.5, region, find_region: false, channel: 0, tight: false }
    }
}

/// What a drag in the viewer holds.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Grab {
    Split,
    Region,
    /// An edge or corner: -1, 0 or 1 in each direction.
    Edge(i8, i8),
}

const REACH: f32 = 6.0;

impl Layout {
    /// `region` and `tab` are where the region and its label are on the screen. The wipe line has a tab while it
    /// is out of sight.
    fn grab(&self, compare: Compare, p: Pos2, split: f32, region: Rect, tab: Rect) -> Option<Grab> {
        match compare {
            Compare::Wipe => ((p.x - split).abs() < REACH || tab.contains(p)).then_some(Grab::Split),
            Compare::Region if tab.contains(p) => Some(Grab::Region),
            Compare::Region if region.expand(REACH).contains(p) => {
                let side = |v: f32, lo: f32, hi: f32| ((v - hi).abs() < REACH) as i8 - ((v - lo).abs() < REACH) as i8;
                let edge = (side(p.x, region.left(), region.right()), side(p.y, region.top(), region.bottom()));
                (edge != (0, 0)).then_some(Grab::Edge(edge.0, edge.1))
            }
            _ => None,
        }
    }

    /// `delta` is a fraction of the image.
    fn pull(&mut self, grab: Grab, delta: Vec2) {
        const MIN: f32 = 0.02;
        let r = &mut self.region;
        match grab {
            Grab::Split => {}
            Grab::Region => {
                let x = delta.x.clamp(-r.min.x, (1.0 - r.max.x).max(-r.min.x));
                let y = delta.y.clamp(-r.min.y, (1.0 - r.max.y).max(-r.min.y));
                *r = r.translate(vec2(x, y));
            }
            Grab::Edge(x, y) => {
                for (side, d, i) in [(x, delta.x, 0), (y, delta.y, 1)] {
                    match side {
                        -1 => r.min[i] = (r.min[i] + d).clamp(0.0, r.max[i] - MIN),
                        1 => r.max[i] = (r.max[i] + d).clamp(r.min[i] + MIN, 1.0),
                        _ => {}
                    }
                }
            }
        }
    }
}

/// `image` is the image and its reference; `names` are the labels for the two. The stars are the image's.
#[expect(clippy::too_many_arguments)]
pub fn ui(
    ui: &mut Ui,
    view: &mut View,
    layout: &mut Layout,
    image: Result<(&Img, Option<&Img>), &str>,
    part: Option<&Part>,
    cover: Option<&Cover>,
    names: [String; 2],
    stars: Option<&Stars>,
    stretch: &Stretch,
    input_at: Option<Instant>,
    latency: &Arc<Latency>,
    spots: Option<&Spots>,
) -> Vec<SpotChange> {
    let mut changes = vec![];
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let p = ui.painter().with_clip_rect(rect);
    let (img, reference) = match image {
        Ok(both) => both,
        Err(hint) => {
            p.rect_filled(rect, 0.0, SURROUND);
            let mut job = egui::text::LayoutJob::simple(hint.into(), regular(14.0), QUIET, rect.width() - 24.0);
            job.halign = egui::Align::Center;
            let text = ui.fonts_mut(|f| f.layout_job(job));
            p.galley(rect.center() - vec2(0.0, text.size().y / 2.0), text, QUIET);
            return changes;
        }
    };
    let ppp = ui.pixels_per_point();
    let size = vec2(img.full[0] as f32, img.full[1] as f32);
    let compare = if reference.is_some() { layout.compare } else { Compare::Off };
    // The part of the viewer each image is centered in.
    let [pane, ref_pane] = match compare {
        Compare::Halves => {
            let (left, right) = rect.split_left_right_at_fraction(0.5);
            [right, left]
        }
        _ => [rect, rect],
    };
    let area = pane.size() * ppp;
    let fit = (area.x / size.x).min(area.y / size.y) * 0.96;
    view.fit |= layout.tight && view.zoom < fit * 1.001;
    if view.fit {
        view.zoom = fit;
        view.center = Vec2::ZERO;
    }
    // Whole-pixel origin, so 1:1 shows exact data pixels.
    let origin =
        |view: &View, pane: Rect| (pane.center().to_vec2() * ppp + view.center - size * view.zoom * 0.5).round();
    let on_screen = |view: &View, region: Rect| {
        let at = |p: Pos2| ((origin(view, pane) + p.to_vec2() * size * view.zoom) / ppp).to_pos2();
        Rect::from_min_max(at(region.min), at(region.max))
    };
    if compare == Compare::Region && std::mem::take(&mut layout.find_region) {
        let whole = on_screen(view, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)));
        let seen = whole.intersect(rect);
        if seen.is_positive() && !seen.shrink(20.0).intersects(on_screen(view, layout.region)) {
            let part = Rect::from_center_size(seen.center(), seen.size() * 0.4);
            let back = |p: Pos2| ((p - whole.min) / whole.size()).to_pos2();
            layout.region = Rect::from_min_max(back(part.min), back(part.max));
        }
    }
    let split = |layout: &Layout, view: &View| {
        let whole = on_screen(view, WHOLE);
        ((whole.left() + whole.width() * layout.split) * ppp).round() / ppp
    };
    // At the edge behind which the line is.
    let lost = |x: f32| {
        let size = vec2(22.0, 44.0);
        if x < rect.left() {
            Rect::from_min_size(pos2(rect.left(), rect.center().y - size.y / 2.0), size)
        } else if x > rect.right() {
            Rect::from_min_size(pos2(rect.right() - size.x, rect.center().y - size.y / 2.0), size)
        } else {
            Rect::NOTHING
        }
    };
    let label = |text: &str, ink| p.layout_no_wrap(text.to_owned(), regular(13.0), ink);
    let tab_text = label(&format!("AOI · {}", names[0]), BG);
    // Above the region, or inside it when there is no room above.
    let tab = |region: Rect| {
        let height = tab_text.size().y + 2.0;
        let top = if region.top() - height < rect.top() { region.top().max(rect.top()) } else { region.top() - height };
        Rect::from_min_size(pos2(region.left().max(rect.left()), top), tab_text.size() + vec2(12.0, 2.0))
    };
    let held = resp.id.with("held");
    let hit = |layout: &Layout, view: &View, at: Pos2| {
        let region = on_screen(view, layout.region);
        let x = split(layout, view);
        layout.grab(compare, at, x, region, if compare == Compare::Wipe { lost(x) } else { tab(region) })
    };
    let left = egui::PointerButton::Primary;
    // The Retouch tool takes the left button on the image, and Shift with the wheel, before anything else.
    let painting = resp.id.with("painting");
    let tool = spots;
    let hit_compare = &hit;
    let mut painted = false;
    // Drawn after the image, which would cover them.
    let mut rings: Vec<egui::Shape> = vec![];
    if let Some(s) = tool {
        let to_image = |q: Pos2| ((q.to_vec2() * ppp - origin(view, pane)) / (size * view.zoom)).to_pos2();
        let to_screen = |f: [f32; 2]| ((origin(view, pane) + vec2(f[0], f[1]) * size * view.zoom) / ppp).to_pos2();
        let on_screen_r = |r: f32| r * view.zoom / ppp;
        let inside = |f: Pos2| (0.0..=1.0).contains(&f.x) && (0.0..=1.0).contains(&f.y);
        // The ring under a place: a spot before its source, the last one first.
        let hit = |q: Pos2| {
            s.list.iter().enumerate().rev().find_map(|(k, (at, from, r))| {
                let reach = on_screen_r(*r).max(6.0);
                if q.distance(to_screen(*at)) <= reach {
                    Some((k, false))
                } else {
                    (q.distance(to_screen(*from)) <= (reach * 0.5).max(6.0)).then_some((k, true))
                }
            })
        };
        // Where the pixels of a new spot come from: a little to the side, inside the image.
        let offset = |f: Pos2| {
            let dx = 2.5 * s.brush / size.x;
            [if f.x + dx <= 1.0 { dx } else { -dx }, 0.0]
        };
        let pair = |f: Pos2, o: [f32; 2]| ([f.x, f.y], [f.x + o[0], f.y + o[1]]);
        let alt = ui.input(|i| i.modifiers.alt);
        let held = ui.data(|d| d.get_temp::<Option<Painting>>(painting)).flatten();
        let over_compare = |q: Pos2| hit_compare(layout, view, q).is_some();
        if resp.drag_started_by(left)
            && let Some(q) = ui.input(|i| i.pointer.press_origin()).filter(|q| !over_compare(*q))
            && inside(to_image(q))
        {
            let f = to_image(q);
            let now = match hit(q) {
                Some((k, source)) => Painting::Spot(k, source),
                None => {
                    let o = offset(f);
                    let (at, from) = pair(f, o);
                    changes.push(SpotChange::Add(at, from));
                    Painting::Stroke(s.list.len(), at, None)
                }
            };
            ui.data_mut(|d| d.insert_temp(painting, Some(now)));
        } else if resp.dragged_by(left)
            && let (Some(h), Some(q)) = (held, resp.interact_pointer_pos())
        {
            let f = to_image(q);
            match h {
                Painting::Spot(k, source) => changes.push(SpotChange::Move(k, source, [f.x, f.y])),
                Painting::Stroke(first, last, o) => {
                    let step = vec2(f.x - last[0], f.y - last[1]) * size;
                    if step.length() >= 0.8 * s.brush && inside(f) {
                        let o = o.unwrap_or_else(|| {
                            // Across the row, in pixels, then as fractions again.
                            let side = step.normalized().rot90() * 2.5 * s.brush;
                            let o = [side.x / size.x, side.y / size.y];
                            let near = s.list.get(first).map_or(last, |q| q.0);
                            changes.push(SpotChange::Move(first, true, [near[0] + o[0], near[1] + o[1]]));
                            o
                        });
                        let (at, from) = pair(f, o);
                        changes.push(SpotChange::Add(at, from));
                        ui.data_mut(|d| d.insert_temp(painting, Some(Painting::Stroke(first, at, Some(o)))));
                    }
                }
            }
        } else if !resp.dragged() && held.is_some() {
            ui.data_mut(|d| d.insert_temp::<Option<Painting>>(painting, None));
        }
        painted = resp.dragged_by(left) && ui.data(|d| d.get_temp::<Option<Painting>>(painting)).flatten().is_some();
        if let Some(q) = resp.interact_pointer_pos().filter(|_| resp.clicked_by(left)) {
            let f = to_image(q);
            if alt && !s.list.is_empty() {
                changes.push(SpotChange::Move(s.list.len() - 1, true, [f.x, f.y]));
            } else if hit(q).is_none() && inside(f) && !over_compare(q) {
                let (at, from) = pair(f, offset(f));
                changes.push(SpotChange::Add(at, from));
            }
        }
        if let Some(q) = resp.interact_pointer_pos().filter(|_| resp.secondary_clicked())
            && let Some((k, _)) = hit(q)
        {
            changes.push(SpotChange::Remove(k));
        }
        let hover = resp.hover_pos();
        if let Some(q) = hover.filter(|_| ui.input(|i| i.modifiers.shift)) {
            let wheel = ui.input(|i| i.smooth_scroll_delta().x + i.smooth_scroll_delta().y);
            if wheel != 0.0 {
                let k = hit(q).map(|h| h.0);
                let now = k.map_or(s.brush, |k| s.list[k].2);
                changes.push(SpotChange::Size(k, now * (wheel / 300.0).exp()));
            }
        }
        // The rings, and the brush where a new spot would go.
        let ring = |rings: &mut Vec<egui::Shape>, c: Pos2, r: f32, ink: Color32| {
            rings.push(egui::Shape::circle_stroke(c, r, Stroke::new(3.0, BG.gamma_multiply(0.6))));
            rings.push(egui::Shape::circle_stroke(c, r, Stroke::new(1.0, ink)));
        };
        let hot = hover.and_then(hit);
        for (k, (at, from, r)) in s.list.iter().enumerate() {
            let (a, b, r) = (to_screen(*at), to_screen(*from), on_screen_r(*r).max(3.0));
            let ink = if hot.is_some_and(|h| h.0 == k) { FOCUS } else { TEXT };
            ring(&mut rings, a, r, ink);
            rings.push(egui::Shape::line_segment([a, b], Stroke::new(1.0, ink.gamma_multiply(0.6))));
            ring(&mut rings, b, (r * 0.5).max(3.0), ink.gamma_multiply(0.7));
        }
        if let Some(q) = hover.filter(|q| hot.is_none() && inside(to_image(*q))) {
            ring(&mut rings, q, on_screen_r(s.brush).max(3.0), QUIET);
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        } else if hot.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    }
    if resp.drag_started() {
        let press = ui.input(|i| i.pointer.press_origin()).filter(|_| resp.drag_started_by(left));
        let grab = press.and_then(|at| hit(layout, view, at));
        ui.data_mut(|d| d.insert_temp(held, grab));
    }
    let grab = if resp.dragged() {
        ui.data(|d| d.get_temp::<Option<Grab>>(held)).flatten()
    } else {
        resp.hover_pos().and_then(|at| hit(layout, view, at))
    };
    if let Some(g) = grab {
        ui.ctx().set_cursor_icon(match g {
            Grab::Split | Grab::Edge(_, 0) => CursorIcon::ResizeHorizontal,
            Grab::Edge(0, _) => CursorIcon::ResizeVertical,
            Grab::Edge(x, y) if x == y => CursorIcon::ResizeNwSe,
            Grab::Edge(..) => CursorIcon::ResizeNeSw,
            Grab::Region => CursorIcon::Move,
        });
    }
    if resp.double_clicked() && grab == Some(Grab::Split) {
        let whole = on_screen(view, WHOLE);
        layout.split = ((rect.center().x - whole.left()) / whole.width()).clamp(0.0, 1.0);
    } else if resp.dragged() && resp.drag_delta() != Vec2::ZERO && !painted {
        match (grab, resp.interact_pointer_pos()) {
            (Some(Grab::Split), Some(at)) => {
                let whole = on_screen(view, WHOLE);
                layout.split = ((at.x - whole.left()) / whole.width()).clamp(0.0, 1.0);
            }
            (Some(g), _) => layout.pull(g, resp.drag_delta() * ppp / (size * view.zoom)),
            _ => {
                view.center += resp.drag_delta() * ppp;
                view.fit = false;
            }
        }
    }
    if resp.contains_pointer()
        && let Some(at) = resp.hover_pos()
    {
        let wheel = ui.input(|i| i.smooth_scroll_delta().y + i.zoom_delta().ln() * 300.0);
        let sizing = tool.is_some() && ui.input(|i| i.modifiers.shift);
        if wheel != 0.0 && !sizing {
            let over = if ref_pane.contains(at) { ref_pane } else { pane };
            view.set_zoom(view.zoom * (wheel / 300.0).exp(), (at - over.center()) * ppp);
            if layout.tight && view.zoom < fit {
                (view.fit, view.zoom, view.center) = (true, fit, Vec2::ZERO);
            }
        }
    }
    let whole = on_screen(view, WHOLE);
    let sight = whole.intersect(pane);
    view.seen = Rect::from_min_max(
        ((sight.min - whole.min) / whole.size()).to_pos2(),
        ((sight.max - whole.min) / whole.size()).to_pos2(),
    );
    let paint_one = |slot: usize, img: &Img, pane: Rect, clip: Rect| {
        let clip = clip.intersect(rect);
        if !clip.is_positive() {
            return;
        }
        let level = if view.zoom >= 1.0 { 0 } else { (1.0 / view.zoom).log2().floor() as u32 };
        let plain = [[0.0; 4], [1.0; 4], [0.5; 4]];
        let [lo, hi, mid] = if slot >= MASK_SLOT || stretch.masks[slot % 2] { plain } else { stretch.params() };
        let level =
            if slot < 2 || slot == MASK_SLOT { level.saturating_sub(img.reduced).min(img.levels - 1) } else { 0 };
        let uniforms = Uniforms {
            origin: origin(view, pane).into(),
            size: size.into(),
            lo,
            hi,
            mid,
            zoom: view.zoom,
            // A part has no smaller versions.
            level,
            channels: img.channels,
            exact: (view.zoom >= 1.0 && img.reduced == 0) as u32,
            dims: img.size.map(|v| (v >> level).max(1) as i32),
            start: img.start().map(|v| v as i32),
            solo: if slot >= MASK_SLOT { 0 } else { layout.channel as u32 },
            pad: [0; 3],
            tint: cover.filter(|_| slot >= MASK_SLOT).map_or([0.0; 4], |c| c.tint),
        };
        // Only the image itself answers an input.
        let input_at = input_at.filter(|_| slot == 0 && !view.copy);
        let paint =
            Paint { slot: slot + if view.copy { SLOTS } else { 0 }, uniforms, input_at, latency: latency.clone() };
        p.with_clip_rect(clip).add(egui_wgpu::Callback::new_paint_callback(rect, paint));
    };
    let paint = |slot: usize, img: &Img, pane: Rect, clip: Rect| {
        paint_one(slot, img, pane, clip);
        let over = cover.filter(|_| slot == 0);
        if let Some(mask) = over.and_then(|c| c.mask.as_ref()) {
            paint_one(MASK_SLOT, mask, pane, clip);
        }
        let Some(part) = part else { return };
        let Some(img) = (if slot == 0 { Some(&part.img) } else { part.reference.as_ref() }) else { return };
        let at = |p: Pos2| (origin(view, pane) + p.to_vec2() * size * view.zoom).round();
        let done = Rect::from_min_max((at(part.rect.min) / ppp).to_pos2(), (at(part.rect.max) / ppp).to_pos2());
        paint_one(slot + 2, img, pane, clip.intersect(done));
        if let Some(mask) = part.mask.as_ref().filter(|_| over.is_some()) {
            paint_one(MASK_SLOT + 1, mask, pane, clip.intersect(done));
        }
    };
    let line = split(layout, view);
    let x = line.clamp(rect.left(), rect.right());
    let region = on_screen(view, layout.region);
    match (compare, reference) {
        (Compare::Wipe, Some(r)) => {
            paint(1, r, rect, rect.with_max_x(x));
            paint(0, img, rect, rect.with_min_x(x));
        }
        (Compare::Halves, Some(r)) => {
            paint(1, r, ref_pane, ref_pane);
            paint(0, img, pane, pane);
        }
        (Compare::Region, Some(r)) => {
            paint(1, r, rect, rect);
            paint(0, img, rect, region);
        }
        _ => paint(0, img, rect, rect),
    }
    if let Some(stars) = stars {
        let clip = match compare {
            Compare::Off => rect,
            Compare::Wipe => rect.with_min_x(x),
            Compare::Halves => pane,
            Compare::Region => region.intersect(rect),
        };
        let p = p.with_clip_rect(clip);
        let start = origin(view, pane);
        let place = |s: &crate::application::engine::stars::Star| {
            ((start + vec2(s.x + 0.5, s.y + 0.5) * view.zoom) / ppp).to_pos2()
        };
        // The brightest ones in sight; more circles than this only hide the image.
        let seen = stars.list.iter().filter(|s| clip.expand(20.0).contains(place(s))).take(4000);
        for s in seen {
            let radius = (s.fwhm * 1.5 * view.zoom / ppp).max(4.0);
            p.circle_stroke(place(s), radius, Stroke::new(1.0, ANALYSIS));
        }
    }
    // Which channels one looks at.
    let (color, says) = match (img.channels, layout.channel) {
        _ if stretch.masks[0] => (MASK, "MASK"),
        (1, _) => (MONO, "MONO"),
        (_, n) => [(RGB, "RGB"), (RED, "RED"), (GREEN, "GREEN"), (BLUE, "BLUE")][n.min(3)],
    };
    let text = label(says, color);
    let chip = Rect::from_min_size(rect.min + vec2(8.0, 8.0), text.size() + vec2(28.0, 4.0));
    p.rect(chip, 0.0, CHIP, Stroke::new(1.0, color), StrokeKind::Inside);
    p.rect_filled(Rect::from_center_size(pos2(chip.left() + 12.0, chip.center().y), Vec2::splat(8.0)), 0.0, color);
    p.galley(chip.min + vec2(21.0, 2.0), text, color);
    if let Some(c) = cover {
        let [r, g, b, _] = c.tint.map(|v| (v * 255.0) as u8);
        let color = if c.mask.is_some() { Color32::from_rgb(r, g, b) } else { WARN };
        let text = label(&c.label, TEXT);
        let chip = Rect::from_min_size(chip.right_top() + vec2(6.0, 0.0), text.size() + vec2(28.0, 4.0));
        p.rect(chip, 0.0, CHIP, Stroke::new(1.0, color), StrokeKind::Inside);
        let dot = Rect::from_center_size(pos2(chip.left() + 12.0, chip.center().y), Vec2::splat(8.0));
        p.rect_filled(dot, 0.0, color);
        p.galley(chip.min + vec2(21.0, 2.0), text, TEXT);
    } else if img.channels > 1 && !stretch.masks[0] && rect.width() > 800.0 {
        let at = pos2(chip.right() + 8.0, chip.center().y);
        p.text(at, Align2::LEFT_CENTER, "Use [ ] to toggle channels", regular(11.0), QUIET.gamma_multiply(0.8));
    }
    match compare {
        Compare::Off => {}
        Compare::Region => {
            let outline = region.expand(1.0 / ppp);
            p.rect_stroke(outline, 0.0, Stroke::new(1.0, FOCUS), StrokeKind::Outside);
            if region.intersects(rect) {
                let tab = tab(region);
                p.rect_filled(tab, 0.0, FOCUS);
                p.galley(tab.min + vec2(6.0, 1.0), tab_text, BG);
            }
        }
        Compare::Wipe | Compare::Halves => {
            let x = if compare == Compare::Wipe { x } else { pane.left() };
            let tab = if compare == Compare::Wipe { lost(line) } else { Rect::NOTHING };
            if tab.is_positive() {
                let side = if line < rect.left() { "A" } else { "B" };
                p.rect(tab, 0.0, CHIP, Stroke::new(1.0, TEXT), StrokeKind::Inside);
                p.text(tab.center(), Align2::CENTER_CENTER, side, semibold(14.0), TEXT);
            } else {
                p.vline(x, rect.y_range(), Stroke::new(1.0, TEXT));
            }
            // Each label sits next to the line, on its own side.
            for (side, align, name) in [(-8.0, Align2::RIGHT_TOP, &names[1]), (8.0, Align2::LEFT_TOP, &names[0])] {
                let text = label(&format!("{} · {name}", if side < 0.0 { "A" } else { "B" }), TEXT);
                let r = align.anchor_size(pos2(x + side, rect.top() + 8.0), text.size() + vec2(12.0, 2.0));
                let own = if side < 0.0 { rect.with_max_x(x) } else { rect.with_min_x(x) };
                if own.width() > 1.0 {
                    let p = p.with_clip_rect(own);
                    p.rect_filled(r, 0.0, CHIP);
                    p.galley(r.min + vec2(6.0, 1.0), text, TEXT);
                }
            }
        }
    }
    p.extend(rings);
    changes
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    origin: [f32; 2],
    size: [f32; 2],
    lo: [f32; 4],
    hi: [f32; 4],
    mid: [f32; 4],
    zoom: f32,
    level: u32,
    channels: u32,
    exact: u32,
    dims: [i32; 2],
    start: [i32; 2],
    solo: u32,
    pad: [u32; 3],
    /// Of a mask: its color, and how strong it is.
    tint: [f32; 4],
}

const SLOTS: usize = 6;
/// The slot of the mask, before that of its part.
pub const MASK_SLOT: usize = 4;

/// GPU objects kept by egui's renderer between frames.
pub struct Gpu {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    /// For the image and its reference, then for the same two of a [`Part`]. Then all again for a copy of
    /// the viewer, which has a zoom of its own.
    uniforms: [wgpu::Buffer; 2 * SLOTS],
    bind: [Option<wgpu::BindGroup>; 2 * SLOTS],
}

impl Gpu {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("viewer.wgsl"));
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("viewer"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("viewer"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("viewer"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    // Images cover everything. Only a mask over one lets it through.
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let uniforms = [(); 2 * SLOTS].map(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("viewer"),
                size: size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        Self { pipeline, layout, uniforms, bind: [const { None }; 2 * SLOTS] }
    }

    /// Slot 0 is the image, slot 1 its reference. Slots 2 and 3 are those of a part. Then come the mask over the
    /// image, and that of the part.
    pub fn set_image(&mut self, device: &wgpu::Device, slot: usize, texture: &wgpu::TextureView) {
        for slot in [slot, slot + SLOTS] {
            self.bind[slot] = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("viewer"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.uniforms[slot].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(texture) },
                ],
            }));
        }
    }
}

struct Paint {
    slot: usize,
    uniforms: Uniforms,
    input_at: Option<Instant>,
    latency: Arc<Latency>,
}

impl CallbackTrait for Paint {
    fn prepare(
        &self,
        _: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(gpu) = resources.get::<Gpu>() {
            queue.write_buffer(&gpu.uniforms[self.slot], 0, bytemuck::bytes_of(&self.uniforms));
        }
        if let Some(t) = self.input_at {
            self.latency.track(encoder, t);
        }
        vec![]
    }

    fn paint(&self, _: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, resources: &CallbackResources) {
        if let Some(gpu) = resources.get::<Gpu>()
            && let Some(bind) = &gpu.bind[self.slot]
        {
            pass.set_pipeline(&gpu.pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autostretch_puts_the_median_at_the_target() {
        let stats = [
            Stats { median: 0.010, madn: 0.0008, max: 0.9 },
            Stats { median: 0.014, madn: 0.0011, max: 1.0 },
            Stats { median: 0.012, madn: 0.0009, max: 0.8 },
        ];
        let mut s = Stretch { mode: Mode::Autostretch, ..Stretch::start() };
        s.reset(&stats);
        let [lo, hi, mid] = s.params();
        for ch in 0..3 {
            let shown = mtf(mid[ch], (0.012 - lo[ch]) / (hi[ch] - lo[ch]));
            assert!((shown - TARGET).abs() < 1e-3, "channel {ch}: {shown}");
        }
    }

    #[test]
    fn the_range_comes_down_after_a_bypass_unless_it_was_set_by_hand() {
        let up_to = |max| [Stats { median: 0.2, madn: 0.1, max }];
        let mut s = Stretch::start();
        s.reset(&up_to(4.0));
        s.lower(&up_to(6.0));
        assert_eq!(s.hi, 4.0, "a brighter image shows as brighter");
        s.lower(&up_to(1.0));
        assert_eq!(s.hi, 1.0);
        s.reset(&up_to(4.0));
        s.hi = 3.0;
        s.lower(&up_to(1.0));
        assert_eq!(s.hi, 3.0);
    }

    #[test]
    fn white_stays_at_1_in_a_stretched_image() {
        let mut s = Stretch::start();
        for (normalized, hi) in [(true, 1.0), (false, 2.5)] {
            s.normalized = normalized;
            s.reset(&[Stats { median: 0.2, madn: 0.1, max: 2.5 }]);
            assert_eq!([s.lo, s.hi, s.top(&s.stats)], [0.0, hi, hi]);
        }
    }

    #[test]
    fn the_node_shows_what_the_view_shows() {
        let stats = [Stats { median: 0.012, madn: 0.0009, max: 1.0 }];
        let mut s =
            Stretch { mode: Mode::Autostretch, lo: 0.0, hi: 1.0, stats: vec![], masks: [false; 2], normalized: false };
        s.reset(&stats);
        let [shadows, midtones, highlights] = s.as_node().map(f64::from);
        let node = crate::application::math::Mtf { shadows, midtones, highlights };
        let [lo, hi, mid] = s.params();
        for v in [0.011f32, 0.012, 0.05, 0.4, 1.0] {
            let view = mtf(mid[0], (v - lo[0]) / (hi[0] - lo[0]));
            assert!((node.at(v as f64) as f32 - view).abs() < 1e-4, "{v}");
        }
    }

    #[test]
    fn the_region_moves_and_resizes_inside_the_image() {
        let mut l = Layout { region: Rect::from_min_max(pos2(0.2, 0.2), pos2(0.6, 0.5)), ..Default::default() };
        let near = |l: &Layout, a: [f32; 4]| {
            let r = l.region;
            [r.min.x, r.min.y, r.max.x, r.max.y].iter().zip(a).all(|(x, y)| (x - y).abs() < 1e-5)
        };
        l.pull(Grab::Region, vec2(9.0, -0.1));
        assert!(near(&l, [0.6, 0.1, 1.0, 0.4]), "{:?}", l.region);
        l.pull(Grab::Edge(-1, 1), vec2(-0.1, 0.2));
        assert!(near(&l, [0.5, 0.1, 1.0, 0.6]), "{:?}", l.region);
        l.pull(Grab::Edge(1, 0), vec2(-5.0, 1.0));
        assert!(near(&l, [0.5, 0.1, 0.52, 0.6]), "{:?}", l.region);

        let region = Rect::from_min_max(pos2(100.0, 100.0), pos2(300.0, 200.0));
        let tab = Rect::from_min_max(pos2(100.0, 80.0), pos2(180.0, 98.0));
        let grab = |c, x, y| l.grab(c, pos2(x, y), 50.0, region, tab);
        assert_eq!(grab(Compare::Region, 299.0, 198.0), Some(Grab::Edge(1, 1)));
        assert_eq!(grab(Compare::Region, 200.0, 101.0), Some(Grab::Edge(0, -1)));
        assert_eq!(grab(Compare::Region, 120.0, 90.0), Some(Grab::Region));
        assert_eq!(grab(Compare::Region, 200.0, 150.0), None, "inside, a drag moves the image");
        assert_eq!(grab(Compare::Wipe, 53.0, 400.0), Some(Grab::Split));
        assert_eq!(grab(Compare::Off, 50.0, 400.0), None);
    }

    #[test]
    fn linear_is_the_identity() {
        let stats = [Stats { median: 0.1, madn: 0.01, max: 0.7 }];
        let mut s =
            Stretch { mode: Mode::Linear, lo: 0.3, hi: 0.4, stats: vec![], masks: [false; 2], normalized: false };
        s.reset(&stats);
        let [lo, hi, mid] = s.params();
        assert_eq!((lo[0], hi[0], mid[0]), (0.0, 1.0, 0.5));
        assert!((mtf(0.5, 0.37) - 0.37).abs() < 1e-6);
    }
}
