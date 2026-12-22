//! Statistics: what the values of the image are, in the properties. The image goes on unchanged.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "STATISTICS",
    group: "ANALYSIS",
    about: "Shows the lowest, middle, mean and highest value of each channel in its properties, from a small copy \
            of the image. The image goes through unchanged.",
    words: "mean median min max measure numbers info",
    inputs: &[Ty::Image],
    work: Work::Measured(
        Pixel { names: &[], ..Pixel::of("fn pixel(v: vec3f, p: vec2u) -> vec3f { return v; }") },
        numbers,
    ),
    ..OP
};

fn numbers(_: &Node, m: &Measured) -> (Vec<f32>, Option<String>) {
    let names = if m.small.data.len() == 1 { &["grey"][..] } else { &["red", "green", "blue"][..] };
    let lines: Vec<String> = m
        .small
        .data
        .iter()
        .zip(names)
        .map(|(plane, name)| {
            let mut finite: Vec<f32> = plane.iter().copied().filter(|v| v.is_finite()).collect();
            let low = finite.iter().copied().fold(f32::MAX, f32::min);
            let high = finite.iter().copied().fold(f32::MIN, f32::max);
            let mean = finite.iter().sum::<f32>() / finite.len().max(1) as f32;
            format!("{name}: low {low:.4} · middle {:.4} · mean {mean:.4} · high {high:.4}", median(&mut finite))
        })
        .collect();
    (vec![], Some(lines.join("\n")))
}
