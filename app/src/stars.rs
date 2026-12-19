//! Finds stars in a brightness plane, and draws masks from them. Runs on the CPU, on every core.
//!
//! A star is a local peak above the sky around it whose width is within limits and similar in all
//! directions. That leaves out noise, hot pixels, nebula edges and trails.

/// Positions and sizes are in pixels of the full image; a pixel's center is at a whole number.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Star {
    pub x: f32,
    pub y: f32,
    /// Width at half the peak.
    pub fwhm: f32,
    /// Where the star fades into the sky.
    pub radius: f32,
    /// Sum of its light above the sky.
    pub flux: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stars {
    /// Brightest first.
    pub list: Vec<Star>,
}

impl Stars {
    pub fn fwhm(&self) -> Option<f32> {
        let mut w: Vec<f32> = self.list.iter().map(|s| s.fwhm).collect();
        let mid = w.len() / 2;
        (!w.is_empty()).then(|| *w.select_nth_unstable_by(mid, f32::total_cmp).1)
    }

    pub fn summary(&self) -> String {
        let n = self.list.len();
        let width = self.fwhm().map_or(String::new(), |w| format!(" · FWHM {w:.2} px"));
        format!("{n} star{}{width}", if n == 1 { "" } else { "s" })
    }
}

pub struct Limits {
    /// Multiples of the noise.
    pub threshold: f32,
    /// Widths in pixels of the full image.
    pub smallest: f32,
    pub largest: f32,
}

use std::collections::VecDeque;

const TILE: usize = 64;
/// How far away a peak is compared with its surroundings at first.
const FAR: usize = 12;
const MOST: usize = 20_000;
/// What the 3 x 3 smoothing leaves of independent noise.
const SMOOTHED_NOISE: f32 = 0.375;

/// Noise, measured in tiles and interpolated between their centers.
struct Noise {
    across: usize,
    down: usize,
    tiles: Vec<f32>,
}

impl Noise {
    fn measure(plane: &[f32], w: usize, h: usize) -> Self {
        let (across, down) = (w.div_ceil(TILE), h.div_ceil(TILE));
        let mut tiles = vec![0.0; across * down];
        let tile = |i: usize| {
            let (x0, y0) = (i % across * TILE, i / across * TILE);
            // Differences over three pixels: gradients and nebulae cancel, and so do most of the
            // likenesses between neighbors that stacking leaves.
            let mut v: Vec<f32> = (y0..(y0 + TILE).min(h))
                .step_by(2)
                .flat_map(|y| {
                    let row = &plane[y * w..][..w];
                    (x0.max(3)..(x0 + TILE).min(w.saturating_sub(3)))
                        .step_by(2)
                        .map(|x| (row[x] - (row[x - 3] + row[x + 3]) * 0.5).abs())
                })
                .filter(|v| v.is_finite())
                .collect();
            if v.is_empty() {
                return f32::MAX;
            }
            let mid = v.len() / 2;
            // The difference has 1.5 times the variance of a pixel.
            (*v.select_nth_unstable_by(mid, f32::total_cmp).1 * 1.4826 / 1.5f32.sqrt()).max(1e-6)
        };
        spread(&mut tiles, 1, |first, part| {
            part.iter_mut().enumerate().for_each(|(i, t)| *t = tile(first + i));
        });
        Self { across, down, tiles }
    }

    fn at(&self, x: usize, y: usize) -> f32 {
        let place = |v: usize, n: usize| {
            let t = ((v as f32 + 0.5) / TILE as f32 - 0.5).clamp(0.0, (n - 1) as f32);
            let i = (t as usize).min(n.saturating_sub(2));
            (i, (i + 1).min(n - 1), t - i as f32)
        };
        let ((a, b, v), (i, j, u)) = (place(y, self.down), place(x, self.across));
        let row = |r: usize| {
            let [p, q] = [i, j].map(|k| self.tiles[r * self.across + k]);
            p + (q - p) * u
        };
        row(a) + (row(b) - row(a)) * v
    }
}

/// Splits a slice between the cores. `size` is how many items must stay together.
fn spread<T: Send>(items: &mut [T], size: usize, work: impl Fn(usize, &mut [T]) + Sync) {
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    let part = (items.len() / size).div_ceil(cores).max(1) * size;
    std::thread::scope(|s| {
        for (i, p) in items.chunks_mut(part).enumerate() {
            let work = &work;
            s.spawn(move || work(i * part, p));
        }
    });
}

