//! Radial Gradient: an oval mask with a soft edge.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "RADIAL GRADIENT",
    group: "MASK",
    about: "An oval mask with a soft edge. It needs no input: without one it is as large as the image that it masks.",
    free: true,
    words: "ellipse circle vignette",
    params: &[
        float("x", 0.0, 1.0, 0.5, 3),
        float("y", 0.0, 1.0, 0.5, 3),
        float("width", 0.01, 1.5, 0.3, 3),
        float("height", 0.01, 1.5, 0.3, 3),
        float("softness", 0.0, 1.0, 0.5, 2),
        choice("invert", OFF_ON),
    ],
    work: Work::Pixel(Pixel {
        names: &["x", "y", "across", "down", "softness", "invert"],
        args: |n, at| {
            let [x, y, w, h, soft] = [0, 1, 2, 3, 4].map(|i| n.float(i));
            // The width counts in image heights too, so that equal numbers make a circle.
            Some(vec![x, y, at.aspect() / w, 1.0 / h, soft, n.choice(5) as f32])
        },
        code: CODE,
    }),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    ..MASK
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let d = length((place(p) - vec2f($x, $y)) * vec2f($across, $down) * 2.0);
    let m = 1.0 - smoothstep(1.0 - $softness, 1.0 + 1e-4, d);
    return vec3f(select(m, 1.0 - m, $invert != 0.0));
}
";

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let f = Picture::new(ui, behind);
    let [x, y, w, h] = [0, 1, 2, 3].map(|i| n.float(i));
    let half = [w / 2.0 / f.aspect, h / 2.0];
    f.oval([x, y], half);
    match f.handles(ui, &[[x, y], [x + half[0], y], [x, y + half[1]]]) {
        Some((0, to)) => vec![(0, to[0].clamp(0.0, 1.0)), (1, to[1].clamp(0.0, 1.0))],
        Some((1, to)) => vec![(2, (to[0] - x).abs() * 2.0 * f.aspect)],
        Some((_, to)) => vec![(3, (to[1] - y).abs() * 2.0)],
        None => vec![],
    }
}
