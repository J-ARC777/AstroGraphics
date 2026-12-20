//! Local Contrast: the difference from the surroundings, made stronger or weaker.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "LOCAL CONTRAST",
    group: "ADJUST",
    about: "Strengthens or softens structures of about this size.",
    words: "clarity texture detail",
    params: &[
        float("amount", -1.0, 2.0, 0.5, 2).was(-1.0, 3.0),
        float("radius", 1.0, 200.0, 30.0, 0),
        choice("midtones", &["On", "Off"]),
    ],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    if n.float(0) != 0.0 {
        let around = c.blur(0, gaussian(n.float(1) / at.scale));
        c.add(&LOCAL, vec![n.float(0), 1.0 - n.choice(2) as f32], around, &[], 3.0);
    }
}

static LOCAL: Kernel = Kernel {
    names: &["amount", "protect"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let o = load_other(p);
    let l = clamp(grey(o), 0.0, 1.0);
    let w = select(1.0, 4.0 * l * (1.0 - l), $protect != 0.0);
    return o + (grey(o) - grey(load_src(p))) * w * $amount;
}
",
};
