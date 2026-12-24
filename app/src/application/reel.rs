//! The pictures of a Process Reel Export node: their names, the text on them, and the one with all of them.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::epaint::text::{Fonts, LayoutJob, TextOptions};
use egui::{Color32, ColorImage, FontDefinitions, FontFamily, FontId};

use crate::application::graph::doc::{Doc, Kind, Node, NodeId, plain};
use crate::application::params::{Value, in_name};
use crate::nodes::io::reel::*;

/// One picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// The node that it shows, in the flat graph.
    pub node: NodeId,
    /// What the user calls that node.
    pub name: String,
    /// What to write onto the picture.
    pub text: String,
    pub linear: Option<bool>,
}

/// The name of what comes in at an input. Dots only lead there.
pub fn source_name(doc: &Doc, n: &Node, input: usize) -> Option<String> {
    let (mut from, mut out) = n.source(input)?;
    let mut node = doc.nodes.get(&from)?;
    while node.kind == Kind::Dot
        && let Some(next) = node.source(0)
    {
        (from, out) = next;
        node = doc.nodes.get(&from)?;
    }
    // The number that the app gave it says nothing when it is the only one.
    let twin = |(i, n): (&NodeId, &Arc<Node>)| *i != from && n.kind == node.kind;
    let name = if node.is_numbered() && !doc.nodes.iter().any(twin) { node.kind.name() } else { &node.name };
    let part = node.outputs().get(out).filter(|_| out > 0).map_or(String::new(), |o| format!(" {o}"));
    Some(format!("{name}{part}"))
}

/// The steps of a node: the inputs that have a wire. `node` is the number of an input's source in the flat graph.
pub fn steps(doc: &Doc, n: &Node, look: &dyn Fn(usize) -> Option<(NodeId, Option<bool>)>) -> Vec<Step> {
    let mut all: Vec<Step> = vec![];
    for i in 0..n.inputs.len() {
        let Some((name, (node, linear))) = source_name(doc, n, i).zip(look(i)) else { continue };
        let own = match n.params.get(TEXTS + i) {
            Some(Value::Expr(s)) if !s.trim().is_empty() => s.trim().to_owned(),
            _ => name.clone(),
        };
        let text = if n.choice(NUMBERS) == 1 { format!("{} · {own}", all.len() + 1) } else { own };
        all.push(Step { node, name, text, linear });
    }
    all
}

/// The names of the files, and last that of the reel if there is one.
pub fn names(n: &Node, steps: &[Step]) -> Vec<String> {
    let end = ["jpg", "png"][n.choice(FORMAT)];
    let clean = |s: &str| plain(s).chars().filter(|c| in_name(*c)).collect::<String>();
    let one = |(i, s): (usize, &Step)| format!("{:02}_{}.{end}", i + 1, clean(&s.name));
    let reel = (n.choice(REEL) > 0 && !steps.is_empty()).then(|| format!("reel.{end}"));
    steps.iter().enumerate().map(one).chain(reel).collect()
}

/// Places in a folder where there are no files yet. All of one export get the same number.
pub fn free(folder: &Path, names: &[String]) -> Vec<PathBuf> {
    let numbered = |k: usize| -> Vec<PathBuf> {
        let one = |name: &String| match name.rsplit_once('.') {
            Some((stem, end)) if k > 1 => folder.join(format!("{stem}_{k}.{end}")),
            _ => folder.join(name),
        };
        names.iter().map(one).collect()
    };
    (1..).map(numbered).find(|all| all.iter().all(|p| !p.exists())).expect("there is always a next number")
}

/// Writes onto pictures. It only knows the font of the app, so a text looks the same on every computer.
pub struct Pen(Fonts);

impl Pen {
    pub fn new() -> Self {
        let mut fonts = FontDefinitions::empty();
        fonts.font_data.insert("own".into(), crate::application::ui::theme::roboto(500.0).into());
        for family in [FontFamily::Monospace, FontFamily::Proportional] {
            fonts.families.insert(family, vec!["own".into()]);
        }
        Self(Fonts::new(TextOptions::default(), fonts))
    }

