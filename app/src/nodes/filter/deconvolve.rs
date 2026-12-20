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
        // How much the dark rings around bright stars are held back.
        float("deringing", 0.0, 1.0, 1.0, 2),
    ],
    work: Work::Passes(passes),
    detail: Some(|n| n.float(0)),
    old: Some((1, |mut p| {
        p.push("0".into()); // version 1 left the rings in
        p
    })),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let noise = c.noise(at);
    // From the full width at half height to the spread of the bell curve.
    let sigma = n.float(0) / 2.3548 / at.scale;
    if sigma >= 0.25 {
        let w = gaussian(sigma);
        let keep = n.float(3);
        // Light that was spread out cannot leave a place darker than all around it.
        let darkest = if keep > 0.0 { c.grow(0, (n.float(0) / at.scale).max(1.0), -1.0) } else { 0 };
        let mut guess = 0;
        for _ in 0..n.float(1) as usize {
            let blurred = c.blur(guess, w.clone());
            let ratio = c.add(&RATIO, noise.map(|s| s * n.float(2)).into(), blurred, &[], 3.0);
            let back = c.blur(ratio, w.clone());
            guess = c.add(&PRODUCT, vec![keep], back, &[guess, darkest], 5.0);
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
    names: &["keep"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let v = load_src(p) * load_third(p);
    if ($keep <= 0.0) { return v; }
    return max(v, mix(v, load_extra3(p), $keep));
}
",
};
