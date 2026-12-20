//! Noise Reduction: takes off noise on each scale.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "NOISE REDUCTION",
    group: "NOISE",
    about: "Takes off noise on each scale. It measures the noise by itself.",
    words: "denoise wavelet smooth luminance chroma",
    params: &[
        float("luminance", 0.0, 7.0, 2.0, 1).was(0.0, 10.0),
        float("color", 0.0, 7.0, 3.0, 1).was(0.0, 10.0),
        float("scales", 1.0, 6.0, 4.0, 0),
    ],
    work: Work::Passes(passes),
    detail: Some(|n| n.float(2).exp2()),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let limits = [n.float(0), n.float(1)];
    let noise = Noise::of(c, at);
    if limits == [0.0; 2] {
        return;
    }
    let (mut from, mut sum) = (0, 0);
    for i in 0..n.float(2) as usize {
        let step = (1 << i) as f32 / at.scale;
        if step >= 1.0 {
            let next = c.atrous(from, step.round());
            sum = c.layer(sum, [from, next], step, None, limits, &noise);
            from = next;
        }
    }
}
