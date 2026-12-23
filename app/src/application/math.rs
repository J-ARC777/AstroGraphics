//! Formulas that nodes, the engine and the window share. None of them clamps.

/// Half of a normalized Gaussian, from the center out to three deviations.
pub fn gaussian(sigma: f32) -> Vec<f32> {
    let r = (sigma * 3.0).ceil() as i32;
    let s = sigma.max(1e-6) as f64;
    let w: Vec<f64> = (0..=r).map(|i| (-(i as f64).powi(2) / (2.0 * s * s)).exp()).collect();
    let sum = w[0] + 2.0 * w[1..].iter().sum::<f64>();
    w.iter().map(|v| (v / sum) as f32).collect()
}

/// Slopes of a smooth curve through the points that never overshoots them (Fritsch-Carlson).
pub fn slopes(p: &[[f32; 2]]) -> Vec<f32> {
    let d: Vec<f32> = p.windows(2).map(|q| (q[1][1] - q[0][1]) / (q[1][0] - q[0][0])).collect();
    let mut m: Vec<f32> = (0..p.len())
        .map(|i| match (i.checked_sub(1).map(|j| d[j]), d.get(i)) {
            (Some(a), Some(b)) if a * b <= 0.0 => 0.0,
            (Some(a), Some(b)) => (a + b) * 0.5,
            (Some(a), None) => a,
            (None, b) => *b.unwrap(),
        })
        .collect();
    for (i, d) in d.iter().enumerate() {
        if *d == 0.0 {
            (m[i], m[i + 1]) = (0.0, 0.0);
            continue;
        }
        let (a, b) = (m[i] / d, m[i + 1] / d);
        let r = a.hypot(b);
        if r > 3.0 {
            (m[i], m[i + 1]) = (3.0 / r * a * d, 3.0 / r * b * d);
        }
    }
    m
}

/// The curve at `v`, as the shader computes it. For drawing the editor.
pub fn curve_at(p: &[[f32; 2]], m: &[f32], v: f32) -> f32 {
    let last = p.len() - 1;
    if v <= p[0][0] {
        return p[0][1] + m[0] * (v - p[0][0]);
    }
    let Some(i) = (0..last).find(|i| v < p[i + 1][0]) else { return p[last][1] + m[last] * (v - p[last][0]) };
    let h = p[i + 1][0] - p[i][0];
    let t = (v - p[i][0]) / h;
    let s = 1.0 - t;
    p[i][1] * (1.0 + 2.0 * t) * s * s + p[i + 1][1] * t * t * (3.0 - 2.0 * t) + h * s * t * (m[i] * s - m[i + 1] * t)
}

/// How bright a color is, as `luminance` in the shaders.
pub fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// How the values of a channel are spread, fine enough for linear data: the steps are narrow around 0. They go
/// from -1 to 8, as a curve can bring values from outside of 0 to 1 back into sight.
/// A curve can move them, which shows its result without a look at the pixels.
#[derive(Clone, Default)]
pub struct Tones {
    bins: Vec<u32>,
    /// How many values are below and above that.
    beyond: [u32; 2],
}

impl Tones {
    /// From 0 to 1. There are as many below 0, and two times as many above 1.
    const STEPS: usize = 4096;

    /// Where a step begins.
    fn edge(i: usize) -> f32 {
        (i as f32 / Self::STEPS as f32 - 1.0).powi(3)
    }

    pub fn of(values: &[f32]) -> Self {
        let (mut bins, mut beyond) = (vec![0; 3 * Self::STEPS], [0; 2]);
        for v in values.iter().filter(|v| v.is_finite()) {
            match v {
                v if *v < -1.0 => beyond[0] += 1,
                v if *v > 8.0 => beyond[1] += 1,
                v => bins[(((v.cbrt() + 1.0) * Self::STEPS as f32) as usize).min(3 * Self::STEPS - 1)] += 1,
            }
        }
        Self { bins, beyond }
    }

    /// How many values land in each of so many columns from 0 to `wide`, after `f`.
    pub fn columns(&self, f: &dyn Fn(f32) -> f32, wide: f32, count: usize) -> Vec<f32> {
        let mut out = vec![0.0; count];
        let place = |i: usize| f(Self::edge(i)) / wide * count as f32;
        let mut last = (usize::MAX, 0.0);
        for (i, n) in self.bins.iter().enumerate().filter(|b| *b.1 > 0) {
            // A step that the curve stretches fills all the columns it covers.
            let a = if last.0 == i { last.1 } else { place(i) };
            let b = place(i + 1);
            last = (i + 1, b);
            let (a, b) = (a.min(b), a.max(b).max(a.min(b) + 1e-3));
            if !(a < count as f32 && b >= 0.0) {
                continue;
            }
            for (c, v) in out.iter_mut().enumerate().take(b as usize + 1).skip(a.max(0.0) as usize) {
                let covered = b.min(c as f32 + 1.0) - a.max(c as f32);
                *v += *n as f32 * covered.max(0.0) / (b - a);
            }
        }
        out
    }

