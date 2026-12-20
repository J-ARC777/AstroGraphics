//! Black and White: a weight for each channel.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "BLACK AND WHITE",
    group: "ADJUST",
    about: "Turns color into grey, with a weight for each channel.",
    words: "monochrome grey desaturate",
    params: &[
        float("red", -2.0, 2.0, 0.2126, 3),
        float("green", -2.0, 2.0, 0.7152, 3),
        float("blue", -2.0, 2.0, 0.0722, 3),
    ],
    only_color: true,
    work: Work::Pixel(Pixel::of(
        "fn pixel(v: vec3f, p: vec2u) -> vec3f { return vec3f(dot(v, vec3f($red, $green, $blue))); }",
    )),
    ..OP
};
