//! Background Extract: a smooth surface through the dark places of the image.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "BACKGROUND EXTRACT",
    group: "ADJUST",
    about: "Fits a smooth sky to dark places in the image and takes it off.",
    words: "gradient removal light pollution dbe abe flatten",
    params: &[
        choice("model", &["Polynomial", "Spline"])
            .tip("Polynomial is stiff and suits an even gradient. Spline follows uneven light."),
        float("degree", 1.0, 5.0, 2.0, 0)
            .tip("How often the surface may bend. 1 is a flat slope, 2 also takes off a vignette."),
        float("samples", 6.0, 40.0, 20.0, 0)
            .tip("Tiles along the longer side of the image. The middle value of each one is a sample of the sky."),
        float("tolerance", 0.5, 5.0, 2.0, 1).tip(
            "How much brighter than the sky a tile may be, in sigma. Lower leaves out more of nebulas and galaxies.",
        ),
        float("smoothing", 0.1, 1.0, 0.3, 2)
            .was(0.0, 1.0)
            .tip("How far the surface may miss the samples. Higher is calmer, lower follows every bump."),
        choice("correction", &["Subtract", "Divide"])
            .tip("Subtract for light pollution and gradients, Divide for a vignette."),
        choice("show", &["Corrected", "Background", "Samples"]).tip(
            "What the view shows of this node: the result, the surface that comes off, or the tiles, where those left \
             out are red, or bright in a mono image. The outputs do not depend on it.",
        ),
    ],
    outputs: Some((6, &["corrected", "background"])),
    offers: Some(|n, param, _| match param {
        1 => n.choice(0) == 0,
        4 => n.choice(0) == 1,
        _ => true,
    }),
    work: Work::Measured(
        Pixel { names: &["divide", "show", "mean_r", "mean_g", "mean_b", "grid", "across", "down"], ..Pixel::of(CODE) },
        numbers,
    ),
    ..OP
};

fn numbers(n: &Node, m: &Measured) -> (Vec<f32>, Option<String>) {
    let sky = background(n, &m.small);
    let plane = |c: usize| &sky.planes[c.min(sky.planes.len() - 1)];
    let mut args = vec![n.choice(5) as f32, n.choice(6) as f32];
    args.extend((0..3).map(|c| plane(c).iter().sum::<f32>() / plane(c).len() as f32));
    args.extend([GRID, sky.count[0], sky.count[1]].map(|v| v as f32));
    (0..3).for_each(|c| args.extend(plane(c)));
    args.extend(sky.used.iter().map(|u| *u as u8 as f32));
    let used = sky.used.iter().filter(|u| **u).count();
    (args, Some(format!("{used} of {} samples used", sky.used.len())))
}

const CODE: &str = r"
// A surface given by a grid of points, for one channel (Catmull-Rom).
fn surface(at: vec2f, c: u32) -> f32 {
    let n = i32($grid);
    let x = clamp(at, vec2f(0.0), vec2f(1.0)) * f32(n - 1);
    let b = min(vec2i(x), vec2i(n - 2));
    let t = x - vec2f(b);
    let w0 = ((-0.5 * t + 1.0) * t - 0.5) * t;
    let w1 = (1.5 * t - 2.5) * t * t + 1.0;
    let w2 = ((-1.5 * t + 2.0) * t + 0.5) * t;
    let w3 = (0.5 * t - 0.5) * t * t;
    let wx = vec4f(w0.x, w1.x, w2.x, w3.x);
    let wy = vec4f(w0.y, w1.y, w2.y, w3.y);
    var sum = 0.0;
    for (var j = 0; j < 4; j++) {
        for (var i = 0; i < 4; i++) {
            // Past the edge it goes on in a straight line.
            let q = b + vec2i(i, j) - 1;
            let e = clamp(q, vec2i(0), vec2i(n - 1));
            let back = 2 * e - q;
            let first = 8u + c * u32(n * n);
            let here = arg(first + u32(e.y * n + e.x));
            sum += (2.0 * here - arg(first + u32(back.y * n + back.x))) * wx[i] * wy[j];
        }
    }
    return sum;
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let at = place(p);
    if ($show == 2.0) {
        let tiles = vec2f($across, $down);
        let t = min(vec2u(clamp(at, vec2f(0.0), vec2f(1.0)) * tiles), vec2u(tiles) - 1u);
        if (arg(8u + 3u * u32($grid * $grid) + t.y * u32($across) + t.x) != 0.0) { return v; }
        // As bright as the sky at least, or nobody would see it on black.
        return vec3f(max(v.r, 0.0) + 2.0 * max(max($mean_r, $mean_g), $mean_b), v.gb * 0.4);
    }
    let sky = vec3f(surface(at, 0u), surface(at, 1u), surface(at, 2u));
    if ($show != 0.0) { return sky; }
    let mean = vec3f($mean_r, $mean_g, $mean_b);
    if ($divide == 0.0) { return v - sky + mean; }
    return v * select(vec3f(1.0), mean / sky, sky > vec3f(1e-9));
}
";

/// Points on each side of the grid that describes a background.
const GRID: usize = 33;

struct Sky {
    planes: Vec<Vec<f32>>,
    /// Tiles across and down, and which of them the surface was fitted to, row by row.
    count: [usize; 2],
    used: Vec<bool>,
}

