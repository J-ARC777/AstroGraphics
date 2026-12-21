//! Dehaze: takes off a veil that lies over everything, such as glow of the sky.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "DEHAZE",
    group: "ADJUST",
    about: "Takes off a veil of light: what even the darkest places nearby have. White stays white.",
    words: "haze veil fog glow clarity contrast",
    params: &[float("amount", 0.0, 1.0, 0.5, 2), float("radius", 2.0, 200.0, 30.0, 0)],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    if n.float(0) > 0.0 {
        let r = (n.float(1) / at.scale).max(1.0);
        let darkest = c.add(&DARKEST, vec![0.0], 0, &[], 3.0);
        let floor = c.grow(darkest, r, -1.0);
        let veil = c.blur(floor, gaussian(r));
        c.add(&DEHAZE, vec![n.float(0)], veil, &[], 3.0);
    }
}

static DARKEST: Kernel = Kernel {
    names: &[],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let v = load_src(p);
    return vec3f(min(v.x, min(v.y, v.z)));
}
",
};

static DEHAZE: Kernel = Kernel {
    names: &["amount"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let veil = clamp(load_src(p).x * $amount, 0.0, 0.95);
    return (load_other(p) - veil) / (1.0 - veil);
}
",
};
