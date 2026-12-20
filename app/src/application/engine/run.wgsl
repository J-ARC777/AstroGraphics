// Goes behind `nodes.wgsl` for pixel ops. The app adds the ops, and the loop that calls them.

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

// The number of channels decides whether a color means anything.
fn is_color() -> bool { return op_channels >= 3u; }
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

// The other image of this op, and one channel of it. Mono reads as grey.
fn other_channels() -> u32 { return u32(args[op_at + 6u]); }
fn other_channel(p: vec2u, c: u32) -> f32 { return extra(i32(args[op_at + 5u]), p, min(c, other_channels() - 1u)); }
fn other_image(p: vec2u) -> vec3f {
    let r = other_channel(p, 0u);
    if (other_channels() < 3u) { return vec3f(r); }
    return vec3f(r, other_channel(p, 1u), other_channel(p, 2u));
}
