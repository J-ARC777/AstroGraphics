//! Normal Map: the brightness of the image taken as height, and the way each place faces.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "NORMAL MAP",
    group: "FILTER",
    about: "Takes brightness as height and makes the normals of that surface, x y z as red green blue \
            (0.5 is level). Feed it into RELIGHT. Scale smooths the height first, so that larger shapes count.",
    words: "bump emboss relief height surface shading light",
    channels: Channels::Three,
    params: &[dark("strength", 0.0, 1000.0, 20.0, 1), float("scale", 0.0, 50.0, 2.0, 1), choice("invert", OFF_ON)],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let radius = n.float(1) / at.scale;
    let height = if radius > 0.3 { c.blur(0, gaussian(radius)) } else { 0 };
    // A step between two pixels of a smaller preview spans more of the image, so it counts less.
    let sign = if n.choice(2) == 1 { -1.0 } else { 1.0 };
    c.add(&SLOPES, vec![sign * n.float(0) / at.scale], height, &[], 9.0);
}

static SLOPES: Kernel = Kernel {
    names: &["strength"],
    reach: |_| 1,
    code: r"
fn h(p: vec2i) -> f32 { return grey(near(p)); }
fn kernel(p: vec2u) -> vec3f {
    let q = vec2i(p);
    // Sobel: the slope across, steadied by the rows above and below.
    let tl = h(q + vec2i(-1, -1)); let t = h(q + vec2i(0, -1)); let tr = h(q + vec2i(1, -1));
    let l = h(q + vec2i(-1, 0)); let r = h(q + vec2i(1, 0));
    let bl = h(q + vec2i(-1, 1)); let b = h(q + vec2i(0, 1)); let br = h(q + vec2i(1, 1));
    let dx = ((tr + 2.0 * r + br) - (tl + 2.0 * l + bl)) / 8.0;
    let dy = ((bl + 2.0 * b + br) - (tl + 2.0 * t + tr)) / 8.0;
    // Green points up the picture, as most programs expect.
    let n = normalize(vec3f(-dx * $strength, dy * $strength, 1.0));
    return n * 0.5 + 0.5;
}
",
};
