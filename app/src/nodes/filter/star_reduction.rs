//! Star Reduction: makes stars smaller or fainter, and leaves what is larger than a star alone.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "STAR REDUCTION",
    group: "FILTER",
    about: "Makes stars smaller or fainter. It finds small bright spots, up to star size, and shrinks them by up to \
            the shrink radius or pulls them towards the sky around them. Nebulae and other large shapes stay. \
            Works best after the stretch.",
    words: "stars smaller shrink reduce minimize morphological",
    params: &[
        float("amount", 0.0, 1.0, 0.5, 2),
        float("star_size", 1.0, 30.0, 6.0, 0),
        float("shrink", 1.0, 10.0, 2.0, 0),
        float("threshold", 0.0, 0.5, 0.02, 3),
        choice("mode", &["Shrink", "Dim"]),
    ],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    if n.float(0) <= 0.0 {
        return;
    }
    let star = (n.float(1) / at.scale).max(1.0);
    // What an opening of star size takes away is the stars.
    let shrunk = c.grow(0, star, -1.0);
    let sky = c.grow(shrunk, star, 1.0);
    let mask = c.add(&MASK, vec![n.float(3)], 0, &[sky], 3.0);
    let mask = c.grow(mask, (n.float(2) / at.scale).max(1.0), 1.0);
    let mask = c.blur(mask, gaussian((n.float(2) / at.scale * 0.5).max(0.5)));
    let goal = if n.choice(4) == 0 { c.grow(0, (n.float(2) / at.scale).max(1.0), -1.0) } else { sky };
    c.add(&REDUCE, vec![n.float(0)], 0, &[mask, goal], 3.0);
}

static MASK: Kernel = Kernel {
    names: &["threshold"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let lift = grey(load_src(p)) - grey(load_third(p));
    return vec3f(smoothstep($threshold, $threshold * 2.0 + 1e-4, lift));
}
",
};

static REDUCE: Kernel = Kernel {
    names: &["amount"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let v = load_src(p);
    let m = clamp(load_third(p).x, 0.0, 1.0) * $amount;
    // Never brighter than before.
    return mix(v, min(v, load_extra3(p)), m);
}
",
};
