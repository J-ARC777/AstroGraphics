//! What the nodes of `nodes.rs` do to pixels: numbers for the shaders in `kernels.wgsl` and `filters.wgsl`,
//! written from published formulas.
use crate::application::engine::{Kernel, curve_at, gaussian, slopes};
use crate::application::graph::doc::{Kind, Node, Value};
use crate::application::io::image_io::Planes;

/// Functions of the `color` op, in the shader's order.
#[derive(Clone, Copy)]
enum Fun {
    Levels,
    Matrix,
    Saturation,
    Hsl,
    HueCurves,
    Balance,
    RemoveGreen,
    Vignette,
    Noise,
    Depth,
    Shift,
    Background,
    Linear,
    Radial,
    ColorRange,
    Extract,
}

/// Whether a node does nothing to an image without colors.
pub fn only_color(k: Kind) -> bool {
    use Kind::*;
    matches!(
        k,
        WhiteBalance | Mixer | BlackWhite | Saturation | Hsl | HueCurves | ColorBalance | RemoveGreen | Neutralize
    )
}

/// Entries in each table of Hue Curves.
const HUES: usize = 96;

/// Numbers for the `color` op of a node, at a size that was halved until a pixel is `scale` wide.
/// `None` when it would change nothing.
pub fn color(n: &Node, scale: f32, full: [u32; 2]) -> Option<Vec<f32>> {
    let all: Vec<f32> = (0..n.params.len()).map(|i| if let Value::Float(v) = n.params[i] { v } else { 0.0 }).collect();
    let p = |i: usize| all[i];
    let pick = |i: usize| n.choice(i) as f32;
    let aspect = full[0] as f32 / full[1] as f32;
    let (fun, args) = match n.kind {
        Kind::Levels => {
            let neutral = all == [0.0, 1.0, 1.0, 0.0, 1.0];
            let args = vec![p(0), 1.0 / (p(2) - p(0)).max(1e-6), 1.0 / p(1), p(3), p(4) - p(3)];
            (!neutral).then_some((Fun::Levels, args))?
        }
        Kind::WhiteBalance => {
            // One step of 100 is a stop between red and blue, or half a stop of green.
            let (t, g) = (p(0) / 200.0, p(1) / 200.0);
            let gains = [t.exp2() * p(2), (-g).exp2() * p(3), (-t).exp2() * p(4)];
            let grey = gains[0] * 0.2126 + gains[1] * 0.7152 + gains[2] * 0.0722;
            let [r, g, b] = gains.map(|v| v / grey); // grey keeps its brightness
            (gains != [1.0; 3]).then_some((Fun::Matrix, vec![r, 0.0, 0.0, 0.0, g, 0.0, 0.0, 0.0, b]))?
        }
        Kind::Mixer => {
            let same = all == [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
            (!same).then(|| (Fun::Matrix, all.clone()))?
        }
        Kind::BlackWhite => (Fun::Matrix, [p(0), p(1), p(2)].repeat(3)),
        Kind::Invert => (Fun::Levels, vec![0.0, 1.0, 1.0, 1.0, -1.0]),
        Kind::Saturation => (all != [1.0, 0.0]).then_some((Fun::Saturation, vec![p(0), p(1)]))?,
        Kind::Hsl => {
            let a = p(0).to_radians();
            (all != [0.0; 3]).then(|| (Fun::Hsl, vec![a.cos(), a.sin(), 1.0 + p(1), p(2).exp2()]))?
        }
        Kind::HueCurves => {
            let mut args = vec![];
            for v in &n.params {
                let Value::Curve(points) = v else { return None };
                args.extend(hue_table(points));
            }
            args.iter().any(|v| *v != 0.0).then_some((Fun::HueCurves, args))?
        }
        Kind::ColorBalance => {
            let neutral = all == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];
            let mut args = all.clone();
            args[3..6].iter_mut().for_each(|g| *g = 1.0 / *g);
            (!neutral).then_some((Fun::Balance, args))?
        }
        Kind::RemoveGreen => (p(0) > 0.0).then(|| (Fun::RemoveGreen, vec![p(0), pick(1), pick(2), 1.0 - pick(3)]))?,
        Kind::Vignette => {
            let args = vec![p(0), p(1), p(1) + p(2), p(3), p(4), aspect];
            (p(0) != 0.0).then_some((Fun::Vignette, args))?
        }
        // Halving an image averages its grain away at this rate.
        Kind::AddNoise => (p(0) > 0.0).then(|| (Fun::Noise, vec![p(0) / scale, pick(1), pick(2), p(3), scale]))?,
        Kind::BitDepth => (Fun::Depth, vec![p(0).exp2() - 1.0, pick(1)]),
        Kind::LinearGradient => {
            let d = [(p(2) - p(0)) * aspect, p(3) - p(1)];
            let len = (d[0] * d[0] + d[1] * d[1]).max(1e-8);
            (Fun::Linear, vec![p(0), p(1), d[0] / len, d[1] / len, aspect, pick(4)])
        }
        Kind::RadialGradient => {
            // The width counts in image heights too, so that equal numbers make a circle.
            (Fun::Radial, vec![p(0), p(1), aspect / p(2), 1.0 / p(3), p(4), pick(5)])
        }
        Kind::ColorRange => (Fun::ColorRange, vec![p(0) / 360.0, p(1) / 720.0, p(2) / 360.0, p(3), pick(4)]),
        Kind::Extract => (Fun::Extract, vec![pick(0)]),
        _ => unreachable!("not a pixel op of this kind"),
    };
    Some([fun as u32 as f32].into_iter().chain(args).collect())
}

