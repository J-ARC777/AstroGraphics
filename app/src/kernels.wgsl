// The GPU side of every node. `run_main` does any run of pixel ops in one pass.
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
// Only `run_main` reads these. It takes the three above as the first of its eight extra images.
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

// Next mip level: 2x2 average of `src`.
@compute @workgroup_size(8, 8)
fn mip_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let a = p * 2u;
    let b = min(a + 1u, textureDimensions(src) - 1u);
    store(p, (load_src(a) + load_src(vec2u(b.x, a.y)) + load_src(vec2u(a.x, b.y)) + load_src(b)) * 0.25);
}

// Rec. 709 weights. They add up to 1, so a grey pixel keeps its value.
fn luminance(v: vec3f) -> f32 { return dot(v, vec3f(0.2126, 0.7152, 0.0722)); }

// args: 0 for plain brightness, or 1, low, high, softness, invert for a range of it.
@compute @workgroup_size(8, 8)
fn luma_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    var v = load_src(p);
    var l = v.x;
    if (host.src_channels >= 3u) { l = luminance(v); }
    if (args[0] != 0.0) {
        let soft = max(args[3], 1e-6);
        // A limit at the end of the range is no limit.
        var m = 1.0;
        if (args[1] > 0.0) { m *= smoothstep(args[1] - soft, args[1] + soft, l); }
        if (args[2] < 1.0) { m *= 1.0 - smoothstep(args[2] - soft, args[2] + soft, l); }
        l = select(m, 1.0 - m, args[4] != 0.0);
    }
    store(p, vec3f(l));
}

// args: operation, math (0 screen and product, 1 min and max).
@compute @workgroup_size(8, 8)
fn mask_merge_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let a = clamp(load_src(p).x, 0.0, 1.0);
    let b = clamp(load_other(p).x, 0.0, 1.0);
    let hard = args[1] != 0.0;
    var m: f32;
    switch u32(args[0]) {
        case 0u: { m = select(a + b - a * b, max(a, b), hard); }
        case 1u: { m = select(a * b, min(a, b), hard); }
        default: { m = select(a * (1.0 - b), min(a, 1.0 - b), hard); }
    }
    store(p, vec3f(m));
}

// Largest value along a line, or smallest with sign -1. args: x step, y step, reach, sign.
@compute @workgroup_size(8, 8)
fn grow_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let last = vec2i(host.size) - 1;
    let dir = vec2i(i32(args[0]), i32(args[1]));
    var m = load_src(p).x * args[3];
    for (var i = 1; i <= i32(args[2]); i++) {
        let a = clamp(vec2i(p) - dir * i, vec2i(0), last);
        let b = clamp(vec2i(p) + dir * i, vec2i(0), last);
        m = max(m, args[3] * load_src(vec2u(a)).x);
        m = max(m, args[3] * load_src(vec2u(b)).x);
    }
    store(p, vec3f(m * args[3]));
}

// args: black, 1 / range, invert.
@compute @workgroup_size(8, 8)
fn refine_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let m = clamp((load_src(p).x - args[0]) * args[1], 0.0, 1.0);
    store(p, vec3f(select(m, 1.0 - m, args[2] != 0.0)));
}

// Runs of pixel ops. `args` holds the ops one after the other. Each one starts with HEAD numbers:
// which op, where the next one starts, channels of the image so far, mix, then the places of its mask
// and of its other image among the extra images (-1 for none), and the channels of that other image.
//
// One op and many run through the same compiled code, and no op is known when it is compiled, so the
// compiler cannot merge the arithmetic of two ops. A run gives the same bits as its ops one by one.
const HEAD = 8u;
var<private> op_at: u32;
var<private> op_channels: u32;
fn arg(i: u32) -> f32 { return args[op_at + HEAD + i]; }

fn extra(slot: i32, p: vec2u, c: u32) -> f32 {
    switch slot {
        case 0: { return textureLoad(other, p - host.starts[1].xy, c, 0).r; }
        case 1: { return textureLoad(mask, p - host.starts[1].zw, c, 0).r; }
        case 2: { return textureLoad(third, p - host.starts[2].xy, c, 0).r; }
        case 3: { return textureLoad(extra3, p - host.starts[2].zw, c, 0).r; }
        case 4: { return textureLoad(extra4, p - host.starts[3].xy, c, 0).r; }
        case 5: { return textureLoad(extra5, p - host.starts[3].zw, c, 0).r; }
        case 6: { return textureLoad(extra6, p - host.starts[4].xy, c, 0).r; }
        default: { return textureLoad(extra7, p - host.starts[4].zw, c, 0).r; }
    }
}

fn exposure(v: vec3f) -> vec3f { // args: gain, offset, 1 / gamma
    var o = v * arg(0) + arg(1);
    if (arg(2) != 1.0) {
        for (var c = 0u; c < 3u; c++) {
            if (o[c] != 0.0) { o[c] = sign(o[c]) * pow(abs(o[c]), arg(2)); } // negatives keep their sign
        }
    }
    return o;
}

