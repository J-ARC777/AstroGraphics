//! Chromatic Aberration: red and blue scaled to meet green (lateral color).
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CHROMATIC ABERRATION",
    group: "ADJUST",
    about: "Moves red and blue towards or away from the middle, so that colored fringes at the edges meet. \
            The numbers are pixels at the corners.",
    words: "fringe lateral color lens correction purple",
    only_color: true,
    params: &[float("red", -5.0, 5.0, 0.0, 2), float("blue", -5.0, 5.0, 0.0, 2)],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let (red, blue) = (n.float(0) / at.scale, n.float(1) / at.scale);
    if red == 0.0 && blue == 0.0 {
        return;
    }
    let [w, h] = at.full.map(|v| v as f32 / at.scale);
    let half = w.hypot(h) / 2.0;
    let reach = red.abs().max(blue.abs()).ceil() + 3.0;
    c.add(&FRINGE, vec![w / 2.0, h / 2.0, half, red, blue, reach], 0, &[], 32.0);
}

static FRINGE: Kernel = Kernel {
    names: &["cx", "cy", "half", "red", "blue", "reach"],
    reach: |a| a[5] as u32,
    code: r"
fn fringe_at(q: vec2f) -> vec3f {
    let b = floor(q);
    let t = q - b;
    let a = vec2i(b);
    let w0 = ((-0.5 * t + 1.0) * t - 0.5) * t;
    let w1 = (1.5 * t - 2.5) * t * t + 1.0;
    let w2 = ((-1.5 * t + 2.0) * t + 0.5) * t;
    let w3 = (0.5 * t - 0.5) * t * t;
    let wx = array<f32, 4>(w0.x, w1.x, w2.x, w3.x);
    let wy = array<f32, 4>(w0.y, w1.y, w2.y, w3.y);
    var sum = vec3f(0.0);
    for (var j = 0; j < 4; j++) {
        var row = vec3f(0.0);
        for (var i = 0; i < 4; i++) { row += near(a + vec2i(i - 1, j - 1)) * wx[i]; }
        sum += row * wy[j];
    }
    return sum;
}
fn kernel(p: vec2u) -> vec3f {
    let c = vec2f($cx, $cy);
    let d = vec2f(p) + 0.5 - c;
    // A positive number moves the channel outwards: it is read from closer to the middle.
    let r = fringe_at(c + d * (1.0 - $red / $half) - 0.5).x;
    let b = fringe_at(c + d * (1.0 - $blue / $half) - 0.5).z;
    return vec3f(r, load_src(p).y, b);
}
",
};