/// A curve over the hue circle as a table. The points give 0 to 1, and one half changes nothing.
fn hue_table(points: &[[f32; 2]]) -> Vec<f32> {
    (0..HUES).map(|i| hue_at(points, i as f32 / HUES as f32) * 2.0 - 1.0).collect()
}

/// A curve that goes around the hue circle: what leaves at 1 comes in at 0.
pub fn hue_at(points: &[[f32; 2]], x: f32) -> f32 {
    if points.iter().all(|p| p[1] == points[0][1]) {
        return points[0][1];
    }
    // The ends are one place on the circle, so a point on each would be one too many.
    let (first, last) = (points[0], points[points.len() - 1]);
    let inner = if last[0] - first[0] > 0.999 { &points[..points.len() - 1] } else { points };
    let turn = |by: f32| inner.iter().map(move |p| [p[0] + by, p[1]]);
    let round: Vec<_> = turn(-1.0).chain(turn(0.0)).chain(turn(1.0)).collect();
    curve_at(&round, &slopes(&round), x)
}

/// What a look at the whole image found.
#[derive(Debug)]
pub struct Measured {
    /// Middle value of each channel.
    pub median: Vec<f32>,
    /// Spread of the noise of each channel, at the size it was measured.
    pub noise: Vec<f32>,
    /// A small copy of the image.
    pub small: Planes,
}

pub fn median(v: &mut [f32]) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mid = v.len() / 2;
    *v.select_nth_unstable_by(mid, f32::total_cmp).1
}

/// Numbers for the `color` op of a node that needs a look at the whole image first, and a note about it.
pub fn measured(n: &Node, m: &Measured) -> (Vec<f32>, Option<String>) {
    let three = |v: &[f32]| [0, 1, 2].map(|i| v[i.min(v.len() - 1)]);
    if n.kind == Kind::Neutralize {
        let sky = three(&m.median);
        let goal = match n.choice(0) {
            0 => (sky[0] + sky[1] + sky[2]) / 3.0,
            _ => sky.into_iter().fold(f32::MAX, f32::min),
        };
        let args = [Fun::Shift as u32 as f32].into_iter().chain(sky.map(|s| goal - s));
        return (args.collect(), None);
    }
    let sky = background(n, &m.small);
    let mean = sky.planes.iter().map(|p| p.iter().sum::<f32>() / p.len() as f32);
    let mean = three(&mean.collect::<Vec<_>>());
    let mut args = vec![Fun::Background as u32 as f32, n.choice(5) as f32, n.choice(6) as f32];
    args.extend(mean);
    args.push(GRID as f32);
    (0..3).for_each(|c| args.extend(&sky.planes[c.min(sky.planes.len() - 1)]));
    (args, Some(format!("{} of {} samples used", sky.used, sky.all)))
}

