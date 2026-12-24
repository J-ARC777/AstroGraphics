//! Linear Gradient: a mask that fades from one point to another.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "LINEAR GRADIENT",
    group: "MASK",
    about: "A mask that fades from one point to another. It needs no input: without one it is as large as the image \
            that it masks.",
    free: true,
    words: "graduated ramp",
    params: &[
        float("x1", 0.0, 1.0, 0.5, 3),
        float("y1", 0.0, 1.0, 0.2, 3),
        float("x2", 0.0, 1.0, 0.5, 3),
        float("y2", 0.0, 1.0, 0.8, 3),
        choice("invert", OFF_ON),
    ],
    work: Work::Pixel(Pixel {
        names: &["x", "y", "dx", "dy", "aspect", "invert"],
        args: |n, at| {
            let [x1, y1, x2, y2] = [0, 1, 2, 3].map(|i| n.float(i));
            let d = [(x2 - x1) * at.aspect(), y2 - y1];
            let len = (d[0] * d[0] + d[1] * d[1]).max(1e-8);
            Some(vec![x1, y1, d[0] / len, d[1] / len, at.aspect(), n.choice(4) as f32])
        },
        code: CODE,
    }),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    ..MASK
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let m = smoothstep(0.0, 1.0, dot((place(p) - vec2f($x, $y)) * vec2f($aspect, 1.0), vec2f($dx, $dy)));
    return vec3f(select(m, 1.0 - m, $invert != 0.0));
}
";

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let f = Picture::new(ui, behind);
    let [x1, y1, x2, y2] = [0, 1, 2, 3].map(|i| n.float(i));
    f.ramp([x1, y1], [x2, y2]);
    let at = f.handles(ui, &[[x1, y1], [x2, y2]]);
    at.map_or(vec![], |(i, to)| vec![(i * 2, to[0].clamp(0.0, 1.0)), (i * 2 + 1, to[1].clamp(0.0, 1.0))])
}
