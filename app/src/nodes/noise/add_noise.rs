//! Add Noise: grain that the seed decides.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "ADD NOISE",
    group: "NOISE",
    about: "Adds noise to single pixels, as strong everywhere. The same seed gives the same noise. For grain like \
            that of film, use FILM GRAIN.",
    words: "grain film dither",
    params: &[
        float("amount", 0.0, 0.25, 0.02, 4).was(0.0, 0.5),
        choice("shape", &["Gaussian", "Uniform"]),
        choice("color", &["Mono", "Color"]),
        float("seed", 0.0, 999.0, 1.0, 0),
    ],
    work: Work::Pixel(Pixel {
        names: &["amount", "shape", "color", "seed", "width"],
        args: |n, at| {
            // Halving an image averages its grain away at this rate.
            let amount = n.float(0) / at.scale;
            (amount > 0.0).then(|| vec![amount, n.choice(1) as f32, n.choice(2) as f32, n.float(3), at.scale])
        },
        code: CODE,
    }),
    ..OP
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let at = vec2u(vec2f(p) * $width);
    let r = random(at, u32($seed));
    let s = random(at, u32($seed) + 1000u);
    var n = vec3f(r.xyz) * 2.0 - 1.0;
    if ($shape == 0.0) { n = sqrt(-2.0 * log(r.xyz)) * cos(6.28318531 * s.xyz); }
    if ($color == 0.0 || !is_color()) { n = vec3f(n.x); }
    return v + n * $amount;
}
";
