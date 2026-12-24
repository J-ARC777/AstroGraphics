//! Noise Reduction: takes off noise on each scale.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "NOISE REDUCTION",
    group: "NOISE",
    about: "Takes off noise on each scale. It measures the noise by itself, in the quieter parts of the image.",
    words: "denoise wavelet smooth luminance chroma blotches mottle grain",
    params: &[
        float("luminance", 0.0, 7.0, 1.5, 1).was(0.0, 10.0).tip("How far above the noise something must be to stay."),
        float("color", 0.0, 7.0, 3.0, 1).was(0.0, 10.0).tip("The same for differences in color."),
        float("scales", 1.0, 6.0, 4.0, 0)
            .tip("How large the blotches are that go: up to 2, 4, 8, 16, 32 or 64 pixels."),
        choice("measure", &["Each scale", "Finest only"]).tip(
            "Finest only takes the noise for even grain, which it is not in a stacked image. Older projects use it.",
        ),
    ],
    work: Work::Passes(passes),
    old: Some((14, |mut p| {
        p.push("finest only".into());
        p
    })),
    detail: Some(|n| n.float(2).exp2()),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let limits = [n.float(0), n.float(1)];
    let noise = if n.choice(3) == 0 { Noise::of_each_layer(c, at) } else { Noise::of(c, at) };
    if limits == [0.0; 2] {
        return;
    }
    // What is taken off comes from an image without stars, and goes off the one with them.
    let mut from = if n.choice(3) == 0 { c.without_stars(&noise, at.scale) } else { 0 };
    let mut sum = 0;
    for i in 0..n.float(2) as usize {
        let step = (1 << i) as f32 / at.scale;
        if step >= 1.0 {
            let next = c.atrous(from, step.round());
            sum = c.layer(sum, [from, next], step, None, limits, &noise);
            from = next;
        }
    }
}
