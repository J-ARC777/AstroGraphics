//! Bool: on or off.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "BOOL",
    about: "On or off, for switches. A slider takes it as 1 or 0.",
    words: "switch toggle boolean on off",
    params: &[choice("value", OFF_ON)],
    ..DATA
};
