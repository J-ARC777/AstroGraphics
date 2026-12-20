//! Surface Blur: the mean of near pixels that are alike.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "SURFACE BLUR",
    group: "FILTER",
    about: "Smooths areas and leaves edges alone.",
    words: "bilateral smooth edge",
    params: &[float("radius", 1.0, 12.0, 4.0, 1), float("range", 0.001, 0.5, 0.05, 3)],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let s = (n.float(0) / at.scale).max(0.3);
    let r = (s * 2.0).ceil();
    let args = vec![r, 0.5 / (s * s), 0.5 / (n.float(1) * n.float(1))];
    c.add(&BILATERAL, args, 0, &[], (2.0 * r + 1.0).powi(2));
}

/// `space` and `range` are one half over the square of the widths.
static BILATERAL: Kernel = Kernel {
    names: &["reach", "space", "range"],
    reach: |a| a[0] as u32,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let r = i32($reach);
    let here = load_src(p);
    var sum = vec3f(0.0);
    var all = 0.0;
    for (var y = -r; y <= r; y++) {
        for (var x = -r; x <= r; x++) {
            let v = near(vec2i(p) + vec2i(x, y));
            let d = v - here;
            let w = exp(-f32(x * x + y * y) * $space - dot(d, d) / 3.0 * $range);
            sum += v * w;
            all += w;
        }
    }
    return sum / all;
}
",
};
