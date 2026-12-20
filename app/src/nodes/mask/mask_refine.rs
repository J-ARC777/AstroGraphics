//! Mask Refine: grows, feathers, tightens and inverts a mask.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "MASK REFINE",
    group: "MASK",
    about: "Grows or shrinks, feathers, tightens and inverts a mask.",
    words: "blur invert dilate erode levels",
    inputs: &[Ty::Mask],
    params: &[
        float("grow", -50.0, 50.0, 0.0, 0),
        float("feather", 0.0, 100.0, 0.0, 1),
        float("black", 0.0, 1.0, 0.0, 2),
        float("white", 0.0, 1.0, 1.0, 2),
        choice("invert", OFF_ON),
    ],
    work: Work::Passes(passes),
    ..MASK
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let grow = n.float(0) / at.scale;
    let mut from = c.grow(0, grow.abs(), grow.signum());
    if n.float(1) > 0.0 {
        from = c.blur(from, gaussian(n.float(1) / at.scale));
    }
    let range = (n.float(3) - n.float(2)).max(1e-4);
    c.add(&REFINE, vec![n.float(2), 1.0 / range, n.choice(4) as f32], from, &[], 1.0);
}

static REFINE: Kernel = Kernel {
    names: &["black", "scale", "invert"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let m = clamp((load_src(p).x - $black) * $scale, 0.0, 1.0);
    return vec3f(select(m, 1.0 - m, $invert != 0.0));
}
",
};
