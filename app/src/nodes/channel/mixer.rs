//! Channel Mixer: each channel from a mix of all three.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CHANNEL MIXER",
    group: "CHANNEL",
    about: "Makes each channel from a mix of all three.",
    words: "swizzle matrix swap",
    params: &[
        float("red_r", -2.0, 2.0, 1.0, 3),
        float("red_g", -2.0, 2.0, 0.0, 3),
        float("red_b", -2.0, 2.0, 0.0, 3),
        float("green_r", -2.0, 2.0, 0.0, 3),
        float("green_g", -2.0, 2.0, 1.0, 3),
        float("green_b", -2.0, 2.0, 0.0, 3),
        float("blue_r", -2.0, 2.0, 0.0, 3),
        float("blue_g", -2.0, 2.0, 0.0, 3),
        float("blue_b", -2.0, 2.0, 1.0, 3),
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
    return vec3f(dot(v, vec3f($red_r, $red_g, $red_b)), dot(v, vec3f($green_r, $green_g, $green_b)),
        dot(v, vec3f($blue_r, $blue_g, $blue_b)));
}
";
