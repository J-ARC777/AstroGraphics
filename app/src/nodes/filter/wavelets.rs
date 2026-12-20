//! Wavelet Sharpen: detail of each size by itself.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "WAVELET SHARPEN",
    group: "FILTER",
    about: "Strengthens or weakens detail of each size by itself.",
    words: "atrous multiscale layers detail",
    params: &[
        float("1px", -1.0, 5.0, 0.0, 2),
        float("2px", -1.0, 5.0, 0.5, 2),
        float("4px", -1.0, 5.0, 0.3, 2),
        float("8px", -1.0, 5.0, 0.0, 2),
        float("16px", -1.0, 5.0, 0.0, 2),
        float("noise", 0.0, 5.0, 0.0, 1),
    ],
    work: Work::Passes(passes),
    detail: Some(|n| {
        let last = (0..LAYERS).rfind(|i| n.float(*i) != 0.0);
        last.map_or(f32::INFINITY, |i| (2 << i) as f32)
    }),
    panel: Some(Panel { shows_input: false, draw: panel }),
    ..OP
};

const LAYERS: usize = 5;

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let threshold = n.float(LAYERS);
    let noise = if threshold > 0.0 { Noise::of(c, at) } else { Noise::default() };
    // The last size, and the result so far.
    let (mut from, mut sum) = (0, 0);
    for i in 0..LAYERS {
        let step = (1 << i) as f32 / at.scale;
        if step < 1.0 {
            continue; // smaller than a pixel here
        }
        let gain = 1.0 + n.float(i);
        if gain == 1.0 && (i + 1..LAYERS).all(|k| n.float(k) == 0.0) {
            break;
        }
        let next = c.atrous(from, step.round());
        if gain != 1.0 {
            sum = c.layer(sum, [from, next], step, Some(gain), [threshold; 2], &noise);
        }
        from = next;
    }
    c.passes.truncate(sum); // nothing needs what came after the last layer
}

/// The gain of each layer as a bar.
fn panel(ui: &mut Ui, n: &Node, _: Option<&Behind>) -> Vec<(usize, f32)> {
    let a = Area::new(ui, 0.4, 1.0);
    a.grid();
    let up = |v: f32| (v + 1.0) / 6.0;
    let x = |i: usize| (i as f32 + 0.5) / LAYERS as f32;
    let spots: Vec<_> = (0..LAYERS).map(|i| ([x(i), up(n.float(i))], n.param(i).name)).collect();
    spots.iter().for_each(|([x, y], _)| a.bar(*x, 0.07, up(0.0), *y));
    a.level(up(0.0));
    a.handles(ui, &spots).map_or(vec![], |(i, [_, y])| {
        let v = y * 6.0 - 1.0;
        vec![(i, if v.abs() < 0.08 { 0.0 } else { v })]
    })
}
