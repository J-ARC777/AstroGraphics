//! Bit Depth: converts to the values that a file of 8, 16 or 32 bits can hold.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "BIT DEPTH",
    group: "ADJUST",
    about: "Converts to 8, 16 or 32 bits, to write deep images to files of fewer bits. More bits than the input has add no detail. 8 and 16 cut off below 0 and above 1. 32 keeps everything.",
    words: "convert quantize dither 8 16 32",
    inputs: &[Ty::Image],
    params: &[choice("depth", &["8", "16", "32"]).first(1), choice("dither", OFF_ON)],
    work: Work::Pixel(Pixel {
        names: &["top", "dither"],
        args: |n, _| [255.0, 65535.0].get(n.choice(0)).map(|top| vec![*top, n.choice(1) as f32]),
        code: CODE,
    }),
    ..OP
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    var d = vec3f(0.5);
    if ($dither != 0.0) {
        d = random(p, 7u).xyz;
        if (!is_color()) { d = vec3f(d.x); }
    }
    return floor(clamp(v, vec3f(0.0), vec3f(1.0)) * $top + min(d, vec3f(0.99999))) / $top;
}
";