struct Plane<'a> {
    data: &'a [f32],
    w: usize,
    h: usize,
}

impl Plane<'_> {
    fn at(&self, x: i32, y: i32) -> f32 {
        let (x, y) = (x.clamp(0, self.w as i32 - 1), y.clamp(0, self.h as i32 - 1));
        self.data[y as usize * self.w + x as usize]
    }
    fn smooth(&self, x: i32, y: i32) -> f32 {
        let row = |y| self.at(x - 1, y) + 2.0 * self.at(x, y) + self.at(x + 1, y);
        (row(y - 1) + 2.0 * row(y) + row(y + 1)) / 16.0
    }

    /// Level of the surroundings: the median of a ring.
    fn ring(&self, x: i32, y: i32, r: f32) -> f32 {
        let mut v: [f32; 16] = std::array::from_fn(|i| {
            let (s, c) = (i as f32 * std::f32::consts::TAU / 16.0).sin_cos();
            self.smooth(x + (c * r).round() as i32, y + (s * r).round() as i32)
        });
        v.sort_by(f32::total_cmp);
        (v[7] + v[8]) * 0.5
    }

    /// Measures the peak at a pixel against a ring around it, which grows until the star fits inside.
    fn shape(&self, x: i32, y: i32, noise: f32, limits: [f32; 3]) -> Option<Shape> {
        let [threshold, _, largest] = limits;
        let mut r = 4.0f32;
        while r < largest * 2.0 + 4.0 {
            let sky = self.ring(x, y, r);
            let height = self.smooth(x, y) - sky;
            if height > threshold * SMOOTHED_NOISE * noise {
                // Faint stars are measured on smoothed pixels, or noise would decide their shape.
                let faint = height < 10.0 * noise;
                let mut s = Shape { sky, faint, ..Default::default() };
                let around = (-1..=1).flat_map(|j| (-1..=1).map(move |i| (i, j)));
                s.peak = around.map(|(i, j)| self.above(&s, x + i, y + j)).fold(0.0, f32::max);
                if let Some(widths) = self.widths(&s, x, y, noise, r) {
                    s.fwhm = widths.iter().sum::<f32>() / 4.0;
                    let ends = widths.iter().fold((f32::MAX, 0.0f32), |(a, b), w| (a.min(*w), b.max(*w)));
                    s.stretched = ends.1 / ends.0.max(1.0);
                    if s.fwhm * 1.5 + 1.0 <= r {
                        return Some(s);
                    }
                }
            }
            r *= 1.5;
        }
        None
    }

    fn above(&self, s: &Shape, x: i32, y: i32) -> f32 {
        if s.faint { self.smooth(x, y) - s.sky } else { self.at(x, y) - s.sky }
    }

    /// Width at half the peak in four directions.
    fn widths(&self, s: &Shape, x: i32, y: i32, noise: f32, most: f32) -> Option<[f32; 4]> {
        let mut half = [0.0f32; 8];
        for (r, way) in half.iter_mut().zip(WAYS) {
            let mut last = self.above(s, x, y).max(s.peak * 0.5);
            let steps = (most / step(way)).ceil() as i32;
            let crossing = (1..=steps).find_map(|t| {
                let v = self.above(s, x + way.0 * t, y + way.1 * t);
                if v > s.peak * 1.05 + 2.0 * noise {
                    return Some(None); // the slope of something brighter
                }
                if v < s.peak * 0.5 {
                    let part = (last - s.peak * 0.5) / (last - v).max(1e-12);
                    return Some(Some((t as f32 - 1.0 + part) * step(way)));
                }
                last = v;
                None
            });
            *r = crossing??;
        }
        Some([0, 1, 2, 3].map(|k| half[k] + half[k + 4]))
    }

    /// The star with its peak near a pixel, or `None` if it is none. Sizes are in this plane's pixels.
    fn star(&self, x: i32, y: i32, noise: f32, limits: [f32; 3]) -> Option<Star> {
        let (mut x, mut y) = (x, y);
        // The peak of a saturated star is flat. Walk from its rim to the center.
        let mut moves = 0;
        let (s, dx, dy) = loop {
            let s = self.shape(x, y, noise, limits)?;
            let (mut sum, mut cx, mut cy) = (0.0f64, 0.0f64, 0.0f64);
            let r = s.fwhm.ceil() as i32;
            for (i, j) in (-r..=r).flat_map(|j| (-r..=r).map(move |i| (i, j))) {
                let v = (self.above(&s, x + i, y + j) - s.peak * 0.3).max(0.0) as f64;
                (sum, cx, cy) = (sum + v, cx + v * i as f64, cy + v * j as f64);
            }
            let (dx, dy) = ((cx / sum) as f32, (cy / sum) as f32);
            if dx.abs().max(dy.abs()) < 0.75 || moves == 6 {
                break (s, dx, dy);
            }
            (x, y, moves) = (x + dx.round() as i32, y + dy.round() as i32, moves + 1);
        };
        // Smoothing made it wider.
        let fwhm = if s.faint { (s.fwhm * s.fwhm - 2.77).max(0.25).sqrt() } else { s.fwhm };
        if s.stretched > 2.0 || !(limits[1]..=limits[2]).contains(&fwhm) {
            return None;
        }
        let edge = (3.0 * noise).max(s.peak * 0.01);
        let mut reach = WAYS.map(|way| {
            let most = (fwhm * 6.0 / step(way)).ceil() as i32;
            let t = (1..=most).find(|t| self.above(&s, x + way.0 * t, y + way.1 * t) < edge).unwrap_or(most);
            t as f32 * step(way)
        });
        reach.sort_by(f32::total_cmp);
        let radius = (reach[3] + reach[4]) * 0.5;
        let r = radius.ceil() as i32;
        let near = (-r..=r).flat_map(|j| (-r..=r).map(move |i| (i, j)));
        let flux = near.filter(|(i, j)| i * i + j * j <= r * r).map(|(i, j)| self.at(x + i, y + j) - s.sky).sum();
        Some(Star { x: x as f32 + dx, y: y as f32 + dy, fwhm, radius, flux })
    }
}

