//! Vignette: up to two stops towards the edges.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "VIGNETTE",
    group: "ADJUST",
    about: "Darkens or brightens the edges, also to correct a lens.",
    words: "falloff edges finish",
    params: &[
        float("amount", -1.5, 1.5, -0.5, 2).was(-2.0, 2.0),
        float("size", 0.0, 1.5, 0.5, 2),
        float("softness", 0.01, 1.5, 0.6, 2),
        float("x", 0.0, 1.0, 0.5, 3),
        float("y", 0.0, 1.0, 0.5, 3),
    ],
    work: Work::Pixel(Pixel {
        names: &["stops", "start", "end", "x", "y", "aspect"],
        args: |n, at| {
            let [stops, size, soft, x, y] = [0, 1, 2, 3, 4].map(|i| n.float(i));
            (stops != 0.0).then(|| vec![stops, size, size + soft, x, y, at.aspect()])
        },
        code: CODE,
    }),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    ..OP
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let d = (place(p) - vec2f($x, $y)) * vec2f($aspect, 1.0) * 2.0 / length(vec2f($aspect, 1.0));
    return v * exp2($stops * smoothstep($start, $end, length(d)) * 2.0);
}
";

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let f = Picture::new(ui, behind);
    let (x, y) = (n.float(3), n.float(4));
    let half = n.float(1) * f.aspect.hypot(1.0) / 2.0;
    f.oval([x, y], [half / f.aspect, half]);
    match f.handles(ui, &[[x, y], [x, y + half]]) {
        Some((0, to)) => vec![(3, to[0].clamp(0.0, 1.0)), (4, to[1].clamp(0.0, 1.0))],
        Some((_, to)) => vec![(1, (to[1] - y).abs() * 2.0 / f.aspect.hypot(1.0))],
        None => vec![],
    }
}