/// Points on each side of the grid that describes a background.
const GRID: usize = 33;

struct Sky {
    planes: Vec<Vec<f32>>,
    used: usize,
    all: usize,
}

/// Fits a smooth surface to the dark places of an image.
///
/// The middle value of each tile stands for it, so that stars do not count. Tiles that are much brighter than
/// the surface belong to an object: they are left out, and the surface is fitted again.
fn background(n: &Node, img: &Planes) -> Sky {
    let [w, h] = img.size.map(|v| v as usize);
    let across = (n.float(2) as usize).min(w.min(h).max(2));
    let cell = (w.max(h) as f32 / across as f32).max(1.0);
    let count = [w, h].map(|v| ((v as f32 / cell).round() as usize).max(2).min(v));
    let mut places = vec![];
    let mut values = vec![vec![]; img.data.len()];
    for y in 0..count[1] {
        for x in 0..count[0] {
            let span = |i: usize, k: usize, size: usize| [i * size / k, ((i + 1) * size / k).max(i * size / k + 1)];
            let ([x0, x1], [y0, y1]) = (span(x, count[0], w), span(y, count[1], h));
            // From -1 to 1 over the whole image.
            let at = |a: usize, b: usize, size: usize| (a + b) as f64 / size as f64 - 1.0;
            places.push([at(x0, x1, w), at(y0, y1, h)]);
            for (plane, out) in img.data.iter().zip(&mut values) {
                let mut tile: Vec<f32> = (y0..y1).flat_map(|y| plane[y * w + x0..y * w + x1].iter().copied()).collect();
                out.push(median(&mut tile) as f64);
            }
        }
    }
    let all = places.len();
    // All channels use the same tiles, or the colors of an object would end up in the sky.
    let grey: Vec<f64> = (0..all).map(|i| values.iter().map(|v| v[i]).sum::<f64>() / values.len() as f64).collect();
    let limit = n.float(3) as f64;
    let spread = |of: &[f64]| {
        let mut v: Vec<f32> = of.iter().map(|v| *v as f32).collect();
        let mid = median(&mut v);
        v.iter_mut().for_each(|x| *x = (*x - mid).abs());
        (mid as f64, (median(&mut v) as f64 * 1.4826).max(1e-9))
    };
    let mut keep: Vec<usize> = (0..all).collect();
    // First against a plain, stiff surface, because the final one could bend around an object.
    for _ in 0..6 {
        let near = |i: &usize| (places[*i], grey[*i]);
        let fit = polynomial(&keep.iter().map(near).collect::<Vec<_>>(), 2.min(n.float(1) as usize));
        let off: Vec<f64> = (0..all).map(|i| grey[i] - fit(places[i])).collect();
        let (mid, s) = spread(&keep.iter().map(|i| off[*i]).collect::<Vec<_>>());
        let next: Vec<usize> =
            (0..all).filter(|i| off[*i] - mid <= limit * s && off[*i] - mid >= -4.0 * limit * s).collect();
        if next.len() < (all / 5).max(8).min(all) || next == keep {
            break;
        }
        keep = next;
    }
    let planes = values.iter().map(|v| {
        let points: Vec<_> = keep.iter().map(|i| (places[*i], v[*i])).collect();
        let surface: Box<dyn Fn([f64; 2]) -> f64> = if n.choice(0) == 0 {
            Box::new(polynomial(&points, n.float(1) as usize))
        } else {
            Box::new(spline(&points, n.float(4) as f64))
        };
        let at = |i: usize| i as f64 / (GRID - 1) as f64 * 2.0 - 1.0;
        (0..GRID * GRID).map(|i| surface([at(i % GRID), at(i / GRID)]) as f32).collect()
    });
    Sky { planes: planes.collect(), used: keep.len(), all }
}

