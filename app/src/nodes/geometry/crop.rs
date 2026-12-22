//! Crop: cuts the image to a rectangle.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "CROP",
    group: "GEOMETRY",
    about: "Cuts the image to a rectangle, of any shape or with a ratio of width to height. Turn swaps the two, for a \
            picture that stands instead of one that lies.",
    words: "geometry frame trim aspect ratio square portrait landscape preset",
    inputs: &[Ty::Image],
    params: &[
        float("left", 0.0, 1.0, 0.0, 4),
        float("top", 0.0, 1.0, 0.0, 4),
        float("right", 0.0, 1.0, 1.0, 4),
        float("bottom", 0.0, 1.0, 1.0, 4),
        choice("ratio", RATIOS),
        choice("turn", OFF_ON),
    ],
    work: Work::Geometry(warp),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: None }),
    offers: Some(|n, param, _| param != 5 || !matches!(RATIOS[n.choice(4)], "Free" | "1:1")),
    ..OP
};

const RATIOS: &[&str] = &["Free", "Original", "1:1", "5:4", "4:3", "3:2", "16:9", "21:9", "4:5", "3:4", "2:3", "9:16"];

/// Width by height of the frame as parts of the image's own, if it is to have a ratio.
fn ratio(n: &Node, aspect: f32) -> Option<f32> {
    let shape = match RATIOS[n.choice(4)] {
        "Free" => return None,
        "Original" => aspect,
        text => {
            let (w, h) = text.split_once(':')?;
            w.parse::<f32>().ok()? / h.parse::<f32>().ok()?
        }
    };
    Some(if n.choice(5) == 1 { 1.0 / shape } else { shape } / aspect)
}

/// Left, top, right and bottom. With a ratio, the largest frame of that shape in the middle of what the sides say.
fn frame(n: &Node, aspect: f32) -> [f32; 4] {
    let (x0, y0) = (n.float(0), n.float(1));
    let (x1, y1) = (n.float(2).max(x0), n.float(3).max(y0));
    let Some(k) = ratio(n, aspect) else { return [x0, y0, x1, y1] };
    let w = (x1 - x0).min((y1 - y0) * k);
    let (cx, cy, w, h) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, w / 2.0, w / k / 2.0);
    [cx - w, cy - h, cx + w, cy + h]
}

fn warp(n: &Node, size: [u32; 2]) -> Warp {
    let span = |a: f32, b: f32, len: u32| {
        let a = ((a * len as f32).round() as u32).min(len - 1);
        (a, ((b * len as f32).round() as u32).clamp(a + 1, len)) // never empty
    };
    let [left, top, right, bottom] = frame(n, size[0] as f32 / size[1] as f32);
    let (x0, x1) = span(left, right, size[0]);
    let (y0, y1) = span(top, bottom, size[1]);
    Warp { size: [x1 - x0, y1 - y0], m: [[1.0, 0.0], [0.0, 1.0]], t: [x0 as f32, y0 as f32], sampling: 3 }
}

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let f = Picture::new(ui, behind);
    let sides = frame(n, f.aspect);
    let [x0, y0, x1, y1] = sides;
    f.cut([x0, y0], [x1, y1]);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let spots = [[x0, y0], [x1, y0], [x0, y1], [x1, y1], [x0, cy], [x1, cy], [cx, y0], [cx, y1], [cx, cy]];
    f.handles(ui, &spots).map_or(vec![], |(i, to)| moved(sides, ratio(n, f.aspect), i, to))
}

