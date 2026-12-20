//! Star Detect. `engine/stars.rs` finds them.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "STAR DETECT",
    group: "ANALYSIS",
    about: "Finds stars and measures their size and brightness.",
    words: "points fwhm find",
    class: Class::Analysis,
    inputs: &[Ty::Image],
    output: Some(Ty::Points),
    params: &[
        float("threshold", 2.0, 50.0, 6.0, 1),
        float("smallest", 0.5, 10.0, 1.5, 1),
        float("largest", 2.0, 60.0, 20.0, 1),
    ],
    work: Work::Stars,
    ..OP
};
