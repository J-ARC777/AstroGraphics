//! Exposure: stops, black level and gamma.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "EXPOSURE",
    group: "ADJUST",
    about: "Brightens or darkens in stops, shifts the black level, and sets gamma.",
    words: "gain brightness levels",
    params: &[
        float("exposure", -5.0, 5.0, 0.0, 2).was(-10.0, 10.0),
        float("offset", -0.25, 0.25, 0.0, 4).was(-0.5, 0.5),
        float("gamma", 0.25, 4.0, 1.0, 2).was(0.1, 5.0),
    ],
    work: Work::Pixel(Pixel {
        names: &["gain", "offset", "power"],
        args: |n, _| Some(vec![n.float(0).exp2(), n.float(1), 1.0 / n.float(2)]),
        code: CODE,
    }),
    ..OP
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    var o = v * $gain + $offset;
    if ($power != 1.0) {
        for (var c = 0u; c < 3u; c++) {
            if (o[c] != 0.0) { o[c] = sign(o[c]) * pow(abs(o[c]), $power); } // negatives keep their sign
        }
    }
    return o;
}
";
