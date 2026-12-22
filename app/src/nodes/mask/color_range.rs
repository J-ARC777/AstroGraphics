//! Color Range: selects pixels by their hue.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "COLOR RANGE",
    group: "MASK",
    about: "Selects pixels by their hue.",
    words: "hue select",
    params: &[
        float("hue", 0.0, 360.0, 0.0, 0).hue(),
        float("width", 1.0, 180.0, 40.0, 0),
        float("softness", 1.0, 180.0, 30.0, 0),
        float("saturation", 0.0, 1.0, 0.1, 2),
        choice("invert", OFF_ON),
    ],
    work: Work::Pixel(Pixel {
        names: &["hue", "half", "softness", "saturation", "invert"],
        args: |n, _| {
            let p = |i: usize| n.float(i);
            Some(vec![p(0) / 360.0, p(1) / 720.0, p(2) / 360.0, p(3), n.choice(4) as f32])
        },
        code: CODE,
    }),
    ..MASK
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let h = hue_of(v);
    let d = abs(fract(h.x - $hue + 1.5) - 0.5);
    let m = (1.0 - smoothstep($half, $half + $softness, d)) * smoothstep($saturation * 0.5, $saturation + 1e-4, h.y);
    return vec3f(select(m, 1.0 - m, $invert != 0.0));
}
";
