//! Threshold: few steps instead of smooth values. One bit leaves black and white.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "THRESHOLD",
    group: "ADJUST",
    about: "Leaves only a few steps of brightness. With one bit, what is above the threshold is white.",
    words: "posterize quantize binarize steps dither",
    inputs: &[Ty::Image],
    params: &[float("bits", 1.0, 16.0, 1.0, 0), choice("dither", OFF_ON), dark("threshold", 0.0, 1.0, 0.5, 4)],
    work: Work::Pixel(Pixel {
        names: &["top", "dither", "up"],
        args: |n, _| Some(vec![n.float(0).round().exp2() - 1.0, n.choice(1) as f32, 1.0 - n.float(2)]),
        code: CODE,
    }),
    ..OP
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    var d = vec3f($up);
    if ($dither != 0.0) {
        d = random(p, 7u).xyz;
        if (!is_color()) { d = vec3f(d.x); }
        d += $up - 0.5;
    }
    return floor(clamp(v, vec3f(0.0), vec3f(1.0)) * $top + clamp(d, vec3f(0.0), vec3f(0.99999))) / $top;
}
";
