//! Layer Merge: rows of layers on a base image.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "LAYER MERGE",
    group: "CHANNEL",
    about: "Stacks layers on a base image: B lies over A, C over both. Each row has a blend mode, opacity and mask. \
            Color takes the color of the layer and the brightness of what is below it.",
    words: "layer blend merge composite screen add multiply layers",
    inputs: &[Ty::Image],
    channels: Channels::Most,
    params: &[choice("mode", MODES), float("opacity", 0.0, 1.0, 1.0, 2)],
    rows: true,
    work: Work::Layers(Pixel { names: &["mode"], ..Pixel::of(CODE) }, layers),
    ..OP
};

pub const MODES: &[&str] =
    &["Normal", "Add", "Subtract", "Multiply", "Screen", "Overlay", "Lighten", "Darken", "Difference", "Color"];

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
// The color of `b` with the brightness of `a`. Where that would go below zero, the color gets weaker.
fn blend_color(a: vec3f, b: vec3f) -> vec3f {
    let l = luminance(a);
    let c = b + l - luminance(b);
    let low = min(c.x, min(c.y, c.z));
    if (low >= 0.0 || l <= 0.0) { return c; }
    return l + (c - l) * l / (l - low);
}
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
        case 9u: { return blend_color(a, b); }
        default: { return b; }
    }
}
";
