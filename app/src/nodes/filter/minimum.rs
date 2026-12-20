//! Minimum: the darkest value nearby.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "MINIMUM",
    group: "FILTER",
    about: "Takes the darkest value nearby. Shrinks stars.",
    words: "erode morphology star reduction",
    params: &[float("radius", 0.0, 50.0, 1.0, 0)],
    work: Work::Passes(|n, at, c| _ = c.grow(0, n.float(0) / at.scale, -1.0)),
    ..OP
};
