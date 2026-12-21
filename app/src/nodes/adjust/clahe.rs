//! CLAHE: the histogram of each part of the image spread out, with a limit on contrast.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CLAHE",
    group: "ADJUST",
    about: "Spreads out the brightness of each part of the image by itself, with a limit on how much \
            contrast it adds (contrast limited adaptive histogram equalization).",
    words: "local histogram equalization equalize contrast adaptive",
    params: &[float("amount", 0.0, 1.0, 0.5, 2), float("tiles", 2.0, 16.0, 8.0, 0), float("limit", 1.0, 8.0, 2.5, 1)],
    work: Work::Measured(Pixel::of(CODE), numbers),
    ..OP
};

/// Steps of brightness in each histogram.
const BINS: usize = 256;

/// The amount, the tiles along a side, and for each tile how brightness maps, at the ends of the bins.
fn numbers(n: &Node, m: &Measured) -> (Vec<f32>, Option<String>) {
    let tiles = n.float(1) as usize;
    let mut args = vec![n.float(0), tiles as f32];
    if n.float(0) == 0.0 {
        return (args, None); // the shader looks at the amount first
    }
    let img = &m.small;
    let [w, h] = img.size.map(|v| v as usize);
    let bright = |i: usize| match &img.data[..] {
        [r, g, b] => 0.2126 * r[i] + 0.7152 * g[i] + 0.0722 * b[i],
        planes => planes[0][i],
    };
    for ty in 0..tiles {
        for tx in 0..tiles {
            let span = |t: usize, size: usize| {
                (t * size / tiles)..((t + 1) * size / tiles).max(t * size / tiles + 1).min(size)
            };
            let mut bins = [0f32; BINS];
            for y in span(ty, h) {
                for x in span(tx, w) {
                    let v = bright(y * w + x).clamp(0.0, 1.0);
                    bins[((v * BINS as f32) as usize).min(BINS - 1)] += 1.0;
                }
            }
            // What a bin has above the limit goes to all bins alike.
            let total: f32 = bins.iter().sum();
            let limit = n.float(2) * total / BINS as f32;
            let over: f32 = bins.iter().map(|b| (b - limit).max(0.0)).sum();
            bins.iter_mut().for_each(|b| *b = b.min(limit) + over / BINS as f32);
            let mut sum = 0.0;
            args.push(0.0);
            for b in bins {
                sum += b / total.max(1.0);
                args.push(sum);
            }
        }
    }
    (args, None)
}

const CODE: &str = r"
fn clahe_map(t: vec2i, l: f32) -> f32 {
    let n = i32(arg(1u));
    let c = clamp(t, vec2i(0), vec2i(n - 1));
    let x = clamp(l, 0.0, 1.0) * 256.0;
    let b = min(u32(x), 255u);
    let at = 2u + u32(c.y * n + c.x) * 257u + b;
    return mix(arg(at), arg(at + 1u), x - f32(b));
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    if (arg(0u) == 0.0) { return v; }
    let l = luminance(v);
    // Between the middles of the four nearest tiles.
    let g = place(p) * arg(1u) - 0.5;
    let b = floor(g);
    let f = g - b;
    let t = vec2i(b);
    let top = mix(clahe_map(t, l), clahe_map(t + vec2i(1, 0), l), f.x);
    let bottom = mix(clahe_map(t + vec2i(0, 1), l), clahe_map(t + 1, l), f.x);
    // What lies outside 0 to 1 moves along.
    let e = mix(l, mix(top, bottom, f.y) + l - clamp(l, 0.0, 1.0), arg(0u));
    if (l > 1e-6) { return v * (e / l); }
    return v + (e - l);
}
";
