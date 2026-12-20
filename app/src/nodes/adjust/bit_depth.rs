//! Bit Depth: the whole steps of an integer file.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "BIT DEPTH",
    group: "ADJUST",
    about: "Rounds to whole steps, as an integer file would. Cuts off below 0 and above 1.",
    words: "quantize posterize dither",
    inputs: &[Ty::Image],
    params: &[float("bits", 1.0, 16.0, 8.0, 0), choice("dither", OFF_ON)],
    work: Work::Pixel(Pixel {
        names: &["top", "dither"],
        args: |n, _| Some(vec![n.float(0).exp2() - 1.0, n.choice(1) as f32]),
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
