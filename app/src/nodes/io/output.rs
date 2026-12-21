//! What a subgraph puts out.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "OUTPUT",
    group: "BUFFER / IO",
    about: "Inside a subgraph: what is wired to it comes out of the subgraph.",
    words: "subgraph out result null",
    class: Class::Buffer,
    inputs: &[],
    // Follows what is wired to it.
    params: &[choice("type", &["Image", "Mask", "Stars"])],
    work: Work::Output,
    ..OP
};
