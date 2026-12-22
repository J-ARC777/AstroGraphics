// An image of another size or direction: matrix, offset, size of the source, sampling, widening and reach.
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
    if (sampling == 4.0) { // Area: each pixel of the result is the mean of what it covers
        if (a < 0.5) { return 1.0; }
        return 0.0;
    }
    return max(1.0 - a, 0.0);
}
fn kernel(p: vec2u) -> vec3f {
    let q = vec2f(p) + 0.5;
    let at = vec2f($m00 * q.x + $m01 * q.y + $t0, $m10 * q.x + $m11 * q.y + $t1);
    let size = vec2f($w, $h);
    if (any(at < vec2f(0.0)) || any(at >= size)) { return vec3f(0.0); }
    let last = vec2i(size) - 1;
    if ($sampling == 3.0) { return load_src(vec2u(clamp(vec2i(floor(at)), vec2i(0), last))); }
    let r = $reach;
    let a = vec2i(ceil(at - 0.5 - r));
    let b = vec2i(floor(at - 0.5 + r));
    var sum = vec3f(0.0);
    var all = 0.0;
    for (var y = a.y; y <= b.y; y++) {
        let wy = kernel_at((f32(y) + 0.5 - at.y) / $widen, $sampling);
        for (var x = a.x; x <= b.x; x++) {
            let w = wy * kernel_at((f32(x) + 0.5 - at.x) / $widen, $sampling);
            sum += load_src(vec2u(clamp(vec2i(x, y), vec2i(0), last))) * w;
            all += w;
        }
    }
    return sum / all;
}