/// Solves a system of linear equations in place (Gauss, with the largest pivot).
fn solve(a: &mut [Vec<f64>], b: &mut [f64]) -> Vec<f64> {
    let n = b.len();
    for i in 0..n {
        let best = (i..n).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs())).unwrap();
        a.swap(i, best);
        b.swap(i, best);
        if a[i][i].abs() < 1e-14 {
            continue; // nothing is known about this one: it stays 0
        }
        for r in i + 1..n {
            let f = a[r][i] / a[i][i];
            if f != 0.0 {
                let (upper, lower) = a.split_at_mut(r);
                lower[0][i..].iter_mut().zip(&upper[i][i..]).for_each(|(x, y)| *x -= f * y);
                b[r] -= f * b[i];
            }
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let rest: f64 = (i + 1..n).map(|k| a[i][k] * x[k]).sum();
        x[i] = if a[i][i].abs() < 1e-14 { 0.0 } else { (b[i] - rest) / a[i][i] };
    }
    x
}

/// Least squares with all products of powers of x and y up to `degree`.
fn polynomial(points: &[([f64; 2], f64)], degree: usize) -> impl Fn([f64; 2]) -> f64 + use<> {
    // Legendre polynomials stay apart, where plain powers would look alike to the solver.
    let terms = move |[x, y]: [f64; 2]| {
        let line = |v: f64| {
            let mut p = vec![1.0, v];
            (2..=degree)
                .for_each(|k| p.push(((2 * k - 1) as f64 * v * p[k - 1] - (k - 1) as f64 * p[k - 2]) / k as f64));
            p
        };
        let (x, y) = (line(x), line(y));
        (0..=degree).flat_map(|i| (0..=degree - i).map(move |j| [i, j])).map(|[i, j]| x[i] * y[j]).collect::<Vec<f64>>()
    };
    let n = (degree + 1) * (degree + 2) / 2;
    let (mut a, mut b) = (vec![vec![0.0; n]; n], vec![0.0; n]);
    for (p, v) in points {
        let t = terms(*p);
        for i in 0..n {
            (0..n).for_each(|j| a[i][j] += t[i] * t[j]);
            b[i] += t[i] * v;
        }
    }
    (0..n).for_each(|i| a[i][i] += 1e-9 * points.len() as f64); // few points must not make it swing
    let x = solve(&mut a, &mut b);
    move |p| terms(p).iter().zip(&x).map(|(t, x)| t * x).sum()
}

/// Thin plate spline (Duchon). `smooth` is how far it may miss its points.
fn spline(points: &[([f64; 2], f64)], smooth: f64) -> impl Fn([f64; 2]) -> f64 + use<> {
    // More points add little, and the time grows with the third power.
    let step = points.len().div_ceil(400);
    let points: Vec<_> = points.iter().copied().step_by(step.max(1)).collect();
    let bend = |[ax, ay]: [f64; 2], [bx, by]: [f64; 2]| {
        let r2 = (ax - bx).powi(2) + (ay - by).powi(2);
        if r2 < 1e-18 { 0.0 } else { r2 * r2.ln() * 0.5 }
    };
    let n = points.len();
    let (mut a, mut b) = (vec![vec![0.0; n + 3]; n + 3], vec![0.0; n + 3]);
    for i in 0..n {
        for j in 0..n {
            a[i][j] = bend(points[i].0, points[j].0);
        }
        a[i][i] += smooth.powi(3) * n as f64 * 0.1;
        for (k, v) in [1.0, points[i].0[0], points[i].0[1]].into_iter().enumerate() {
            (a[i][n + k], a[n + k][i]) = (v, v);
        }
        b[i] = points[i].1;
    }
    let x = solve(&mut a, &mut b);
    move |p| {
        let bends: f64 = points.iter().zip(&x).map(|(q, x)| x * bend(p, q.0)).sum();
        bends + x[n] + x[n + 1] * p[0] + x[n + 2] * p[1]
    }
}

/// One pass of a filter. It reads image `from` and, if it needs more, those in `with`. Image 0 is the
/// node's input, and pass number i makes image i + 1.
pub struct Pass {
    pub kernel: Kernel,
    pub args: Vec<f32>,
    pub from: usize,
    pub with: Vec<usize>,
    /// Texel reads per pixel and channel.
    pub cost: f32,
}

