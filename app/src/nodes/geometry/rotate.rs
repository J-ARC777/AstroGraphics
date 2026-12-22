//! Rotate: turns and flips.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "ROTATE",
    group: "GEOMETRY",
    about: "Turns and flips the image. The canvas grows so that nothing is lost.",
    words: "geometry flip mirror straighten turn",
    inputs: &[Ty::Image],
    params: &[
        choice("turn", &["0", "90", "180", "270"]),
        float("angle", -45.0, 45.0, 0.0, 2),
        choice("flip", &["None", "Horizontal", "Vertical"]),
        choice("sampling", SAMPLING),
    ],
    work: Work::Geometry(warp),
    ..OP
};

fn warp(n: &Node, size: [u32; 2]) -> Warp {
    let [w, h] = size.map(|v| v as f32);
    let angle = n.float(1);
    // Exact for quarter turns.
    let (s, c) = match n.choice(0) {
        0 => (0.0, 1.0),
        1 => (1.0, 0.0),
        2 => (0.0, -1.0),
        _ => (-1.0, 0.0f32),
    };
    let (s2, c2) = angle.to_radians().sin_cos();
    let (s, c) = if angle == 0.0 { (s, c) } else { (s * c2 + c * s2, c * c2 - s * s2) };
    let out = [(w * c.abs() + h * s.abs()).round().max(1.0), (w * s.abs() + h * c.abs()).round().max(1.0)];
    // Back from the turned image: first the turn, then the flip.
    let (fx, fy) = (if n.choice(2) == 1 { -1.0 } else { 1.0 }, if n.choice(2) == 2 { -1.0 } else { 1.0 });
    let m = [[c * fx, s * fx], [-s * fy, c * fy]];
    let mid = |row: [f32; 2], len: f32| len / 2.0 - row[0] * out[0] / 2.0 - row[1] * out[1] / 2.0;
    let sampling = if angle == 0.0 { 3 } else { n.choice(3) };
    Warp { size: out.map(|v| v as u32), m, t: [mid(m[0], w), mid(m[1], h)], sampling }
}
