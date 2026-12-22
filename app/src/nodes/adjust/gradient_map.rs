//! Gradient Map: brightness becomes a color between two hues.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "GRADIENT MAP",
    group: "ADJUST",
    about: "Colors the image by its brightness, from the shadow hue to the highlight hue. Brightness stays.",
    words: "tone split toning colorize duotone false color",
    channels: Channels::Three,
    params: &[
        float("shadow_hue", 0.0, 360.0, 220.0, 0).hue(),
        float("shadow_sat", 0.0, 1.0, 0.6, 2),
        float("light_hue", 0.0, 360.0, 35.0, 0).hue(),
        float("light_sat", 0.0, 1.0, 0.6, 2),
        float("balance", 0.05, 0.95, 0.5, 2),
        float("amount", 0.0, 1.0, 1.0, 2),
    ],
    work: Work::Pixel(Pixel {
        names: &["sh", "ss", "lh", "ls", "power", "amount"],
        args: |n, _| {
            let turn = |i: usize| n.float(i) / 360.0;
            let power = 0.5f32.ln() / n.float(4).ln();
            (n.float(5) > 0.0).then(|| vec![turn(0), n.float(1), turn(2), n.float(3), power, n.float(5)])
        },
        code: CODE,
    }),
    ..OP
};

const CODE: &str = r"
fn gradient_color(h: f32, s: f32, l: f32) -> vec3f {
    let c = clamp(abs(fract(vec3f(h) + vec3f(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0) - 1.0, vec3f(0.0), vec3f(1.0));
    // The color around grey, as much as fits between black and white.
    return vec3f(l) + (c - luminance(c)) * s * max(2.0 * min(l, 1.0 - l), 0.0);
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let l = luminance(v);
    let t = pow(clamp(l, 0.0, 1.0), $power);
    let turn = fract($lh - $sh + 0.5) - 0.5; // the short way around
    let o = gradient_color($sh + turn * t, mix($ss, $ls, t), l);
    return mix(v, o, $amount);
}
";
