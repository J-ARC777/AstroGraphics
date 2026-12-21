//! Convolve: a square of weights that you type.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CONVOLVE",
    group: "FILTER",
    about: "Adds up the pixels around each one with weights that you type: rows apart by ; (up to 15 × 15).",
    words: "kernel custom matrix filter emboss edge",
    params: &[param("kernel", ParamKind::Numbers), choice("divide", &["By sum", "No"])],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, _: &At, c: &mut Chain) {
    let Value::Expr(text) = &n.params[0] else { return };
    let Ok((side, mut weights)) = grid(text) else { return };
    let sum: f32 = weights.iter().sum();
    if n.choice(1) == 0 && sum.abs() > 1e-9 {
        weights.iter_mut().for_each(|w| *w /= sum);
    }
    // One in the middle and nothing else changes nothing.
    let mid = side * side / 2;
    if weights.iter().enumerate().all(|(i, w)| *w == if i == mid { 1.0 } else { 0.0 }) {
        return;
    }
    let cost = (side * side) as f32;
    c.add(&WEIGHTS, [side as f32].into_iter().chain(weights).collect(), 0, &[], cost);
}

static WEIGHTS: Kernel = Kernel {
    names: &[],
    reach: |a| a[0] as u32 / 2,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let n = i32(args[0u]);
    let h = n / 2;
    var sum = vec3f(0.0);
    for (var j = 0; j < n; j++) {
        for (var i = 0; i < n; i++) {
            sum += near(vec2i(p) + vec2i(i - h, j - h)) * args[1u + u32(j * n + i)];
        }
    }
    return sum;
}
",
};
