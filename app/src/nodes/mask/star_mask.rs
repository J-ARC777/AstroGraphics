//! Star Mask: a soft disc on every star. `engine/stars.rs` draws it.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "STAR MASK",
    group: "MASK",
    about: "Draws a soft disc on every star that Star Detect found.",
    words: "points",
    inputs: &[Ty::Points],
    params: &[float("size", 0.2, 5.0, 1.5, 2), float("softness", 0.0, 1.0, 0.5, 2)],
    work: Work::Drawn(|n, stars, size, scale| star_disc(stars, size, scale, n.float(0), n.float(1))),
    ..MASK
};
