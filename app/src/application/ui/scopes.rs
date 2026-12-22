//! The scopes: histogram, waveform, parade and vectorscope of the viewed node.
use std::collections::HashMap;
use std::sync::Arc;

use egui::{Align2, Color32, ColorImage, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2, pos2, vec2};

use crate::application::engine::Small;
use crate::application::ui::plots::Area;
use crate::application::ui::theme::*;
use crate::application::ui::viewer::Stretch;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Scope {
    Histogram,
    Waveform,
    Parade,
    Vector,
}

const SCOPES: [(Scope, &str, &str); 4] = [
    (Scope::Histogram, "HIST", "Histogram: how many pixels have each value. Logarithmic height."),
    (Scope::Waveform, "WAVE", "Waveform: the values in each column of the image, from left to right."),
    (Scope::Parade, "PARADE", "The waveform of red, green and blue side by side. Equal heights mean no color cast."),
    (Scope::Vector, "VECTOR", "Vectorscope: hue as the direction, saturation as the distance from the middle."),
];

/// Height of the pictures of waveforms. Their width is that of the small copy.
const TALL: usize = 192;
/// Side of the vectorscope, and how much of it the most saturated colors reach.
const SIDE: usize = 224;
const REACH: f32 = 0.92;
/// Brings the purest colors to 1.
const SPREAD: f32 = 1.5;

/// What a picture is made from.
#[derive(Clone)]
struct Given {
    small: Arc<Small>,
    curve: Option<[f32; 3]>,
}

pub struct Scopes {
    /// Without one, all of them show.
    one: Option<Scope>,
    /// The values as the view stretch shows them, not those of the data.
    seen: bool,
    made: HashMap<Scope, (Given, TextureHandle)>,
}

impl Default for Scopes {
    fn default() -> Self {
        Self { one: Some(Scope::Histogram), seen: true, made: HashMap::new() }
    }
}

