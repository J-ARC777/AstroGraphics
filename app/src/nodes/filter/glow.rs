//! Glow: bright parts shine into their surroundings.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "GLOW",
    group: "FILTER",
    about: "Lets bright parts shine into their surroundings.",
    words: "bloom orton halation soft",
    params: &[
        float("radius", 1.0, 200.0, 30.0, 0),
        float("amount", 0.0, 2.0, 0.4, 2),
        float("threshold", 0.0, 1.0, 0.5, 2)
            .tip("Only what is brighter than this shines. Soft light uses the whole image."),
        choice("mode", &["Screen", "Add", "Soft light"]),
    ],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    if n.float(1) > 0.0 {
        // Soft light needs the whole image, or it would darken what is below the threshold.
        let bright = if n.choice(3) == 2 { 0 } else { c.add(&ABOVE, vec![n.float(2)], 0, &[], 3.0) };
        let shine = c.blur(bright, gaussian(n.float(0) / at.scale));
        c.add(&GLOW, vec![n.float(1), n.choice(3) as f32], shine, &[], 3.0);
    }
}

static ABOVE: Kernel = Kernel {
    names: &["threshold"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f { return max(load_src(p) - $threshold, vec3f(0.0)); }
",
};

static GLOW: Kernel = Kernel {
    names: &["amount", "mode"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let a = load_src(p);
    let o = load_other(p);
    let g = a * $amount;
    if ($mode == 0.0) { return o + g - o * g; }
    if ($mode == 1.0) { return o + g; }
    return o + ((1.0 - 2.0 * a) * o * o + 2.0 * a * o - o) * $amount;
}
",
};