// args: point count, channel (0 = all), then x, y and slope of each point.
fn curve(v: f32) -> f32 {
    let n = u32(arg(0));
    if (n == 0u) { return v; }
    // Outside the points the curve goes on in a straight line: nothing is clamped.
    if (v <= arg(2)) { return arg(3) + arg(4) * (v - arg(2)); }
    for (var i = 1u; i < n; i++) {
        let a = 3u * i - 1u;
        let b = a + 3u;
        if (v < arg(b)) {
            let h = arg(b) - arg(a);
            let t = (v - arg(a)) / h;
            let s = 1.0 - t;
            return arg(a + 1u) * (1.0 + 2.0 * t) * s * s + arg(b + 1u) * t * t * (3.0 - 2.0 * t)
                + h * s * t * (arg(a + 2u) * s - arg(b + 2u) * t);
        }
    }
    let e = 3u * n - 1u;
    return arg(e + 1u) + arg(e + 2u) * (v - arg(e));
}
fn curves(v: vec3f) -> vec3f {
    let ch = u32(arg(1));
    if (ch == 0u || op_channels < 3u) { return vec3f(curve(v.x), curve(v.y), curve(v.z)); }
    var o = v;
    o[ch - 1u] = curve(v[ch - 1u]);
    return o;
}

// Accurate near zero, where the built-in one may not be.
fn asinh_exact(x: f32) -> f32 {
    let a = abs(x);
    if (a < 0.02) { return x * (1.0 - x * x / 6.0 * (1.0 - 0.45 * x * x)); }
    return sign(x) * log(a + sqrt(a * a + 1.0));
}
// Area under the GHS contrast curve, from the symmetry point out. See `stretch.rs`.
fn ghs_area(u: f32) -> f32 {
    let d = arg(2) * u;
    let b = arg(3);
    if (b == 0.0) { return 1.0 - exp(-d); }
    if (b == -1.0) { return log(1.0 + d); }
    if (b < 0.0) { return (1.0 - pow(1.0 - b * d, (b + 1.0) / b)) / (b + 1.0); }
    return 1.0 - pow(1.0 + b * d, -1.0 / b);
}
// args: which function, keep color, then the numbers of that function. None of them clamps.
fn stretch_one(v: f32) -> f32 {
    switch u32(arg(0)) {
        case 0u: { // MTF: shadows, midtones, 1 / range
            let m = arg(3);
            let x = (v - arg(2)) * arg(4);
            if (m == 0.5) { return x; }
            if (x <= 0.0) { return x * (1.0 - m) / m; }
            if (x >= 1.0) { return 1.0 + (x - 1.0) * m / (1.0 - m); }
            return (m - 1.0) * x / ((2.0 * m - 1.0) * x - m);
        }
        case 1u: { // GHS: d, b, symmetry, low, high, value and slope at low and at high, offset, scale
            if (arg(2) == 0.0) { return v; }
            var o: f32;
            if (v < arg(5)) { o = arg(7) + arg(8) * (v - arg(5)); }
            else if (v < arg(4)) { o = -ghs_area(arg(4) - v); }
            else if (v < arg(6)) { o = ghs_area(v - arg(4)); }
            else { o = arg(9) + arg(10) * (v - arg(6)); }
            return (o - arg(11)) * arg(12);
        }
        default: { // Asinh: strength, black, 1 / range, scale
            let x = (v - arg(3)) * arg(4);
            if (arg(2) == 0.0) { return x; }
            return asinh_exact(arg(2) * x) * arg(5);
        }
    }
}
fn stretch(v: vec3f) -> vec3f {
    if (arg(1) != 0.0 && op_channels >= 3u) {
        // One factor for all three channels keeps their ratios. The black point still comes off first.
        var low = 0.0;
        if (arg(0) == 2.0) { low = arg(3); }
        let l = luminance(v);
        let s = stretch_one(l);
        if (s == l - low) { return v - low; } // no rounding when nothing changes
        if (l - low > 1e-9) { return (v - low) * (s / (l - low)); }
    }
    return vec3f(stretch_one(v.x), stretch_one(v.y), stretch_one(v.z));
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
fn run_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    var v = load_src(p);
    let end = arrayLength(&args);
    op_at = 0u;
    while (op_at < end) {
        op_channels = u32(args[op_at + 2u]);
        var o: vec3f;
        switch u32(args[op_at]) { // order as in `Code`
            case 0u: { o = exposure(v); }
            case 1u: { o = curves(v); }
            case 2u: { o = stretch(v); }
            default: {
                let slot = i32(args[op_at + 5u]);
                var b = vec3f(extra(slot, p, 0u));
                if (args[op_at + 6u] >= 3.0) { b = vec3f(b.x, extra(slot, p, 1u), extra(slot, p, 2u)); }
                o = blend_mode(v, b, u32(arg(0u)));
            }
        }
        // The mix and mask strip, exact at both ends.
        var m = args[op_at + 3u];
        let masked = i32(args[op_at + 4u]);
        if (masked >= 0) { m *= clamp(extra(masked, p, 0u), 0.0, 1.0); }
        if (m >= 1.0) { v = o; } else if (m > 0.0) { v = v * (1.0 - m) + o * m; }
        op_at = u32(args[op_at + 1u]);
    }
    store(p, v);
}
