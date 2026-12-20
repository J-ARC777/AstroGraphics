//! Draws in graph coordinates and applies the zoom once, like a CSS `transform: scale`.
//!
//! egui snaps rectangles, straight segments and text to whole pixels, each on its own. That keeps a
//! fixed layout crisp, but while zooming it makes lines shift against each other. Everything here is
//! emitted as shapes that are not snapped, so a drawing keeps its proportions at every zoom.
use egui::emath::{GuiRounding as _, TSTransform};
use egui::epaint::TextShape;
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2};
use std::sync::Arc;

use crate::application::ui::theme::{self, Glyph};

pub struct Canvas {
    pub painter: Painter,
    pub to_screen: TSTransform,
}

/// Corner radii: top left, top right, bottom right, bottom left.
pub type Radii = [f32; 4];

impl Canvas {
    pub fn new(painter: Painter, origin: Pos2, zoom: f32) -> Self {
        Self { painter, to_screen: TSTransform::new(origin.to_vec2(), zoom) }
    }

    pub fn zoom(&self) -> f32 {
        self.to_screen.scaling
    }

    /// The same, but nothing shows outside of this rectangle.
    pub fn within(&self, r: Rect) -> Self {
        let clip = (self.to_screen * r).intersect(self.painter.clip_rect());
        Self { painter: self.painter.with_clip_rect(clip), to_screen: self.to_screen }
    }

    /// Whether any part of a graph-space rectangle is in view.
    pub fn sees(&self, r: Rect) -> bool {
        self.painter.clip_rect().intersects(self.to_screen * r)
    }

    /// Scales with the zoom, but never gets thinner than one physical pixel.
    fn stroke(&self, width: f32, color: Color32) -> Stroke {
        Stroke::new((width * self.zoom()).max(1.0 / self.painter.pixels_per_point()), color)
    }

    fn points(&self, pts: &[Pos2]) -> Vec<Pos2> {
        pts.iter().map(|p| self.to_screen * *p).collect()
    }

    pub fn fill(&self, r: Rect, radii: Radii, color: Color32) {
        let mut pts = outline(r, radii);
        pts.pop(); // closed shape: the last point repeats the first
        self.painter.add(Shape::convex_polygon(self.points(&pts), color, Stroke::NONE));
    }

    /// Outline whose line is centered on the edge of `r`.
    pub fn frame(&self, r: Rect, radii: Radii, width: f32, color: Color32) {
        let mut pts = outline(r, radii);
        pts.pop();
        self.painter.add(Shape::closed_line(self.points(&pts), self.stroke(width, color)));
    }

    pub fn line(&self, pts: &[Pos2], width: f32, color: Color32) {
        self.painter.add(Shape::line(self.points(pts), self.stroke(width, color)));
    }

    /// Dashes are laid out in graph units, so their number does not change with the zoom.
    pub fn dashed(&self, pts: &[Pos2], width: f32, color: Color32, dash: f32, gap: f32) {
        for d in dashes(pts, dash, gap) {
            self.line(&d, width, color);
        }
    }

    pub fn dot(&self, c: Pos2, radius: f32, color: Color32) {
        self.painter.circle_filled(self.to_screen * c, (radius * self.zoom()).max(1.5), color);
    }

    /// A 10-unit role or socket glyph.
    pub fn glyph(&self, g: Glyph, at: Pos2, color: Color32) {
        let r = Rect::from_center_size(at, Vec2::splat(10.0));
        match g {
            Glyph::Square => self.fill(r, [0.0; 4], color),
            Glyph::Open => self.frame(r.shrink(0.5), [0.0; 4], 1.0, color),
            Glyph::Merged => {
                self.frame(r.shrink(0.5), [0.0; 4], 1.0, color);
                self.fill(r.shrink(2.5), [0.0; 4], color);
            }
            // The round and pointed glyphs are paths already.
            _ => theme::glyph(&self.painter, g, self.to_screen * at, 10.0 * self.zoom(), color),
        }
    }

