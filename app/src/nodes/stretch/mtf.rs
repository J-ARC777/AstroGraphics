//! MTF Stretch: a midtones curve between a black and a white point.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "MTF STRETCH",
    group: "STRETCH",
    about: "Brightens faint data with a midtones curve between a black and a white point.",
    words: "histogram transfer levels midtones linear",
    params: &[
        float("shadows", 0.0, 1.0, 0.0, 4),
        dark("midtones", 0.0001, 0.9999, 0.5, 4),
        float("highlights", 0.0, 1.0, 1.0, 4),
    ],
    work: Work::Pixel(Pixel {
        names: &["shadows", "midtones", "scale"],
        args: |n, _| {
            let t = of(n);
            Some(vec![t.shadows as f32, t.midtones as f32, t.scale() as f32])
        },
        code: CODE,
    }),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    ..OP
};

fn of(n: &Node) -> Mtf {
    let [shadows, midtones, highlights] = [0, 1, 2].map(|i| n.float(i) as f64);
    Mtf { shadows, midtones, highlights }
}

/// As `Mtf::at`.
const CODE: &str = r"
fn mtf(v: f32) -> f32 {
    let m = $midtones;
    let x = (v - $shadows) * $scale;
    if (m == 0.5) { return x; }
    if (x <= 0.0) { return x * (1.0 - m) / m; }
    if (x >= 1.0) { return 1.0 + (x - 1.0) * m / (1.0 - m); }
    return (m - 1.0) * x / ((2.0 * m - 1.0) * x - m);
}
fn pixel(v: vec3f, p: vec2u) -> vec3f { return vec3f(mtf(v.x), mtf(v.y), mtf(v.z)); }
";

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let t = of(n);
    let f = |x: f32| t.at(x as f64) as f32;
    let a = Area::tone(ui, n, behind, 0, Live::Each(&|_, v| f(v)));
    a.curve(&f);
    a.readout(&f);
    let [low, mid, high] = [0, 1, 2].map(|i| n.float(i));
    let middle = low + mid * (high - low);
    let spots = [([middle, 0.5], "midtones"), ([low, 0.0], "shadows"), ([high, 1.0], "highlights")];
    match a.handles(ui, &spots) {
        Some((0, [x, _])) => vec![(1, (x - low) / (high - low).max(GAP))],
        // The middle of the curve stays at its brightness while an end moves.
        Some((1, [x, _])) => vec![(0, x.min(high - GAP))],
        Some((_, [x, _])) => vec![(2, x.max(low + GAP))],
        None => vec![],
    }
}
