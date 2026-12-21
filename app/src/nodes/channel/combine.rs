//! Channel Bind: three mono images as red, green and blue.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CHANNEL BIND",
    group: "CHANNEL",
    about: "Makes a color image from three mono images: red, green, blue.",
    words: "combine rgb merge channels narrowband sho hoo",
    inputs: &[Ty::Image, Ty::Image, Ty::Image],
    channels: Channels::Three,
    work: Work::Layers(Pixel { names: &["channel"], ..Pixel::of(CODE) }, |_| {
        let put = |other, needs| Layer { args: vec![other as f32], mix: 1.0, mask: None, other, needs: Some(needs) };
        vec![put(1, "green input"), put(2, "blue input")]
    }),
    ..OP
};

/// Puts in one channel of another image.
const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    var o = v;
    let k = u32($channel);
    o[k] = other_channel(p, k);
    return o;
}
";
