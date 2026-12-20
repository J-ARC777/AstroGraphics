//! Hue Curves: hue, saturation and lightness of single colors.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "HUE CURVES",
    group: "ADJUST",
    about: "Changes hue, saturation and lightness of single colors with curves over the hue.",
    words: "selective color hsl",
    params: &[param("hue", ParamKind::Hue), param("saturation", ParamKind::Hue), param("lightness", ParamKind::Hue)],
    only_color: true,
    work: Work::Pixel(Pixel { args, ..Pixel::of(CODE) }),
    ..OP
};

/// Entries in the table of each curve.
const HUES: usize = 96;

fn args(n: &Node, _: &At) -> Option<Vec<f32>> {
    let mut all = vec![];
    for v in &n.params {
        let Value::Curve(points) = v else { return None };
        // The points give 0 to 1, and one half changes nothing.
        all.extend((0..HUES).map(|i| hue_at(points, i as f32 / HUES as f32) * 2.0 - 1.0));
    }
    all.iter().any(|v| *v != 0.0).then_some(all)
}

const CODE: &str = r"
fn hue_table(which: u32, h: f32) -> f32 {
    let n = 96u; // as HUES
    let x = h * f32(n);
    let i = u32(x) % n;
    return mix(arg(which * n + i), arg(which * n + (i + 1u) % n), fract(x));
}
// Up to a third of the circle, up to twice the color, up to a stop.
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let h = hue_of(v);
    let a = hue_table(0u, h.x) * 2.0943951;
    let o = recolor(v, vec2f(cos(a), sin(a)), 1.0 + hue_table(1u, h.x));
    return o * exp2(hue_table(2u, h.x) * h.y);
}
";
