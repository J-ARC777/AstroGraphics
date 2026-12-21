//! RGB to Luminance: the brightness of a color image as a mono image.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "RGB TO LUMINANCE",
    group: "CHANNEL",
    about: "Makes a mono image from the brightness of a color image, with the weights you choose.",
    words: "luma grey gray average mono convert maximum",
    inputs: &[Ty::Image],
    channels: Channels::One,
    params: &[
        choice("type", &["Luminance Weighted", "Average", "Custom", "Maximum"]),
        float("red", -2.0, 2.0, 0.2126, 4),
        float("green", -2.0, 2.0, 0.7152, 4),
        float("blue", -2.0, 2.0, 0.0722, 4),
    ],
    work: Work::Pixel(Pixel { names: &["max", "r", "g", "b"], args: |n, _| Some(args(n)), code: CODE }),
    panel: Some(Panel {
        shows_input: false,
        draw: panel,
        sliders: Some(|_, n| if n.choice(0) == 2 { 0..4 } else { 0..1 }),
    }),
    // Was a part of Channel Extract.
    old: Some((4, |p| {
        let kind = if p[0] == "maximum" { "maximum" } else { "luminance weighted" };
        [kind, "0.2126", "0.7152", "0.0722"].map(String::from).into()
    })),
    ..OP
};

fn weights(n: &Node) -> [f32; 3] {
    match n.choice(0) {
        1 => [1.0 / 3.0; 3],
        2 => [1, 2, 3].map(|i| n.float(i)),
        _ => [0.2126, 0.7152, 0.0722],
    }
}

fn args(n: &Node) -> Vec<f32> {
    let mut all = vec![if n.choice(0) == 3 { 1.0 } else { 0.0 }];
    all.extend(weights(n));
    all
}

/// Says what is mixed.
fn panel(ui: &mut Ui, n: &Node, _: Option<&Behind>) -> Vec<(usize, f32)> {
    if n.choice(0) == 3 {
        ui.label(quiet("the highest of R, G and B"));
        return vec![];
    }
    let w = weights(n);
    ui.label(quiet(format!("{:.4} R + {:.4} G + {:.4} B", w[0], w[1], w[2])));
    let sum: f32 = w.iter().sum();
    // Always there and always as long, or the sliders below would jump away from the mouse.
    let same = (sum - 1.0).abs() < 5e-4;
    ui.label(quiet(format!("sum {sum:.3}: {}", if same { "brightness stays" } else { "brightness changes" })));
    vec![]
}

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    if (!is_color()) { return v; }
    if ($max != 0.0) { return vec3f(max(v.x, max(v.y, v.z))); }
    return vec3f(dot(v, vec3f($r, $g, $b)));
}
";
