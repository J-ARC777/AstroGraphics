//! The shaders: kernels that several nodes or the engine itself use, and how the code of nodes becomes a shader.
use std::fmt::Write as _;

use crate::application::spec::{At, Chain, Kernel, Pixel, Spec, Work};
use crate::nodes::SPECS;

/// What all shaders start with.
pub const BASE: &str = include_str!("nodes.wgsl");
const RUN: &str = include_str!("run.wgsl");

/// Blur along one axis. The numbers are one weight per distance from the center.
static BLUR_H: Kernel = Kernel {
    names: &[],
    reach: |a| a.len() as u32,
    code: "fn kernel(p: vec2u) -> vec3f { return convolve(p, vec2i(1, 0)); }",
};
static BLUR_V: Kernel = Kernel {
    names: &[],
    reach: |a| a.len() as u32,
    code: "fn kernel(p: vec2u) -> vec3f { return convolve(p, vec2i(0, 1)); }",
};

/// Five taps of a B3 spline with gaps between them.
static ATROUS: Kernel = Kernel {
    names: &["x", "y"],
    reach: |a| (2.0 * (a[0] + a[1])) as u32,
    code: "fn kernel(p: vec2u) -> vec3f {
    let d = vec2i(i32($x), i32($y));
    let q = vec2i(p);
    return (near(q) * 6.0 + (near(q - d) + near(q + d)) * 4.0 + near(q - 2 * d) + near(q + 2 * d)) / 16.0;
}",
};

/// Puts one wavelet layer, the difference of two sizes, back with a gain and without its noise.
static LAYER: Kernel = Kernel {
    names: &["gain", "grey", "color", "r", "g", "b", "sharpen"],
    reach: |_| 0,
    code: "fn kernel(p: vec2u) -> vec3f {
    let w = load_third(p) - load_extra3(p);
    let m = vec3f((w.x + w.y + w.z) / 3.0);
    let s = soften(m, vec3f($grey)) + soften(w - m, $color * vec3f($r, $g, $b));
    if ($sharpen != 0.0) { return load_src(p) + s * ($gain - 1.0); }
    return load_src(p) + (s - w);
}",
};

/// Largest value along a line, or smallest with sign -1.
static LINE: Kernel = Kernel {
    code: "fn kernel(p: vec2u) -> vec3f {
    let d = vec2i(i32($x), i32($y));
    var m = near(vec2i(p)) * $sign;
    for (var i = 1; i <= i32($reach); i++) {
        m = max(m, max(near(vec2i(p) - d * i) * $sign, near(vec2i(p) + d * i) * $sign));
    }
    return m * $sign;
}",
    names: &["x", "y", "reach", "sign"],
    reach: |a| a[2] as u32,
};

/// Next mip level: 2x2 average.
pub static MIP: Kernel = Kernel {
    code: "fn kernel(p: vec2u) -> vec3f {
    let a = p * 2u;
    let b = min(a + 1u, textureDimensions(src) - 1u);
    return (load_src(a) + load_src(vec2u(b.x, a.y)) + load_src(vec2u(a.x, b.y)) + load_src(b)) * 0.25;
}",
    names: &[],
    reach: |_| 0,
};

/// Brightness.
pub static GREY: Kernel =
    Kernel { code: "fn kernel(p: vec2u) -> vec3f { return vec3f(grey(load_src(p))); }", names: &[], reach: |_| 0 };

/// An image of another size or direction.
pub static WARP: Kernel = Kernel {
    code: include_str!("warp.wgsl"),
    names: &["m00", "m01", "m10", "m11", "t0", "t1", "w", "h", "sampling", "widen", "reach"],
    reach: |_| 0,
};

/// A look at the whole image: for each block its mean, one pixel, or what is left without flat areas, slopes
/// and edges (Immerkaer).
pub static PICK: Kernel = Kernel {
    code: "fn kernel(p: vec2u) -> vec3f {
    let size = vec2i(textureDimensions(src));
    let b = i32($block);
    let mid = vec2i(p) * b + b / 2;
    var v = vec3f(0.0);
    switch u32($what) {
        case 0u: {
            var n = 0.0;
            for (var y = 0; y < b; y++) {
                for (var x = 0; x < b; x++) {
                    let q = vec2i(p) * b + vec2i(x, y);
                    if (all(q < size)) { v += load_src(vec2u(q)); n += 1.0; }
                }
            }
            v /= max(n, 1.0);
        }
        case 1u: { v = load_src(vec2u(min(mid, size - 1))); }
        default: {
            // What the finest wavelet layer has here. Debayering and aligning smooth the noise, and this
            // sees as much of it as the layers do.
            var taps = array<f32, 3>(0.375, 0.25, 0.0625);
            for (var y = -2; y <= 2; y++) {
                for (var x = -2; x <= 2; x++) {
                    let w = taps[abs(x)] * taps[abs(y)];
                    v -= load_src(vec2u(clamp(mid + vec2i(x, y), vec2i(0), size - 1))) * w;
                }
            }
            v = abs(v + load_src(vec2u(min(mid, size - 1))));
        }
    }
    return v;
}",
    names: &["block", "what"],
    reach: |_| 0,
};

/// How much of the noise of an image is left in each wavelet layer (B3 spline, two dimensions).
pub(super) const LAYER_NOISE: [f32; 6] = [0.8908, 0.2007, 0.0856, 0.0413, 0.0205, 0.0103];

