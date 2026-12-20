//! What comes into a subgraph from outside.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "INPUT",
    group: "BUFFER / IO",
    about: "Inside a subgraph: brings in an image, mask or stars from outside.",
    words: "subgraph in",
    class: Class::Buffer,
    inputs: &[],
    params: &[choice("type", &["Image", "Mask", "Stars"])],
    work: Work::Input,
    ..OP
};
