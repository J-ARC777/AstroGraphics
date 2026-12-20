//! Combine Mask: adds, intersects or subtracts two masks.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "COMBINE MASK",
    group: "MASK",
    about: "Adds, intersects or subtracts two masks.",
    words: "mask merge combine screen product union",
    inputs: &[Ty::Mask, Ty::Mask],
    params: &[
        choice("operation", &["Add", "Intersect", "Subtract"]),
        // Screen for Add and product for Intersect belong together.
        choice("math", &["Screen", "Min/max"]),
    ],
    work: Work::Layers(Pixel::of(CODE), |n| {
        vec![Layer { args: plain_args(n), mix: 1.0, mask: None, other: 1, needs: Some("second mask") }]
    }),
    ..MASK
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let a = clamp(v.x, 0.0, 1.0);
    let b = clamp(other_image(p).x, 0.0, 1.0);
    let hard = $math != 0.0;
    switch u32($operation) {
        case 0u: { return vec3f(select(a + b - a * b, max(a, b), hard)); }
        case 1u: { return vec3f(select(a * b, min(a, b), hard)); }
        default: { return vec3f(select(a * (1.0 - b), min(a, 1.0 - b), hard)); }
    }
}
";
