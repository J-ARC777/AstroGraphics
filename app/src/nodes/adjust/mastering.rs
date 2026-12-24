//! Image Mastering: the last, subtle touch on a finished image.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "IMAGE MASTERING",
    group: "ADJUST",
    about: "The last touch on a finished, stretched image, near the end of the graph. Every slider moves little over \
            its whole length, so a lifted black or a slightly lower contrast is easy to set exactly. Nothing gets \
            cut off, and the tone sliders keep the colors. A look sets all sliders at once, and your own looks can \
            be saved. Use MIX for less of all of it. For strong changes there are LEVELS, CURVES and COLOR BALANCE.",
    words: "look preset film emulation analog negative slide print master finish grade lift tone fade matte black \
            white decontrast split toning",
    params: &[
        float("lift", 0.0, 0.08, 0.01, 4).tip("How bright black becomes. It fades out softly before the midtones."),
        float("contrast", -0.4, 0.35, 0.06, 3).tip("Steeper or flatter around the pivot. Black and white stay."),
        float("pivot", 0.0, 0.9, 0.0, 3)
            .tip("The tone that contrast leaves alone. At 0 it is the median of the image."),
        float("white", 0.85, 1.0, 0.99, 4)
            .tip("How bright white becomes. The highlights come down with it softly, and star cores brighter than white, too."),
        float("saturation", -1.0, 0.3, 0.05, 3)
            .tip("More color mostly where there is little, so strong colors stay. At -1 the image is black and white."),
        float("warmth", -1.0, 1.0, 0.0, 2).ends(0x4f7fd0, 0xe0a040),
        float("split_tone", 0.0, 1.0, 0.0, 2)
            .tip("Gives the shadows one color and the highlights another. The two hues below say which."),
        float("shadow_hue", 0.0, 360.0, 200.0, 0).hue().tip("The color that split_tone gives the shadows."),
        float("light_hue", 0.0, 360.0, 40.0, 0).hue().tip("The color that split_tone gives the highlights."),
    ],
    looks: LOOKS,
    work: Work::Measured(
        Pixel { names: &["lift", "contrast", "pivot", "down", "saturation", "warmth", "split", "low", "high"], ..Pixel::of(CODE) },
        numbers,
    ),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    old: Some((14, old)),
    ..OP
};

/// Our own, made by eye from what kinds of film and print are known for. In the order of the parameters.
const LOOKS: &[Look] = &[
    ("Neutral", &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 200.0, 40.0]),
    ("Clean Finish", &[0.01, 0.06, 0.0, 0.99, 0.05, 0.0, 0.0, 200.0, 40.0]),
    ("Matte", &[0.05, -0.12, 0.0, 0.96, -0.05, 0.0, 0.0, 200.0, 40.0]),
    ("Soft Film", &[0.03, -0.08, 0.0, 0.975, -0.05, 0.1, 0.25, 200.0, 40.0]),
    ("Warm Print", &[0.025, 0.04, 0.0, 0.98, 0.0, 0.4, 0.15, 200.0, 40.0]),
    ("Cool Print", &[0.025, 0.06, 0.0, 0.98, -0.08, -0.3, 0.3, 200.0, 40.0]),
    ("Vivid Slide", &[0.0, 0.18, 0.0, 1.0, 0.2, 0.05, 0.1, 200.0, 40.0]),
    ("Faded Print", &[0.065, -0.2, 0.0, 0.94, -0.2, 0.25, 0.4, 200.0, 40.0]),
    ("B&W Fine", &[0.015, 0.05, 0.0, 0.985, -1.0, 0.0, 0.0, 200.0, 40.0]),
    ("B&W Strong", &[0.0, 0.2, 0.0, 1.0, -1.0, 0.0, 0.0, 200.0, 40.0]),
    ("B&W Warm", &[0.03, 0.04, 0.0, 0.975, -1.0, 0.5, 0.1, 200.0, 40.0]),
];