/// Functions of `combine_main`, in the shader's order.
#[derive(Clone, Copy)]
enum Join {
    Copy,
    Unsharp,
    HighPass,
    Glow,
    Tone,
    Local,
    Layer,
    Ratio,
    Product,
    Above,
}

#[derive(Default)]
struct Chain(Vec<Pass>);

impl Chain {
    fn add(&mut self, kernel: Kernel, args: Vec<f32>, from: usize, with: &[usize], cost: f32) -> usize {
        self.0.push(Pass { kernel, args, from, with: with.to_vec(), cost });
        self.0.len()
    }
    fn blur(&mut self, from: usize, weights: Vec<f32>) -> usize {
        let cost = weights.len() as f32 * 2.0;
        let mid = self.add(Kernel::BlurH, weights.clone(), from, &[], cost);
        self.add(Kernel::BlurV, weights, mid, &[], cost)
    }
    fn join(&mut self, f: Join, args: &[f32], from: usize, with: &[usize]) -> usize {
        let args = [f as u32 as f32].into_iter().chain(args.iter().copied()).collect();
        self.add(Kernel::Combine, args, from, with, 3.0 + with.len() as f32)
    }
    /// Smooths with gaps of `step` pixels between the five taps.
    fn atrous(&mut self, from: usize, step: f32) -> usize {
        let mid = self.add(Kernel::Atrous, vec![step, 0.0], from, &[], 5.0);
        self.add(Kernel::Atrous, vec![0.0, step], mid, &[], 5.0)
    }
}

/// How much of the noise of an image is left in each wavelet layer (B3 spline, two dimensions).
const LAYER_NOISE: [f32; 6] = [0.8908, 0.2007, 0.0856, 0.0413, 0.0205, 0.0103];

/// Whether [`passes`] wants to know the noise.
pub fn needs_noise(n: &Node) -> bool {
    match n.kind {
        Kind::Denoise | Kind::Deconvolve => true,
        Kind::Wavelets => n.float(5) > 0.0,
        _ => false,
    }
}

