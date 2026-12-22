// Viewer: maps image data to the screen. View transform only; the data is never changed.
struct View {
    origin: vec2f,   // screen position of the image's top-left corner, in physical pixels
    size: vec2f,     // image size in pixels
    lo: vec4f,       // per channel
    hi: vec4f,
    mid: vec4f,      // midtones balance per channel (0.5 = linear)
    zoom: f32,       // physical pixels per image pixel
    level: u32,      // mip level to read
    channels: u32,
    exact: u32,      // show single data pixels
    dims: vec2i,     // size of the image at that level
    start: vec2i,    // where the texture starts in it, when it holds only a part
    solo: u32,       // shows only this channel, counted from 1; 0 shows all
    tint: vec4f,     // of a mask over the image: its color, and how strong it is; 0 for an image
};
@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var image: texture_2d_array<f32>; // one layer per channel, R32Float

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

fn load(p: vec2i, ch: u32, dims: vec2i) -> f32 {
    return textureLoad(image, clamp(p, vec2i(0), dims - 1) - view.start, ch, view.level).r;
}

fn sample_channel(img: vec2f, ch: u32) -> f32 {
    let dims = view.dims;
    if (view.exact != 0u) { return load(vec2i(floor(img)), ch, dims); } // exact pixels
    let p = img / view.size * vec2f(dims) - 0.5;
    let b = vec2i(floor(p));
    let f = p - floor(p);
    return mix(
        mix(load(b, ch, dims), load(b + vec2i(1, 0), ch, dims), f.x),
        mix(load(b + vec2i(0, 1), ch, dims), load(b + vec2i(1, 1), ch, dims), f.x),
        f.y);
}

fn stretch(v: f32, ch: u32) -> f32 {
    let x = clamp((v - view.lo[ch]) / max(view.hi[ch] - view.lo[ch], 1e-7), 0.0, 1.0);
    let m = view.mid[ch];
    return (m - 1.0) * x / ((2.0 * m - 1.0) * x - m); // midtones transfer function
}

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let img = (pos.xy - view.origin) / view.zoom;
    if (any(img < vec2f(0.0)) || any(img >= view.size)) {
        if (view.tint.a > 0.0) { return vec4f(0.0); }
        return vec4f(vec3f(11.0 / 255.0), 1.0); // viewer surround
    }
    if (view.solo != 0u && view.channels >= 3u) {
        let ch = view.solo - 1u;
        return vec4f(vec3f(stretch(sample_channel(img, ch), ch)), 1.0);
    }
    let r = stretch(sample_channel(img, 0u), 0u);
    if (view.tint.a > 0.0) { return vec4f(view.tint.rgb, view.tint.a * r); }
    if (view.channels < 3u) { return vec4f(r, r, r, 1.0); }
    return vec4f(r, stretch(sample_channel(img, 1u), 1u), stretch(sample_channel(img, 2u), 2u), 1.0);
}