/// The noise of an image: in each channel, and in their mean.
#[derive(Default)]
pub struct Noise {
    channels: [f32; 3],
    pub grey: f32,
}

impl Noise {
    /// Asks for a measurement.
    pub fn of(c: &mut Chain, at: &At) -> Self {
        let channels = c.noise(at);
        let mono = at.look.is_some_and(|m| m.noise.len() == 1);
        let all = (channels[0].powi(2) + channels[1].powi(2) + channels[2].powi(2)).sqrt() / 3.0;
        Self { channels, grey: if mono { channels[0] } else { all } }
    }
}

/// Passes that several nodes use.
impl Chain {
    /// Adds up neighbors in both directions, by one weight per distance.
    pub fn blur(&mut self, from: usize, weights: Vec<f32>) -> usize {
        let cost = weights.len() as f32 * 2.0;
        let mid = self.add(&BLUR_H, weights.clone(), from, &[], cost);
        self.add(&BLUR_V, weights, mid, &[], cost)
    }

    /// The largest value nearby, or the smallest with sign -1.
    pub fn grow(&mut self, from: usize, reach: f32, sign: f32) -> usize {
        // Lines in four directions, one after the other, reach an octagon, which is nearly round.
        let reach = reach.round();
        let slant = (reach * 0.2929).round();
        let straight = reach - 2.0 * slant;
        let lines = [([1.0, 0.0], straight), ([0.0, 1.0], straight), ([1.0, 1.0], slant), ([1.0, -1.0], slant)];
        let lines = lines.into_iter().filter(|(_, r)| *r > 0.0);
        lines.fold(from, |from, ([x, y], r)| self.add(&LINE, vec![x, y, r, sign], from, &[], r * 2.0 + 1.0))
    }

    /// Smooths with gaps of `step` pixels between the five taps.
    pub fn atrous(&mut self, from: usize, step: f32) -> usize {
        let mid = self.add(&ATROUS, vec![step, 0.0], from, &[], 5.0);
        self.add(&ATROUS, vec![0.0, step], mid, &[], 5.0)
    }

    /// Adds what is between two sizes of an image to `sum`, with a gain, or only takes its noise off.
    /// `limits` count in widths of the noise, for brightness and for color.
    pub fn layer(
        &mut self,
        sum: usize,
        [fine, coarse]: [usize; 2],
        step: f32,
        gain: Option<f32>,
        limits: [f32; 2],
        noise: &Noise,
    ) -> usize {
        // The noise was measured at this size, so count layers from here.
        let left = LAYER_NOISE[step.log2().round() as usize];
        let ([r, g, b], [bright, color]) = (noise.channels, limits);
        let sharpen = gain.is_some() as u32 as f32;
        let args = vec![gain.unwrap_or(1.0), bright * left * noise.grey, color * left, r, g, b, sharpen];
        self.add(&LAYER, args, sum, &[fine, coarse], 5.0)
    }
}

/// Puts a place in `args` for every `$name`.
fn fill(code: &str, names: &[&str], place: &dyn Fn(usize) -> String) -> String {
    let mut parts = code.split('$');
    let mut out = parts.next().unwrap_or("").to_owned();
    for part in parts {
        let end = part.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(part.len());
        let i = names.iter().position(|n| *n == &part[..end]);
        out += &place(i.unwrap_or_else(|| panic!("no number is called {}", &part[..end])));
        out += &part[end..];
    }
    out
}

/// The shader of one kernel.
pub fn kernel_shader(k: &Kernel) -> String {
    let code = fill(k.code, k.names, &|i| format!("args[{i}u]"));
    format!(
        "{BASE}{code}
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3u) {{
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) {{ return; }}
    finish(p, kernel(p));
}}
"
    )
}

fn pixel(s: &Spec) -> Option<&Pixel> {
    match &s.work {
        Work::Pixel(p) | Work::Layers(p, _) | Work::Measured(p, _) | Work::StarNet(p) => Some(p),
        _ => None,
    }
}

/// The shader that does any run of pixel ops in one pass. An op's number is that of its node in `SPECS`.
pub fn run_shader() -> String {
    let mut code = format!("{BASE}{RUN}");
    let mut cases = String::new();
    for (i, s) in SPECS.iter().enumerate() {
        let Some(p) = pixel(s) else { continue };
        let own: Vec<&str> = s.params.iter().map(|p| p.name).collect();
        let names = if p.names.is_empty() { &own[..] } else { p.names };
        let body = fill(p.code, names, &|i| format!("arg({i}u)"));
        code += &body.replace("fn pixel(", &format!("fn pixel{i}("));
        code += "\n";
        let _ = writeln!(cases, "            case {i}u: {{ o = pixel{i}(v, p); }}");
    }
    code + &format!(
        "@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3u) {{
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) {{ return; }}
    var v = load_src(p);
    let end = arrayLength(&args);
    op_at = 0u;
    while (op_at < end) {{
        op_channels = u32(args[op_at + 2u]);
        var o = v;
        switch u32(args[op_at]) {{
{cases}            default: {{}}
        }}
        // The mix and mask strip, exact at both ends.
        var m = args[op_at + 3u];
        let masked = i32(args[op_at + 4u]);
        if (masked >= 0) {{ m *= clamp(extra(masked, p, 0u), 0.0, 1.0); }}
        if (m >= 1.0) {{ v = o; }} else if (m > 0.0) {{ v = v * (1.0 - m) + o * m; }}
        op_at = u32(args[op_at + 1u]);
    }}
    store(p, v);
}}
"
    )
}
