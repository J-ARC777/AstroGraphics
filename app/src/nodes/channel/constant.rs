//! Constant: one color everywhere, at the size of its input.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CONSTANT",
    group: "CHANNEL",
    about: "One color everywhere, at the size of its input, as a plate to blend over or a mask of one value. A \
            mono input gives a mono image of the red value.",
    words: "solid fill color plate flat value",
    params: &[float("red", 0.0, 1.0, 0.5, 3), float("green", 0.0, 1.0, 0.5, 3), float("blue", 0.0, 1.0, 0.5, 3)],
    work: Work::Pixel(Pixel {
        args: |n, _| Some(plain_args(n)),
        ..Pixel::of("fn pixel(v: vec3f, p: vec2u) -> vec3f { return vec3f($red, $green, $blue); }")
    }),
    ..OP
};
