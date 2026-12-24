//! Add Noise: noise or film grain that the seed decides.
use crate::nodes::prelude::*;

const FILM: usize = 2;

pub const NODE: Spec = Spec {
    name: "ADD NOISE",
    group: "NOISE",
    about: "Adds noise or film grain. Gaussian and Uniform are noise in single pixels, as strong everywhere. Film \
            grain has soft clumps, strongest in the midtones and gone in black and white: a last step for a \
            finished image, after noise reduction. The same seed gives the same noise.",
    words: "grain film dither analog texture",
    params: &[
        float("amount", 0.0, 0.25, 0.02, 4).was(0.0, 0.5),
        choice("shape", &["Gaussian", "Uniform", "Film grain"]),
        choice("color", &["Mono", "Color"]),
        float("seed", 0.0, 999.0, 1.0, 0),
        float("size", 1.0, 8.0, 2.0, 1).tip("Of the clumps of film grain, in pixels of the image."),
        float("roughness", 0.0, 1.0, 0.4, 2).tip("How much finer grain there is between the clumps."),
    ],
    offers: Some(|n, i, _| i < 4 || n.choice(1) == FILM),
    work: Work::Pixel(Pixel {
        names: &["amount", "shape", "color", "seed", "width", "size", "coarse", "fine"],
        args: |n, at| {
            let [amount, size, rough] = [0, 4, 5].map(|i| n.float(i));
            // Making an image smaller averages its grain away, small grain first.
            let left = |size: f32| ((size * size + 1.0) / (size * size + at.scale * at.scale)).sqrt();
            let film = amount / (rough * rough + (1.0 - rough) * (1.0 - rough)).sqrt();
            let grain = [size, film * (1.0 - rough) * left(size), film * rough * left(size / 2.0)];
            let noise = [amount / at.scale, n.choice(1) as f32, n.choice(2) as f32, n.float(3), at.scale];
            (amount > 0.0).then(|| noise.into_iter().chain(grain).collect())
        },
        code: CODE,
    }),
    ..OP
};

const CODE: &str = r"
// Soft dots of random strength around random places, one in each cell. Red, green, blue and grey, with a spread of 1.
fn film_grain(at: vec2f, seed: u32) -> vec4f {
    let cell = vec2i(floor(at));
    var sum = vec4f(0.0);
    var square = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = cell + vec2i(x, y);
            let id = vec2u(c + 16);
            let d = vec2f(c) + random(id, seed + 2000u).xy - at;
            let w = exp(-3.0 * dot(d, d));
            sum += w * (random(id, seed) * 2.0 - 1.0);
            square += w * w;
        }
    }
    return sum * 1.7320508 / sqrt(square);
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let grey = $color == 0.0 || !is_color();
    if ($shape == 2.0) {
        let at = (vec2f(p) + 0.5) * $width / $size;
        let g = film_grain(at, u32($seed)) * $coarse + film_grain(at * 2.0, u32($seed) + 4000u) * $fine;
        let y = clamp(luminance(v), 0.0, 1.0);
        return v + select(g.xyz, vec3f(g.w), grey) * 4.0 * y * (1.0 - y);
    }
    let at = vec2u(vec2f(p) * $width);
    let r = random(at, u32($seed));
    let s = random(at, u32($seed) + 1000u);
    var n = vec3f(r.xyz) * 2.0 - 1.0;
    if ($shape == 0.0) { n = sqrt(-2.0 * log(r.xyz)) * cos(6.28318531 * s.xyz); }
    if (grey) { n = vec3f(n.x); }
    return v + n * $amount;
}
";