/// What a peak looks like above the sky around it.
#[derive(Default)]
struct Shape {
    sky: f32,
    peak: f32,
    fwhm: f32,
    /// Widest over thinnest direction.
    stretched: f32,
    faint: bool,
}

const WAYS: [(i32, i32); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];
fn step((i, j): (i32, i32)) -> f32 {
    ((i * i + j * j) as f32).sqrt()
}

/// `halved` is how often the plane was halved from the full image.
pub fn detect(data: &[f32], [w, h]: [usize; 2], limits: &Limits, halved: u32) -> Stars {
    let scale = (1u32 << halved) as f32;
    let limits = [limits.threshold, limits.smallest / scale, limits.largest / scale];
    let plane = Plane { data, w, h };
    let noise = Noise::measure(data, w, h);
    let mut rows: Vec<Vec<Star>> = vec![vec![]; h];
    spread(&mut rows, 1, |first, part| {
        let smooth = |y: i64| -> Vec<f32> {
            let row = |y: i64| &data[y.clamp(0, h as i64 - 1) as usize * w..][..w];
            let y = y.clamp(0, h as i64 - 1);
            let (a, b, c) = (row(y - 1), row(y), row(y + 1));
            let sums: Vec<f32> = (0..w).map(|x| a[x] + 2.0 * b[x] + c[x]).collect();
            (0..w).map(|x| (sums[x.saturating_sub(1)] + 2.0 * sums[x] + sums[(x + 1).min(w - 1)]) / 16.0).collect()
        };
        // Smoothed rows around the current one, which is in the middle.
        let start = first as i64;
        let mut near: VecDeque<Vec<f32>> = (start - FAR as i64..=start + FAR as i64).map(smooth).collect();
        for (i, out) in part.iter_mut().enumerate() {
            let y = first + i;
            if i > 0 {
                near.pop_front();
                near.push_back(smooth((y + FAR) as i64));
            }
            if y == 0 || y + 1 >= h || w < 3 {
                continue;
            }
            let [a, b, c] = [FAR - 1, FAR, FAR + 1].map(|i| &near[i]);
            for x in 1..w - 1 {
                let v = b[x];
                // On a flat top only the first pixel counts.
                let before = v > a[x - 1] && v > a[x] && v > a[x + 1] && v > b[x - 1];
                if !(before && v >= b[x + 1] && v >= c[x - 1] && v >= c[x] && v >= c[x + 1]) {
                    continue;
                }
                let noise = noise.at(x, y);
                // Most peaks are noise: hardly higher than the pixels a few steps away.
                let above = |r: usize| {
                    let (l, t) = (x.saturating_sub(r), (x + r).min(w - 1));
                    v - (near[FAR - r][x] + near[FAR + r][x] + b[l] + b[t]) * 0.25
                };
                let enough = limits[0] * SMOOTHED_NOISE * noise * 0.6;
                if above(4) > enough || above(FAR) > enough {
                    out.extend(plane.star(x as i32, y as i32, noise, limits));
                }
            }
        }
    });
    let mut all: Vec<Star> = rows.into_iter().flatten().filter(|s| s.flux.is_finite() && s.flux > 0.0).collect();
    all.sort_by(|a, b| b.flux.total_cmp(&a.flux).then(a.y.total_cmp(&b.y)).then(a.x.total_cmp(&b.x)));

    // A bright star with a flat top gives several peaks. Keep the first.
    let mut cells: std::collections::HashMap<(i32, i32), Vec<Star>> = Default::default();
    let cell = |v: f32| (v / 32.0).floor() as i32;
    let mut list = vec![];
    for s in all {
        let close = |o: &Star| (o.x - s.x).hypot(o.y - s.y) < o.fwhm.max(s.fwhm) * 0.6 + 0.5;
        let (i, j) = (cell(s.x), cell(s.y));
        let around = (-2..=2).flat_map(|dj| (-2..=2).map(move |di| (i + di, j + dj)));
        if around.filter_map(|k| cells.get(&k)).flatten().any(close) {
            continue;
        }
        cells.entry((i, j)).or_default().push(s);
        let place = |v: f32| (v + 0.5) * scale - 0.5;
        let flux = s.flux * scale * scale;
        list.push(Star { x: place(s.x), y: place(s.y), fwhm: s.fwhm * scale, radius: s.radius * scale, flux });
        if list.len() == MOST {
            break;
        }
    }
    Stars { list }
}

