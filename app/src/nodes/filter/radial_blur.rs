//! Radial Blur: towards a center, or around it.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "RADIAL BLUR",
    group: "FILTER",
    about: "Blurs towards a center (zoom), in percent of the distance, or around it (spin), in degrees.",
    words: "zoom spin rotate circular",
    params: &[
        choice("mode", &["Zoom", "Spin"]),
        float("amount", 0.0, 30.0, 5.0, 1),
        float("x", 0.0, 1.0, 0.5, 3),
        float("y", 0.0, 1.0, 0.5, 3),
    ],
    work: Work::Passes(passes),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let [w, h] = at.full.map(|v| v as f32 / at.scale);
    let (cx, cy) = (n.float(2) * w, n.float(3) * h);
    let far = (cx.max(w - cx)).hypot(cy.max(h - cy));
    let spin = n.choice(0) == 1;
    let amount = if spin { n.float(1).to_radians() } else { n.float(1) / 100.0 };
    // How far the farthest pixel is smeared.
    let reach = amount * far;
    if reach >= 0.5 {
        let steps = reach.ceil().min(96.0);
        c.add(&RADIAL, vec![cx, cy, amount, spin as u32 as f32, steps, reach.ceil() + 2.0], 0, &[], steps * 8.0);
    }
}

static RADIAL: Kernel = Kernel {
    names: &["cx", "cy", "amount", "spin", "steps", "reach"],
    reach: |a| a[5] as u32,
    code: r"
fn radial_at(q: vec2f) -> vec3f {
    let b = floor(q);
    let f = q - b;
    let a = vec2i(b);
    return mix(mix(near(a), near(a + vec2i(1, 0)), f.x), mix(near(a + vec2i(0, 1)), near(a + 1), f.x), f.y);
}
fn kernel(p: vec2u) -> vec3f {
    let c = vec2f($cx, $cy);
    let d = vec2f(p) + 0.5 - c;
    let n = i32($steps);
    var sum = vec3f(0.0);
    for (var i = -n; i <= n; i++) {
        let t = f32(i) / f32(2 * n);
        var q = c + d * (1.0 + $amount * t);
        if ($spin != 0.0) {
            let a = $amount * t;
            q = c + vec2f(d.x * cos(a) - d.y * sin(a), d.x * sin(a) + d.y * cos(a));
        }
        sum += radial_at(q - 0.5);
    }
    return sum / f32(2 * n + 1);
}
",
};

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let f = Picture::new(ui, behind);
    let (x, y) = (n.float(2), n.float(3));
    f.oval([x, y], [0.02 / f.aspect, 0.02]);
    match f.handles(ui, &[[x, y]]) {
        Some((_, to)) => vec![(2, to[0].clamp(0.0, 1.0)), (3, to[1].clamp(0.0, 1.0))],
        None => vec![],
    }
}
