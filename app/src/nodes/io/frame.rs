//! A frame around nodes.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "FRAME",
    group: "BUFFER / IO",
    about: "A titled frame around nodes. Drag its title to move what is inside, and its corner to change the size.",
    words: "backdrop group box comment note color title",
    class: Class::Buffer,
    inputs: &[],
    output: None,
    params: &[
        float("width", 180.0, 20000.0, 720.0, 0),
        float("height", 108.0, 20000.0, 360.0, 0),
        choice("color", &["Grey", "Blue", "Green", "Amber", "Red", "Purple"]),
    ],
    work: Work::Frame,
    ..OP
};
