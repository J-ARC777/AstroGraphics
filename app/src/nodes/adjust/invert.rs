//! Invert: the negative.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "INVERT",
    group: "ADJUST",
    about: "Turns the image into its negative.",
    words: "negative",
    work: Work::Pixel(Pixel::of("fn pixel(v: vec3f, p: vec2u) -> vec3f { return 1.0 - v; }")),
    ..OP
};
