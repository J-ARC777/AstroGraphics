//! Banding Reduction: smooths steps in smooth areas, such as a sky saved in 8 bits, and dithers them.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "BANDING REDUCTION",
    group: "NOISE",
    about: "Smooths the steps of a gradient, such as a sky after a strong stretch of 8 or 16 bit data, and adds a \
            little dither so that they do not come back. Only areas that differ from their surroundings by less \
            than the threshold change; edges and stars stay.",
    words: "posterize steps gradient dither smooth deband",
    params: &[
        float("threshold", 0.0, 0.05, 0.01, 4),
        float("radius", 1.0, 32.0, 8.0, 0),
        float("dither", 0.0, 1.0, 0.5, 2),
    ],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    if n.float(0) <= 0.0 {
        return;
    }
    let smooth = c.blur(0, gaussian((n.float(1) / at.scale).max(0.5)));
    c.add(&DEBAND, vec![n.float(0), n.float(2), at.scale], 0, &[smooth], 3.0);
}

static DEBAND: Kernel = Kernel {
    names: &["threshold", "dither", "scale"],
    reach: |_| 0,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let v = load_src(p);
    let s = load_third(p);
    // Fully smooth where the difference is well below the threshold, untouched above it.
    let d = max(abs(v.x - s.x), max(abs(v.y - s.y), abs(v.z - s.z)));
    let w = 1.0 - smoothstep($threshold * 0.5, $threshold, d);
    // Dither of about one step of 8 bits, on the grid of the full image, so that previews look alike.
    let r = random(vec2u(vec2f(p) * $scale), 7u);
    let dn = (r.x + r.y - 1.0) * $dither / 255.0;
    return mix(v, s + dn, w);
}
",
};
