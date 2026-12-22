//! Pixelate: the image in square blocks, each the mean of what it covers.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "PIXELATE",
    group: "FILTER",
    about: "Makes the image out of square blocks of a size, each the mean of its pixels, and keeps its size. \
            Levels above 1 also cut each channel to that many steps, for a small palette.",
    words: "mosaic blocks minecraft pixel art retro posterize",
    params: &[dark("size", 2.0, 512.0, 16.0, 0), float("levels", 0.0, 32.0, 0.0, 0)],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    // The blocks lie on the grid of the full image, so that a preview shows the same ones.
    let args = vec![n.float(0), at.scale, n.float(1).round()];
    let across = c.add(&ROWS, args.clone(), 0, &[], n.float(0) / at.scale);
    c.add(&COLUMNS, args, across, &[], n.float(0) / at.scale);
}

/// The mean of each row of a block.
static ROWS: Kernel = Kernel {
    names: &["size", "scale", "levels"],
    reach: |a| (a[0] / a[1]).ceil() as u32 + 1,
    code: r"
fn block(i: u32, len: u32) -> vec2u {
    let size = $size / $scale;
    let k = floor((f32(i) + 0.5) / size);
    let a = u32(max(round(k * size), 0.0));
    let b = u32(min(round((k + 1.0) * size), f32(len)));
    return vec2u(min(a, i), max(b, i + 1u));
}
fn kernel(p: vec2u) -> vec3f {
    let r = block(p.x, host.size.x);
    var sum = vec3f(0.0);
    for (var x = r.x; x < r.y; x++) { sum += load_src(vec2u(x, p.y)); }
    return sum / f32(r.y - r.x);
}
",
};

/// And of the columns of those, and the steps.
static COLUMNS: Kernel = Kernel {
    names: &["size", "scale", "levels"],
    reach: |a| (a[0] / a[1]).ceil() as u32 + 1,
    code: r"
fn block(i: u32, len: u32) -> vec2u {
    let size = $size / $scale;
    let k = floor((f32(i) + 0.5) / size);
    let a = u32(max(round(k * size), 0.0));
    let b = u32(min(round((k + 1.0) * size), f32(len)));
    return vec2u(min(a, i), max(b, i + 1u));
}
fn kernel(p: vec2u) -> vec3f {
    let r = block(p.y, host.size.y);
    var sum = vec3f(0.0);
    for (var y = r.x; y < r.y; y++) { sum += load_src(vec2u(p.x, y)); }
    var v = sum / f32(r.y - r.x);
    if ($levels > 1.0) {
        let top = $levels - 1.0;
        v = round(clamp(v, vec3f(0.0), vec3f(1.0)) * top) / top;
    }
    return v;
}
",
};
