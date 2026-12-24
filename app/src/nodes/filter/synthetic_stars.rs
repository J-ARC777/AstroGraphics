//! Synthetic Stars: new, round stars where Star Detect found the old ones.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "SYNTHETIC STARS",
    group: "FILTER",
    about: "Draws a round star (Moffat profile) with the light of each star that Star Detect found, as a mono \
            layer. Put it over a starless image with Layer Merge, mode Screen or Add. Bypassed, the layer is empty.",
    words: "stars replace round reduce moffat recompose star layer",
    inputs: &[Ty::Points],
    channels: Channels::One,
    params: &[
        float("fwhm", 1.0, 10.0, 2.5, 2),
        float("beta", 1.5, 6.0, 3.0, 1),
        float("brightness", 0.0, 4.0, 1.0, 2),
        float("count", 1.0, 5000.0, 2000.0, 0),
    ],
    work: Work::Drawn(draw),
    ..OP
};

fn draw(n: &Node, stars: &Stars, [w, h]: [usize; 2], scale: f32) -> Vec<f32> {
    let [fwhm, beta, brightness] = [0, 1, 2].map(|i| n.float(i));
    // The width of the profile from its width at half height, in pixels of the full image.
    let alpha = fwhm / (2.0 * (2f32.powf(1.0 / beta) - 1.0).sqrt());
    let mut out = vec![0.0f32; w * h];
    let list = &stars.list[..stars.list.len().min(n.float(3) as usize)];
    spread(&mut out, w, |first, part| {
        let (top, rows) = ((first / w) as i32, (part.len() / w) as i32);
        for s in list {
            // The same light as the star had.
            let peak = brightness * s.flux * (beta - 1.0) / (std::f32::consts::PI * alpha * alpha);
            let a = alpha / scale;
            let (x, y) = ((s.x + 0.5) / scale - 0.5, (s.y + 0.5) / scale - 0.5);
            // Out to where a ten-thousandth of the peak is left.
            let r = (a * (1e4f32.powf(1.0 / beta) - 1.0).sqrt()).min(100.0 / scale).max(1.0);
            let (y0, y1) = (((y - r).floor() as i32).max(top), ((y + r).ceil() as i32).min(top + rows - 1));
            let (x0, x1) = (((x - r).floor() as i32).max(0), ((x + r).ceil() as i32).min(w as i32 - 1));
            for j in y0..=y1 {
                let row = &mut part[(j - top) as usize * w..][..w];
                for i in x0..=x1 {
                    let d2 = ((i as f32 - x).powi(2) + (j as f32 - y).powi(2)) / (a * a);
                    row[i as usize] += peak * (1.0 + d2).powf(-beta);
                }
            }
        }
    });
    out
}
