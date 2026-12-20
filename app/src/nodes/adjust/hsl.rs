//! HSL: turns every hue, and changes saturation and lightness.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "HSL",
    group: "ADJUST",
    about: "Turns every hue, and changes saturation and lightness.",
    words: "hue saturation lightness color",
    params: &[
        float("hue", -180.0, 180.0, 0.0, 1),
        float("saturation", -1.0, 1.0, 0.0, 2),
        float("lightness", -2.0, 2.0, 0.0, 2),
    ],
    only_color: true,
    work: Work::Pixel(Pixel {
        names: &["cos", "sin", "saturation", "gain"],
        args: |n, _| {
            let a = n.float(0).to_radians();
            let args = vec![a.cos(), a.sin(), 1.0 + n.float(1), n.float(2).exp2()];
            (plain_args(n) != [0.0; 3]).then_some(args)
        },
        code: "fn pixel(v: vec3f, p: vec2u) -> vec3f { return recolor(v, vec2f($cos, $sin), $saturation) * $gain; }",
    }),
    ..OP
};
