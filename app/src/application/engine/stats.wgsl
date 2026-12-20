// Maximum of every pixel, and an even sample of them, per channel.
struct Host {
    y0: u32,
    step: u32,
    samples: u32, // per channel
    channels: u32,
    size: vec2u,
    _pad: vec2u,
};
struct Out {
    top: array<atomic<u32>, 4>,
    samples: array<f32>,
};
@group(0) @binding(0) var<uniform> host: Host;
@group(0) @binding(1) var<storage, read_write> out: Out;
@group(0) @binding(2) var src: texture_2d_array<f32>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let keep = all(p % host.step == vec2u(0u));
    let at = p.y / host.step * ((host.size.x + host.step - 1u) / host.step) + p.x / host.step;
    for (var c = 0u; c < host.channels; c++) {
        let v = textureLoad(src, p, c, 0).r;
        let bits = bitcast<u32>(v);
        // Positive floats order like their bits. Skip negatives, infinity and NaN.
        if (bits < 0x7f800000u && bits > atomicLoad(&out.top[c])) { atomicMax(&out.top[c], bits); }
        if (keep) { out.samples[c * host.samples + at] = v; }
    }
}