/// The sides after handle `i` went to a place. The order is that of `spots`.
fn moved(sides: [f32; 4], ratio: Option<f32>, i: usize, [x, y]: [f32; 2]) -> Vec<(usize, f32)> {
    const LEAST: f32 = 0.01;
    let v = |i: usize| sides[i];
    if i == 8 {
        let (w, h) = (v(2) - v(0), v(3) - v(1));
        let (x, y) = ((x - w / 2.0).clamp(0.0, 1.0 - w), (y - h / 2.0).clamp(0.0, 1.0 - h));
        return vec![(0, x), (1, y), (2, x + w), (3, y + h)];
    }
    let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
    if let Some(k) = ratio {
        // What is across from the handle stays, and the middle does on the other axis.
        let [left, right] = [[0, 2, 4].contains(&i), [1, 3, 5].contains(&i)];
        let [top, bottom] = [[0, 1, 6].contains(&i), [2, 3, 7].contains(&i)];
        let axis = |low: bool, high: bool, a: f32, b: f32, to: f32| match (low, high) {
            (true, _) => (b - to, b, 1.0),
            (_, true) => (to - a, 1.0 - a, 0.0),
            _ => (0.0, (a + b).min(2.0 - a - b), 0.5),
        };
        // How far it is pulled, how much room there is, and which part of the size lies before what stays.
        let (w, wide, px) = axis(left, right, v(0), v(2), x);
        let (h, high, py) = axis(top, bottom, v(1), v(3), y);
        let w = w.max(h * k).max(LEAST).min(wide).min(high * k);
        let h = w / k;
        let x0 = v(0) + (v(2) - v(0)) * px - w * px;
        let y0 = v(1) + (v(3) - v(1)) * py - h * py;
        return vec![(0, x0), (1, y0), (2, x0 + w), (3, y0 + h)];
    }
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
        let n = [0.2, 0.3, 0.6, 0.9];
        let near = |a: Vec<(usize, f32)>, b: &[(usize, f32)]| {
            let same = a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() < 1e-5);
            assert!(same, "{a:?}");
        };
        near(moved(n, None, 0, [0.1, 0.1]), &[(0, 0.1), (1, 0.1)]);
        near(moved(n, None, 0, [0.8, -0.5]), &[(0, 0.59), (1, 0.0)]);
        near(moved(n, None, 5, [3.0, 0.5]), &[(2, 1.0)]);
        near(moved(n, None, 8, [1.0, 1.0]), &[(0, 0.6), (1, 0.4), (2, 1.0), (3, 1.0)]);
    }

    #[test]
    fn a_ratio_turns() {
        let mut n = Node::new(Kind::Crop, "C".into(), Default::default());
        for (name, want) in [("Original", [800, 1200]), ("16:9", [800, 1422]), ("1:1", [800, 800])] {
            n.params[4] = Value::Choice(RATIOS.iter().position(|r| *r == name).unwrap());
            n.params[5] = Value::Choice(1);
            let [w, h] = warp(&n, [1800, 1200]).size;
            assert!((w as f32 / h as f32 / (want[0] as f32 / want[1] as f32) - 1.0).abs() < 0.01, "{name}: {w} {h}");
            assert_eq!(h, 1200, "{name}");
        }
    }

    #[test]
    fn a_ratio_holds_wherever_the_frame_is_pulled() {
        let mut n = Node::new(Kind::Crop, "C".into(), Default::default());
        for (choice, name) in RATIOS.iter().enumerate().skip(2) {
            n.params[4] = Value::Choice(choice);
            let (w, h) = name.split_once(':').unwrap();
            let want = w.parse::<f32>().unwrap() / h.parse::<f32>().unwrap();
            for size in [[3000, 2000], [1000, 4000]] {
                let cut = warp(&n, size).size;
                let got = cut[0] as f32 / cut[1] as f32;
                assert!((got / want - 1.0).abs() < 0.01, "{name}: {cut:?}");
                assert!(cut[0] == size[0] || cut[1] == size[1], "{name} is the largest that fits");
            }
            let k = ratio(&n, 1.5);
            for i in 0..9 {
                for to in [[0.0, 0.0], [1.0, 0.2], [0.45, 0.55], [2.0, 2.0]] {
                    let m = moved(frame(&n, 1.5), k, i, to);
                    let s = [0, 1, 2, 3].map(|i| m.iter().find(|m| m.0 == i).unwrap().1);
                    assert!(s.iter().all(|v| (-1e-4..=1.0001).contains(v)), "{name} {i} {to:?}: {s:?}");
                    assert!(((s[2] - s[0]) / (s[3] - s[1]) / k.unwrap() - 1.0).abs() < 1e-3, "{name} {i}: {s:?}");
                }
            }
        }
    }
}
