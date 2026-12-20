//! Luminance Insert: the brightness of one image with the colors of another.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "LUMINANCE INSERT",
    group: "CHANNEL",
    about: "Gives the first image the brightness of the second and keeps its colors.",
    words: "lrgb combine",
    inputs: &[Ty::Image, Ty::Mask, Ty::Image],
    params: &[choice("colors", &["Ratio", "Offset"])],
    work: Work::Layers(Pixel::of(CODE), |n| {
        vec![Layer { args: plain_args(n), mix: n.mix, mask: Some(1), other: 2, needs: Some("luminance input") }]
    }),
    ..OP
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let b = other_image(p);
    var l = b.x;
    if (other_channels() >= 3u) { l = luminance(b); }
    let old = luminance(v);
    if ($colors == 0.0 && old > 1e-9) { return v * (l / old); }
    return v + (l - old);
}
";