    /// One line in a corner, white with a soft shadow. `percent` is the size of the letters, of the picture's
    /// height, and `corner` an option of the node. A text that is too long ends in dots.
    pub fn write(&mut self, img: &mut ColorImage, text: &str, percent: f32, corner: usize) {
        let [w, h] = img.resolution();
        // Small enough for the line and its margins, whatever the picture.
        let px = (h as f32 * percent / 100.0).max(9.0).min(h as f32 / 2.6).round().max(1.0);
        let margin = (px * 0.6).round();
        let mut job = LayoutJob::simple_singleline(text.into(), FontId::new(px, FontFamily::Monospace), Color32::WHITE);
        job.wrap.max_width = (w as f32 - 2.0 * margin).max(1.0);
        (job.wrap.max_rows, job.wrap.break_anywhere) = (1, true);
        let line = self.0.layout_uncached(1.0, Arc::new(job));
        let atlas = self.0.image();
        let size = line.size();
        let left = if matches!(corner, 0 | 2) { margin } else { w as f32 - margin - size.x };
        let top = if corner >= 2 { margin } else { h as f32 - margin - size.y };

        // How much of each pixel the letters cover.
        let mut ink = vec![0.0f32; w * h];
        let [mut x0, mut y0, mut x1, mut y1] = [w, h, 0, 0];
        for row in &line.rows {
            for g in row.row.glyphs.iter().filter(|g| !g.uv_rect.is_nothing()) {
                let at = egui::pos2(left, top) + row.pos.to_vec2() + g.pos.to_vec2() + g.uv_rect.offset;
                let (x, y) = (at.x.round() as i64, at.y.round() as i64);
                let [from, to] = [g.uv_rect.min, g.uv_rect.max];
                for v in from[1]..to[1] {
                    for u in from[0]..to[0] {
                        let (px, py) = (x + (u - from[0]) as i64, y + (v - from[1]) as i64);
                        if px < 0 || py < 0 || px >= w as i64 || py >= h as i64 {
                            continue;
                        }
                        let (px, py) = (px as usize, py as usize);
                        let a = atlas.pixels()[v as usize * atlas.resolution()[0] + u as usize].a() as f32 / 255.0;
                        ink[py * w + px] = ink[py * w + px].max(a);
                        (x0, y0, x1, y1) = (x0.min(px), y0.min(py), x1.max(px + 1), y1.max(py + 1));
                    }
                }
            }
        }
        if x0 >= x1 {
            return;
        }
        let r = (px / 8.0).round().max(1.0) as usize;
        let [x0, y0] = [x0.saturating_sub(2 * r), y0.saturating_sub(2 * r)];
        let [x1, y1] = [(x1 + 2 * r).min(w), (y1 + 2 * r).min(h)];
        let (rw, rh) = (x1 - x0, y1 - y0);
        let part: Vec<f32> = (y0..y1).flat_map(|y| ink[y * w + x0..y * w + x1].iter().copied()).collect();
        let shadow = blur(&blur(&part, rw, rh, r), rw, rh, r);
        for y in 0..rh {
            for x in 0..rw {
                let p = &mut img.pixels_mut()[(y + y0) * w + x + x0];
                let (ink, dark) = (part[y * rw + x], 1.0 - 0.75 * (2.5 * shadow[y * rw + x]).min(1.0));
                let mix = |v: u8| (v as f32 * dark * (1.0 - ink) + 255.0 * ink).round() as u8;
                *p = Color32::from_rgb(mix(p.r()), mix(p.g()), mix(p.b()));
            }
        }
    }
}

/// The mean of each square with `r` pixels to every side. Outside there is nothing.
fn blur(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let n = (2 * r + 1) as f32;
    let rows: Vec<f32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            v[y * w + x.saturating_sub(r)..y * w + (x + r + 1).min(w)].iter().sum::<f32>() / n
        })
        .collect();
    let mean = |i: usize| {
        let (x, y) = (i % w, i / w);
        (y.saturating_sub(r)..(y + r + 1).min(h)).map(|y| rows[y * w + x]).sum::<f32>() / n
    };
    (0..w * h).map(mean).collect()
}

