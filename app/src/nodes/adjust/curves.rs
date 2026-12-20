//! Curves: smooth curves through points, one for all channels and one for each.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CURVES",
    group: "ADJUST",
    about: "Maps values through smooth curves: one for all channels, then one for each.",
    words: "contrast tone levels",
    params: &[
        param("rgb", ParamKind::Curve),
        param("red", ParamKind::Curve),
        param("green", ParamKind::Curve),
        param("blue", ParamKind::Curve),
    ],
    work: Work::Pixel(Pixel { args, ..Pixel::of(CODE) }),
    old: Some((1, old)),
    ..OP
};

/// Version 1 had a single curve, and the channel it was for.
fn old(p: Vec<String>) -> Vec<String> {
    let [channel, curve] = &p[..] else { return p };
    ["rgb", "r", "g", "b"].map(|c| if c == channel { curve.clone() } else { "0,0 1,1".into() }).into()
}

/// How many points each curve has, then x, y and slope of each point. A curve that changes nothing has none.
fn args(n: &Node, _: &At) -> Option<Vec<f32>> {
    let (mut args, mut points) = (vec![], vec![]);
    for v in &n.params {
        let Value::Curve(p) = v else { return None };
        let p = if p.iter().all(|[x, y]| x == y) { &[][..] } else { p };
        args.push(p.len() as f32);
        if !p.is_empty() {
            p.iter().zip(slopes(p)).for_each(|([x, y], m)| points.extend([*x, *y, m]));
        }
    }
    args.append(&mut points);
    (args.len() > 4).then_some(args)
}

const CODE: &str = r"
// `at` is the place of the first of `n` points.
fn curve(v: f32, at: u32, n: u32) -> f32 {
    if (n == 0u) { return v; }
    // Outside the points the curve goes on in a straight line: nothing is clamped.
    if (v <= arg(at)) { return arg(at + 1u) + arg(at + 2u) * (v - arg(at)); }
    for (var i = 1u; i < n; i++) {
        let a = at + 3u * i - 3u;
        let b = a + 3u;
        if (v < arg(b)) {
            let h = arg(b) - arg(a);
            let t = (v - arg(a)) / h;
            let s = 1.0 - t;
            return arg(a + 1u) * (1.0 + 2.0 * t) * s * s + arg(b + 1u) * t * t * (3.0 - 2.0 * t)
                + h * s * t * (arg(a + 2u) * s - arg(b + 2u) * t);
        }
    }
    let e = at + 3u * n - 3u;
    return arg(e + 1u) + arg(e + 2u) * (v - arg(e));
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let n = vec4u(u32(arg(0u)), u32(arg(1u)), u32(arg(2u)), u32(arg(3u)));
    let o = vec3f(curve(v.x, 4u, n.x), curve(v.y, 4u, n.x), curve(v.z, 4u, n.x));
    if (!is_color()) { return o; }
    let r = 4u + 3u * n.x;
    let g = r + 3u * n.y;
    let b = g + 3u * n.z;
    return vec3f(curve(o.x, r, n.y), curve(o.y, g, n.z), curve(o.z, b, n.w));
}
";
