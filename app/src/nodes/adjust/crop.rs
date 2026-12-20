//! Crop: cuts the image to a rectangle.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CROP",
    group: "ADJUST",
    about: "Cuts the image to a rectangle.",
    words: "geometry frame trim",
    inputs: &[Ty::Image],
    params: &[
        float("left", 0.0, 1.0, 0.0, 4),
        float("top", 0.0, 1.0, 0.0, 4),
        float("right", 0.0, 1.0, 1.0, 4),
        float("bottom", 0.0, 1.0, 1.0, 4),
    ],
    work: Work::Geometry(warp),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    ..OP
};

fn warp(n: &Node, size: [u32; 2]) -> Warp {
    let span = |a: f32, b: f32, len: u32| {
        let a = ((a * len as f32).round() as u32).min(len - 1);
        (a, ((b * len as f32).round() as u32).clamp(a + 1, len)) // never empty
    };
    let (x0, x1) = span(n.float(0), n.float(2), size[0]);
    let (y0, y1) = span(n.float(1), n.float(3), size[1]);
    Warp { size: [x1 - x0, y1 - y0], m: [[1.0, 0.0], [0.0, 1.0]], t: [x0 as f32, y0 as f32], sampling: 3 }
}

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let f = Picture::new(ui, behind);
    let (x0, y0) = (n.float(0), n.float(1));
    let (x1, y1) = (n.float(2).max(x0), n.float(3).max(y0));
    f.cut([x0, y0], [x1, y1]);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let spots = [[x0, y0], [x1, y0], [x0, y1], [x1, y1], [x0, cy], [x1, cy], [cx, y0], [cx, y1], [cx, cy]];
    f.handles(ui, &spots).map_or(vec![], |(i, to)| moved(n, i, to))
}

/// The sides after handle `i` went to a place. The order is that of `spots`.
fn moved(n: &Node, i: usize, [x, y]: [f32; 2]) -> Vec<(usize, f32)> {
    const LEAST: f32 = 0.01;
    let v = |i: usize| n.float(i);
    if i == 8 {
        let (w, h) = (v(2) - v(0), v(3) - v(1));
        let (x, y) = ((x - w / 2.0).clamp(0.0, 1.0 - w), (y - h / 2.0).clamp(0.0, 1.0 - h));
        return vec![(0, x), (1, y), (2, x + w), (3, y + h)];
    }
    let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
    let mut out = vec![];
    if [0, 2, 4].contains(&i) {
        out.push((0, x.min(v(2) - LEAST)));
    }
    if [1, 3, 5].contains(&i) {
        out.push((2, x.max(v(0) + LEAST)));
    }
    if [0, 1, 6].contains(&i) {
        out.push((1, y.min(v(3) - LEAST)));
    }
    if [2, 3, 7].contains(&i) {
        out.push((3, y.max(v(1) + LEAST)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_stays_in_the_image() {
        let mut n = Node::new(Kind::Crop, "C".into(), Default::default());
        for (i, v) in [0.2, 0.3, 0.6, 0.9].into_iter().enumerate() {
            n.params[i] = Value::Float(v);
        }
        let near = |a: Vec<(usize, f32)>, b: &[(usize, f32)]| {
            let same = a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() < 1e-5);
            assert!(same, "{a:?}");
        };
        near(moved(&n, 0, [0.1, 0.1]), &[(0, 0.1), (1, 0.1)]);
        near(moved(&n, 0, [0.8, -0.5]), &[(0, 0.59), (1, 0.0)]);
        near(moved(&n, 5, [3.0, 0.5]), &[(2, 1.0)]);
        near(moved(&n, 8, [1.0, 1.0]), &[(0, 0.6), (1, 0.4), (2, 1.0), (3, 1.0)]);
    }
}
