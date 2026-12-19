//! The math of the stretch nodes, written from the published formulas. The shader gets numbers that are
//! worked out here once; the functions also serve tests, StarNet's linear input and APPLY AS NODE.
//!
//! None of them clamps. Outside their range the curves go on in a straight line.
use crate::doc::{Kind, Node};

/// Midtones transfer function between a black point and a white point.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mtf {
    pub shadows: f64,
    pub midtones: f64,
    pub highlights: f64,
}

impl Mtf {
    fn scale(&self) -> f64 {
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

/// Generalized hyperbolic stretch. `d` is how strong, `b` how local, `sp` the brightness that gains most.
/// Below `lp` and above `hp` it is a straight line.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ghs {
    d: f64,
    b: f64,
    sp: f64,
    lp: f64,
    hp: f64,
}

impl Ghs {
    pub fn new(stretch: f64, b: f64, sp: f64, lp: f64, hp: f64) -> Self {
        // These two values have formulas of their own, and the general one fails close to them.
        let b = [0.0, -1.0].into_iter().find(|s| (b - s).abs() < 0.005).unwrap_or(b);
        Self { d: stretch.exp_m1(), b, sp, lp: lp.min(sp), hp: hp.max(sp) }
    }

    /// Contrast at a distance from the symmetry point.
    fn slope(&self, u: f64) -> f64 {
        let Self { d, b, .. } = *self;
        if b == 0.0 {
            d * (-d * u).exp()
        } else if b < 0.0 {
            d * (1.0 - b * d * u).powf(1.0 / b)
        } else {
            d * (1.0 + b * d * u).powf(-(1.0 + b) / b)
        }
    }

    /// The area under `slope` from 0 to `u`.
    fn area(&self, u: f64) -> f64 {
        let Self { d, b, .. } = *self;
        if b == 0.0 {
            -(-d * u).exp_m1()
        } else if b == -1.0 {
            (d * u).ln_1p()
        } else if b < 0.0 {
            (1.0 - (1.0 - b * d * u).powf((b + 1.0) / b)) / (b + 1.0)
        } else {
            1.0 - (1.0 + b * d * u).powf(-1.0 / b)
        }
    }

    fn raw(&self, x: f64) -> f64 {
        let Self { sp, lp, hp, .. } = *self;
        if x < lp {
            -self.area(sp - lp) + self.slope(sp - lp) * (x - lp)
        } else if x < sp {
            -self.area(sp - x)
        } else if x < hp {
            self.area(x - sp)
        } else {
            self.area(hp - sp) + self.slope(hp - sp) * (x - hp)
        }
    }

    /// 0 stays 0 and 1 stays 1.
    #[cfg(test)]
    pub fn at(&self, x: f64) -> f64 {
        if self.d == 0.0 { x } else { (self.raw(x) - self.raw(0.0)) / (self.raw(1.0) - self.raw(0.0)) }
    }
}

/// Asinh stretch of a value that has its black point at 0 already.
#[cfg(test)]
pub fn asinh(stretch: f64, x: f64) -> f64 {
    let beta = stretch.exp_m1();
    if beta == 0.0 { x } else { (beta * x).asinh() / beta.asinh() }
}

/// Numbers for the shader: which function, whether to keep colors, then its own.
pub fn args(n: &Node) -> Vec<f32> {
    let p = |i: usize| n.float(i) as f64;
    let (function, color, own) = match n.kind {
        Kind::Mtf => {
            let t = Mtf { shadows: p(0), midtones: p(1), highlights: p(2) };
            (0, false, vec![t.shadows, t.midtones, t.scale()])
        }
        Kind::Ghs => {
            let g = Ghs::new(p(0), p(1), p(2), p(3), p(4));
            let (low, high) = (g.sp - g.lp, g.hp - g.sp);
            let ends = [-g.area(low), g.slope(low), g.area(high), g.slope(high)];
            let first = g.raw(0.0);
            let scale = if g.d == 0.0 { 1.0 } else { 1.0 / (g.raw(1.0) - first) };
            let mut all = vec![g.d, g.b, g.sp, g.lp, g.hp];
            all.extend(ends);
            all.extend([first, scale]);
            (1, n.choice(5) == 1, all)
        }
        Kind::Asinh => {
            let beta = p(0).exp_m1();
            let scale = if beta == 0.0 { 1.0 } else { 1.0 / beta.asinh() };
            (2, n.choice(2) == 0, vec![beta, p(1), 1.0 / (1.0 - p(1)), scale])
        }
        _ => unreachable!("not a stretch node"),
    };
    [function as f32, color as u32 as f32].into_iter().chain(own.into_iter().map(|v| v as f32)).collect()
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
    fn ghs_is_smooth_rising_and_keeps_both_ends() {
        for b in [-4.0, -1.0, -0.998, -0.3, 0.0, 0.004, 0.02, 1.0, 12.0] {
            for (sp, lp, hp) in [(0.0, 0.0, 1.0), (0.1, 0.02, 0.8), (0.5, 0.5, 0.5), (1.0, 0.3, 0.4)] {
                let g = Ghs::new(4.0, b, sp, lp, hp);
                assert!(g.at(0.0).abs() < 1e-12 && (g.at(1.0) - 1.0).abs() < 1e-12);
                let mut last = g.at(-0.2);
                for i in -199..1200 {
                    let v = g.at(i as f64 * 1e-3);
                    assert!(v >= last && v.is_finite(), "b {b} sp {sp} at {i}"); // equal where it is saturated
                    last = v;
                }
                // The area really is the area: no jump in contrast where the pieces meet.
                for x in [g.lp, g.sp, g.hp] {
                    let h = 1e-7;
                    let (l, r) = ((g.at(x) - g.at(x - h)) / h, (g.at(x + h) - g.at(x)) / h);
                    assert!((l - r).abs() < 1e-3 * l.max(1.0), "b {b} at {x}: {l} and {r}");
                }
            }
        }
        // The contrast is highest at the symmetry point.
        let g = Ghs::new(3.0, 2.0, 0.3, 0.0, 1.0);
        let gain = |x: f64| g.at(x + 1e-4) - g.at(x - 1e-4);
        assert!(gain(0.3) > gain(0.2) && gain(0.3) > gain(0.4));
    }
}
