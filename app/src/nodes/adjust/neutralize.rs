//! Background Neutral: shifts the channels so that the sky is grey.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "BACKGROUND NEUTRAL",
    group: "ADJUST",
    about: "Makes the sky grey by shifting the channels to one level.",
    words: "neutralize color cast",
    params: &[choice("level", &["Average", "Darkest"])],
    only_color: true,
    work: Work::Measured(
        Pixel {
            names: &["r", "g", "b"],
            ..Pixel::of("fn pixel(v: vec3f, p: vec2u) -> vec3f { return v + vec3f($r, $g, $b); }")
        },
        numbers,
    ),
    ..OP
};

fn numbers(n: &Node, m: &Measured) -> (Vec<f32>, Option<String>) {
    let sky = [0, 1, 2].map(|i| m.median[i.min(m.median.len() - 1)]);
    let goal = match n.choice(0) {
        0 => (sky[0] + sky[1] + sky[2]) / 3.0,
        _ => sky.into_iter().fold(f32::MAX, f32::min),
    };
    (sky.map(|s| goal - s).into(), None)
}
