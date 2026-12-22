//! Asinh Stretch.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "ASINH STRETCH",
    group: "STRETCH",
    about: "Brightens faint data strongly and keeps star colors.",
    words: "arcsinh linear color",
    params: &[
        float("stretch", 0.0, 10.0, 0.0, 2),
        float("black", 0.0, 0.2, 0.0, 4),
        choice("color", &["Keep color", "Per channel"]),
    ],
    work: Work::Pixel(Pixel {
        names: &["split", "beta", "black", "range", "scale"],
        args: |n, _| {
            let (beta, black) = ((n.float(0) as f64).exp_m1(), n.float(1) as f64);
            let scale = if beta == 0.0 { 1.0 } else { 1.0 / beta.asinh() };
            Some([n.choice(2) as f64, beta, black, 1.0 / (1.0 - black), scale].map(|v| v as f32).into())
        },
        code: CODE,
    }),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    ..OP
};

/// The stretch of a value that has its black point at 0 already.
pub fn asinh(stretch: f64, x: f64) -> f64 {
    let beta = stretch.exp_m1();
    if beta == 0.0 { x } else { (beta * x).asinh() / beta.asinh() }
}

const CODE: &str = r"
// Accurate near zero, where the built-in one may not be.
fn asinh_exact(x: f32) -> f32 {
    let a = abs(x);
    if (a < 0.02) { return x * (1.0 - x * x / 6.0 * (1.0 - 0.45 * x * x)); }
    return sign(x) * log(a + sqrt(a * a + 1.0));
}
fn asinh_one(v: f32) -> f32 {
    let x = (v - $black) * $range;
    if ($beta == 0.0) { return x; }
    return asinh_exact($beta * x) * $scale;
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    if ($split == 0.0 && is_color()) {
        // One factor for all three channels keeps their ratios. The black point still comes off first.
        let l = luminance(v);
        let s = asinh_one(l);
        if (s == l - $black) { return v - $black; } // no rounding when nothing changes
        if (l - $black > 1e-9) { return (v - $black) * (s / (l - $black)); }
    }
    return vec3f(asinh_one(v.x), asinh_one(v.y), asinh_one(v.z));
}
";

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let (stretch, black) = (n.float(0), n.float(1));
    let of = |stretch: f32, x: f32| asinh(stretch as f64, ((x - black) / (1.0 - black)) as f64) as f32;
    let f = |x: f32| of(stretch, x);
    let each = |_: usize, v: f32| f(v);
    let live = if n.choice(2) == 0 { Live::Ratio(&f, black) } else { Live::Each(&each) };
    let a = Area::tone(ui, n, behind, 0, live);
    a.curve(&f);
    a.readout(&f);
    // One place on the curve to pull up and down, always in sight.
    let grip = black + (1.0 - black) * 0.2 * a.wide;
    match a.handles(ui, &[([grip, f(grip)], "stretch"), ([black, 0.0], "black")]) {
        Some((0, [_, y])) => {
            let (mut lo, mut hi) = (0.0f32, 10.0f32);
            for _ in 0..24 {
                let mid = (lo + hi) / 2.0;
                if of(mid, grip) < y { lo = mid } else { hi = mid }
            }
            vec![(0, lo)]
        }
        Some((_, [x, _])) => vec![(1, x)],
        None => vec![],
    }
}
