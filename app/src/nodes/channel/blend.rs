//! Layer Merge: rows of layers on a base image.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "LAYER MERGE",
    group: "CHANNEL",
    about: "Stacks layers on a base image. Each row has a blend mode, opacity and mask.",
    words: "layer blend merge composite screen add multiply layers",
    inputs: &[Ty::Image],
    channels: Channels::Most,
    params: &[choice("mode", MODES), float("opacity", 0.0, 1.0, 1.0, 2)],
    rows: true,
    work: Work::Layers(Pixel { names: &["mode"], ..Pixel::of(CODE) }, layers),
    ..OP
};

pub const MODES: &[&str] =
    &["Normal", "Add", "Subtract", "Multiply", "Screen", "Overlay", "Lighten", "Darken", "Difference"];

fn layers(n: &Node) -> Vec<Layer> {
    let row = |i: usize| Layer {
        args: vec![n.choice(i * 2) as f32],
        mix: n.float(i * 2 + 1),
        mask: Some(i * 2 + 2),
        other: i * 2 + 1,
        needs: None,
    };
    (0..n.rows()).map(row).collect()
}

const CODE: &str = r"
fn pixel(a: vec3f, p: vec2u) -> vec3f {
    let b = other_image(p);
    switch u32($mode) { // order as in MODES
        case 1u: { return a + b; }
        case 2u: { return a - b; }
        case 3u: { return a * b; }
        case 4u: { return a + b - a * b; }
        case 5u: { return select(1.0 - 2.0 * (1.0 - a) * (1.0 - b), 2.0 * a * b, a < vec3f(0.5)); }
        case 6u: { return max(a, b); }
        case 7u: { return min(a, b); }
        case 8u: { return abs(a - b); }
        default: { return b; }
    }
}
";
