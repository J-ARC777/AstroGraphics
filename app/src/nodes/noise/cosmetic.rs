//! Cosmetic Correction: hot and cold pixels, and only those, become the middle of their neighbors.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "COSMETIC CORRECTION",
    group: "NOISE",
    about: "Replaces hot and cold pixels with the middle of their eight neighbors, and leaves every other pixel as \
            it is, unlike MEDIAN. A pixel counts as hot when it is brighter than that middle by more than hot \
            times the noise, and cold likewise. 0 turns either off. It measures the noise by itself.",
    words: "hot pixels cold dead defect outlier clean",
    params: &[float("hot", 0.0, 30.0, 8.0, 1), float("cold", 0.0, 30.0, 8.0, 1)],
    detail: Some(|_| 1.0),
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    if n.float(0) <= 0.0 && n.float(1) <= 0.0 {
        return;
    }
    let noise = Noise::of(c, at).grey.max(1e-6);
    c.add(&FIX, vec![n.float(0) * noise, n.float(1) * noise], 0, &[], 9.0);
}

static FIX: Kernel = Kernel {
    names: &["hot", "cold"],
    reach: |_| 1,
    code: r"
fn mid8(c: u32, p: vec2i) -> f32 {
    var a: array<f32, 8>;
    var k = 0u;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            if (x != 0 || y != 0) {
                let v = near(p + vec2i(x, y));
                a[k] = v[c];
                k++;
            }
        }
    }
    // Sorts the eight; the middle is the mean of the two in the middle.
    for (var i = 1u; i < 8u; i++) {
        let t = a[i];
        var j = i;
        while (j > 0u && a[j - 1u] > t) { a[j] = a[j - 1u]; j--; }
        a[j] = t;
    }
    return (a[3] + a[4]) * 0.5;
}
fn kernel(p: vec2u) -> vec3f {
    var v = load_src(p);
    for (var c = 0u; c < 3u; c++) {
        let m = mid8(c, vec2i(p));
        let d = v[c] - m;
        if (($hot > 0.0 && d > $hot) || ($cold > 0.0 && -d > $cold)) { v[c] = m; }
    }
    return v;
}
",
};
