// Host side of every kernel. A pixel op supplies only `op`, a function of one pixel,
// so that runs of pixel ops can later be fused into one pass.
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
};
@group(0) @binding(0) var<uniform> host: Host;
@group(0) @binding(1) var<storage, read> args: array<f32>;
@group(0) @binding(2) var dst: texture_storage_2d_array<r32float, write>;
@group(0) @binding(3) var src: texture_2d_array<f32>;
@group(0) @binding(4) var other: texture_2d_array<f32>;
@group(0) @binding(5) var mask: texture_2d_array<f32>;
@group(0) @binding(6) var third: texture_2d_array<f32>;

// Mono images read as grey.
fn load_src(p: vec2u) -> vec3f {
    let r = textureLoad(src, p, 0u, 0).r;
    if (host.src_channels < 3u) { return vec3f(r); }
    return vec3f(r, textureLoad(src, p, 1u, 0).r, textureLoad(src, p, 2u, 0).r);
}
fn load_other(p: vec2u) -> vec3f {
    let r = textureLoad(other, p, 0u, 0).r;
    if (host.other_channels < 3u) { return vec3f(r); }
    return vec3f(r, textureLoad(other, p, 1u, 0).r, textureLoad(other, p, 2u, 0).r);
}
fn load_third(p: vec2u) -> vec3f {
    let r = textureLoad(third, p, 0u, 0).r;
    if (host.third_channels < 3u) { return vec3f(r); }
    return vec3f(r, textureLoad(third, p, 1u, 0).r, textureLoad(third, p, 2u, 0).r);
}
fn store(p: vec2u, v: vec3f) {
    for (var c = 0u; c < host.channels; c++) {
        textureStore(dst, p, c, vec4f(v[c], 0.0, 0.0, 0.0));
    }
}
// Mix and mask strip. Exact at both ends.
fn blend_in(dry: vec3f, wet: vec3f, p: vec2u) -> vec3f {
    var m = host.mix;
    if (host.has_mask != 0u) { m *= clamp(textureLoad(mask, p, 0u, 0).r, 0.0, 1.0); }
    if (m >= 1.0) { return wet; }
    if (m <= 0.0) { return dry; }
    return dry * (1.0 - m) + wet * m;
}

fn exposure(v: vec3f) -> vec3f { // args: gain, offset, 1 / gamma
    var o = v * args[0] + args[1];
    if (args[2] != 1.0) {
        for (var c = 0u; c < 3u; c++) {
            if (o[c] != 0.0) { o[c] = sign(o[c]) * pow(abs(o[c]), args[2]); } // negatives keep their sign
        }
    }
    return o;
}

// args: point count, channel (0 = all), then x, y and slope of each point.
fn curve(v: f32) -> f32 {
    let n = u32(args[0]);
    if (n == 0u) { return v; }
    // Outside the points the curve goes on in a straight line: nothing is clamped.
    if (v <= args[2]) { return args[3] + args[4] * (v - args[2]); }
    for (var i = 1u; i < n; i++) {
        let a = 3u * i - 1u;
        let b = a + 3u;
        if (v < args[b]) {
            let h = args[b] - args[a];
            let t = (v - args[a]) / h;
            let s = 1.0 - t;
            return args[a + 1u] * (1.0 + 2.0 * t) * s * s + args[b + 1u] * t * t * (3.0 - 2.0 * t)
                + h * s * t * (args[a + 2u] * s - args[b + 2u] * t);
        }
    }
    let e = 3u * n - 1u;
    return args[e + 1u] + args[e + 2u] * (v - args[e]);
}
fn curves(v: vec3f) -> vec3f {
    let ch = u32(args[1]);
    if (ch == 0u || host.channels < 3u) { return vec3f(curve(v.x), curve(v.y), curve(v.z)); }
    var o = v;
    o[ch - 1u] = curve(v[ch - 1u]);
    return o;
}

@compute @workgroup_size(8, 8)
fn exposure_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let v = load_src(p);
    store(p, blend_in(v, exposure(v), p));
}

@compute @workgroup_size(8, 8)
fn curves_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let v = load_src(p);
    store(p, blend_in(v, curves(v), p));
}

// args: one weight per distance from the center.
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
@compute @workgroup_size(8, 8)
fn blur_h_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    store(p, convolve(p, vec2i(1, 0)));
}
// `other` is the image before the blur, for the mix.
@compute @workgroup_size(8, 8)
fn blur_v_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    store(p, blend_in(load_other(p), convolve(p, vec2i(0, 1)), p));
}

fn blend_mode(a: vec3f, b: vec3f, mode: u32) -> vec3f { // order as in MODES
    switch mode {
        case 1u: { return a + b; }
        case 2u: { return a - b; }
        case 3u: { return a * b; }
        case 4u: { return a + b - a * b; }
        case 5u: { return select(1.0 - 2.0 * (1.0 - a) * (1.0 - b), 2.0 * a * b, a < vec3f(0.5)); }
        case 6u: { return max(a, b); }
        case 7u: { return min(a, b); }
        case 8u: { return abs(a - b); }
        default: { return b; }
    }
}
@compute @workgroup_size(8, 8)
fn blend_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let a = load_src(p);
    store(p, blend_in(a, blend_mode(a, load_other(p), u32(args[0])), p));
}

// Next mip level: 2x2 average of `src`.
@compute @workgroup_size(8, 8)
fn mip_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let a = p * 2u;
    let b = min(a + 1u, textureDimensions(src) - 1u);
    store(p, (load_src(a) + load_src(vec2u(b.x, a.y)) + load_src(vec2u(a.x, b.y)) + load_src(b)) * 0.25);
}
