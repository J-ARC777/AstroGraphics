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