/// The passes of a node at this size. The last one gets the mix and the mask. Empty when nothing would change.
pub fn passes(n: &Node, scale: f32, noise: Option<&Measured>) -> Vec<Pass> {
    let p = |i: usize| n.float(i);
    let mut c = Chain::default();
    let mono = noise.is_some_and(|m| m.noise.len() == 1);
    let noise = noise.map_or([0.0; 3], |m| [0, 1, 2].map(|i| m.noise[i.min(m.noise.len() - 1)]));
    match n.kind {
        Kind::BoxBlur => {
            // The ends count in part, so that the radius moves smoothly at every size.
            let r = p(0) / scale;
            let whole = r.floor();
            let mut w = vec![1.0; whole as usize + 1];
            w.push(r - whole);
            let sum = 1.0 + 2.0 * r;
            w.iter_mut().for_each(|v| *v /= sum);
            if r > 0.0 {
                let a = c.blur(0, w);
                c.join(Join::Copy, &[], a, &[]);
            }
        }
        Kind::MotionBlur => {
            let half = p(0) / scale / 2.0;
            let a = p(1).to_radians();
            let steps = half.ceil().max(1.0);
            if half > 0.0 {
                let args = vec![a.cos() * half / steps, -a.sin() * half / steps, steps];
                let a = c.add(Kernel::Motion, args, 0, &[], (steps * 2.0 + 1.0) * 4.0);
                c.join(Join::Copy, &[], a, &[]);
            }
        }
        Kind::SurfaceBlur => {
            let s = (p(0) / scale).max(0.3);
            let r = (s * 2.0).ceil();
            let a =
                c.add(Kernel::Bilateral, vec![r, 0.5 / (s * s), 0.5 / (p(1) * p(1))], 0, &[], (2.0 * r + 1.0).powi(2));
            c.join(Join::Copy, &[], a, &[]);
        }
        Kind::Minimum | Kind::Maximum => {
            let sign = if n.kind == Kind::Maximum { 1.0 } else { -1.0 };
            let mut at = 0;
            for (dir, reach) in octagon((p(0) / scale).round()) {
                at = c.add(Kernel::Line, vec![dir[0], dir[1], reach, sign], at, &[], reach * 2.0 + 1.0);
            }
            if at > 0 {
                c.join(Join::Copy, &[], at, &[]);
            }
        }
        Kind::Median => {
            // Hot pixels are gone from a halved image anyway.
            let r = (p(0) / scale).round();
            if r >= 1.0 {
                let count = (2.0 * r + 1.0).powi(2);
                let a = c.add(Kernel::Median, vec![r], 0, &[], count * count * 0.2);
                c.join(Join::Copy, &[], a, &[]);
            }
        }
        Kind::Unsharp => {
            if p(1) > 0.0 {
                let a = c.blur(0, gaussian(p(0) / scale));
                c.join(Join::Unsharp, &[p(1), p(2)], a, &[]);
            }
        }
        Kind::HighPass => {
            let a = c.blur(0, gaussian(p(0) / scale));
            c.join(Join::HighPass, &[p(1)], a, &[]);
        }
        Kind::Glow => {
            if p(1) > 0.0 {
                // Soft light needs the whole image, or it would darken what is below the limit.
                let a = if n.choice(3) == 2 { 0 } else { c.join(Join::Above, &[p(2)], 0, &[]) };
                let a = c.blur(a, gaussian(p(0) / scale));
                c.join(Join::Glow, &[p(1), n.choice(3) as f32], a, &[]);
            }
        }
        Kind::ShadowsHighlights => {
            if p(0) != 0.0 || p(1) != 0.0 {
                let a = c.blur(0, gaussian(p(2) / scale));
                c.join(Join::Tone, &[p(0), p(1)], a, &[]);
            }
        }
        Kind::LocalContrast => {
            if p(0) != 0.0 {
                let a = c.blur(0, gaussian(p(1) / scale));
                c.join(Join::Local, &[p(0), 1.0 - n.choice(2) as f32], a, &[]);
            }
        }
        Kind::Wavelets | Kind::Denoise => {
            let sharpen = n.kind == Kind::Wavelets;
            let layers = if sharpen { 5 } else { p(2) as usize };
            // The last size, and the result so far.
            let (mut at, mut sum) = (0, 0);
            for i in 0..layers {
                let step = (1 << i) as f32 / scale;
                if step < 1.0 {
                    continue; // smaller than a pixel here
                }
                let rest = if sharpen { (i + 1..layers).any(|k| p(k) != 0.0) } else { true };
                let gain = if sharpen { 1.0 + p(i) } else { 1.0 };
                let (bright, color) = if sharpen { (p(5), p(5)) } else { (p(0), p(1)) };
                if sharpen && gain == 1.0 && !rest {
                    break;
                }
                let next = c.atrous(at, step.round());
                if gain != 1.0 || !sharpen && (bright > 0.0 || color > 0.0) {
                    // The noise was measured at this size, so count layers from here.
                    let left = LAYER_NOISE[step.log2().round() as usize];
                    let grey = (noise[0].powi(2) + noise[1].powi(2) + noise[2].powi(2)).sqrt() / 3.0;
                    let grey = if mono { noise[0] } else { grey };
                    let args =
                        [gain, bright * left * grey, color * left, noise[0], noise[1], noise[2], sharpen as u32 as f32];
                    sum = c.join(Join::Layer, &args, sum, &[at, next]);
                }
                at = next;
            }
            c.0.truncate(sum); // nothing needs what came after the last join
        }
        Kind::Deconvolve => {
            // From the full width at half height to the spread of the bell curve.
            let sigma = p(0) / 2.3548 / scale;
            if sigma >= 0.25 {
                let w = gaussian(sigma);
                let mut at = 0;
                for _ in 0..p(1) as usize {
                    let blurred = c.blur(at, w.clone());
                    let t = noise.map(|s| s * p(2));
                    let ratio = c.join(Join::Ratio, &t, blurred, &[]);
                    let back = c.blur(ratio, w.clone());
                    at = c.join(Join::Product, &[], back, &[at]);
                }
            }
        }
        _ => unreachable!("not made of passes"),
    }
    c.0
}

