//! Vector: three numbers.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "VECTOR",
    about: "Three numbers. Each can drive a parameter of its own. All stay between min and max.",
    words: "number xyz triple position",
    params: &[
        float("x", -FAR, FAR, 0.0, 4),
        float("y", -FAR, FAR, 0.0, 4),
        float("z", -FAR, FAR, 0.0, 4),
        float("min", -FAR, FAR, -100.0, 4),
        float("max", -FAR, FAR, 100.0, 4),
    ],
    ..DATA
};
