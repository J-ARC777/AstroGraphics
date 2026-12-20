//! Float: a number.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "FLOAT",
    about: "A number that drives parameters of other nodes.",
    words: "number value decimal slider",
    params: &[float("value", -100.0, 100.0, 0.0, 4)],
    ..DATA
};
