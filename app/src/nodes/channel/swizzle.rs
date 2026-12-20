//! Swizzle: each channel taken whole from another one.
use crate::nodes::prelude::*;

const FROM: &[&str] = &["Red", "Green", "Blue", "Luminance", "Zero", "One"];

pub const NODE: Spec = Spec {
    name: "SWIZZLE",
    group: "CHANNEL",
    about: "Chooses for red, green and blue which channel each one takes.",
    words: "swap shuffle reorder channels rgb bgr",
    channels: Channels::Three,
    params: &[choice("red", FROM), choice("green", FROM).first(1), choice("blue", FROM).first(2)],
    work: Work::Pixel(Pixel::of(CODE)),
    ..OP
};

const CODE: &str = r"
fn swizzle(v: vec3f, k: f32) -> f32 {
    switch u32(k) {
        case 0u: { return v.x; }
        case 1u: { return v.y; }
        case 2u: { return v.z; }
        case 3u: { return luminance(v); }
        case 4u: { return 0.0; }
        default: { return 1.0; }
    }
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    return vec3f(swizzle(v, $red), swizzle(v, $green), swizzle(v, $blue));
}
";