    /// Returns the text's rectangle in graph units. It does not depend on the zoom.
    pub fn text(&self, at: Pos2, align: Align2, text: &str, font: FontId, color: Color32) -> Rect {
        let size = font.size;
        let layout = |size| self.painter.layout_no_wrap(text.to_owned(), FontId { size, ..font.clone() }, color);
        let base = layout(size);
        // Whole graph units, so text lands on whole pixels at 1:1.
        let min = align.anchor_size(at, base.size()).min.round();
        let bounds = Rect::from_min_size(min, base.size());
        if !self.sees(bounds) || base.size().x <= 0.0 {
            return bounds;
        }
        // Rasterize at a few fixed sizes and scale the rest of the way. Text then grows smoothly
        // and the font atlas does not collect a new set of glyphs for every zoom step.
        let z = self.zoom();
        let step = (z.log2() * 4.0 - 1e-3).ceil() / 4.0;
        let raster = layout(size * step.exp2());
        let scale = base.size().x * z / raster.size().x;

        let mut shape = TextShape::new(Pos2::ZERO, raster, color);
        shape.transform(TSTransform::from_scaling(scale));
        // The tessellator rounds `pos` to a pixel, so carry the fraction in the rows instead.
        let exact = self.to_screen * min;
        shape.pos = exact.round_to_pixels(self.painter.pixels_per_point());
        for row in &mut Arc::make_mut(&mut shape.galley).rows {
            row.pos += exact - shape.pos;
        }
        self.painter.add(shape);
        bounds
    }
}

pub fn outline(r: Rect, [tl, tr, br, bl]: Radii) -> Vec<Pos2> {
    let top = pos2(r.center().x, r.top());
    let corners = [(r.right_top(), tr), (r.right_bottom(), br), (r.left_bottom(), bl), (r.left_top(), tl)];
    let mut pts = vec![(top, 0.0)];
    pts.extend(corners);
    pts.push((top, 0.0));
    round_path(&pts)
}

pub fn round_corners(pts: &[Pos2], radius: f32) -> Vec<Pos2> {
    round_path(&pts.iter().map(|p| (*p, radius)).collect::<Vec<_>>())
}

fn round_path(pts: &[(Pos2, f32)]) -> Vec<Pos2> {
    let mut out = vec![pts[0].0];
    for q in pts.windows(3) {
        let (prev, (corner, radius), next) = (q[0].0, q[1], q[2].0);
        let (u, v): (Vec2, Vec2) = (prev - corner, next - corner);
        let r = radius.min(u.length() * 0.5).min(v.length() * 0.5);
        if r <= 0.0 {
            out.push(corner);
            continue;
        }
        let (a, b) = (corner + u.normalized() * r, corner + v.normalized() * r);
        for i in 0..=6 {
            let t = i as f32 / 6.0;
            out.push(a.lerp(corner, t).lerp(corner.lerp(b, t), t));
        }
    }
    out.push(pts[pts.len() - 1].0);
    out
}

/// Cuts a path into dashes that follow its corners.
fn dashes(pts: &[Pos2], dash: f32, gap: f32) -> Vec<Vec<Pos2>> {
    let mut out = vec![];
    let mut current = vec![pts[0]];
    let (mut on, mut left) = (true, dash);
    for q in pts.windows(2) {
        let (mut a, b) = (q[0], q[1]);
        while a.distance(b) > left {
            a += (b - a).normalized() * left;
            if on {
                current.push(a);
                out.push(std::mem::take(&mut current));
            } else {
                current = vec![a];
            }
            on = !on;
            left = if on { dash } else { gap };
        }
        left -= a.distance(b);
        if on && a != b {
            current.push(b);
        }
    }
    if on && current.len() > 1 {
        out.push(current);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashes_have_the_requested_length_and_gap() {
        let d = dashes(&[pos2(0.0, 0.0), pos2(20.0, 0.0)], 5.0, 4.0);
        let spans: Vec<(f32, f32)> = d.iter().map(|d| (d[0].x, d[d.len() - 1].x)).collect();
        assert_eq!(spans, [(0.0, 5.0), (9.0, 14.0), (18.0, 20.0)]);
        // Around a corner the dash bends and keeps its length.
        let d = dashes(&[pos2(0.0, 0.0), pos2(3.0, 0.0), pos2(3.0, 9.0)], 5.0, 4.0);
        assert_eq!(d[0], [pos2(0.0, 0.0), pos2(3.0, 0.0), pos2(3.0, 2.0)]);
    }
}
