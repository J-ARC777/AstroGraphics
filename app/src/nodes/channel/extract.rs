//! Channel Extract: one channel as a mono image.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CHANNEL EXTRACT",
    group: "CHANNEL",
    about: "Puts out one channel as a mono image, which can be a mask.",
    words: "extract split channel to mask",
    inputs: &[Ty::Image],
    channels: Channels::One,
    params: &[choice("channel", &["Red", "Green", "Blue", "Luminance", "Maximum", "Saturation"])],
    work: Work::Pixel(Pixel::of(CODE)),
    ..OP
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    if (!is_color()) { return v; }
    switch u32($channel) {
        case 0u: { return vec3f(v.x); }
        case 1u: { return vec3f(v.y); }
        case 2u: { return vec3f(v.z); }
        case 3u: { return vec3f(luminance(v)); }
        case 4u: { return vec3f(max(v.x, max(v.y, v.z))); }
        default: { return vec3f(hue_of(v).y); }
    }
}
";
