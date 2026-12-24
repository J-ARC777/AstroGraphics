//! RGB to Luminance: the brightness of a color image as a mono image.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "RGB TO LUMINANCE",
    group: "CHANNEL",
    about: "Makes a mono image from the brightness of a color image, with the weights you choose.",
    words: "luma grey gray average mono convert maximum",
    inputs: &[Ty::Image],
    channels: Channels::One,
    params: &[
        choice("type", &["Luminance Weighted", "Average", "Custom", "Maximum"]),
        float("red", 0.0, 1.0, 0.2126, 4).was(-2.0, 2.0).tip(TIP),
        float("green", 0.0, 1.0, 0.7152, 4).was(-2.0, 2.0).tip(TIP),
        float("blue", 0.0, 1.0, 0.0722, 4).was(-2.0, 2.0).tip(TIP),
    ],
    work: Work::Pixel(Pixel { names: &["max", "r", "g", "b"], args: |n, _| Some(args(n)), code: CODE }),
    panel: Some(Panel {
        shows_input: false,
        draw: panel,
        sliders: Some(|_, n| if n.choice(0) == 2 { 0..4 } else { 0..1 }),
    }),
    settle: Some(settle),
    // Was a part of Channel Extract.
    old: Some((4, |p| {
        let kind = if p[0] == "maximum" { "maximum" } else { "luminance weighted" };
        [kind, "0.2126", "0.7152", "0.0722"].map(String::from).into()
    })),
    ..OP
};

const TIP: &str = "The three weights always add up to 1. The other two make room and keep their ratio.";

/// The other two weights share what one leaves of 1, in the ratio they have. With a weight that a data node drives,
/// all of them are as they are set.
fn settle(n: &mut Node, changed: usize) {
    if !(1..=3).contains(&changed) || (1..=3).any(|i| n.bound(i).is_some()) {
        return;
    }
    // Never quite nothing, so that the ratio is still there when the weight comes back from 1.
    let left = (1.0 - n.float(changed)).max(1e-6);
    let others: Vec<usize> = (1..=3).filter(|i| *i != changed).collect();
    // Older projects may have weights below 0.
    let had: Vec<f32> = others.iter().map(|i| n.float(*i).max(0.0)).collect();
    let sum: f32 = had.iter().sum();
    for (i, v) in others.into_iter().zip(had) {
        n.params[i] = Value::Float(if sum > 0.0 { v / sum * left } else { left / 2.0 });
    }
}

fn weights(n: &Node) -> [f32; 3] {
    match n.choice(0) {
        1 => [1.0 / 3.0; 3],
        2 => [1, 2, 3].map(|i| n.float(i)),
        _ => [0.2126, 0.7152, 0.0722],
    }
}

fn args(n: &Node) -> Vec<f32> {
    let mut all = vec![if n.choice(0) == 3 { 1.0 } else { 0.0 }];
    all.extend(weights(n));
    all
}

/// Says what is mixed.
fn panel(ui: &mut Ui, n: &Node, _: Option<&Behind>) -> Vec<(usize, f32)> {
    if n.choice(0) == 3 {
        ui.label(quiet("the highest of R, G and B"));
        return vec![];
    }
    let w = weights(n);
    ui.label(quiet(format!("{:.4} R + {:.4} G + {:.4} B", w[0], w[1], w[2])));
    let sum: f32 = w.iter().sum();
    // Always there and always as long, or the sliders below would jump away from the mouse.
    let same = (sum - 1.0).abs() < 5e-4;
    ui.label(quiet(format!("sum {sum:.3}: {}", if same { "brightness stays" } else { "brightness changes" })));
    vec![]
}

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    if (!is_color()) { return v; }
    if ($max != 0.0) { return vec3f(max(v.x, max(v.y, v.z))); }
    return vec3f(dot(v, vec3f($r, $g, $b)));
}
";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::graph::doc::{Doc, Edit, History, Kind};

    #[test]
    fn the_weights_add_up_to_1_and_keep_their_ratio() {
        let (mut d, mut h) = (Doc::default(), History::default());
        let id = d.add(Kind::ToLuminance, Default::default());
        let get = |d: &Doc| [1, 2, 3].map(|i| d.nodes[&id].float(i));
        let set = |param: usize, v: f32| Edit::Set { id, param, value: Value::Float(v) };
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
        let start = get(&d);
        h.run(&mut d, set(2, 0.5)).unwrap();
        let [r, g, b] = get(&d);
        assert!(g == 0.5 && (r + g + b - 1.0).abs() < 1e-5 && (r / b - 0.2126 / 0.0722).abs() < 1e-3);
        // One step back brings back all three.
        h.undo(&mut d);
        assert_eq!(get(&d), start);
        // All the way up and back, as a drag may go.
        for v in [0.9, 1.0, 0.3, 1.0, 0.7152] {
            h.run(&mut d, set(2, v)).unwrap();
            assert!((get(&d).iter().sum::<f32>() - 1.0).abs() < 1e-5);
        }
        assert!(near(get(&d), start), "{:?}", get(&d));
        // Resetting one follows the rule, and resetting all gives a new node.
        h.run(&mut d, set(1, 0.6)).unwrap();
        h.run(&mut d, Edit::Reset { id, params: vec![1] }).unwrap();
        assert!(near(get(&d), start));
        h.run(&mut d, set(3, 0.6)).unwrap();
        h.run(&mut d, Edit::Reset { id, params: vec![] }).unwrap();
        assert_eq!(get(&d), start);
        // Three at once that fit stay as they are.
        h.run(&mut d, Edit::SetAll { id, values: vec![(1, 0.25), (2, 0.25), (3, 0.5)] }).unwrap();
        assert!(near(get(&d), [0.25, 0.25, 0.5]));
        // With nothing in the other two they share equally, also after negative weights of an older project.
        for others in [0.0, -1.0] {
            let n = d.node_mut(id).unwrap();
            (n.params[1], n.params[2], n.params[3]) = (Value::Float(1.0), Value::Float(others), Value::Float(others));
            h.run(&mut d, set(1, 0.4)).unwrap();
            assert!(near(get(&d), [0.4, 0.3, 0.3]));
        }
        assert!(h.run(&mut d, set(1, 1.5)).is_err());
        // A driven weight and the others do not fight.
        h.run(&mut d, Edit::Add { kind: Kind::Float, pos: Default::default() }).unwrap();
        let from = d.last_added().unwrap();
        h.run(&mut d, Edit::Bind { from, part: 0, to: id, param: 1 }).unwrap();
        let [r, _, b] = get(&d);
        h.run(&mut d, set(2, 0.9)).unwrap();
        assert_eq!(get(&d), [r, 0.9, b]);
    }
}
