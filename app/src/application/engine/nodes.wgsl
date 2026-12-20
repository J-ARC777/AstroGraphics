// What the WGSL of every node can use. `nodes::prelude` tells how a node's own code is put behind it.

struct Host {
    y0: u32,          // first row of this strip
    channels: u32,    // written
    src_channels: u32,
    other_channels: u32,
    size: vec2u,
    mix: f32,
    has_mask: u32,
    x0: u32,          // first column, when a strip is split
    third_channels: u32,
    // Where in the image each texture starts, when it holds only a part. Two to an entry:
    // `src` and `dst`, then the extra images.
    starts: array<vec4u, 5>,
};
@group(0) @binding(0) var<uniform> host: Host;
@group(0) @binding(1) var<storage, read> args: array<f32>;
@group(0) @binding(2) var dst: texture_storage_2d_array<r32float, write>;
@group(0) @binding(3) var src: texture_2d_array<f32>;
@group(0) @binding(4) var other: texture_2d_array<f32>;
@group(0) @binding(5) var mask: texture_2d_array<f32>;
@group(0) @binding(6) var third: texture_2d_array<f32>;
// Only runs of pixel ops read the last ones. They take the three above as the first of its eight extra images.
@group(0) @binding(7) var extra3: texture_2d_array<f32>;
@group(0) @binding(8) var extra4: texture_2d_array<f32>;
@group(0) @binding(9) var extra5: texture_2d_array<f32>;
@group(0) @binding(10) var extra6: texture_2d_array<f32>;
@group(0) @binding(11) var extra7: texture_2d_array<f32>;

// Mono images read as grey.
fn load_src(p: vec2u) -> vec3f {
    let r = textureLoad(src, p - host.starts[0].xy, 0u, 0).r;
    if (host.src_channels < 3u) { return vec3f(r); }
    return vec3f(r, textureLoad(src, p - host.starts[0].xy, 1u, 0).r, textureLoad(src, p - host.starts[0].xy, 2u, 0).r);
}
fn load_other(p: vec2u) -> vec3f {
    let r = textureLoad(other, p - host.starts[1].xy, 0u, 0).r;
    if (host.other_channels < 3u) { return vec3f(r); }
    return vec3f(r, textureLoad(other, p - host.starts[1].xy, 1u, 0).r, textureLoad(other, p - host.starts[1].xy, 2u, 0).r);
}
fn load_third(p: vec2u) -> vec3f {
    let r = textureLoad(third, p - host.starts[2].xy, 0u, 0).r;
    if (host.third_channels < 3u) { return vec3f(r); }
    return vec3f(r, textureLoad(third, p - host.starts[2].xy, 1u, 0).r, textureLoad(third, p - host.starts[2].xy, 2u, 0).r);
}
fn store(p: vec2u, v: vec3f) {
    for (var c = 0u; c < host.channels; c++) {
        textureStore(dst, p - host.starts[0].zw, c, vec4f(v[c], 0.0, 0.0, 0.0));
    }
}
// Mix and mask strip. Exact at both ends.
fn blend_in(dry: vec3f, wet: vec3f, p: vec2u) -> vec3f {
    var m = host.mix;
    if (host.has_mask != 0u) { m *= clamp(textureLoad(mask, p - host.starts[1].zw, 0u, 0).r, 0.0, 1.0); }
    if (m >= 1.0) { return wet; }
    if (m <= 0.0) { return dry; }
    return dry * (1.0 - m) + wet * m;
}

// The end of a pass.
fn finish(p: vec2u, wet: vec3f) {
    if (host.mix >= 1.0 && host.has_mask == 0u) { store(p, wet); } else { store(p, blend_in(load_other(p), wet, p)); }
}

// A place in the image, from 0 to 1.
fn place(p: vec2u) -> vec2f { return (vec2f(p) + 0.5) / vec2f(host.size); }

// Rec. 709 weights. They add up to 1, so a grey pixel keeps its value.
fn luminance(v: vec3f) -> f32 { return dot(v, vec3f(0.2126, 0.7152, 0.0722)); }

// Hue from 0 to 1, red first, and how far the color is from grey.
fn hue_of(v: vec3f) -> vec2f {
    let high = max(v.x, max(v.y, v.z));
    let low = min(v.x, min(v.y, v.z));
    if (high - low < 1e-9 || high <= 0.0) { return vec2f(0.0); }
    let h = atan2(0.8660254 * (v.y - v.z), v.x - 0.5 * (v.y + v.z)) / 6.28318531;
    return vec2f(fract(h + 1.0), clamp((high - low) / high, 0.0, 1.0));
}
// Turns the color around grey, and scales it. The brightness stays.
fn recolor(v: vec3f, turn: vec2f, saturation: f32) -> vec3f {
    var c = v - (v.x + v.y + v.z) / 3.0;
    if (turn.y != 0.0) { c = c * turn.x + cross(vec3f(0.57735027), c) * turn.y; }
    return luminance(v) + (c - luminance(c)) * saturation;
}
// Four random numbers for a pixel (PCG).
fn random(p: vec2u, seed: u32) -> vec4f {
    var v = vec4u(p, seed, p.x ^ (p.y << 16u)) * 1664525u + 1013904223u;
    v += v.yzxy * v.wxyz;
    v ^= v >> vec4u(16u);
    v += v.yzxy * v.wxyz;
    return (vec4f(v >> vec4u(8u)) + 0.5) / 16777216.0;
}

// For kernels, which look at pixels nearby.
fn load_extra3(p: vec2u) -> vec3f {
    let r = textureLoad(extra3, p - host.starts[2].zw, 0u, 0).r;
    if (host.third_channels < 3u) { return vec3f(r); }
    return vec3f(r, textureLoad(extra3, p - host.starts[2].zw, 1u, 0).r, textureLoad(extra3, p - host.starts[2].zw, 2u, 0).r);
}
fn near(p: vec2i) -> vec3f { return load_src(vec2u(clamp(p, vec2i(0), vec2i(host.size) - 1))); }
fn grey(v: vec3f) -> f32 {
    if (host.src_channels < 3u) { return v.x; }
    return luminance(v);
}
// Adds up what lies along a line. `args` has one weight per distance from the center.
fn convolve(p: vec2u, dir: vec2i) -> vec3f {
    let last = vec2i(host.size) - 1;
    var sum = load_src(p) * args[0];
    for (var i = 1; i < i32(arrayLength(&args)); i++) {
        let a = clamp(vec2i(p) - dir * i, vec2i(0), last);
        let b = clamp(vec2i(p) + dir * i, vec2i(0), last);
        sum += (load_src(vec2u(a)) + load_src(vec2u(b))) * args[i];
    }
    return sum;
}
// Takes `t` off the size of each number, and nothing more than it has.
fn soften(v: vec3f, t: vec3f) -> vec3f { return sign(v) * max(abs(v) - t, vec3f(0.0)); }
