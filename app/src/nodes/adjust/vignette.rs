//! Vignette: up to two stops towards the edges.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "VIGNETTE",
    group: "ADJUST",
    about: "Darkens or brightens the edges, also to correct a lens. The center may lie outside the image, and size \
            and softness reach past the corners, for a slight or lopsided falloff. Roundness 1 is a circle, 0 the \
            shape of the image; angle turns the oval.",
    words: "falloff edges finish",
    params: &[
        float("amount", -1.5, 1.5, -0.5, 2).was(-2.0, 2.0),
        float("size", 0.0, 3.0, 0.5, 2),
        float("softness", 0.01, 3.0, 0.6, 2),
        float("x", -0.5, 1.5, 0.5, 3),
        float("y", -0.5, 1.5, 0.5, 3),
        float("roundness", 0.0, 1.0, 1.0, 2),
        float("angle", -90.0, 90.0, 0.0, 0),
    ],
    work: Work::Pixel(Pixel {
        names: &["stops", "start", "end", "x", "y", "aspect", "k", "c", "s"],
        args: |n, at| {
            let [stops, size, soft, x, y, round, angle] = [0, 1, 2, 3, 4, 5, 6].map(|i| n.float(i));
            // Across: as wide as tall at roundness 1, the image's shape at 0.
            let k = 1.0 + (at.aspect() - 1.0) * round;
            let (s, c) = angle.to_radians().sin_cos();
            (stops != 0.0).then(|| vec![stops, size, size + soft, x, y, at.aspect(), k, c, s])
        },
        code: CODE,
    }),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    ..OP
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    // In the image's own units across, turned, then as wide as roundness says.
    let q = (place(p) - vec2f($x, $y)) * vec2f($aspect, 1.0);
    let t = vec2f($c * q.x + $s * q.y, -$s * q.x + $c * q.y) * vec2f($k / $aspect, 1.0);
    let d = t * 2.0 / length(vec2f($k, 1.0));
    return v * exp2($stops * smoothstep($start, $end, length(d)) * 2.0);
}
";

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let f = Picture::new(ui, behind);
    let (x, y) = (n.float(3), n.float(4));
    // The oval of the shader: as wide as roundness says, then turned.
    let k = 1.0 + (f.aspect - 1.0) * n.float(5);
    let r = n.float(1) * k.hypot(1.0) / 2.0;
    let (s, c) = n.float(6).to_radians().sin_cos();
    let on = |i: i32| Vec2::angled(i as f32 / 64.0 * std::f32::consts::TAU);
    f.outline((0..=64).map(|i| {
        let (u, v) = (r * on(i).x * f.aspect / k, r * on(i).y);
        [x + (c * u - s * v) / f.aspect, y + s * u + c * v]
    }));
    match f.handles(ui, &[[x, y], [x, y + r]]) {
        Some((0, to)) => vec![(3, to[0].clamp(-0.5, 1.5)), (4, to[1].clamp(-0.5, 1.5))],
        Some((_, to)) => vec![(1, ((to[1] - y).abs() * 2.0 / k.hypot(1.0)).min(3.0))],
        None => vec![],
    }
}