/// A disc on every star: 1 inside, falling to 0 at `size` times its radius.
pub fn mask(stars: &Stars, [w, h]: [usize; 2], halved: u32, size: f32, softness: f32) -> Vec<f32> {
    let scale = (1u32 << halved) as f32;
    let mut out = vec![0.0f32; w * h];
    spread(&mut out, w, |first, part| {
        let (top, rows) = ((first / w) as i32, (part.len() / w) as i32);
        for s in &stars.list {
            let (x, y) = ((s.x + 0.5) / scale - 0.5, (s.y + 0.5) / scale - 0.5);
            let r = (s.radius * size / scale).max(0.5);
            let (y0, y1) = (((y - r).ceil() as i32).max(top), ((y + r).floor() as i32).min(top + rows - 1));
            let (x0, x1) = (((x - r).ceil() as i32).max(0), ((x + r).floor() as i32).min(w as i32 - 1));
            for j in y0..=y1 {
                let row = &mut part[(j - top) as usize * w..][..w];
                for i in x0..=x1 {
                    let d = (i as f32 - x).hypot(j as f32 - y) / r;
                    let t =
                        if softness > 0.0 { ((1.0 - d) / softness).clamp(0.0, 1.0) } else { (d <= 1.0) as u32 as f32 };
                    let v = &mut row[i as usize];
                    *v = v.max(t * t * (3.0 - 2.0 * t));
                }
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const LIMITS: Limits = Limits { threshold: 6.0, smallest: 1.5, largest: 20.0 };

    /// Sky with a gradient and noise, and stars at known places: x, y, peak, sigma.
    fn field(w: usize, h: usize, stars: &[[f32; 4]]) -> Vec<f32> {
        let mut seed = 7u64;
        let mut random = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 40) as f32 / (1u64 << 24) as f32
        };
        let mut v: Vec<f32> = (0..w * h)
            .map(|i| 0.02 + 0.03 * (i % w) as f32 / w as f32 + (random() + random() + random() - 1.5) * 0.002)
            .collect();
        for [x, y, peak, s] in stars {
            for (i, v) in v.iter_mut().enumerate() {
                let d = ((i % w) as f32 - x).powi(2) + ((i / w) as f32 - y).powi(2);
                *v = (*v + peak * (-d / (2.0 * s * s)).exp()).min(1.0);
            }
        }
        v
    }

    #[test]
    fn finds_every_star_and_nothing_else() {
        let (w, h) = (500, 300);
        let mut want = vec![];
        for i in 0..40 {
            let (x, y) = (20.3 + (i % 10) as f32 * 49.0, 25.7 + (i / 10) as f32 * 70.0);
            want.push([x, y, 0.01 * 1.12f32.powi(i), 1.0 + (i % 4) as f32 * 0.5]);
        }
        want.push([250.0, 150.0, 6.0, 3.0]); // saturated: a flat top
        let mut v = field(w, h, &want);
        v[130 * w + 222] = 0.9; // a hot pixel
        for x in 300..420 {
            v[128 * w + x] += 0.1; // a trail
        }
        for (i, v) in v.iter_mut().enumerate() {
            let d = ((i % w) as f32 - 130.0).powi(2) + ((i / w) as f32 - 130.0).powi(2);
            *v += 0.2 * (-d / (2.0 * 15.0f32.powi(2))).exp(); // a small nebula
        }
        let found = detect(&v, [w, h], &LIMITS, 0);
        for [x, y, peak, s] in &want {
            let star = found.list.iter().find(|f| (f.x - x).hypot(f.y - y) < 0.5);
            let star = star.unwrap_or_else(|| panic!("no star at {x}, {y} with peak {peak}"));
            if *peak < 0.9 {
                let error = star.fwhm / (s * 2.355) - 1.0;
                assert!(error.abs() < if *peak < 0.03 { 0.35 } else { 0.12 }, "width {} for {}", star.fwhm, s * 2.355);
            }
        }
        assert_eq!(found.list.len(), want.len(), "{:?}", found.list);
        assert!(found.list.is_sorted_by(|a, b| a.flux >= b.flux));
        assert_eq!(found, detect(&v, [w, h], &LIMITS, 0), "the same every time");
    }

    /// `cargo test --release -- --ignored --nocapture detect_cost`
    #[test]
    #[ignore = "measurement, not a check"]
    fn detect_cost() {
        let (w, h) = (6000, 4000);
        let v = field(w, h, &[[3000.0, 2000.0, 0.5, 2.0]]);
        for _ in 0..4 {
            let t = std::time::Instant::now();
            let n = detect(&v, [w, h], &LIMITS, 0).list.len();
            println!("{:.0} ms, {n} stars in {w} x {h}", t.elapsed().as_secs_f32() * 1e3);
        }
    }

    #[test]
    fn odd_images_do_not_panic() {
        for (w, h) in [(1, 1), (2, 5), (3, 3), (64, 1), (65, 70)] {
            for v in [0.0, 1.0, f32::NAN, f32::INFINITY] {
                assert!(detect(&vec![v; w * h], [w, h], &LIMITS, 0).list.is_empty());
            }
        }
    }

    #[test]
    fn places_hold_when_the_image_is_halved() {
        let v = field(256, 256, &[[100.5, 60.5, 0.5, 4.0]]);
        let half: Vec<f32> = (0..128 * 128)
            .map(|i| {
                let (x, y) = (i % 128 * 2, i / 128 * 2);
                (v[y * 256 + x] + v[y * 256 + x + 1] + v[(y + 1) * 256 + x] + v[(y + 1) * 256 + x + 1]) / 4.0
            })
            .collect();
        let (a, b) = (detect(&v, [256, 256], &LIMITS, 0).list, detect(&half, [128, 128], &LIMITS, 1).list);
        assert_eq!((a.len(), b.len()), (1, 1));
        assert!((a[0].x - b[0].x).abs() < 0.2 && (a[0].fwhm / b[0].fwhm - 1.0).abs() < 0.1, "{a:?} {b:?}");
    }

    #[test]
    fn mask_is_full_inside_and_zero_outside() {
        let stars = Stars { list: vec![Star { x: 20.0, y: 30.0, fwhm: 3.0, radius: 6.0, flux: 1.0 }] };
        let m = mask(&stars, [64, 50], 0, 2.0, 0.5);
        let at = |x: usize, y: usize| m[y * 64 + x];
        assert_eq!((at(20, 30), at(25, 30), at(20, 42), at(33, 30)), (1.0, 1.0, 0.0, 0.0));
        assert!((at(29, 30) - 0.5).abs() < 1e-5, "half way down the soft edge");
        assert!(mask(&stars, [64, 50], 0, 2.0, 0.0).iter().all(|v| *v == 0.0 || *v == 1.0));
        assert!(mask(&stars, [8, 8], 0, 5.0, 0.5).iter().all(|v| v.is_finite()));
    }
}