/// Lines in four directions, one after the other, reach an octagon, which is nearly round.
pub fn octagon(reach: f32) -> impl Iterator<Item = ([f32; 2], f32)> {
    let slant = (reach.abs() * 0.2929).round();
    let straight = reach.abs() - 2.0 * slant;
    [([1.0, 0.0], straight), ([0.0, 1.0], straight), ([1.0, 1.0], slant), ([1.0, -1.0], slant)]
        .into_iter()
        .filter(|(_, r)| *r > 0.0)
}

/// How far a chain of passes looks sideways.
pub fn reach(passes: &[Pass]) -> u32 {
    let mut far = vec![0u32];
    for p in passes {
        let own = match p.kernel {
            Kernel::BlurH | Kernel::BlurV => p.args.len() as u32,
            Kernel::Atrous => (2.0 * (p.args[0] + p.args[1])) as u32,
            Kernel::Motion => p.args[2] as u32 + 2,
            Kernel::Line => p.args[2] as u32,
            Kernel::Bilateral | Kernel::Median => p.args[0] as u32,
            _ => 0,
        };
        far.push(own + p.with.iter().chain([&p.from]).map(|i| far[*i]).max().unwrap());
    }
    far[far.len() - 1]
}

/// Where the pixels of an image come from: `at = m * p + t`, in pixels of the full images.
pub struct Warp {
    pub size: [u32; 2],
    pub m: [[f32; 2]; 2],
    pub t: [f32; 2],
    /// See [`crate::application::spec::SAMPLING`].
    pub sampling: usize,
}

pub fn warp(n: &Node, size: [u32; 2]) -> Warp {
    let [w, h] = size.map(|v| v as f32);
    match n.kind {
        Kind::Crop => {
            let span = |a: f32, b: f32, len: u32| {
                let a = ((a * len as f32).round() as u32).min(len - 1);
                (a, ((b * len as f32).round() as u32).clamp(a + 1, len)) // never empty
            };
            let (x0, x1) = span(n.float(0), n.float(2), size[0]);
            let (y0, y1) = span(n.float(1), n.float(3), size[1]);
            let m = [[1.0, 0.0], [0.0, 1.0]];
            Warp { size: [x1 - x0, y1 - y0], m, t: [x0 as f32, y0 as f32], sampling: 3 }
        }
        Kind::Resample => {
            let size = size.map(|v| ((v as f32 * n.float(0)).round() as u32).max(1));
            let m = [[w / size[0] as f32, 0.0], [0.0, h / size[1] as f32]];
            Warp { size, m, t: [0.0; 2], sampling: n.choice(1) }
        }
        _ => {
            let angle = n.float(1);
            // Exact for quarter turns.
            let (s, c) = match n.choice(0) {
                0 => (0.0, 1.0),
                1 => (1.0, 0.0),
                2 => (0.0, -1.0),
                _ => (-1.0, 0.0f32),
            };
            let (s2, c2) = angle.to_radians().sin_cos();
            let (s, c) = if angle == 0.0 { (s, c) } else { (s * c2 + c * s2, c * c2 - s * s2) };
            let out = [(w * c.abs() + h * s.abs()).round().max(1.0), (w * s.abs() + h * c.abs()).round().max(1.0)];
            // Back from the turned image: first the turn, then the flip.
            let (fx, fy) = (if n.choice(2) == 1 { -1.0 } else { 1.0 }, if n.choice(2) == 2 { -1.0 } else { 1.0 });
            let m = [[c * fx, s * fx], [-s * fy, c * fy]];
            let mid = |row: [f32; 2], len: f32| len / 2.0 - row[0] * out[0] / 2.0 - row[1] * out[1] / 2.0;
            let sampling = if angle == 0.0 { 3 } else { n.choice(3) };
            Warp { size: out.map(|v| v as u32), m, t: [mid(m[0], w), mid(m[1], h)], sampling }
        }
    }
}

