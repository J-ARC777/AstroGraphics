//! A subgraph or merged run. It is made from other nodes, never added by itself.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "SUBGRAPH",
    group: "SUBGRAPHS",
    about: "Holds other nodes.",
    words: "merge",
    inputs: &[],
    output: None,
    work: Work::Group,
    ..OP
};
