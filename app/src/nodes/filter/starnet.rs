//! StarNet: runs the user's own program as a job. `engine/starnet.rs` does that.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "STARNET",
    group: "FILTER",
    about: "Supports StarNet++ CLI Integration: removes stars with StarNet++ (StarNet2), run as a separate \
            command-line program when you press RUN. StarNet++ is not included: install it from its official site. \
            Installed in its default folder, it is found by itself; otherwise the first RUN asks for starnet2.exe, \
            and Edit > Preferences > STARNET changes it later. The image goes to StarNet and comes back as 32-bit \
            FITS, or as 16-bit TIFF with versions that take no 32-bit files. StarNet++ is made by Nikita Misiura; AstroGraphics is not affiliated with or endorsed by StarNet++ or its author, \
            and StarNet++ is used under its own license, which comes with it.",
    words: "starless stars remove ai",
    params: &[
        choice("input", &["Stretched", "Linear"]),
        choice("show", &["Starless", "Stars"])
            .tip("What the view shows of this node. Both have an output of their own, which does not depend on it."),
        choice("stride", &["256", "128", "64"]),
    ],
    outputs: Some((1, &["starless", "stars"])),
    work: Work::StarNet(Pixel::of(CODE)),
    ..OP
};

/// `other_image` is what the program made: the layer itself, or what is left of the image without it.
const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let b = other_image(p);
    if ($show == 0.0) { return b; }
    return v - b;
}
";
