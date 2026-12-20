//! Deconvolution (Richardson-Lucy).
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "DECONVOLUTION",
    group: "FILTER",
    about: "Reverses the blur of air and optics, for linear data (Richardson-Lucy).",
    words: "sharpen restore psf",
    params: &[
        float("fwhm", 1.0, 12.0, 3.0, 2),
        float("iterations", 1.0, 50.0, 10.0, 0),
        float("protect", 0.0, 10.0, 2.0, 1),
    ],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let noise = c.noise(at);
    // From the full width at half height to the spread of the bell curve.
    let sigma = n.float(0) / 2.3548 / at.scale;
    if sigma >= 0.25 {
        let w = gaussian(sigma);
        let mut guess = 0;
        for _ in 0..n.float(1) as usize {
            let blurred = c.blur(guess, w.clone());
            let ratio = c.add(&RATIO, noise.map(|s| s * n.float(2)).into(), blurred, &[], 3.0);
            let back = c.blur(ratio, w.clone());
            guess = c.add(&PRODUCT, vec![0.0], back, &[guess], 4.0);
        }
    }
}

/// How much the image differs from the blurred guess, noise left out.
static RATIO: Kernel = Kernel {
    names: &["r", "g", "b"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let a = load_src(p);
    let d = soften(load_other(p) - a, vec3f($r, $g, $b));
    return select(vec3f(1.0), max((a + d) / max(a, vec3f(1e-9)), vec3f(0.0)), a > vec3f(1e-9));
}
",
};

static PRODUCT: Kernel = Kernel {
    names: &[],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f { return load_src(p) * load_third(p); }
",
};
