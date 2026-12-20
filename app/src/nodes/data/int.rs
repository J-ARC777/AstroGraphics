//! Int: a whole number.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "INT",
    about: "A whole number. It drives sliders, and choices by their place in the list.",
    words: "number integer count whole",
    params: &[float("value", -1000.0, 1000.0, 0.0, 0)],
    ..DATA
};
