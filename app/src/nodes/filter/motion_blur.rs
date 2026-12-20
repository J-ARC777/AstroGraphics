//! Motion Blur: the mean along a line at any angle.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "MOTION BLUR",
    group: "FILTER",
    about: "Averages along a line.",
    words: "directional smear",
    params: &[float("length", 0.0, 200.0, 20.0, 0), float("angle", -90.0, 90.0, 0.0, 1)],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let half = n.float(0) / at.scale / 2.0;
    let a = n.float(1).to_radians();
    let steps = half.ceil().max(1.0);
    if half > 0.0 {
        let args = vec![a.cos() * half / steps, -a.sin() * half / steps, steps];
        c.add(&MOTION, args, 0, &[], (steps * 2.0 + 1.0) * 4.0);
    }
}

static MOTION: Kernel = Kernel {
    names: &["x", "y", "steps"],
    reach: |a| a[2] as u32 + 2,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let n = i32($steps);
    var sum = vec3f(0.0);
    for (var i = -n; i <= n; i++) {
        let q = vec2f($x, $y) * f32(i);
        let b = floor(q);
        let f = q - b;
        let a = vec2i(p) + vec2i(b);
        sum += mix(mix(near(a), near(a + vec2i(1, 0)), f.x), mix(near(a + vec2i(0, 1)), near(a + 1), f.x), f.y);
    }
    return sum / f32(2 * n + 1);
}
",
};
