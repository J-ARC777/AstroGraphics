//! Curves: a smooth curve through points.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CURVES",
    group: "ADJUST",
    about: "Maps values through a smooth curve, for all channels or one.",
    words: "contrast tone levels",
    params: &[choice("channel", &["RGB", "R", "G", "B"]), param("curve", ParamKind::Curve)],
    work: Work::Pixel(Pixel { names: &["count", "channel"], args, code: CODE }),
    ..OP
};

/// How many points, which channel, then x, y and slope of each point.
fn args(n: &Node, _: &At) -> Option<Vec<f32>> {
    let Value::Curve(p) = &n.params[1] else { return None };
    if p.iter().all(|[x, y]| x == y) {
        return None; // the identity changes no bit
    }
    let mut args = vec![p.len() as f32, n.choice(0) as f32];
    p.iter().zip(slopes(p)).for_each(|([x, y], m)| args.extend([*x, *y, m]));
    Some(args)
}

const CODE: &str = r"
fn curve(v: f32) -> f32 {
    let n = u32($count);
    // Outside the points the curve goes on in a straight line: nothing is clamped.
    if (v <= arg(2)) { return arg(3) + arg(4) * (v - arg(2)); }
    for (var i = 1u; i < n; i++) {
        let a = 3u * i - 1u;
        let b = a + 3u;
        if (v < arg(b)) {
            let h = arg(b) - arg(a);
            let t = (v - arg(a)) / h;
            let s = 1.0 - t;
            return arg(a + 1u) * (1.0 + 2.0 * t) * s * s + arg(b + 1u) * t * t * (3.0 - 2.0 * t)
                + h * s * t * (arg(a + 2u) * s - arg(b + 2u) * t);
        }
    }
    let e = 3u * n - 1u;
    return arg(e + 1u) + arg(e + 2u) * (v - arg(e));
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let ch = u32($channel);
    if (ch == 0u || !is_color()) { return vec3f(curve(v.x), curve(v.y), curve(v.z)); }
    var o = v;
    o[ch - 1u] = curve(v[ch - 1u]);
    return o;
}
";
