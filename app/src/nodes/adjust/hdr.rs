//! HDR Multiscale: bright large areas darker, small detail as it is.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "HDR MULTISCALE",
    group: "ADJUST",
    about: "Brings bright areas larger than the radius down, such as the core of a nebula, and keeps the \
            detail in them. Below the pivot nothing changes.",
    words: "dynamic range compress tone mapping core high dynamic",
    params: &[
        float("compress", 0.0, 1.0, 0.5, 2),
        float("radius", 4.0, 300.0, 60.0, 0),
        float("pivot", 0.01, 1.0, 0.25, 2),
    ],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    if n.float(0) > 0.0 {
        let log = c.add(&LOG, vec![0.0], 0, &[], 3.0);
        let base = c.blur(log, gaussian(n.float(1) / at.scale));
        c.add(&HDR, vec![n.float(0), n.float(2).log2()], base, &[], 3.0);
    }
}

/// Brightness in stops.
static LOG: Kernel = Kernel {
    names: &[],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f { return vec3f(log2(max(grey(load_src(p)), 1e-6))); }
",
};

static HDR: Kernel = Kernel {
    names: &["compress", "pivot"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let above = max(load_src(p).x - $pivot, 0.0);
    return load_other(p) * exp2(-$compress * above);
}
",
};
