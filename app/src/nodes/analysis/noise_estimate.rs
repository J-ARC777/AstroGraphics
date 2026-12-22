//! Noise Estimate: how strong the noise is, in the properties. The image goes on unchanged.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "NOISE ESTIMATE",
    group: "ANALYSIS",
    about: "Shows how strong the noise of each channel is (its standard deviation, from the finest detail), and the \
            signal to noise of the middle value. Measured at the size the viewer cooks; full size has more noise.",
    words: "sigma snr measure numbers",
    inputs: &[Ty::Image],
    work: Work::Measured(
        Pixel { names: &[], ..Pixel::of("fn pixel(v: vec3f, p: vec2u) -> vec3f { return v; }") },
        numbers,
    ),
    ..OP
};

fn numbers(_: &Node, m: &Measured) -> (Vec<f32>, Option<String>) {
    let names = if m.noise.len() == 1 { &["grey"][..] } else { &["red", "green", "blue"][..] };
    let lines: Vec<String> = m
        .noise
        .iter()
        .zip(&m.median)
        .zip(names)
        .map(|((sigma, mid), name)| {
            let snr = if *sigma > 0.0 { format!("{:.1}", mid / sigma) } else { "-".into() };
            format!("{name}: noise {sigma:.5} · middle {mid:.4} · SNR {snr}")
        })
        .collect();
    (vec![], Some(lines.join("\n")))
}
