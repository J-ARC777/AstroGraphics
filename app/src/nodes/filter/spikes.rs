//! Diffraction Spikes: rays from the brightest stars, as the vanes of a telescope make them.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "DIFFRACTION SPIKES",
    group: "FILTER",
    about: "Draws rays from the brightest stars that Star Detect found, as a mono layer. Put it over the image \
            with Layer Merge, mode Screen or Add. Bypassed, the layer is empty.",
    words: "rays vanes newtonian stars flare",
    inputs: &[Ty::Points],
    channels: Channels::One,
    params: &[
        float("count", 1.0, 500.0, 40.0, 0),
        float("length", 5.0, 600.0, 120.0, 0),
        float("width", 0.5, 4.0, 1.0, 2),
        float("strength", 0.0, 2.0, 0.5, 2),
        float("angle", -90.0, 90.0, 0.0, 1),
        choice("rays", &["4", "6", "8", "2"]),
    ],
    work: Work::Drawn(draw),
    ..OP
};

fn draw(n: &Node, stars: &Stars, [w, h]: [usize; 2], scale: f32) -> Vec<f32> {
    let list = &stars.list[..stars.list.len().min(n.float(0) as usize)];
    let mut out = vec![0.0f32; w * h];
    let Some(first) = list.first() else { return out };
    let rays = [4, 6, 8, 2][n.choice(5)];
    let width = n.float(2) / scale;
    let dirs: Vec<(f32, f32)> = (0..rays)
        .map(|k| (n.float(4).to_radians() + k as f32 * std::f32::consts::TAU / rays as f32).sin_cos())
        .map(|(s, c)| (c, -s))
        .collect();
    spread(&mut out, w, |at, part| {
        let (top, rows) = ((at / w) as i32, (part.len() / w) as i32);
        for s in list {
            // The brightest star has the full length; others by the root of their light.
            let len = n.float(1) * (s.flux / first.flux).max(0.0).sqrt() / scale;
            let sigma = s.fwhm.max(1.0) / 2.3548;
            let peak = n.float(3) * s.flux / (std::f32::consts::TAU * sigma * sigma);
            let (x, y) = ((s.x + 0.5) / scale - 0.5, (s.y + 0.5) / scale - 0.5);
            for (dx, dy) in &dirs {
                let (ex, ey) = (x + dx * len, y + dy * len);
                let pad = 3.0 * width + 1.0;
                let (y0, y1) = ((y.min(ey) - pad).floor() as i32, (y.max(ey) + pad).ceil() as i32);
                let (x0, x1) = ((x.min(ex) - pad).floor() as i32, (x.max(ex) + pad).ceil() as i32);
                for j in y0.max(top)..=y1.min(top + rows - 1) {
                    let row = &mut part[(j - top) as usize * w..][..w];
                    for i in x0.max(0)..=x1.min(w as i32 - 1) {
                        let (px, py) = (i as f32 - x, j as f32 - y);
                        let along = px * dx + py * dy;
                        if along <= 0.0 || along >= len {
                            continue;
                        }
                        let across = px * dy - py * dx;
                        let fade = (1.0 - along / len).powi(2);
                        row[i as usize] += peak * fade * (-across * across / (2.0 * width * width)).exp();
                    }
                }
            }
        }
    });
    out
}
