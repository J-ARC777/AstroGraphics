//! Constant: one color everywhere, at the size of its input or of the image it goes with.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CONSTANT",
    group: "CHANNEL",
    about: "One color everywhere, as a plate to blend over or a mask of one value. It needs no input: without one it \
            is as large as the image that it goes with, Mix and its mask fade it to black, and bypassed it is black. A mono input, or \
            feeding masks only, gives a mono image of the red value.",
    free: true,
    channels: Channels::Count(|n, from| n.lent.unwrap_or(from)),
    words: "solid fill color plate flat value",
    params: &[float("red", 0.0, 1.0, 0.5, 3), float("green", 0.0, 1.0, 0.5, 3), float("blue", 0.0, 1.0, 0.5, 3)],
    work: Work::Pixel(Pixel {
        args: |n, _| Some(plain_args(n)),
        ..Pixel::of("fn pixel(v: vec3f, p: vec2u) -> vec3f { return vec3f($red, $green, $blue); }")
    }),
    ..OP
};
