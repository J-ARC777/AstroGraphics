//! Gauss Blur.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "GAUSS BLUR",
    group: "FILTER",
    about: "Smooths the image with a bell-shaped kernel.",
    words: "gaussian smooth soften",
    params: &[float("radius", 0.0, 100.0, 3.0, 1)],
    work: Work::Passes(|n, at, c| {
        if n.float(0) > 0.0 {
            c.blur(0, gaussian(n.float(0) / at.scale));
        }
    }),
    ..OP
};
