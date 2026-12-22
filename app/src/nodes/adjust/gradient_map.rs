//! Gradient Map: brightness becomes a color between two hues.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "GRADIENT MAP",
    group: "ADJUST",
    about: "Colors the image by its brightness, from the shadow color to the highlight color. Brightness stays. \
            The colors mix straight, so opposite hues meet in grey.",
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
fn hue_color(h: f32) -> vec3f {
    let c = clamp(abs(fract(vec3f(h) + vec3f(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0) - 1.0, vec3f(0.0), vec3f(1.0));
    return c - luminance(c); // only the color, around grey
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let l = luminance(v);
    let t = pow(clamp(l, 0.0, 1.0), $power);
    // The two colors mix straight, not around the hue circle, so no pair of hues makes a jump.
    // Opposite hues meet in grey.
    let color = mix(hue_color($sh) * $ss, hue_color($lh) * $ls, t);
    // As much color as fits between black and white.
    let o = vec3f(l) + color * max(2.0 * min(l, 1.0 - l), 0.0);
    return mix(v, o, $amount);
}
";