/// Until version 14 split went both ways, from cool shadows and warm highlights to the opposite.
fn old(mut p: Vec<String>) -> Vec<String> {
    if let Some(split) = p.get(6).and_then(|v| v.parse::<f32>().ok()) {
        let hues = if split < 0.0 { ["40", "200"] } else { ["200", "40"] };
        p[6] = split.abs().to_string();
        p.extend(hues.map(String::from));
    }
    p
}

/// The pivot, from the middle of the image if the node leaves it to that.
fn pivot(n: &Node, median: &[f32]) -> f32 {
    let of = |i: usize| median.get(i).or(median.first()).copied().unwrap_or(0.2);
    let middle = 0.2126 * of(0) + 0.7152 * of(1) + 0.0722 * of(2);
    if n.float(2) > 0.0 { n.float(2) } else { middle }.clamp(0.02, 0.9)
}

fn numbers(n: &Node, m: &Measured) -> (Vec<f32>, Option<String>) {
    let p = pivot(n, &m.median);
    let note = (n.float(2) <= 0.0).then(|| format!("pivot at the median, {p:.3}"));
    (
        vec![n.float(0), n.float(1), p, 1.0 - n.float(3), n.float(4), n.float(5), n.float(6), n.float(7), n.float(8)],
        note,
    )
}

/// What the tone sliders make of a grey, as in the shader.
fn tone(n: &Node, p: f32, y: f32) -> f32 {
    let t = y.clamp(0.0, 1.0);
    let u = if t < p { t / p } else { (1.0 - t) / (1.0 - p) };
    y + n.float(0) * (1.0 - t).powi(6) - (1.0 - n.float(3)) * t.powi(4) + n.float(1) * (t - p) * u * u
}

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let middle: Vec<f32> = behind.iter().flat_map(|b| b.tones.iter().filter_map(|t| t.middle(&|v| v))).collect();
    let p = pivot(n, &middle);
    let f = |x: f32| tone(n, p, x);
    let a = Area::new(ui, 0.5, 1.0);
    a.grid();
    a.line(p);
    a.faint(&|x| x, 0);
    a.curve(&f);
    a.readout(&f);
    vec![]
}

const CODE: &str = r"
fn master_hue(degrees: f32) -> vec3f {
    let c = cos((vec3f(0.0, 120.0, 240.0) - degrees) * 0.01745329);
    return c - luminance(c); // the brightness stays
}
// Tints end before white, so they push no channel over it.
fn master_room(v: vec3f) -> f32 { return 1.0 - smoothstep(0.6, 1.0, max(v.x, max(v.y, v.z))); }
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    var o = v;
    if (is_color()) {
        var s = $saturation;
        if (s > 0.0) { s *= (1.0 - hue_of(v).y) * master_room(v); }
        if (s != 0.0) { o = recolor(o, vec2f(1.0, 0.0), 1.0 + s); }
        let gain = exp2(vec3f($warmth, 0.0, -$warmth) * 0.2);
        let y = clamp(luminance(o), 0.0, 1.0);
        let split = (1.0 - y) * (1.0 - y) * master_hue($low) + y * y * master_hue($high);
        o += o * (gain / luminance(gain) - 1.0 + 0.15 * $split * split) * master_room(o);
    }
    // What is brighter than white comes down to a little over the new one, and keeps its order and hue.
    let over = luminance(o);
    if ($down > 0.0 && over > 1.0) {
        let room = 0.25 * $down;
        o *= (1.0 + room * (over - 1.0) / (over - 1.0 + room)) / over;
    }
    // One step for all three channels, so the hue stays, and never past black or white.
    let y = luminance(o);
    let t = clamp(y, 0.0, 1.0);
    let u = select((1.0 - t) / (1.0 - $pivot), t / $pivot, t < $pivot);
    var d = $lift * pow(1.0 - t, 6.0) - $down * pow(t, 4.0) + $contrast * (t - $pivot) * u * u;
    d = min(d, max(1.0 - max(o.x, max(o.y, o.z)), 0.0));
    d = max(d, -max(min(o.x, min(o.y, o.z)), 0.0));
    return o + d;
}
";
