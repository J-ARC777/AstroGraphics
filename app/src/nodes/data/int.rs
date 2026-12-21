//! Int: a whole number.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "INT",
    about: "A whole number. It drives sliders, and choices by their place in the list. It stays between min and max.",
    words: "number integer count whole",
    params: &[
        float("value", -FAR, FAR, 0.0, 0),
        float("min", -FAR, FAR, -1000.0, 0),
        float("max", -FAR, FAR, 1000.0, 0),
    ],
    ..DATA
};
