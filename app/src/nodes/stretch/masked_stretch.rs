//! Masked Stretch: many small stretches, each one held back where the image is already bright.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "MASKED STRETCH",
    group: "STRETCH",
    about: "Stretches linear data in many small steps. Each step is held back where the image is already bright, \
            so star cores and bright nebulae keep their color and shape while the sky comes up to the target. \
            Clip takes that much off the sky first. It measures the image by itself.",
    words: "linear stretch nonlinear stars protect auto",
    params: &[float("target", 0.05, 0.5, 0.2, 3), float("steps", 2.0, 100.0, 30.0, 0), float("clip", 0.0, 0.5, 0.0, 3)],
    work: Work::Measured(Pixel { names: &["m", "steps", "clip"], ..Pixel::of(CODE) }, numbers),
    ..OP
};

const CODE: &str = r"
fn mtf_at(m: f32, x: f32) -> f32 {
    return (m - 1.0) * x / ((2.0 * m - 1.0) * x - m);
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let lo = $clip;
    var c = clamp((v - lo) / (1.0 - lo), vec3f(0.0), vec3f(1.0));
    for (var i = 0; i < i32($steps); i++) {
        // Bright places, by the brightest channel, take less of each step.
        let mask = max(c.x, max(c.y, c.z));
        let s = vec3f(mtf_at($m, c.x), mtf_at($m, c.y), mtf_at($m, c.z));
        c = mix(s, c, mask);
    }
    return c;
}
";

fn mtf(m: f64, x: f64) -> f64 {
    (m - 1.0) * x / ((2.0 * m - 1.0) * x - m)
}

/// Where a value lands after all steps with one midtones value.
fn after(m: f64, steps: usize, x: f64) -> f64 {
    (0..steps).fold(x, |c, _| {
        let s = mtf(m, c);
        s + (c - s) * c
    })
}

/// The midtones value of each step that brings the middle of the sky to the target.
pub fn midtones(sky: f64, target: f64, steps: usize) -> f64 {
    if sky <= 0.0 || sky >= target {
        return 0.5;
    }
    // Smaller values stretch more; after() grows as m shrinks.
    let (mut lo, mut hi) = (1e-6f64, 0.5f64);
    for _ in 0..60 {
        let m = (lo + hi) / 2.0;
        if after(m, steps, sky) < target { hi = m } else { lo = m }
    }
    (lo + hi) / 2.0
}

fn numbers(n: &Node, m: &Measured) -> (Vec<f32>, Option<String>) {
    let clip = n.float(2) as f64;
    let sky = m.median.iter().map(|v| *v as f64).sum::<f64>() / m.median.len().max(1) as f64;
    let sky = ((sky - clip) / (1.0 - clip)).clamp(0.0, 1.0);
    let steps = n.float(1).round() as usize;
    vec_and(midtones(sky, n.float(0) as f64, steps) as f32, n)
}

fn vec_and(m: f32, n: &Node) -> (Vec<f32>, Option<String>) {
    (vec![m, n.float(1).round(), n.float(2)], None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sky_lands_on_the_target() {
        for (sky, target, steps) in [(0.01, 0.2, 30), (0.002, 0.25, 50), (0.05, 0.1, 5)] {
            let m = midtones(sky, target, steps);
            assert!((after(m, steps, sky) - target).abs() < 1e-4, "{sky} {target} {steps}: {}", after(m, steps, sky));
        }
    }
}
