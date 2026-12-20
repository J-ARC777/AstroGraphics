//! High Pass: what a blurred copy lacks.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "HIGH PASS",
    group: "FILTER",
    about: "Keeps only structures smaller than the radius, around middle grey.",
    words: "detail overlay",
    params: &[float("radius", 0.3, 100.0, 5.0, 1), float("grey", 0.0, 1.0, 0.5, 2)],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let blurred = c.blur(0, gaussian(n.float(0) / at.scale));
    c.add(&REST, vec![n.float(1)], blurred, &[], 3.0);
}

static REST: Kernel = Kernel {
    names: &["grey"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f { return load_other(p) - load_src(p) + $grey; }
",
};
