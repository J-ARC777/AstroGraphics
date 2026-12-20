//! Shadows Highlights: up to two stops where the surroundings are dark or bright.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "SHADOWS HIGHLIGHTS",
    group: "ADJUST",
    about: "Lifts shadows and holds back highlights, and keeps local contrast.",
    words: "recover fill light tone",
    params: &[
        float("shadows", -1.0, 1.0, 0.3, 2),
        float("highlights", -1.0, 1.0, 0.3, 2),
        float("radius", 1.0, 200.0, 40.0, 0),
    ],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let (shadows, highlights) = (n.float(0), n.float(1));
    if shadows != 0.0 || highlights != 0.0 {
        let around = c.blur(0, gaussian(n.float(2) / at.scale));
        c.add(&TONE, vec![shadows, highlights], around, &[], 3.0);
    }
}

static TONE: Kernel = Kernel {
    names: &["shadows", "highlights"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let l = clamp(grey(load_src(p)), 0.0, 1.0);
    let s = 1.0 - l;
    return load_other(p) * exp2(2.0 * ($shadows * s * s * s - $highlights * l * l * l));
}
",
};
