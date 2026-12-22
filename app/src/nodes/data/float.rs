//! Float: a number.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "FLOAT",
    about: "A number that drives parameters of other nodes. It stays between min and max.",
    words: "number value decimal slider",
    params: &[float("value", -FAR, FAR, 0.0, 4), float("min", -FAR, FAR, -100.0, 4), float("max", -FAR, FAR, 100.0, 4)],
    ..DATA
};
