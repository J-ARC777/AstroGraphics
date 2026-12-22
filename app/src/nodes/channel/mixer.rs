//! Channel Mixer: each channel from a mix of all three.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CHANNEL MIXER",
    group: "CHANNEL",
    about: "Makes each channel from a mix of all three. Weights go from 0 to 1, so that no channel turns negative.",
    words: "matrix weights",
    // Older projects may hold weights below 0 or above 1. They count as 0 or 1.
    params: &[
        float("red_r", 0.0, 1.0, 1.0, 3).was(-2.0, 2.0),
        float("red_g", 0.0, 1.0, 0.0, 3).was(-2.0, 2.0),
        float("red_b", 0.0, 1.0, 0.0, 3).was(-2.0, 2.0),
        float("green_r", 0.0, 1.0, 0.0, 3).was(-2.0, 2.0),
        float("green_g", 0.0, 1.0, 1.0, 3).was(-2.0, 2.0),
        float("green_b", 0.0, 1.0, 0.0, 3).was(-2.0, 2.0),
        float("blue_r", 0.0, 1.0, 0.0, 3).was(-2.0, 2.0),
        float("blue_g", 0.0, 1.0, 0.0, 3).was(-2.0, 2.0),
        float("blue_b", 0.0, 1.0, 1.0, 3).was(-2.0, 2.0),
    ],
    only_color: true,
    work: Work::Pixel(Pixel {
        args: |n, _| Some(plain_args(n)).filter(|a| *a != [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]),
        ..Pixel::of(CODE)
    }),
    ..OP
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let r = clamp(vec3f($red_r, $red_g, $red_b), vec3f(0.0), vec3f(1.0));
    let g = clamp(vec3f($green_r, $green_g, $green_b), vec3f(0.0), vec3f(1.0));
    let b = clamp(vec3f($blue_r, $blue_g, $blue_b), vec3f(0.0), vec3f(1.0));
    return vec3f(dot(v, r), dot(v, g), dot(v, b));
}
";
