//! A point that a wire goes through, to lead it around other nodes.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "DOT",
    group: "BUFFER / IO",
    about: "A point that a wire goes through. Drag it to lead the wire around other nodes.",
    words: "wire route reroute elbow point",
    class: Class::Buffer,
    inputs: &[],
    // Follows what is wired to it.
    params: &[choice("type", &["Image", "Mask", "Stars"])],
    work: Work::Dot,
    ..OP
};
