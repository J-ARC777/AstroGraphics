//! Saturation and vibrance.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "SATURATION",
    group: "ADJUST",
    about: "Makes colors stronger or weaker. Vibrance works most on the weak ones.",
    words: "vibrance color vivid",
    params: &[float("saturation", 0.0, 3.0, 1.0, 2).was(0.0, 4.0), float("vibrance", -1.0, 1.0, 0.0, 2)],
    only_color: true,
    work: Work::Pixel(Pixel { args: |n, _| Some(plain_args(n)).filter(|a| *a != [1.0, 0.0]), ..Pixel::of(CODE) }),
    ..OP
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let s = $saturation * (1.0 + $vibrance * (1.0 - hue_of(v).y));
    return recolor(v, vec2f(1.0, 0.0), s);
}
";
