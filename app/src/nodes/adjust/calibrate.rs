//! Calibrate: a light frame without its dark frame, and divided by its flat.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CALIBRATE",
    group: "ADJUST",
    about: "Takes a master dark off a light frame and divides it by a master flat, for one image; stacking is not \
            part of it. The dark should hold the bias, or use a master bias in its place. Flat level is the mean \
            of the flat, so that the light keeps its brightness: view the flat and the STATISTICS panel (F7) shows it. Either input may be left \
            open. Use it on linear data, before Debayer's colors are judged.",
    words: "dark flat bias master preprocess light frame",
    inputs: &[Ty::Image, Ty::Mask, Ty::Image, Ty::Image],
    params: &[float("dark_scale", 0.0, 2.0, 1.0, 3), float("flat_level", 0.01, 1.0, 0.5, 3)],
    work: Work::Layers(Pixel::of(CODE), |n| {
        vec![
            Layer { args: vec![0.0, n.float(0)], mix: n.mix, mask: Some(1), other: 2, needs: None },
            Layer { args: vec![1.0, n.float(1)], mix: n.mix, mask: Some(1), other: 3, needs: None },
        ]
    }),
    ..OP
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let o = other_image(p);
    if (arg(0u) == 0.0) { return v - o * arg(1u); }
    // A flat of nearly nothing would make huge values: those places stay.
    return select(v, v * arg(1u) / o, o > vec3f(1e-4));
}
";
