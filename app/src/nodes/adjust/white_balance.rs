//! White Balance: one gain for each channel.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "WHITE BALANCE",
    group: "ADJUST",
    about: "Makes the image warmer or cooler, and corrects green or magenta casts.",
    words: "temperature tint color cast",
    params: &[
        float("temperature", -100.0, 100.0, 0.0, 1).ends(0x4f7fd0, 0xe0a040),
        float("tint", -100.0, 100.0, 0.0, 1).ends(0x50b050, 0xc050c0),
        gain("red"),
        gain("green"),
        gain("blue"),
    ],
    only_color: true,
    work: Work::Pixel(Pixel {
        names: &["r", "g", "b"],
        args,
        code: "fn pixel(v: vec3f, p: vec2u) -> vec3f { return v * vec3f($r, $g, $b); }",
    }),
    ..OP
};

/// From half to twice as much. Temperature and tint are for more than that.
const fn gain(name: &'static str) -> Param {
    scaled(name, 0.5, 2.0, 1.0, 3, Scale::Factor)
        .was(0.1, 4.0)
        .tip("How much this channel counts beside the other two. The brightness of grey stays.")
}

fn args(n: &Node, _: &At) -> Option<Vec<f32>> {
    // One step of 100 is a stop between red and blue, or half a stop of green.
    let (t, g) = (n.float(0) / 200.0, n.float(1) / 200.0);
    let gains = [t.exp2() * n.float(2), (-g).exp2() * n.float(3), (-t).exp2() * n.float(4)];
    let grey = gains[0] * 0.2126 + gains[1] * 0.7152 + gains[2] * 0.0722;
    (gains != [1.0; 3]).then(|| gains.map(|v| v / grey).into()) // grey keeps its brightness
}
