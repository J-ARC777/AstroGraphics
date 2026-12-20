//! Median: the middle value nearby.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "MEDIAN",
    group: "NOISE",
    about: "Takes the middle value nearby. Removes hot pixels.",
    words: "despeckle cosmetic",
    params: &[float("radius", 1.0, 3.0, 1.0, 0)],
    work: Work::Passes(passes),
    detail: Some(|n| n.float(0) * 2.0 + 1.0),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    // Hot pixels are gone from a halved image anyway.
    let r = (n.float(0) / at.scale).round();
    if r >= 1.0 {
        let count = (2.0 * r + 1.0).powi(2);
        c.add(&MEDIAN, vec![r], 0, &[], count * count * 0.2);
    }
}

static MEDIAN: Kernel = Kernel {
    names: &["reach"],
    reach: |a| a[0] as u32,
    code: r"
fn kernel(p: vec2u) -> vec3f {
    let r = i32($reach); // 3 at most
    var v: array<vec3f, 49>;
    var n = 0;
    for (var y = -r; y <= r; y++) {
        for (var x = -r; x <= r; x++) { v[n] = near(vec2i(p) + vec2i(x, y)); n++; }
    }
    // Sort up to the middle, all channels at once.
    for (var i = 0; i <= n / 2; i++) {
        for (var k = i + 1; k < n; k++) {
            let a = v[i];
            v[i] = min(a, v[k]);
            v[k] = max(a, v[k]);
        }
    }
    return v[n / 2];
}
",
};
