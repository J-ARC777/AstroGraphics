//! Radial Gradient: an oval mask with a soft edge.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "RADIAL GRADIENT",
    group: "MASK",
    about: "An oval mask with a soft edge, turned to any angle. It needs no input: without one it is as large as the image that it masks.",
    free: true,
    words: "ellipse circle vignette rotate rotation angle",
    params: &[
        float("x", 0.0, 1.0, 0.5, 3),
        float("y", 0.0, 1.0, 0.5, 3),
        float("width", 0.01, 1.5, 0.3, 3),
        float("height", 0.01, 1.5, 0.3, 3),
        float("softness", 0.0, 1.0, 0.5, 2),
        choice("invert", OFF_ON),
        float("angle", -180.0, 180.0, 0.0, 1).tip("Turns the oval around its center, clockwise."),
    ],
    work: Work::Pixel(Pixel {
        names: &["x", "y", "xx", "xy", "yx", "yy", "softness", "invert"],
        args: |n, at| {
            let [x, y, w, h, soft] = [0, 1, 2, 3, 4].map(|i| n.float(i));
            let (s, c) = n.float(6).to_radians().sin_cos();
            // The width counts in image heights too, so that equal numbers make a circle, at any angle.
            let a = at.aspect();
            Some(vec![x, y, c * (a / w), s / w, -s * (a / h), c * (1.0 / h), soft, n.choice(5) as f32])
        },
        code: CODE,
    }),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    ..MASK
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let q = place(p) - vec2f($x, $y);
    let d = length(vec2f(q.x * $xx + q.y * $xy, q.x * $yx + q.y * $yy) * 2.0);
    let m = 1.0 - smoothstep(1.0 - $softness, 1.0 + 1e-4, d);
    return vec3f(select(m, 1.0 - m, $invert != 0.0));
}
";

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let f = Picture::new(ui, behind);
    let [x, y, w, h] = [0, 1, 2, 3].map(|i| n.float(i));
    let (s, c) = n.float(6).to_radians().sin_cos();
    // From the center, along and across the turned oval, in image heights.
    let on = |u: f32, v: f32| [x + (c * u - s * v) / f.aspect, y + s * u + c * v];
    f.outline((0..=64).map(|i| {
        let q = Vec2::angled(i as f32 / 64.0 * std::f32::consts::TAU);
        on(q.x * w / 2.0, q.y * h / 2.0)
    }));
    // The last handle turns it.
    let (top, turn) = (on(0.0, -h / 2.0), on(0.0, -h / 2.0 - 0.12));
    f.link(top, turn);
    let from = |to: [f32; 2]| ((to[0] - x) * f.aspect, to[1] - y);
    match f.handles(ui, &[[x, y], on(w / 2.0, 0.0), on(0.0, h / 2.0), turn]) {
        Some((0, to)) => vec![(0, to[0].clamp(0.0, 1.0)), (1, to[1].clamp(0.0, 1.0))],
        Some((i, to)) => {
            let (u, v) = from(to);
            match i {
                1 => vec![(2, (c * u + s * v).abs() * 2.0)],
                2 => vec![(3, (c * v - s * u).abs() * 2.0)],
                _ => vec![(6, u.atan2(-v).to_degrees())],
            }
        }
        None => vec![],
    }
}
