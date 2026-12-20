//! Maximum: the brightest value nearby.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "MAXIMUM",
    group: "FILTER",
    about: "Takes the brightest value nearby.",
    words: "dilate morphology",
    params: &[float("radius", 0.0, 50.0, 1.0, 0)],
    work: Work::Passes(|n, at, c| _ = c.grow(0, n.float(0) / at.scale, 1.0)),
    ..OP
};
