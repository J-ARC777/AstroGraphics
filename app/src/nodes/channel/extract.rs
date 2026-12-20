//! Channel Extract: one channel as a mono image, or several as a color image without the others.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CHANNEL EXTRACT",
    group: "CHANNEL",
    about: "One channel comes out as a mono image, which can be a mask. Several stay in their colors.",
    words: "extract split separate channel to mask",
    inputs: &[Ty::Image],
    channels: Channels::Count(|n, from| if picked(n) > 1 { from } else { 1 }),
    params: &[choice("red", OFF_ON).first(1), choice("green", OFF_ON), choice("blue", OFF_ON)],
    work: Work::Pixel(Pixel::of(CODE)),
    old: Some((4, |p| ["red", "green", "blue"].map(|c| if p[0] == c { "on" } else { "off" }.into()).into())),
    ..OP
};

fn picked(n: &Node) -> usize {
    (0..3).map(|i| n.choice(i)).sum()
}

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let on = vec3f($red, $green, $blue);
    if (on.x + on.y + on.z == 0.0) { return vec3f(0.0); }
    if (!is_color()) { return v; }
    if (on.x + on.y + on.z == 1.0) { return vec3f(select(select(v.z, v.y, on.y > 0.0), v.x, on.x > 0.0)); }
    return select(vec3f(0.0), v, on > vec3f(0.0));
}
";
