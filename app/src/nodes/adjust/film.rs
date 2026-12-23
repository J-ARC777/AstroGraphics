//! Film Emulation: the tone and the colors of film, as a finishing touch.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "FILM EMULATION",
    group: "ADJUST",
    about: "Gives a finished, stretched image a touch of the tone and the colors of film. A look sets all sliders at \
            once, each of them can be changed, and your own looks can be saved. The looks are approximations of kinds \
            of film, not copies of products. Use MIX for less of all of it. It adds no grain: that is FILM GRAIN.",
    words: "look preset analog negative slide print master grade tone black white fade split toning",
    params: &[
        float("contrast", -1.0, 1.0, 0.15, 2).tip("More or less contrast around the middle. Black and white stay."),
        float("toe", 0.0, 1.0, 0.2, 2).tip("Presses the shadows together, so they sink into black softly."),
        float("shoulder", 0.0, 1.0, 0.35, 2).tip("Presses the highlights together, so they reach white softly."),
        float("fade", 0.0, 1.0, 0.1, 2).tip("Lifts black, as in an old print."),
        float("saturation", -1.0, 0.5, -0.05, 2).tip("At -1 the image is black and white."),
        float("density", 0.0, 1.0, 0.3, 2).tip("Makes strong colors darker instead of brighter, as dyes do."),
        float("warmth", -1.0, 1.0, 0.1, 2).ends(0x4f7fd0, 0xe0a040),
        float("shadow_hue", 0.0, 360.0, 200.0, 0).hue(),
        float("shadow_color", 0.0, 1.0, 0.15, 2).tip("How much of that hue the shadows get. Black stays neutral."),
        float("light_hue", 0.0, 360.0, 40.0, 0).hue(),
        float("light_color", 0.0, 1.0, 0.15, 2).tip("How much of that hue the highlights get. White stays neutral."),
    ],
    looks: LOOKS,
    work: Work::Pixel(Pixel {
        args: |n, _| {
            let a = plain_args(n);
            // The hues do nothing by themselves.
            (0..a.len()).any(|i| i != 7 && i != 9 && a[i] != 0.0).then_some(a)
        },
        ..Pixel::of(CODE)
    }),
    ..OP
};

/// Our own, made by eye from what kinds of film are known for. In the order of the parameters: contrast, toe,
/// shoulder, fade, saturation, density, warmth, and hue and amount for shadows and highlights. A new node has the
/// first one that is not neutral.
const LOOKS: &[Look] = &[
    ("Neutral", &[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 200.0, 0.0, 40.0, 0.0]),
    ("Soft Negative", &[0.15, 0.2, 0.35, 0.1, -0.05, 0.3, 0.1, 200.0, 0.15, 40.0, 0.15]),
    ("Warm Negative", &[0.1, 0.15, 0.45, 0.15, 0.0, 0.35, 0.35, 25.0, 0.15, 45.0, 0.3]),
    ("Cool Cinema", &[0.25, 0.35, 0.4, 0.1, -0.12, 0.4, -0.15, 195.0, 0.4, 35.0, 0.3]),
    ("Vivid Slide", &[0.5, 0.4, 0.15, 0.0, 0.2, 0.5, 0.05, 230.0, 0.1, 50.0, 0.05]),
    ("Faded Print", &[-0.3, 0.0, 0.3, 0.6, -0.25, 0.2, 0.25, 215.0, 0.25, 45.0, 0.35]),
    ("B&W Soft", &[-0.1, 0.1, 0.4, 0.15, -1.0, 0.0, 0.0, 200.0, 0.0, 40.0, 0.0]),
    ("B&W Contrast", &[0.8, 0.6, 0.3, 0.0, -1.0, 0.0, 0.0, 200.0, 0.0, 40.0, 0.0]),
    ("B&W Warm Tone", &[0.15, 0.2, 0.35, 0.1, -1.0, 0.0, 0.0, 25.0, 0.25, 42.0, 0.3]),
];

const CODE: &str = r"
fn film_hue(degrees: f32) -> vec3f {
    let c = cos((vec3f(0.0, 120.0, 240.0) - degrees) * 0.01745329);
    return c - luminance(c); // the brightness stays
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    var o = v;
    if (is_color()) {
        let gain = exp2(vec3f($warmth, 0.0, -$warmth) * 0.2);
        o *= gain / luminance(gain);
        let chroma = max(o.x, max(o.y, o.z)) - min(o.x, min(o.y, o.z));
        o *= 1.0 - 0.3 * $density * clamp(chroma, 0.0, 1.0);
        o = recolor(o, vec2f(1.0, 0.0), 1.0 + $saturation);
    }
    // The curve bends between black and white, and goes on straight outside.
    let t = clamp(o, vec3f(0.0), vec3f(1.0));
    let u = 1.0 - t;
    let toe = t * u * u * u * u * u * u;
    let shoulder = u * t * t * t * t * t * t;
    o += 0.4 * $contrast * t * u * (2.0 * t - 1.0) - 0.5 * $toe * toe + 0.5 * $shoulder * shoulder;
    if (is_color()) {
        let y = clamp(luminance(o), 0.0, 1.0);
        let dark = smoothstep(0.0, 0.15, y) * (1.0 - y) * (1.0 - y);
        let light = y * y * (1.0 - smoothstep(0.8, 1.0, y));
        o += 0.08 * ($shadow_color * dark * film_hue($shadow_hue) + $light_color * light * film_hue($light_hue));
    }
    return o + 0.1 * $fade * (1.0 - o);
}
";