impl Scopes {
    pub fn ui(&mut self, ui: &mut Ui, small: Option<&Arc<Small>>, stretch: &Stretch) {
        header(ui, "SCOPES", |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding.x = 6.0;
            for (scope, name, tip) in SCOPES {
                if toggle(ui, self.one == Some(scope), name).on_hover_text(tip).clicked() {
                    self.one = Some(scope);
                }
            }
            if toggle(ui, self.one.is_none(), "ALL").clicked() {
                self.one = None;
            }
            let tip = "AS SEEN: after the view stretch. DATA: the values themselves, from 0 to 1. Click to change.";
            if ui.button(if self.seen { "AS SEEN" } else { "DATA" }).on_hover_text(tip).clicked() {
                self.seen ^= true;
            }
        });
        let whole = ui.available_rect_before_wrap();
        ui.allocate_rect(whole, Sense::hover());
        let room = whole.shrink(8.0);
        let Some(small) = small.filter(|s| s.size[0] > 0 && !s.channels.is_empty()) else {
            ui.painter().text(room.left_top(), Align2::LEFT_TOP, "No image", regular(13.0), QUIET);
            return;
        };
        let given = Given { small: small.clone(), curve: stretch.curve().filter(|_| self.seen) };
        if let Some(scope) = self.one {
            return self.draw(ui, room, scope, &given);
        }
        // Two by two, or below each other where it is narrow.
        let across = if room.width() > room.height() * 0.9 { 2 } else { 1 };
        let down = SCOPES.len() / across;
        let gap = 8.0;
        let share = |all: f32, n: usize| (all - gap * (n - 1) as f32) / n as f32;
        let cell = vec2(share(room.width(), across), share(room.height(), down));
        for (i, (scope, ..)) in SCOPES.into_iter().enumerate() {
            let at = vec2((i % across) as f32, (i / across) as f32) * (cell + Vec2::splat(gap));
            self.draw(ui, Rect::from_min_size(room.min + at, cell), scope, &given);
        }
    }

    fn draw(&mut self, ui: &mut Ui, room: Rect, scope: Scope, given: &Given) {
        if room.width() < 20.0 || room.height() < 20.0 {
            return;
        }
        if scope == Scope::Histogram {
            let count = (room.width() / 2.0).round().max(1.0) as usize;
            let area = Area::within(ui, room);
            area.tones();
            area.bars(&given.columns(count), 0);
            return;
        }
        let p = ui.painter().with_clip_rect(room.intersect(ui.clip_rect()));
        let room = if scope == Scope::Vector {
            Rect::from_center_size(room.center(), Vec2::splat(room.width().min(room.height())))
        } else {
            room
        };
        p.rect_filled(room, 0.0, BG);
        let same = |g: &Given| Arc::ptr_eq(&g.small, &given.small) && g.curve == given.curve;
        if !self.made.get(&scope).is_some_and(|m| same(&m.0)) {
            let picture = if scope == Scope::Vector { given.vector() } else { given.waves(scope == Scope::Parade) };
            let linear = egui::TextureOptions::LINEAR;
            match self.made.get_mut(&scope) {
                Some((old, texture)) => {
                    *old = given.clone();
                    texture.set(picture, linear);
                }
                None => {
                    let texture = ui.ctx().load_texture("scope", picture, linear);
                    self.made.insert(scope, (given.clone(), texture));
                }
            }
        }
        let texture = self.made[&scope].1.id();
        p.image(texture, room, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        let faint = Stroke::new(1.0, QUIET.gamma_multiply(0.3));
        let color = given.small.channels.len() >= 3;
        if scope == Scope::Vector {
            let radius = room.width() / 2.0 * REACH;
            p.circle_stroke(room.center(), radius, faint);
            p.hline(room.x_range(), room.center().y, faint);
            p.vline(room.center().x, room.y_range(), faint);
            for (i, name) in ["R", "G", "Y", "B", "M", "C"].into_iter().enumerate() {
                let [x, y] = place([0, 1, 2].map(|k| ((i + 1) >> k & 1) as f32));
                let at = room.center() + vec2(x, -y) * radius;
                p.rect_stroke(Rect::from_center_size(at, Vec2::splat(6.0)), 0.0, faint, StrokeKind::Middle);
                if room.width() > 110.0 {
                    p.text(at.lerp(room.center(), 0.14), Align2::CENTER_CENTER, name, regular(11.0), QUIET);
                }
            }
            if !color {
                p.text(room.center(), Align2::CENTER_CENTER, "NO COLOR", regular(13.0), QUIET);
            }
        } else {
            for (part, name) in [(0.25, "0.75"), (0.5, "0.5"), (0.75, "0.25")] {
                let y = room.top() + room.height() * part;
                p.hline(room.x_range(), y, faint);
                if room.height() > 70.0 {
                    p.text(pos2(room.left() + 3.0, y), Align2::LEFT_BOTTOM, name, regular(10.0), QUIET);
                }
            }
            if scope == Scope::Parade && color {
                for part in [1.0 / 3.0, 2.0 / 3.0] {
                    p.vline(room.left() + room.width() * part, room.y_range(), faint);
                }
            }
        }
        p.rect_stroke(room, 0.0, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    }
}

/// Where a color is in the vectorscope, 1 being as far out as a pure one gets: blue to the right, red up.
fn place([r, g, b]: [f32; 3]) -> [f32; 2] {
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    [(b - luma) / 1.8556 * SPREAD, (r - luma) / 1.5748 * SPREAD]
}

impl Given {
    /// The value as the scopes show it, from 0 to 1. What is no number does not count.
    fn at(&self, v: f32) -> Option<f32> {
        v.is_finite().then(|| self.curve.map_or(v.clamp(0.0, 1.0), |c| Stretch::shade(c, v)))
    }

    fn columns(&self, count: usize) -> Vec<Vec<f32>> {
        let one = |plane: &Vec<f32>| {
            let mut all = vec![0.0; count];
            for v in plane.iter().filter_map(|v| self.at(*v)) {
                all[((v * count as f32) as usize).min(count - 1)] += 1.0;
            }
            all
        };
        self.small.channels.iter().take(3).map(one).collect()
    }

    /// The waveforms on top of each other, or side by side.
    fn waves(&self, side_by_side: bool) -> ColorImage {
        let [w, h] = self.small.size;
        let color = self.small.channels.len() >= 3;
        let apart = side_by_side && color;
        let wide = if apart { 3 * w } else { w };
        let mut out = vec![[0.0f32; 3]; wide * TALL];
        for (c, plane) in self.small.channels.iter().take(if color { 3 } else { 1 }).enumerate() {
            let mut counts = vec![0u32; w * TALL];
            for (i, v) in plane.iter().enumerate() {
                if let Some(v) = self.at(*v) {
                    let y = TALL - 1 - (v * (TALL - 1) as f32).round() as usize;
                    counts[y * w + i % w] += 1;
                }
            }
            let ink = if color { [RED, GREEN, BLUE][c] } else { TEXT };
            let ink = [ink.r(), ink.g(), ink.b()].map(|v| v as f32);
            for (i, n) in counts.into_iter().enumerate().filter(|(_, n)| *n > 0) {
                let at = i / w * wide + i % w + if apart { c * w } else { 0 };
                let light = glow(n as f32 / h as f32 * TALL as f32);
                (0..3).for_each(|k| out[at][k] += ink[k] * light);
            }
        }
        picture([wide, TALL], out)
    }

    fn vector(&self) -> ColorImage {
        let mut counts = vec![0u32; SIDE * SIDE];
        let half = SIDE as f32 / 2.0;
        if let [r, g, b, ..] = &self.small.channels[..] {
            for ((r, g), b) in r.iter().zip(g).zip(b) {
                let (Some(r), Some(g), Some(b)) = (self.at(*r), self.at(*g), self.at(*b)) else { continue };
                let [x, y] = place([r, g, b]);
                let [x, y] = [half + x * half * REACH, half - y * half * REACH].map(|v| (v as usize).min(SIDE - 1));
                counts[y * SIDE + x] += 1;
            }
        }
        let all = self.small.size[0] * self.small.size[1];
        let dot = |(i, n): (usize, u32)| {
            if n == 0 {
                return [0.0; 3];
            }
            // Each place has the hue that it stands for.
            let [x, y] = [(i % SIDE) as f32 + 0.5 - half, half - (i / SIDE) as f32 - 0.5];
            let [x, y] = [x, y].map(|v| v / (half * REACH * SPREAD));
            let [r, b] = [y * 1.5748, x * 1.8556];
            let rgb = [r, -(0.2126 * r + 0.0722 * b) / 0.7152, b];
            let light = glow(n as f32 / all as f32 * 4000.0) * 255.0;
            rgb.map(|v| (0.65 + v * 0.8).clamp(0.0, 1.0) * light)
        };
        picture([SIDE, SIDE], counts.into_iter().enumerate().map(dot).collect())
    }
}

/// How bright a place is that has this much more than its share. A few pixels show, and many do not blind.
fn glow(share: f32) -> f32 {
    0.15 + 0.85 * share / (share + 6.0)
}

fn picture(size: [usize; 2], light: Vec<[f32; 3]>) -> ColorImage {
    let pixel = |[r, g, b]: [f32; 3]| Color32::from_rgb_additive(r as u8, g as u8, b as u8);
    ColorImage::new(size, light.into_iter().map(pixel).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(channels: Vec<Vec<f32>>, size: [usize; 2]) -> Given {
        Given { small: Arc::new(Small { size, channels }), curve: None }
    }

    fn lit(p: &ColorImage) -> Vec<[usize; 2]> {
        let w = p.resolution()[0];
        (0..p.pixels().len()).filter(|i| p.pixels()[*i] != Color32::TRANSPARENT).map(|i| [i % w, i / w]).collect()
    }

    #[test]
    fn a_waveform_shows_each_column_at_its_height() {
        // Dark at the left, bright at the right, and a pixel that is no number.
        let g = given(vec![vec![0.0, 1.0, f32::NAN, 7.0]], [2, 2]);
        assert_eq!(lit(&g.waves(false)), [[1, 0], [0, TALL - 1]]);
        let g = given(vec![vec![0.0], vec![1.0], vec![0.0]], [1, 1]);
        assert_eq!(lit(&g.waves(true)), [[1, 0], [0, TALL - 1], [2, TALL - 1]]);
        assert_eq!(g.waves(false).resolution(), [1, TALL]);
    }

    #[test]
    fn grey_is_in_the_middle_of_the_vectorscope_and_pure_colors_are_inside() {
        let at = |rgb: [f32; 3]| lit(&given(rgb.map(|v| vec![v]).to_vec(), [1, 1]).vector())[0].map(|v| v as f32);
        let half = SIDE as f32 / 2.0;
        assert!(at([0.4; 3]).iter().all(|v| (v - half).abs() <= 1.0));
        let ([rx, ry], [bx, _]) = (at([1.0, 0.0, 0.0]), at([0.0, 0.0, 1.0]));
        assert!(ry < half && bx > half && rx < half);
        for i in 1..7 {
            let [x, y] = place([0, 1, 2].map(|k| (i >> k & 1) as f32));
            assert!((0.6..=1.0).contains(&x.hypot(y)), "{i} {}", x.hypot(y));
        }
    }

    #[test]
    fn the_scopes_follow_the_view_stretch() {
        let mut g = given(vec![vec![0.01; 4]], [2, 2]);
        assert_eq!(g.columns(10)[0][0], 4.0);
        g.curve = Some([0.0, 0.02, 0.5]);
        assert_eq!(g.columns(10)[0][4..6].iter().sum::<f32>(), 4.0);
    }
}
