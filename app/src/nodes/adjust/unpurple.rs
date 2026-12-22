//! Unpurple: the purple and blue fringes around bright stars, from the lens, made grey.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "UNPURPLE",
    group: "ADJUST",
    about: "Takes the purple or blue halos off bright stars, which lenses make. It works only around small bright \
            spots no wider than star size, out to the radius, and leaves the rest of the image alone, unlike SCNR.",
    words: "fringe halo chromatic aberration purple blue stars lens",
    only_color: true,
    params: &[
        float("amount", 0.0, 1.0, 1.0, 2),
        float("radius", 1.0, 50.0, 8.0, 0),
        float("threshold", 0.0, 0.5, 0.05, 3),
        float("star_size", 1.0, 20.0, 4.0, 0),
    ],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    if n.float(0) <= 0.0 {
        return;
    }
    let r = (n.float(1) / at.scale).max(1.0);
    // Small bright spots: what an opening of star size takes away. Larger bright areas stay in it.
    let star = (n.float(3) / at.scale).max(1.0);
    let shrunk = c.grow(0, star, -1.0);
    let opened = c.grow(shrunk, star, 1.0);
    let spots = c.add(&SPOTS, vec![n.float(2)], 0, &[opened], 3.0);
    let halo = c.grow(spots, r, 1.0);
    let soft = c.blur(halo, gaussian((r * 0.5).max(0.5)));
    c.add(&CLEAN, vec![n.float(0)], 0, &[soft], 2.0);
}

static SPOTS: Kernel = Kernel {
    names: &["threshold"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let lift = grey(load_src(p)) - grey(load_third(p));
    return vec3f(smoothstep($threshold, $threshold * 2.0 + 1e-4, lift));
}
",
};

static CLEAN: Kernel = Kernel {
    names: &["amount"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let v = load_src(p);
    let m = clamp(load_third(p).x, 0.0, 1.0) * $amount;
    // Blue above the others, and red with blue above green, are the fringe.
    let blue = max(v.z - max(v.x, v.y), 0.0);
    let purple = max(min(v.x, v.z) - v.y, 0.0);
    return v - m * vec3f(purple, 0.0, blue + purple);
}
",
};
