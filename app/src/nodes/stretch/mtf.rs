//! MTF Stretch: a midtones curve between a black and a white point.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "MTF STRETCH",
    group: "STRETCH",
    about: "Brightens faint data with a midtones curve between a black and a white point. Keep color applies the curve \
            to the brightness, so that hues stay as they are. Per channel applies it to red, green and blue by \
            themselves, which can turn orange into red.",
    words: "histogram transfer levels midtones linear",
    params: &[
        dark("shadows", 0.0, 1.0, 0.0, 4),
        dark("midtones", 0.0001, 0.9999, 0.5, 4),
        float("highlights", 0.0, 1.0, 1.0, 4),
        choice("color", &["Keep color", "Per channel"]),
    ],
    work: Work::Pixel(Pixel {
        names: &["shadows", "midtones", "scale", "split", "slope"],
        args: |n, _| {
            let t = of(n);
            let numbers = [t.shadows, t.midtones, t.scale(), n.choice(3) as f64, t.slope()];
            Some(numbers.map(|v| v as f32).into())
        },
        code: CODE,
    }),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    old: Some((13, |mut p| {
        p.push("per channel".into()); // there was no other way
        p
    })),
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
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    if ($split != 0.0 || !is_color()) { return vec3f(mtf(v.x), mtf(v.y), mtf(v.z)); }
    if ($shadows == 0.0 && $midtones == 0.5 && $scale == 1.0) { return v; } // no rounding when nothing changes
    let l = luminance(v);
    let s = mtf(l);
    // One factor for all three channels keeps their ratios. Below the black point there is no color left, and what
    // is below 0 already goes on as steep as above it.
    var gain = 0.0;
    if (l > $shadows) { gain = s / l; } else if ($shadows == 0.0) { gain = $slope; }
    // A color brighter than white gets paler. Its hue would change if a channel were cut off later.
    let most = max(v.x, max(v.y, v.z));
    let top = max(mtf(most), 1.0);
    let over = (most - l) * gain;
    if (s + over > top) { gain *= (top - s) / over; }
    return s + (v - l) * gain;
}
";

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let t = of(n);
    let f = |x: f32| t.at(x as f64) as f32;
    let each = |_: usize, v: f32| f(v);
    let whole = |v: [f32; 3]| t.color(v);
    let live = if n.choice(3) == 0 { Live::Color(&whole, &each) } else { Live::Each(&each) };
    let a = Area::tone(ui, n, behind, 0, live);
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
