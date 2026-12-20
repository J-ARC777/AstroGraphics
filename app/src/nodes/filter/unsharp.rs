//! Unsharp Mask: adds the difference from a blurred copy.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "UNSHARP MASK",
    group: "FILTER",
    about: "Sharpens by adding the difference from a blurred copy.",
    words: "sharpen detail",
    params: &[
        float("radius", 0.3, 50.0, 2.0, 1),
        float("amount", 0.0, 3.0, 0.8, 2).was(0.0, 5.0),
        float("threshold", 0.0, 0.1, 0.0, 4),
    ],
    work: Work::Passes(passes),
    detail: Some(|n| n.float(0) * 2.0),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    if n.float(1) > 0.0 {
        let blurred = c.blur(0, gaussian(n.float(0) / at.scale));
        c.add(&SHARPEN, vec![n.float(1), n.float(2)], blurred, &[], 3.0);
    }
}

static SHARPEN: Kernel = Kernel {
    names: &["amount", "threshold"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let o = load_other(p);
    return o + soften(o - load_src(p), vec3f($threshold)) * $amount;
}
",
};
