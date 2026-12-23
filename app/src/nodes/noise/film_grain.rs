//! Film Grain: clumps like those of film, for the finished image.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "FILM GRAIN",
    group: "NOISE",
    about: "Adds the grain of film: soft clumps, strongest in the midtones and gone in black and white. It is for the \
            finished image, after noise reduction. ADD NOISE differs from it: its noise is in single pixels, and as \
            strong everywhere. The same seed gives the same grain.",
    words: "analog texture noise master emulation",
    params: &[
        float("amount", 0.0, 1.0, 0.2, 2),
        float("size", 1.0, 8.0, 2.0, 1).tip("Of the clumps, in pixels of the image."),
        float("roughness", 0.0, 1.0, 0.4, 2).tip("How much finer grain there is between the clumps."),
        float("color", 0.0, 1.0, 0.15, 2).tip("At 0 the grain is grey, at 1 each color has its own."),
        float("seed", 0.0, 999.0, 1.0, 0),
    ],
    work: Work::Pixel(Pixel {
        names: &["coarse", "fine", "size", "color", "seed", "width"],
        args: |n, at| {
            let [amount, size, rough] = [0, 1, 2].map(|i| n.float(i));
            // A smaller image averages grain away, small grain first.
            let left = |size: f32| ((size * size + 1.0) / (size * size + at.scale * at.scale)).sqrt();
            let k = 0.1 * amount / (rough * rough + (1.0 - rough) * (1.0 - rough)).sqrt();
            let (coarse, fine) = (k * (1.0 - rough) * left(size), k * rough * left(size / 2.0));
            (amount > 0.0).then(|| vec![coarse, fine, size, n.float(3), n.float(4), at.scale])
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
    let at = (vec2f(p) + 0.5) * $width;
    let seed = u32($seed);
    let g = film_grain(at / $size, seed) * $coarse + film_grain(at * 2.0 / $size, seed + 4000u) * $fine;
    var n = vec3f(g.w);
    if (is_color()) {
        // Mixed so that the spread stays the same.
        n = (g.xyz * $color + g.w * (1.0 - $color)) / sqrt($color * $color + (1.0 - $color) * (1.0 - $color));
    }
    let y = clamp(luminance(v), 0.0, 1.0);
    return v + n * 4.0 * y * (1.0 - y);
}
";
