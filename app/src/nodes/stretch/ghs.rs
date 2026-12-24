//! GHS Stretch: the generalized hyperbolic stretch, from its published formulas.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "GHS STRETCH",
    group: "STRETCH",
    about: "Adds contrast around one brightness, the symmetry point, and protects the shadows and highlights. Click \
            the histogram to put the symmetry point there. Below shadows and above highlights the curve is a straight \
            line. Shadows ends at the symmetry point and highlights begins there; moving that point takes them along.",
    words: "generalized hyperbolic linear contrast",
    params: &[
        float("stretch", 0.0, 10.0, 0.0, 2),
        float("focus", -5.0, 15.0, 0.0, 2),
        dark("symmetry", 0.0, 1.0, 0.0, 4),
        dark("shadows", 0.0, 1.0, 0.0, 4),
        float("highlights", 0.0, 1.0, 1.0, 4),
        choice("color", &["Per channel", "Keep color"]).first(1),
    ],
    work: Work::Pixel(Pixel {
        names: &["keep", "d", "b", "sp", "lp", "hp", "low", "low_slope", "high", "high_slope", "first", "scale"],
        args,
        code: CODE,
    }),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    settle: Some(settle),
    ..OP
};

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
    pub fn at(&self, x: f64) -> f64 {
        if self.d == 0.0 { x } else { (self.raw(x) - self.raw(0.0)) / (self.raw(1.0) - self.raw(0.0)) }
    }
}

/// Shadows, symmetry and highlights stay in this order. The symmetry point pushes the others, and they stop at it.
fn settle(n: &mut Node, changed: usize) {
    // Numbers from data nodes come later, and only the curve can sort them.
    if !(2..=4).contains(&changed) || (2..=4).any(|i| n.bound(i).is_some()) {
        return;
    }
    let sp = n.float(2);
    n.params[3] = Value::Float(n.float(3).min(sp));
    n.params[4] = Value::Float(n.float(4).max(sp));
}

fn of(n: &Node) -> Ghs {
    let [d, b, sp, lp, hp] = [0, 1, 2, 3, 4].map(|i| n.float(i) as f64);
    Ghs::new(d, b, sp, lp, hp)
}

/// The shader gets numbers that are worked out here once.
fn args(n: &Node, _: &At) -> Option<Vec<f32>> {
    let g = of(n);
    let (low, high) = (g.sp - g.lp, g.hp - g.sp);
    let first = g.raw(0.0);
    let scale = if g.d == 0.0 { 1.0 } else { 1.0 / (g.raw(1.0) - first) };
    let mut all = vec![n.choice(5) as f64, g.d, g.b, g.sp, g.lp, g.hp];
    all.extend([-g.area(low), g.slope(low), g.area(high), g.slope(high), first, scale]);
    Some(all.into_iter().map(|v| v as f32).collect())
}

const CODE: &str = r"
// The area under the contrast curve, from the symmetry point out.
fn ghs_area(u: f32) -> f32 {
    let d = $d * u;
    let b = $b;
    if (b == 0.0) { return 1.0 - exp(-d); }
    if (b == -1.0) { return log(1.0 + d); }
    if (b < 0.0) { return (1.0 - pow(1.0 - b * d, (b + 1.0) / b)) / (b + 1.0); }
    return 1.0 - pow(1.0 + b * d, -1.0 / b);
}
fn ghs(v: f32) -> f32 {
    if ($d == 0.0) { return v; }
    var o: f32;
    if (v < $lp) { o = $low + $low_slope * (v - $lp); }
    else if (v < $sp) { o = -ghs_area($sp - v); }
    else if (v < $hp) { o = ghs_area(v - $sp); }
    else { o = $high + $high_slope * (v - $hp); }
    return (o - $first) * $scale;
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    if ($keep != 0.0 && is_color()) {
        // One factor for all three channels keeps their ratios.
        let l = luminance(v);
        let s = ghs(l);
        if (s == l) { return v; } // no rounding when nothing changes
        if (l > 1e-9) { return v * (s / l); }
    }
    return vec3f(ghs(v.x), ghs(v.y), ghs(v.z));
}
";

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let g = of(n);
    let f = |x: f32| g.at(x as f64) as f32;
    let quick = table(&f);
    let each = |_: usize, v: f32| quick(v);
    let live = if n.choice(5) == 1 { Live::Ratio(&f, 0.0) } else { Live::Each(&each) };
    let a = Area::tone(ui, n, behind, 0, live);
    a.curve(&f);
    a.readout(&f);
    // The limits sit in the corners that the curve leaves free.
    let [sp, lp, hp] = [2, 3, 4].map(|i| n.float(i));
    a.line(lp);
    a.line(hp);
    let spots = [([sp, f(sp)], "symmetry"), ([lp, 1.0], "shadows"), ([hp, 0.0], "highlights")];
    if let Some(x) = a.clicked(&spots) {
        return vec![(2, x)];
    }
    match a.handles(ui, &spots) {
        Some((0, [x, _])) => vec![(2, x)],
        Some((1, [x, _])) => vec![(3, x.min(sp))],
        Some((_, [x, _])) => vec![(4, x.max(sp))],
        None => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_symmetry_point_pushes_and_the_others_stop_at_it() {
        use crate::application::graph::doc::{Doc, Edit, History};
        let (mut d, mut h) = (Doc::default(), History::default());
        d.nodes.insert(1, std::sync::Arc::new(Node::new(Kind::Ghs, "G".into(), Default::default())));
        let mut set = |edit: Edit| {
            h.run(&mut d, edit).unwrap();
            [2, 3, 4].map(|i| d.nodes[&1].float(i))
        };
        let one = |param, v| Edit::Set { id: 1, param, value: Value::Float(v) };
        assert_eq!(set(one(2, 0.3)), [0.3, 0.0, 1.0]);
        assert_eq!(set(one(3, 0.8)), [0.3, 0.3, 1.0]);
        assert_eq!(set(one(4, 0.1)), [0.3, 0.3, 0.3]);
        assert_eq!(set(one(2, 0.2)), [0.2, 0.2, 0.3]);
        assert_eq!(set(one(2, 0.5)), [0.5, 0.2, 0.5]);
        assert_eq!(set(Edit::Reset { id: 1, params: vec![2] }), [0.0, 0.0, 0.5]);
        assert_eq!(set(Edit::SetAll { id: 1, values: vec![(3, 0.6), (4, 0.9), (2, 0.7)] }), [0.7, 0.6, 0.9]);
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
