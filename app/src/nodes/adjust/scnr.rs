//! SCNR, or Subtractive Chromatic Noise Reduction: takes off a cast that the other channels do not explain.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "SCNR",
    group: "ADJUST",
    about: "Subtractive Chromatic Noise Reduction: removes a green or magenta cast.",
    words: "remove green cast unpurple magenta noise",
    params: &[
        float("amount", 0.0, 1.0, 1.0, 2),
        choice("color", &["Green", "Magenta"]),
        choice("limit", &["Average", "Maximum"]),
        choice("brightness", &["Keep", "Change"]),
    ],
    only_color: true,
    work: Work::Pixel(Pixel { args: |n, _| (n.float(0) > 0.0).then(|| plain_args(n)), ..Pixel::of(CODE) }),
    ..OP
};

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    var o = v;
    if ($color == 0.0) {
        let most = select((v.x + v.z) * 0.5, max(v.x, v.z), $limit != 0.0);
        o.y = v.y - max(v.y - most, 0.0) * $amount;
    } else {
        // Magenta is red and blue together, above green.
        let more = max(select((v.x + v.z) * 0.5, min(v.x, v.z), $limit == 0.0) - v.y, 0.0) * $amount;
        o = vec3f(v.x - more, v.y, v.z - more);
    }
    if ($brightness == 0.0) { o += luminance(v) - luminance(o); }
    return o;
}
";
