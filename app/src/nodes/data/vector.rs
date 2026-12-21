//! Vector: three numbers.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "VECTOR",
    about: "Three numbers. Each can drive a parameter of its own.",
    words: "number xyz triple position",
    params: &[float("x", -100.0, 100.0, 0.0, 4), float("y", -100.0, 100.0, 0.0, 4), float("z", -100.0, 100.0, 0.0, 4)],
    ..DATA
};
