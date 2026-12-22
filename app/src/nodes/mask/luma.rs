//! Luminance Mask: selects a range of brightness.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "LUMINANCE MASK",
    group: "MASK",
    about: "Selects a range of brightness.",
    words: "lum range luma luminosity threshold highlights shadows",
    params: &[
        float("low", 0.0, 1.0, 0.2, 4),
        float("high", 0.0, 1.0, 1.0, 4),
        float("softness", 0.0, 0.5, 0.1, 4),
        choice("invert", OFF_ON),
    ],
    work: Work::Pixel(Pixel::of(CODE)),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    ..MASK
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    var l = v.x;
    if (is_color()) { l = luminance(v); }
    let soft = max($softness, 1e-6);
    // A limit at the end of the range is no limit.
    var m = 1.0;
    if ($low > 0.0) { m *= smoothstep($low - soft, $low + soft, l); }
    if ($high < 1.0) { m *= 1.0 - smoothstep($high - soft, $high + soft, l); }
    return vec3f(select(m, 1.0 - m, $invert != 0.0));
}
";

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let [low, high, soft] = [0, 1, 2].map(|i| n.float(i));
    let invert = n.choice(3) == 1;
    let step = |e: f32, x: f32| {
        let t = ((x - e) / (2.0 * soft.max(1e-6)) + 0.5).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let f = |x: f32| {
        let m = if low > 0.0 { step(low, x) } else { 1.0 } * if high < 1.0 { 1.0 - step(high, x) } else { 1.0 };
        if invert { 1.0 - m } else { m }
    };
    let a = Area::tone(ui, n, behind, 0, Live::Part(&f));
    a.curve(&f);
    a.readout(&f);
    // The softness is pulled on the side that has room for it.
    let (edge, side) = if high < 1.0 - low { (high, 1.0) } else { (low, -1.0) };
    let end = if invert { 1.0 } else { 0.0 };
    match a.handles(ui, &[([low, 0.5], "low"), ([high, 0.5], "high"), ([edge + side * soft, end], "softness")]) {
        Some((0, [x, _])) => vec![(0, x.min(high))],
        Some((1, [x, _])) => vec![(1, x.max(low))],
        Some((_, [x, _])) => vec![(2, (x - edge) * side)],
        None => vec![],
    }
}
