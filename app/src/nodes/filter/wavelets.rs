//! Wavelet Sharpen: detail of each size by itself.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "WAVELET SHARPEN",
    group: "FILTER",
    about: "Strengthens or weakens detail of each size by itself. 1 leaves it alone, 0 takes it out. \
            Detail weaker than the noise setting is not strengthened; at 0 the noise grows too.",
    words: "atrous multiscale layers detail",
    params: &[
        scaled("1px", 0.0, 50.0, 1.0, 2, Scale::Wide),
        scaled("2px", 0.0, 50.0, 1.5, 2, Scale::Wide),
        scaled("4px", 0.0, 50.0, 1.3, 2, Scale::Wide),
        scaled("8px", 0.0, 50.0, 1.0, 2, Scale::Wide),
        scaled("16px", 0.0, 50.0, 1.0, 2, Scale::Wide),
        scaled("32px", 0.0, 50.0, 1.0, 2, Scale::Wide),
        float("noise", 0.0, 5.0, 3.0, 1),
    ],
    work: Work::Passes(passes),
    detail: Some(|n| {
        let last = (0..LAYERS).rfind(|i| n.float(*i) != 1.0);
        last.map_or(f32::INFINITY, |i| (2 << i) as f32)
    }),
    old: Some((1, |p| {
        // Version 1 counted from zero, and had no layer of 32 pixels.
        let up = |v: &String| v.parse::<f32>().map_or(v.clone(), |v| (v + 1.0).to_string());
        let Some((noise, layers)) = p.split_last() else { return p };
        layers.iter().map(up).chain(["1".into(), noise.clone()]).collect()
    })),
    panel: Some(Panel { shows_input: false, draw: panel, sliders: None }),
    ..OP
};

const LAYERS: usize = 6;
const MOST: f32 = 50.0;

fn passes(n: &Node, at: &At, c: &mut Chain) {
    let threshold = n.float(LAYERS);
    let sharpens = (0..LAYERS).any(|i| n.float(i) > 1.0);
    let noise = if threshold > 0.0 && sharpens { Noise::of(c, at) } else { Noise::default() };
    // The last size, and the result so far.
    let (mut from, mut sum) = (0, 0);
    for i in 0..LAYERS {
        let step = (1 << i) as f32 / at.scale;
        if step < 1.0 {
            continue; // smaller than a pixel here
        }
        let gain = n.float(i);
        if gain == 1.0 && (i + 1..LAYERS).all(|k| n.float(k) == 1.0) {
            break;
        }
        let next = c.atrous(from, step.round());
        if gain != 1.0 {
            // What is weakened goes with its noise.
            let limit = if gain > 1.0 { threshold } else { 0.0 };
            sum = c.layer(sum, [from, next], step, Some(gain), [limit; 2], &noise);
        }
        from = next;
    }
    c.passes.truncate(sum); // nothing needs what came after the last layer
}

/// The gain of each layer as a bar.
fn panel(ui: &mut Ui, n: &Node, _: Option<&Behind>) -> Vec<(usize, f32)> {
    let a = Area::new(ui, 0.4, 1.0);
    a.grid();
    let up = |v: f32| Scale::Wide.place(v, 0.0, MOST);
    let x = |i: usize| (i as f32 + 0.5) / LAYERS as f32;
    let spots: Vec<_> = (0..LAYERS).map(|i| ([x(i), up(n.float(i))], n.param(i).name)).collect();
    spots.iter().for_each(|([x, y], _)| a.bar(*x, 0.06, up(1.0), *y));
    a.level(up(1.0));
    a.handles(ui, &spots).map_or(vec![], |(i, [_, y])| {
        let v = Scale::Wide.value(y, 0.0, MOST);
        vec![(i, if (y - up(1.0)).abs() < 0.02 { 1.0 } else { v })]
    })
}
