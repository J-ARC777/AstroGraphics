//! Transform: moves, scales and turns the image on a canvas of the same size.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "TRANSFORM",
    group: "GEOMETRY",
    about: "Moves, scales and turns the image on a canvas of its own size, around its center. What leaves the \
            canvas is cut off, and what comes in is black. To keep everything, use ROTATE or RESAMPLE.",
    words: "geometry move translate offset shift scale zoom rotate turn position",
    params: &[
        float("x", -1.0, 1.0, 0.0, 3),
        float("y", -1.0, 1.0, 0.0, 3),
        dark("scale", 0.05, 8.0, 1.0, 3),
        float("angle", -180.0, 180.0, 0.0, 2),
        choice("sampling", SAMPLING),
    ],
    work: Work::Geometry(warp),
    ..OP
};

fn warp(n: &Node, size: [u32; 2]) -> Warp {
    let [w, h] = size.map(|v| v as f32);
    let (s, c) = n.float(3).to_radians().sin_cos();
    let k = 1.0 / n.float(2).max(1e-3);
    // From the result back to the source: take off the move, turn back, scale back, around the center.
    let m = [[c * k, s * k], [-s * k, c * k]];
    let (cx, cy) = (w / 2.0 + n.float(0) * w, h / 2.0 + n.float(1) * h);
    let t = [w / 2.0 - m[0][0] * cx - m[0][1] * cy, h / 2.0 - m[1][0] * cx - m[1][1] * cy];
    let plain = n.float(3) == 0.0 && n.float(2) == 1.0;
    Warp { size, m, t, sampling: if plain && t.iter().all(|v| v.fract() == 0.0) { NEAREST } else { n.choice(4) } }
}