    /// The middle value after `f`. None without any values.
    pub fn middle(&self, f: &dyn Fn(f32) -> f32) -> Option<f32> {
        let inside = self.bins.iter().enumerate().map(|(i, n)| ((Self::edge(i) + Self::edge(i + 1)) / 2.0, *n));
        let all = inside.chain([(-1.0, self.beyond[0]), (8.0, self.beyond[1])]).filter(|b| b.1 > 0);
        let mut all: Vec<(f32, u32)> = all.map(|(v, n)| (f(v), n)).collect();
        all.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let half = all.iter().map(|b| b.1 as u64).sum::<u64>().div_ceil(2);
        let mut seen = 0;
        all.into_iter().find(|b| (seen += b.1 as u64, seen >= half).1).map(|b| b.0)
    }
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

pub fn median(v: &mut [f32]) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mid = v.len() / 2;
    *v.select_nth_unstable_by(mid, f32::total_cmp).1
}

/// Midtones transfer function between a black point and a white point.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mtf {
    pub shadows: f64,
    pub midtones: f64,
    pub highlights: f64,
}

impl Mtf {
    pub fn scale(&self) -> f64 {
        1.0 / (self.highlights - self.shadows).max(1e-6)
    }

    pub fn at(&self, v: f64) -> f64 {
        let (m, x) = (self.midtones, (v - self.shadows) * self.scale());
        if m == 0.5 {
            x
        } else if x <= 0.0 {
            x * (1.0 - m) / m
        } else if x >= 1.0 {
            1.0 + (x - 1.0) * m / (1.0 - m)
        } else {
            (m - 1.0) * x / ((2.0 * m - 1.0) * x - m)
        }
    }

    /// How steep the curve is just above the shadows.
    pub fn slope(&self) -> f64 {
        self.scale() * if self.midtones == 0.5 { 1.0 } else { (1.0 - self.midtones) / self.midtones }
    }

    /// The same for a color, as the shader does it: its brightness follows the curve and its hue stays. A color that
    /// would be brighter than white, and than its channels would be by themselves, loses some of its strength.
    pub fn color(&self, v: [f32; 3]) -> [f32; 3] {
        let l = luminance(v);
        let s = self.at(l as f64) as f32;
        let gain = if l as f64 > self.shadows {
            s / l
        } else if self.shadows == 0.0 {
            self.slope() as f32
        } else {
            0.0
        };
        let most = v.into_iter().fold(f32::MIN, f32::max);
        let top = (self.at(most as f64) as f32).max(1.0);
        let over = (most - l) * gain;
        let keep = if s + over > top { (top - s) / over } else { 1.0 };
        v.map(|v| s + (v - l) * gain * keep)
    }

    /// The value that [`Mtf::at`] turns into `y`.
    pub fn back(&self, y: f64) -> f64 {
        Mtf { shadows: 0.0, midtones: 1.0 - self.midtones, highlights: 1.0 }.at(y) / self.scale() + self.shadows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mtf_hits_its_targets_and_turns_around() {
        let t = Mtf { shadows: 0.01, midtones: 0.02, highlights: 0.9 };
        assert!(t.at(0.01).abs() < 1e-12 && (t.at(0.9) - 1.0).abs() < 1e-12);
        assert!((t.at(0.01 + 0.02 * 0.89) - 0.5).abs() < 1e-12, "the midtones value becomes one half");
        for v in [-0.3, 0.0, 0.0101, 0.2, 0.89, 1.7] {
            assert!((t.back(t.at(v)) - v).abs() < 1e-9, "{v}");
        }
    }

    #[test]
    fn hue_curves_go_around() {
        let points = [[0.0, 0.5], [0.1, 0.9], [0.9, 0.5], [1.0, 0.5]];
        assert!((hue_at(&points, 0.0) - hue_at(&points, 1.0)).abs() < 1e-5);
        assert!((hue_at(&points, 0.1) - 0.9).abs() < 1e-5);
    }
}
