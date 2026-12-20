// Filters that look at pixels nearby. Compiled together with `kernels.wgsl`, which has the bindings.
// `other` is always the node's input, for the mix; `third` and `extra3` are more images of the chain.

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
// Takes `t` off the size of each number, and nothing more than it has.
fn soften(v: vec3f, t: vec3f) -> vec3f { return sign(v) * max(abs(v) - t, vec3f(0.0)); }

// Five taps of a B3 spline with gaps. args: x step, y step.
@compute @workgroup_size(8, 8)
fn atrous_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let d = vec2i(i32(args[0]), i32(args[1]));
    let q = vec2i(p);
    store(p, (near(q) * 6.0 + (near(q - d) + near(q + d)) * 4.0 + near(q - 2 * d) + near(q + 2 * d)) / 16.0);
}

// Largest value along a line, or smallest with sign -1. args: x step, y step, reach, sign.
@compute @workgroup_size(8, 8)
fn line_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let d = vec2i(i32(args[0]), i32(args[1]));
    let s = args[3];
    var m = near(vec2i(p)) * s;
    for (var i = 1; i <= i32(args[2]); i++) {
        m = max(m, max(near(vec2i(p) - d * i) * s, near(vec2i(p) + d * i) * s));
    }
    store(p, m * s);
}

// Mean along a line at any angle. args: x and y step, steps to each side.
@compute @workgroup_size(8, 8)
fn motion_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let n = i32(args[2]);
    var sum = vec3f(0.0);
    for (var i = -n; i <= n; i++) {
        let q = vec2f(args[0], args[1]) * f32(i);
        let b = floor(q);
        let f = q - b;
        let a = vec2i(p) + vec2i(b);
        sum += mix(mix(near(a), near(a + vec2i(1, 0)), f.x), mix(near(a + vec2i(0, 1)), near(a + 1), f.x), f.y);
    }
    store(p, sum / f32(2 * n + 1));
}

// Mean of near pixels that are alike. args: reach, then one half over the square of the width in space and in value.
@compute @workgroup_size(8, 8)
fn bilateral_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let r = i32(args[0]);
    let here = load_src(p);
    var sum = vec3f(0.0);
    var all = 0.0;
    for (var y = -r; y <= r; y++) {
        for (var x = -r; x <= r; x++) {
            let v = near(vec2i(p) + vec2i(x, y));
            let d = v - here;
            let w = exp(-f32(x * x + y * y) * args[1] - dot(d, d) / 3.0 * args[2]);
            sum += v * w;
            all += w;
        }
    }
    store(p, sum / all);
}

// Middle value of a square. args: reach, 3 at most.
@compute @workgroup_size(8, 8)
fn median_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let r = i32(args[0]);
    var v: array<vec3f, 49>;
    var n = 0;
    for (var y = -r; y <= r; y++) {
        for (var x = -r; x <= r; x++) { v[n] = near(vec2i(p) + vec2i(x, y)); n++; }
    }
    // Sort up to the middle, all channels at once.
    for (var i = 0; i <= n / 2; i++) {
        for (var k = i + 1; k < n; k++) {
            let a = v[i];
            v[i] = min(a, v[k]);
            v[k] = max(a, v[k]);
        }
    }
    store(p, v[n / 2]);
}

// Last step of most filters. args: which function, then its numbers. `src` is the filtered image.
@compute @workgroup_size(8, 8)
fn combine_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let a = load_src(p);
    let o = load_other(p);
    var v = a;
    switch u32(args[0]) { // order as in `Join`
        case 0u: {}
        case 1u: { v = o + soften(o - a, vec3f(args[2])) * args[1]; } // unsharp: amount, threshold
        case 2u: { v = o - a + args[1]; } // high pass: grey
        case 3u: { // glow: amount, mode
            let g = a * args[1];
            if (args[2] == 0.0) { v = o + g - o * g; }
            else if (args[2] == 1.0) { v = o + g; }
            else { v = o + ((1.0 - 2.0 * a) * o * o + 2.0 * a * o - o) * args[1]; }
        }
        case 4u: { // shadows and highlights: up to two stops where the surroundings are dark or bright
            let l = clamp(grey(a), 0.0, 1.0);
            let s = 1.0 - l;
            v = o * exp2(2.0 * (args[1] * s * s * s - args[2] * l * l * l));
        }
        case 5u: { // local contrast: amount, protect the ends
            let l = clamp(grey(o), 0.0, 1.0);
            let w = select(1.0, 4.0 * l * (1.0 - l), args[2] != 0.0);
            v = o + (grey(o) - grey(a)) * w * args[1];
        }
        case 6u: { // one wavelet layer: gain, noise in grey, noise in color, noise of each channel, sharpen
            let w = load_third(p) - load_extra3(p);
            let m = vec3f((w.x + w.y + w.z) / 3.0);
            let c = w - m;
            let s = soften(m, vec3f(args[2])) + soften(c, args[3] * vec3f(args[4], args[5], args[6]));
            if (args[7] != 0.0) { v = a + s * (args[1] - 1.0); } else { v = a + (s - w); }
        }
        case 7u: { // Richardson-Lucy: how much the image differs from the blurred guess, noise left out
            let d = soften(o - a, vec3f(args[1], args[2], args[3]));
            v = select(vec3f(1.0), max((a + d) / max(a, vec3f(1e-9)), vec3f(0.0)), a > vec3f(1e-9));
        }
        case 8u: { v = a * load_third(p); }
        default: { v = max(o - args[1], vec3f(0.0)); }
    }
    store(p, blend_in(o, v, p));
}