/// How much darker than the sky a tile may be, in sigma. Nothing in the sky is darker than the sky, but the
/// surface is only a first guess.
const DARKER: f64 = 4.0;
/// The part of a tile that may be empty: a stack has black borders where no frame reached.
const EMPTY: f32 = 0.1;

/// Fits a smooth surface to the dark places of an image.
///
/// The middle value of each tile stands for it, so that stars do not count. Tiles that are much brighter than
/// the surface belong to an object: they are left out, and the surface is fitted again. So are tiles that
/// are much darker, or on the empty border of a stack.
fn background(n: &Node, img: &Planes) -> Sky {
    let [w, h] = img.size.map(|v| v as usize);
    let across = (n.float(2) as usize).min(w.min(h).max(2));
    let cell = (w.max(h) as f32 / across as f32).max(1.0);
    let count = [w, h].map(|v| ((v as f32 / cell).round() as usize).max(2).min(v));
    let mut places = vec![];
    let mut values = vec![vec![]; img.data.len()];
    let mut filled = vec![];
    for y in 0..count[1] {
        for x in 0..count[0] {
            let span = |i: usize, k: usize, size: usize| [i * size / k, ((i + 1) * size / k).max(i * size / k + 1)];
            let ([x0, x1], [y0, y1]) = (span(x, count[0], w), span(y, count[1], h));
            // From -1 to 1 over the whole image.
            let at = |a: usize, b: usize, size: usize| (a + b) as f64 / size as f64 - 1.0;
            places.push([at(x0, x1, w), at(y0, y1, h)]);
            let empty = |i: usize| img.data.iter().all(|p| p[i] == 0.0 || !p[i].is_finite());
            let gaps = (y0..y1).flat_map(|y| y * w + x0..y * w + x1).filter(|i| empty(*i)).count();
            filled.push(gaps as f32 <= EMPTY * ((x1 - x0) * (y1 - y0)) as f32);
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
    let enough = (all / 5).max(8).min(all);
    let mut keep: Vec<usize> = (0..all).filter(|i| filled[*i]).collect();
    if keep.len() < enough {
        keep = (0..all).collect(); // black is all there is
    }
    let first = keep.clone();
    let fitting = |keep: &[usize], degree: usize| -> Vec<usize> {
        let fit = polynomial(&keep.iter().map(|i| (places[*i], grey[*i])).collect::<Vec<_>>(), degree);
        let off: Vec<f64> = (0..all).map(|i| grey[i] - fit(places[i])).collect();
        let (mid, s) = spread(&keep.iter().map(|i| off[*i]).collect::<Vec<_>>());
        let fits = |i: &usize| (-DARKER * s..=limit * s).contains(&(off[*i] - mid));
        first.iter().copied().filter(fits).collect()
    };
    // Against a flat surface, whatever the final one is: one that bends goes up into a large nebula, and then
    // takes that for sky. Then once against one that bends a little, or the edge of an object hides in the
    // curve of the sky.
    for degree in [1, 1, 1, 1, 1, 1, 2] {
        let next = fitting(&keep, degree);
        if next.len() >= enough {
            keep = next;
        }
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
    let planes = planes.collect();
    let mut used = vec![false; all];
    keep.iter().for_each(|i| used[*i] = true);
    Sky { planes, count, used }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A stack is black where no frame reached, and darker where only some did. The sky goes on behind that.
    #[test]
    fn the_border_of_a_stack_is_no_sky() {
        let (w, h) = (300usize, 200usize);
        let sky = |x: f32, y: f32| 0.02 + 0.004 * x + 0.006 * y;
        let at = |i: usize, n: usize| i as f32 / n as f32 * 2.0 - 1.0;
        let data = (0..w * h).map(|i| {
            let (x, y) = (i % w, i / w);
            let cover = if y < 9 || x < 7 || y >= h - 6 {
                0.0
            } else if y < 14 {
                0.5
            } else {
                1.0
            };
            cover * (sky(at(x, w), at(y, h)) + (i * 7919 % 101) as f32 * 1e-5)
        });
        let img = Planes { size: [w as u32, h as u32], data: vec![data.collect()], depth: "32F" };
        for (model, tolerance) in [(0, 2.0), (0, 4.7), (1, 2.0), (1, 4.7)] {
            let mut n = Node::new(Kind::Background, "B".into(), Default::default());
            n.params[0] = Value::Choice(model);
            (n.params[2], n.params[3], n.params[4]) = (Value::Float(18.0), Value::Float(tolerance), Value::Float(0.1));
            let got = background(&n, &img);
            assert!(!got.used[..got.count[0]].contains(&true), "the top row is on the border");
            for (i, v) in got.planes[0].iter().enumerate() {
                let g = |k: usize| k as f32 / (GRID - 1) as f32 * 2.0 - 1.0;
                let want = sky(g(i % GRID), g(i / GRID));
                assert!((v - want).abs() < 0.002, "model {model}, {tolerance} at {i}: {v}, want {want}");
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
            let mut n = Node::new(Kind::Background, "B".into(), Default::default());
            (n.params[0], n.params[3]) = (Value::Choice(model), Value::Float(2.0));
            let got = background(&n, &img);
            assert!(got.used.contains(&false), "the object was left out");
            for (i, v) in got.planes[0].iter().enumerate() {
                let g = |k: usize| k as f32 / (GRID - 1) as f32 * 2.0 - 1.0;
                let want = sky(g(i % GRID), g(i / GRID));
                assert!((v - want).abs() < 0.008, "model {model} at {i}: {v}, want {want}");
            }
        }
    }
}