impl Warp {
    /// How far around a place to look in the source, in its pixels. A smaller image averages what it leaves out.
    pub fn support(&self, shrink: f32) -> f32 {
        let widen = shrink.max(1.0);
        match self.sampling {
            0 => 3.0 * widen,
            1 => 2.0 * widen,
            2 => widen,
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::graph::doc::{Param, ParamKind};
    use crate::application::spec::{SPECS, Work};

    fn node(kind: Kind, set: &[(usize, Value)]) -> Node {
        let mut n = Node::new(kind, "X".into(), Default::default());
        set.iter().for_each(|(i, v)| n.params[*i] = v.clone());
        n
    }

    #[test]
    fn every_extreme_gives_usable_numbers() {
        let m = Measured {
            median: vec![0.1; 3],
            noise: vec![0.01; 3],
            small: Planes { size: [8, 6], data: vec![vec![0.1; 48]; 3], depth: "32F" },
        };
        for s in SPECS {
            let ends = |p: &Param| match p.kind {
                ParamKind::Float { min, max, .. } => vec![Value::Float(min), Value::Float(max)],
                ParamKind::Choice(o) => (0..o.len()).map(Value::Choice).collect(),
                _ => vec![],
            };
            let all = s.params.iter().enumerate().flat_map(|(i, p)| ends(p).into_iter().map(move |v| (i, v)));
            for change in std::iter::once(None).chain(all.map(Some)) {
                let n = node(s.kind, &change.clone().into_iter().collect::<Vec<_>>());
                for scale in [1.0, 4.0, 64.0] {
                    let numbers: Vec<f32> = match s.work {
                        // These two take numbers from no table here.
                        Work::Pixel if matches!(s.kind, Kind::Combine | Kind::LumInsert) => vec![],
                        Work::Pixel => color(&n, scale, [640, 480]).unwrap_or_default(),
                        Work::Measured => measured(&n, &m).0,
                        Work::Passes => passes(&n, scale, Some(&m)).into_iter().flat_map(|p| p.args).collect(),
                        Work::Geometry => {
                            let w = warp(&n, [640, 480]);
                            assert!(w.size.iter().all(|v| *v >= 1));
                            w.m.into_iter().flatten().chain(w.t).collect()
                        }
                    };
                    assert!(numbers.iter().all(|v| v.is_finite()), "{} {change:?} at {scale}: {numbers:?}", s.name);
                }
            }
        }
    }

    #[test]
    fn a_sky_is_found_below_an_object() {
        let (w, h) = (120usize, 80usize);
        let sky = |x: f32, y: f32| 0.1 + 0.05 * x + 0.03 * y * y;
        let at = |i: usize| [(i % w) as f32 / w as f32 * 2.0 - 1.0, (i / w) as f32 / h as f32 * 2.0 - 1.0];
        let data = (0..w * h).map(|i| {
            let [x, y] = at(i);
            let nebula = 0.5 * (-((x - 0.2).powi(2) + y * y) * 20.0).exp();
            let star = if i % 97 == 0 { 0.8 } else { 0.0 };
            sky(x, y) + nebula + star + (i * 7919 % 101) as f32 * 1e-5
        });
        let img = Planes { size: [w as u32, h as u32], data: vec![data.collect()], depth: "32F" };
        for model in 0..2 {
            let n = node(Kind::Background, &[(0, Value::Choice(model)), (3, Value::Float(2.0))]);
            let got = background(&n, &img);
            assert!(got.used < got.all, "the object was left out");
            for (i, v) in got.planes[0].iter().enumerate() {
                let g = |k: usize| k as f32 / (GRID - 1) as f32 * 2.0 - 1.0;
                let want = sky(g(i % GRID), g(i / GRID));
                assert!((v - want).abs() < 0.008, "model {model} at {i}: {v}, want {want}");
            }
        }
    }

    #[test]
    fn hue_curves_go_around() {
        let points = [[0.0, 0.5], [0.1, 0.9], [0.9, 0.5], [1.0, 0.5]];
        assert!((hue_at(&points, 0.0) - hue_at(&points, 1.0)).abs() < 1e-5);
        assert!((hue_at(&points, 0.1) - 0.9).abs() < 1e-5);
        assert!(hue_table(&[[0.0, 0.5], [1.0, 0.5]]).iter().all(|v| *v == 0.0));
    }
}
