//! Box Blur: the mean of a square.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "BOX BLUR",
    group: "FILTER",
    about: "Averages a square around each pixel.",
    words: "smooth",
    params: &[float("radius", 0.0, 100.0, 3.0, 0)],
    work: Work::Passes(passes),
    ..OP
};

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let r = n.float(0) / at.scale;
    if r > 0.0 {
        // The ends count in part, so that the radius moves smoothly at every size.
        let whole = r.floor();
        let mut w = vec![1.0; whole as usize + 1];
        w.push(r - whole);
        w.iter_mut().for_each(|v| *v /= 1.0 + 2.0 * r);
        c.blur(0, w);
    }
}
