//! Lens Profile: straightens what a lens bent (radial distortion, Brown's model).
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "LENS PROFILE",
    group: "ADJUST",
    about: "Corrects barrel and pincushion distortion with the numbers of a lens profile (k1, k2), \
            counted from the middle to the corner. Zoom fills the edges.",
    words: "distortion barrel pincushion lens correction geometry",
    params: &[float("k1", -0.5, 0.5, 0.0, 3), float("k2", -0.2, 0.2, 0.0, 3), float("zoom", 0.5, 1.5, 1.0, 3)],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let [k1, k2, zoom] = [0, 1, 2].map(|i| n.float(i));
    if k1 == 0.0 && k2 == 0.0 && zoom == 1.0 {
        return;
    }
    let [w, h] = at.full.map(|v| v as f32 / at.scale);
    let half = w.hypot(h) / 2.0;
    // The farthest any pixel comes from, out to the corners.
    let shift = (0..=64).map(|i| i as f32 / 64.0).map(|r| (r * (1.0 + k1 * r * r + k2 * r.powi(4)) / zoom - r).abs());
    let reach = shift.fold(0.0, f32::max) * half + 3.0;
    c.add(&LENS, vec![w / 2.0, h / 2.0, half, k1, k2, zoom, reach.ceil()], 0, &[], 16.0);
}

static LENS: Kernel = Kernel {
    names: &["cx", "cy", "half", "k1", "k2", "zoom", "reach"],
    reach: |a| a[6] as u32,
    code: r"
// Catmull-Rom between 4 × 4 pixels.
fn lens_at(q: vec2f) -> vec3f {
    let b = floor(q);
    let t = q - b;
    let a = vec2i(b);
    let w0 = ((-0.5 * t + 1.0) * t - 0.5) * t;
    let w1 = (1.5 * t - 2.5) * t * t + 1.0;
    let w2 = ((-1.5 * t + 2.0) * t + 0.5) * t;
    let w3 = (0.5 * t - 0.5) * t * t;
    let wx = array<f32, 4>(w0.x, w1.x, w2.x, w3.x);
    let wy = array<f32, 4>(w0.y, w1.y, w2.y, w3.y);
    var sum = vec3f(0.0);
    for (var j = 0; j < 4; j++) {
        var row = vec3f(0.0);
        for (var i = 0; i < 4; i++) { row += near(a + vec2i(i - 1, j - 1)) * wx[i]; }
        sum += row * wy[j];
    }
    return sum;
}
fn kernel(p: vec2u) -> vec3f {
    let c = vec2f($cx, $cy);
    let d = (vec2f(p) + 0.5 - c) / $half;
    let r2 = dot(d, d);
    let f = (1.0 + $k1 * r2 + $k2 * r2 * r2) / $zoom;
    return lens_at(c + d * $half * f - 0.5);
}
",
};