/// All pictures in one, in a row or a grid, each in the middle of its place.
pub fn sheet(all: &[ColorImage], grid: bool) -> ColorImage {
    let columns = if grid { (all.len() as f32).sqrt().ceil() as usize } else { all.len() }.max(1);
    let most = |k: usize| all.iter().map(|p| p.resolution()[k]).max().unwrap_or(1);
    let cell = [most(0), most(1)];
    let gap = (cell[0].max(cell[1]) / 64).max(4);
    let lines = all.len().div_ceil(columns).max(1);
    let size = [columns * (cell[0] + gap) + gap, lines * (cell[1] + gap) + gap];
    let mut out = ColorImage::filled(size, Color32::from_gray(24));
    for (i, p) in all.iter().enumerate() {
        let at = [i % columns, i / columns];
        let [x, y] = [0, 1].map(|k| gap + at[k] * (cell[k] + gap) + (cell[k] - p.resolution()[k]) / 2);
        for (row, from) in p.pixels().chunks_exact(p.resolution()[0]).enumerate() {
            let start = (y + row) * size[0] + x;
            out.pixels_mut()[start..start + from.len()].copy_from_slice(from);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_gets_the_size_that_was_asked_for() {
        use crate::application::io::image_io::Planes;
        let ramp = (0..700 * 451).map(|i| (i % 700) as f32 / 699.0).collect();
        let p = Planes { size: [700, 451], data: vec![ramp], depth: "32F" };
        for (side, size) in [(512, [512, 330]), (128, [128, 82]), (2048, [700, 451])] {
            let got = p.fitted(side);
            assert_eq!((got.size, got.data[0].len()), (size, (size[0] * size[1]) as usize));
            let mean = got.data[0].iter().sum::<f32>() / got.data[0].len() as f32;
            assert!((mean - 0.5).abs() < 1e-3, "{mean}");
            assert!(got.data[0][..size[0] as usize].windows(2).all(|v| v[0] < v[1]));
        }
    }

    /// The rectangle around what changed: left, top, right, bottom.
    fn touched(size: [usize; 2], text: &str, percent: f32, corner: usize) -> [usize; 4] {
        let grey = Color32::from_gray(128);
        let mut img = ColorImage::filled(size, grey);
        Pen::new().write(&mut img, text, percent, corner);
        let bright = |i: &usize| img.pixels()[*i].r() > 200;
        let all: Vec<[usize; 2]> = (0..img.pixels().len()).filter(bright).map(|i| [i % size[0], i / size[0]]).collect();
        assert!(!all.is_empty(), "no text on {size:?} at {percent}");
        assert!(img.pixels().iter().any(|p| p.r() < 100), "no shadow");
        let ends = |k: usize| (all.iter().map(|p| p[k]).min().unwrap(), all.iter().map(|p| p[k]).max().unwrap());
        let ((l, r), (t, b)) = (ends(0), ends(1));
        [l, t, r, b]
    }

    #[test]
    fn a_text_stays_in_its_corner() {
        for size in [[128, 85], [85, 128], [128, 24], [512, 341]] {
            for percent in [2.0, 5.0, 10.0] {
                for corner in 0..4 {
                    let [l, t, r, b] = touched(size, "1 · Ag", percent, corner);
                    assert!(l > 0 && t > 0 && r < size[0] - 1 && b < size[1] - 1, "{size:?} {percent} {corner}");
                    let middle = [l + r, t + b];
                    // A strip has no room for two corners above each other.
                    let tall = size[1] > 60;
                    assert!(!tall || (middle[1] < size[1]) == (corner >= 2), "{size:?} {percent} {corner}");
                    if size[0] > 200 {
                        assert_eq!(middle[0] < size[0], corner % 2 == 0);
                    }
                }
            }
        }
        let [l, _, r, _] = touched([128, 85], &"a long name ".repeat(9), 10.0, 1);
        assert!(l > 0 && r < 127, "a long text is cut");
    }

    #[test]
    fn a_sheet_has_every_picture() {
        let one = |v, size| ColorImage::filled(size, Color32::from_gray(v));
        let all = [one(50, [64, 40]), one(100, [40, 64]), one(150, [64, 40])];
        for (grid, size) in [(false, [208, 72]), (true, [140, 140])] {
            let s = sheet(&all, grid);
            assert_eq!(s.resolution(), size);
            for p in &all {
                assert_eq!(s.pixels().iter().filter(|v| **v == p.pixels()[0]).count(), 64 * 40);
            }
        }
    }
}
