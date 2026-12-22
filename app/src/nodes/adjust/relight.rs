//! Relight: light from one direction over the surface that a normal map tells.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "RELIGHT",
    group: "ADJUST",
    about: "Lights the image from a direction, over the surface of a normal map (from NORMAL MAP). Level places \
            keep their brightness; slopes toward the light get brighter. Shade also darkens the slopes away from it.",
    words: "light shading relief bump normal lamp direction specular",
    inputs: &[Ty::Image, Ty::Mask, Ty::Image],
    params: &[
        float("azimuth", 0.0, 360.0, 315.0, 0),
        float("elevation", 5.0, 90.0, 45.0, 0),
        float("intensity", 0.0, 4.0, 1.0, 2),
        float("ambient", 0.0, 1.0, 0.0, 2),
        float("red", 0.0, 1.0, 1.0, 3),
        float("green", 0.0, 1.0, 1.0, 3),
        float("blue", 0.0, 1.0, 1.0, 3),
        float("specular", 0.0, 2.0, 0.0, 2),
        float("shininess", 1.0, 200.0, 32.0, 0),
        choice("mode", &["Shade", "Light"]),
    ],
    work: Work::Layers(Pixel { code: CODE, names: &[], args: |_, _| None }, layers),
    ..OP
};

/// Where the light comes from: x right, y up the picture, z out of it.
pub fn light(n: &Node) -> [f32; 3] {
    let (az, el) = (n.float(0).to_radians(), n.float(1).to_radians());
    // 0 is from above, then around clockwise.
    [az.sin() * el.cos(), az.cos() * el.cos(), el.sin()]
}

fn layers(n: &Node) -> Vec<Layer> {
    let [x, y, z] = light(n);
    let args = vec![x, y, z, n.float(2), n.float(3), n.float(4), n.float(5), n.float(6), n.float(7), n.float(8)];
    let args = args.into_iter().chain([n.choice(9) as f32]).collect();
    vec![Layer { args, mix: n.mix, mask: Some(1), other: 2, needs: Some("normal map") }]
}

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let l = vec3f(arg(0u), arg(1u), arg(2u));
    let intensity = arg(3u);
    let ambient = arg(4u);
    let color = vec3f(arg(5u), arg(6u), arg(7u));
    let specular = arg(8u);
    let shininess = arg(9u);
    var raw = other_image(p);
    if (other_channels() < 3u) { raw = vec3f(0.5, 0.5, 1.0); }
    let len = length(raw * 2.0 - 1.0);
    var nrm = vec3f(0.0, 0.0, 1.0);
    if (len > 1e-6) { nrm = (raw * 2.0 - 1.0) / len; }
    // Measured against a level place, so that what is level stays as it was.
    let facing = max(dot(nrm, l), 0.0) / max(l.z, 0.2);
    let half = normalize(l + vec3f(0.0, 0.0, 1.0));
    let shine = specular * max(pow(max(dot(nrm, half), 0.0), shininess) - pow(half.z, shininess), 0.0);
    if (arg(10u) == 0.0) {
        let shade = ambient + (1.0 - ambient) * mix(1.0, facing, intensity);
        return v * shade * color + shine * color;
    }
    return v + v * color * intensity * max(facing - 1.0, 0.0) + shine * color;
}
";
