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
fn hue_table(which: u32, h: f32) -> f32 {
    let n = 96u; // as HUES
    let x = h * f32(n);
    let i = u32(x) % n;
    return mix(arg(1u + which * n + i), arg(1u + which * n + (i + 1u) % n), fract(x));
}
// Four random numbers for a pixel (PCG).
fn random(p: vec2u, seed: u32) -> vec4f {
    var v = vec4u(p, seed, p.x ^ (p.y << 16u)) * 1664525u + 1013904223u;
    v += v.yzxy * v.wxyz;
    v ^= v >> vec4u(16u);
    v += v.yzxy * v.wxyz;
    return (vec4f(v >> vec4u(8u)) + 0.5) / 16777216.0;
}
// A surface given by a grid of 33 x 33 points, for one channel (Catmull-Rom).
fn surface(at: vec2f, c: u32) -> f32 {
    let n = i32(arg(6u));
    let x = clamp(at, vec2f(0.0), vec2f(1.0)) * f32(n - 1);
    let b = min(vec2i(x), vec2i(n - 2));
    let t = x - vec2f(b);
    let w0 = ((-0.5 * t + 1.0) * t - 0.5) * t;
    let w1 = (1.5 * t - 2.5) * t * t + 1.0;
    let w2 = ((-1.5 * t + 2.0) * t + 0.5) * t;
    let w3 = (0.5 * t - 0.5) * t * t;
    let wx = vec4f(w0.x, w1.x, w2.x, w3.x);
    let wy = vec4f(w0.y, w1.y, w2.y, w3.y);
    var sum = 0.0;
    for (var j = 0; j < 4; j++) {
        for (var i = 0; i < 4; i++) {
            // Past the edge it goes on in a straight line.
            let q = b + vec2i(i, j) - 1;
            let e = clamp(q, vec2i(0), vec2i(n - 1));
            let back = 2 * e - q;
            let first = 7u + c * u32(n * n);
            let here = arg(first + u32(e.y * n + e.x));
            sum += (2.0 * here - arg(first + u32(back.y * n + back.x))) * wx[i] * wy[j];
        }
    }
    return sum;
}
// args: which function (order as in `Fun`), then its numbers.
fn color(v: vec3f, p: vec2u) -> vec3f {
    let at = (vec2f(p) + 0.5) / vec2f(host.size);
    var o = v;
    var m = 0.0;
    switch u32(arg(0u)) {
        case 0u: { // levels: black, 1 / range, 1 / gamma, low, range to put out
            o = (v - arg(1u)) * arg(2u);
            if (arg(3u) != 1.0) { o = sign(o) * pow(abs(o), vec3f(arg(3u))); }
            return o * arg(5u) + arg(4u);
        }
        case 1u: {
            return vec3f(dot(v, vec3f(arg(1u), arg(2u), arg(3u))), dot(v, vec3f(arg(4u), arg(5u), arg(6u))),
                dot(v, vec3f(arg(7u), arg(8u), arg(9u))));
        }
        case 2u: { // saturation, vibrance
            let s = arg(1u) * (1.0 + arg(2u) * (1.0 - hue_of(v).y));
            return recolor(v, vec2f(1.0, 0.0), s);
        }
        case 3u: { return recolor(v, vec2f(arg(1u), arg(2u)), arg(3u)) * arg(4u); }
        case 4u: { // curves over the hue: up to a third of the circle, up to twice the color, up to a stop
            let h = hue_of(v);
            let a = hue_table(0u, h.x) * 2.0943951;
            o = recolor(v, vec2f(cos(a), sin(a)), 1.0 + hue_table(1u, h.x));
            return o * exp2(hue_table(2u, h.x) * h.y);
        }
        case 5u: { // lift, 1 / gamma, gain
            let lift = vec3f(arg(1u), arg(2u), arg(3u));
            let g = vec3f(arg(4u), arg(5u), arg(6u));
            o = v * vec3f(arg(7u), arg(8u), arg(9u)) + lift * (1.0 - v);
            return select(sign(o) * pow(abs(o), g), o, g == vec3f(1.0));
        }
        case 6u: { // amount, color, limit, keep brightness
            if (arg(2u) == 0.0) {
                let most = select((v.x + v.z) * 0.5, max(v.x, v.z), arg(3u) != 0.0);
                o.y = v.y - max(v.y - most, 0.0) * arg(1u);
            } else {
                // Magenta is red and blue together, above green.
                let more = max(select((v.x + v.z) * 0.5, min(v.x, v.z), arg(3u) == 0.0) - v.y, 0.0) * arg(1u);
                o = vec3f(v.x - more, v.y, v.z - more);
            }
            if (arg(4u) != 0.0) { o += luminance(v) - luminance(o); }
            return o;
        }
        case 7u: { // vignette: stops, start, end, center, shape
            let d = (at - vec2f(arg(4u), arg(5u))) * vec2f(arg(6u), 1.0) * 2.0 / length(vec2f(arg(6u), 1.0));
            return v * exp2(arg(1u) * smoothstep(arg(2u), arg(3u), length(d)) * 2.0);
        }
        case 8u: { // noise: amount, shape, color, seed, width of a pixel
            let r = random(vec2u(vec2f(p) * arg(5u)), u32(arg(4u)));
            let s = random(vec2u(vec2f(p) * arg(5u)), u32(arg(4u)) + 1000u);
            var n = vec3f(r.xyz) * 2.0 - 1.0;
            if (arg(2u) == 0.0) { n = sqrt(-2.0 * log(r.xyz)) * cos(6.28318531 * s.xyz); }
            if (arg(3u) == 0.0 || op_channels < 3u) { n = vec3f(n.x); }
            return v + n * arg(1u);
        }
        case 9u: { // highest step, dither
            var d = vec3f(0.5);
            if (arg(2u) != 0.0) {
                d = random(p, 7u).xyz;
                if (op_channels < 3u) { d = vec3f(d.x); }
            }
            return floor(clamp(v, vec3f(0.0), vec3f(1.0)) * arg(1u) + min(d, vec3f(0.99999))) / arg(1u);
        }
        case 10u: { return v + vec3f(arg(1u), arg(2u), arg(3u)); }
        case 11u: { // background: divide, show it, its mean, grid
            let sky = vec3f(surface(at, 0u), surface(at, 1u), surface(at, 2u));
            if (arg(2u) != 0.0) { return sky; }
            let mean = vec3f(arg(3u), arg(4u), arg(5u));
            if (arg(1u) == 0.0) { return v - sky + mean; }
            return v * select(vec3f(1.0), mean / sky, sky > vec3f(1e-9));
        }
        case 12u: {
            let t = dot((at - vec2f(arg(1u), arg(2u))) * vec2f(arg(5u), 1.0), vec2f(arg(3u), arg(4u)));
            m = smoothstep(0.0, 1.0, t);
            return vec3f(select(m, 1.0 - m, arg(6u) != 0.0));
        }
        case 13u: {
            let d = length((at - vec2f(arg(1u), arg(2u))) * vec2f(arg(3u), arg(4u)) * 2.0);
            m = 1.0 - smoothstep(1.0 - arg(5u), 1.0 + 1e-4, d);
            return vec3f(select(m, 1.0 - m, arg(6u) != 0.0));
        }
        case 14u: { // hue, half width, softness, least saturation
            let h = hue_of(v);
            let d = abs(fract(h.x - arg(1u) + 1.5) - 0.5);
            m = 1.0 - smoothstep(arg(2u), arg(2u) + arg(3u), d);
            m *= smoothstep(arg(4u) * 0.5, arg(4u) + 1e-4, h.y);
            return vec3f(select(m, 1.0 - m, arg(5u) != 0.0));
        }
        default: {
            if (op_channels < 3u) { return v; }
            switch u32(arg(1u)) {
                case 0u: { return vec3f(v.x); }
                case 1u: { return vec3f(v.y); }
                case 2u: { return vec3f(v.z); }
                case 3u: { return vec3f(luminance(v)); }
                case 4u: { return vec3f(max(v.x, max(v.y, v.z))); }
                default: { return vec3f(hue_of(v).y); }
            }
        }
    }
}
// Puts one channel of another image in, or its brightness. args: which channel, or 3 to scale and 4 to add.
fn insert(v: vec3f, p: vec2u) -> vec3f {
    let slot = i32(args[op_at + 5u]);
    let n = u32(args[op_at + 6u]);
    let k = u32(arg(0u));
    var o = v;
    if (k < 3u) {
        o[k] = extra(slot, p, min(k, n - 1u));
        return o;
    }
    var l = extra(slot, p, 0u);
    if (n >= 3u) { l = luminance(vec3f(l, extra(slot, p, 1u), extra(slot, p, 2u))); }
    let old = luminance(v);
    if (k == 3u && old > 1e-9) { return v * (l / old); }
    return v + (l - old);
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
            case 4u: { o = color(v, p); }
            case 5u: { o = insert(v, p); }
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