fn kernel_at(x: f32, sampling: f32) -> f32 {
    let a = abs(x);
    if (sampling == 0.0) { // Lanczos 3
        if (a < 1e-4) { return 1.0; }
        if (a >= 3.0) { return 0.0; }
        let t = a * 3.14159265;
        return 3.0 * sin(t) * sin(t / 3.0) / (t * t);
    }
    if (sampling == 1.0) { // Catmull-Rom
        if (a < 1.0) { return (1.5 * a - 2.5) * a * a + 1.0; }
        if (a < 2.0) { return ((-0.5 * a + 2.5) * a - 4.0) * a + 2.0; }
        return 0.0;
    }
    return max(1.0 - a, 0.0);
}
// An image of another size or direction. args: matrix, offset, size of the source, sampling, widening, reach.
@compute @workgroup_size(8, 8)
fn warp_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let q = vec2f(p) + 0.5;
    let at = vec2f(args[0] * q.x + args[1] * q.y + args[4], args[2] * q.x + args[3] * q.y + args[5]);
    let size = vec2f(args[6], args[7]);
    if (any(at < vec2f(0.0)) || any(at >= size)) { store(p, vec3f(0.0)); return; }
    let last = vec2i(size) - 1;
    if (args[8] == 3.0) { store(p, load_src(vec2u(clamp(vec2i(floor(at)), vec2i(0), last)))); return; }
    let r = args[10];
    let a = vec2i(ceil(at - 0.5 - r));
    let b = vec2i(floor(at - 0.5 + r));
    var sum = vec3f(0.0);
    var all = 0.0;
    for (var y = a.y; y <= b.y; y++) {
        let wy = kernel_at((f32(y) + 0.5 - at.y) / args[9], args[8]);
        for (var x = a.x; x <= b.x; x++) {
            let w = wy * kernel_at((f32(x) + 0.5 - at.x) / args[9], args[8]);
            sum += load_src(vec2u(clamp(vec2i(x, y), vec2i(0), last))) * w;
            all += w;
        }
    }
    store(p, sum / all);
}

// A look at the whole image. args: block size, what to put out for each block.
@compute @workgroup_size(8, 8)
fn pick_main(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2u(id.x + host.x0, id.y + host.y0);
    if (any(p >= host.size)) { return; }
    let size = vec2i(textureDimensions(src));
    let b = i32(args[0]);
    let mid = vec2i(p) * b + b / 2;
    var v = vec3f(0.0);
    switch u32(args[1]) {
        case 0u: { // mean
            var n = 0.0;
            for (var y = 0; y < b; y++) {
                for (var x = 0; x < b; x++) {
                    let q = vec2i(p) * b + vec2i(x, y);
                    if (all(q < size)) { v += load_src(vec2u(q)); n += 1.0; }
                }
            }
            v /= max(n, 1.0);
        }
        case 1u: { v = load_src(vec2u(min(mid, size - 1))); } // one pixel
        default: { // what is left of it without flat areas, slopes and edges (Immerkaer)
            for (var y = -1; y <= 1; y++) {
                for (var x = -1; x <= 1; x++) {
                    let w = f32((2 - 3 * abs(x)) * (2 - 3 * abs(y)));
                    v += load_src(vec2u(clamp(mid + vec2i(x, y), vec2i(0), size - 1))) * w;
                }
            }
            v = abs(v);
        }
    }
    store(p, v);
}
