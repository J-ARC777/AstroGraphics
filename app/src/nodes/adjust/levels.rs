//! Levels: black, gamma, white, and the range to put out.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "LEVELS",
    group: "ADJUST",
    about: "Sets black, white and middle brightness, and the range to put out.",
    words: "histogram gamma contrast",
    params: &[
        float("black", 0.0, 1.0, 0.0, 4),
        float("gamma", 0.25, 4.0, 1.0, 2).was(0.1, 5.0),
        float("white", 0.0, 1.0, 1.0, 4),
        float("out_black", 0.0, 1.0, 0.0, 3),
        float("out_white", 0.0, 1.0, 1.0, 3),
    ],
    work: Work::Pixel(Pixel { names: &["black", "scale", "power", "low", "range"], args, code: CODE }),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    ..OP
};

fn args(n: &Node, _: &At) -> Option<Vec<f32>> {
    let p = |i: usize| n.float(i);
    let args = vec![p(0), 1.0 / (p(2) - p(0)).max(1e-6), 1.0 / p(1), p(3), p(4) - p(3)];
    (plain_args(n) != [0.0, 1.0, 1.0, 0.0, 1.0]).then_some(args)
}

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    var o = (v - $black) * $scale;
    if ($power != 1.0) { o = sign(o) * pow(abs(o), vec3f($power)); }
    return o * $range + $low;
}
";

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let a = Area::tone(ui, behind);
    let [black, gamma, white, low, high] = [0, 1, 2, 3, 4].map(|i| n.float(i));
    let f = move |x: f32| {
        let x = (x - black) / (white - black).max(1e-6);
        x.signum() * x.abs().powf(1.0 / gamma) * (high - low) + low
    };
    a.curve(&f);
    a.readout(&f);
    let mid = black + 0.5f32.powf(gamma) * (white - black);
    let spots = [([mid, (low + high) / 2.0], "gamma"), ([black, low], "black"), ([white, high], "white")];
    match a.handles(ui, &spots) {
        Some((0, [x, _])) => {
            let x = ((x - black) / (white - black).max(1e-6)).clamp(1e-4, 0.9999);
            vec![(1, x.ln() / 0.5f32.ln())]
        }
        Some((1, [x, y])) => vec![(0, x.min(white - GAP)), (3, snap(y))],
        Some((_, [x, y])) => vec![(2, x.max(black + GAP)), (4, snap(y))],
        None => vec![],
    }
}
