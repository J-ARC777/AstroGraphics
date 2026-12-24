//! How strong the noise of an image is in each wavelet layer, measured in parts of it.
use crate::application::engine::kernels::LAYER_NOISE;
use crate::application::engine::stars::spread;
use crate::application::io::image_io::Planes;

/// The side of the blocks that are measured on their own.
const BLOCK: usize = 128;

/// For each layer the spread of the brightness, and of what each channel has beside it. `img` holds parts of this size
/// side by side. Stars, nebulae and galaxies are stronger than the noise, so the quieter blocks tell it.
pub fn noise(img: &Planes, part: [u32; 2]) -> Vec<[f32; 4]> {
    let [w, h] = part.map(|v| v as usize);
    let wide = img.size[0] as usize;
    let across = wide / w;
    let count = across * (img.size[1] as usize / h);
    let mut found: Vec<Vec<Vec<[f32; 4]>>> = vec![vec![]; count];
    spread(&mut found, 1, |first, list| {
        for (k, out) in list.iter_mut().enumerate() {
            let (x0, y0) = ((first + k) % across * w, (first + k) / across * h);
            let tile = |d: &Vec<f32>| (0..h).flat_map(|y| d[(y0 + y) * wide + x0..][..w].iter().copied()).collect();
            *out = layers(img.data.iter().map(tile).collect(), w, h);
        }
    });
    let quiet = |layer: usize, i: usize| {
        let all = found.iter().flat_map(|tile| tile[layer].iter().map(|b| b[i]));
        // Borders without an image have none.
        let mut all: Vec<f32> = all.filter(|v| *v > 1e-9 && v.is_finite()).collect();
        all.sort_by(f32::total_cmp);
        all.get(all.len() * 3 / 10).copied().unwrap_or(0.0)
    };
    (0..LAYER_NOISE.len()).map(|l| [0, 1, 2, 3].map(|i| quiet(l, i))).collect()
}

/// The blocks of one part, in each layer.
fn layers(mut planes: Vec<Vec<f32>>, w: usize, h: usize) -> Vec<Vec<[f32; 4]>> {
    let mut all = vec![];
    for layer in 0..LAYER_NOISE.len() {
        let step = 1 << layer;
        let next: Vec<Vec<f32>> = planes.iter().map(|p| smooth(p, w, h, step)).collect();
        let mut apart = std::mem::replace(&mut planes, next);
        for (a, b) in apart.iter_mut().zip(&planes) {
            a.iter_mut().zip(b).for_each(|(a, b)| *a -= b);
        }
        let n = apart.len() as f32;
        let grey: Vec<f32> = (0..w * h).map(|i| apart.iter().map(|p| p[i]).sum::<f32>() / n).collect();
        // Near the edges of the part the layer is not what it is in the image.
        let edge = |side: usize| Some(2 * (2 * step - 1)).filter(|e| 2 * e + BLOCK <= side).unwrap_or(0);
        let starts = |side: usize| {
            let (from, to) = (edge(side), side - edge(side));
            let blocks = ((to - from) / BLOCK).max(1);
            let long = (to - from) / blocks;
            (0..blocks).map(move |i| from + i * long..from + (i + 1) * long)
        };
        let mut blocks = vec![];
        for ys in starts(h) {
            for xs in starts(w) {
                let spread = |of: &dyn Fn(usize) -> f32| {
                    let mut v: Vec<f32> =
                        ys.clone().flat_map(|y| xs.clone().map(move |x| y * w + x)).map(|i| of(i).abs()).collect();
                    // A quarter of a bell curve is within 0.3186 of its width. Among many stars that is safer than half.
                    let quarter = v.len() / 4;
                    *v.select_nth_unstable_by(quarter, f32::total_cmp).1 / 0.3186
                };
                let color =
                    |c: usize| apart.get(c).filter(|_| apart.len() > 1).map_or(0.0, |p| spread(&|i| p[i] - grey[i]));
                blocks.push([spread(&|i| grey[i]), color(0), color(1), color(2)]);
            }
        }
        all.push(blocks);
    }
    all
}

/// As the passes on the graphics card do it, with gaps of `step` between the five taps.
fn smooth(p: &[f32], w: usize, h: usize, step: usize) -> Vec<f32> {
    const TAPS: [f32; 5] = [0.0625, 0.25, 0.375, 0.25, 0.0625];
    let at = |i: usize, k: usize, side: usize| (i + k * step).saturating_sub(2 * step).min(side - 1);
    let mut mid = vec![0.0; w * h];
    for (row, out) in p.chunks_exact(w).zip(mid.chunks_exact_mut(w)) {
        for (x, o) in out.iter_mut().enumerate() {
            *o = (0..5).map(|k| TAPS[k] * row[at(x, k, w)]).sum();
        }
    }
    let mut out = vec![0.0; w * h];
    for (y, row) in out.chunks_exact_mut(w).enumerate() {
        for (k, t) in TAPS.iter().enumerate() {
            let from = &mid[at(y, k, h) * w..][..w];
            row.iter_mut().zip(from).for_each(|(o, v)| *o += t * v);
        }
    }
    out
}
