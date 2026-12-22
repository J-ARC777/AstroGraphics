//! StarNet: runs the user's own program as a job. `engine/starnet.rs` does that.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "STARNET",
    group: "FILTER",
    about: "Removes stars with StarNet++ (StarNet++ CLI integration). StarNet++ is made by Nikita Misiura and is not \
            included: install its command-line tool and choose it here. AstroGraphics is not affiliated with or \
            endorsed by StarNet++. Runs only when you press RUN.",
    words: "starless stars remove ai",
    params: &[
        choice("input", &["Stretched", "Linear"]),
        choice("output", &["Starless", "Stars"]),
        choice("stride", &["256", "128", "64"]),
    ],
    work: Work::StarNet(Pixel::of(CODE)),
    ..OP
};

/// `other_image` is what the program made: the layer itself, or what is left of the image without it.
const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let b = other_image(p);
    if ($output == 0.0) { return b; }
    return v - b;
}
";
