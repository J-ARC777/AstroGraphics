//! Resample: another size.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "RESAMPLE",
    group: "ADJUST",
    about: "Makes the image larger or smaller.",
    words: "geometry resize scale bin",
    inputs: &[Ty::Image],
    params: &[float("scale", 0.05, 4.0, 0.5, 3), choice("sampling", SAMPLING)],
    work: Work::Geometry(warp),
    ..OP
};

fn warp(n: &Node, from: [u32; 2]) -> Warp {
    let size = from.map(|v| ((v as f32 * n.float(0)).round() as u32).max(1));
    let step = [0, 1].map(|i| from[i] as f32 / size[i] as f32);
    Warp { size, m: [[step[0], 0.0], [0.0, step[1]]], t: [0.0; 2], sampling: n.choice(1) }
}
