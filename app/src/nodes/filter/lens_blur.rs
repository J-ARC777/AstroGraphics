//! Lens Blur: a disc, as an out-of-focus lens makes it, with bright spots that stay bright.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "LENS BLUR",
    group: "FILTER",
    about: "Blurs with a disc, as a lens out of focus does. Highlights keep bright, round shapes.",
    words: "bokeh defocus disc depth",
    params: &[float("radius", 0.0, 100.0, 10.0, 1), float("highlights", 0.0, 1.0, 0.3, 2)],
    work: Work::Passes(passes),
    ..OP
};

/// The most places one pixel reads.
const MOST: f32 = 300.0;

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let r = n.float(0) / at.scale;
    if r < 0.5 {
        return;
    }
    let count = (std::f32::consts::PI * r * r).round().clamp(1.0, MOST);
    // Bright light weighs more when it is spread, as it does in a lens.
    let power = 1.0 + 4.0 * n.float(1);
    let from = if power > 1.0 { c.add(&POWER, vec![power], 0, &[], 1.0) } else { 0 };
    let disc = c.add(&DISC, vec![r, count], from, &[], count * 4.0);
    if power > 1.0 {
        c.add(&POWER, vec![1.0 / power], disc, &[], 1.0);
    }
}

static POWER: Kernel = Kernel {
    names: &["power"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let v = load_src(p);
    return sign(v) * pow(abs(v), vec3f($power));
}
",
};

static DISC: Kernel = Kernel {
    names: &["radius", "count"],
    reach: |a| a[0].ceil() as u32 + 2,
    code: r"
fn disc_at(q: vec2f) -> vec3f {
    let b = floor(q);
    let f = q - b;
    let a = vec2i(b);
    return mix(mix(near(a), near(a + vec2i(1, 0)), f.x), mix(near(a + vec2i(0, 1)), near(a + 1), f.x), f.y);
}
fn kernel(p: vec2u) -> vec3f {
    // Evenly over the disc, on a spiral (Vogel).
    let n = i32($count);
    var sum = vec3f(0.0);
    for (var i = 0; i < n; i++) {
        let r = $radius * sqrt((f32(i) + 0.5) / f32(n));
        let a = f32(i) * 2.3999632;
        sum += disc_at(vec2f(p) + r * vec2f(cos(a), sin(a)));
    }
    return sum / f32(n);
}
",
};
