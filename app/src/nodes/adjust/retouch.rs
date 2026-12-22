//! Retouch: spots painted over with pixels from elsewhere (clone), or with their detail only (heal).
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "RETOUCH",
    group: "ADJUST",
    about: "Covers spots, such as dust, a satellite trail or a hot pixel, with pixels from another place. While it \
            is selected, click the image to place a spot, drag to paint a row of them, drag a ring to move it, \
            right-click a ring to remove it and Shift+wheel to size it. Heal takes only the detail from there.",
    words: "clone heal stamp spot dust satellite trail remove repair",
    params: PARAMS,
    work: Work::Passes(passes),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: Some(|_, _| 0..3) }),
    ..OP
};

/// The most spots.
pub const MOST: usize = 40;
/// The parameters before those of the spots.
const FIRST: usize = 4;

macro_rules! params {
    ($($k:literal)*) => {
        const PARAMS: &[Param] = &[
            choice("mode", &["Heal", "Clone"]),
            float("radius", 2.0, 200.0, 20.0, 0),
            float("feather", 0.0, 1.0, 0.5, 2),
            float("spots", 0.0, MOST as f32, 0.0, 0),
            $(
                float(concat!("x", $k), 0.0, 1.0, 0.5, 4),
                float(concat!("y", $k), 0.0, 1.0, 0.5, 4),
                float(concat!("from_x", $k), 0.0, 1.0, 0.6, 4),
                float(concat!("from_y", $k), 0.0, 1.0, 0.5, 4),
            )*
            // Each spot's own radius, after all the places so that older projects keep theirs. 0: the radius above.
            $(float(concat!("size", $k), 0.0, 200.0, 0.0, 0),)*
        ];
    };
}
params! { "1" "2" "3" "4" "5" "6" "7" "8" "9" "10" "11" "12" "13" "14" "15" "16" "17" "18" "19" "20"
"21" "22" "23" "24" "25" "26" "27" "28" "29" "30" "31" "32" "33" "34" "35" "36" "37" "38" "39" "40" }

/// Where the sizes of the spots start.
const SIZES: usize = FIRST + MOST * 4;

pub fn count(n: &Node) -> usize {
    (n.float(3) as usize).min(MOST)
}

/// Where spot k is, and where its pixels come from, as fractions of the image.
pub fn spot(n: &Node, k: usize) -> [[f32; 2]; 2] {
    let at = FIRST + k * 4;
    [[n.float(at), n.float(at + 1)], [n.float(at + 2), n.float(at + 3)]]
}

/// The radius of spot k in pixels of the full image.
pub fn radius(n: &Node, k: usize) -> f32 {
    let own = n.float(SIZES + k);
    if own > 0.0 { own } else { n.float(1) }
}

/// The size that the next spot gets.
pub fn brush(n: &Node) -> f32 {
    n.float(1)
}

/// What a change on the image does to the parameters.
pub enum Change {
    /// A new spot here, with its pixels from there.
    Add([f32; 2], [f32; 2]),
    /// Spot k, or its source, goes to a place.
    Move(usize, bool, [f32; 2]),
    Remove(usize),
    /// A new size for the next spots, and for spot k.
    Size(Option<usize>, f32),
}

/// The parameters that a change sets.
pub fn change(n: &Node, c: Change) -> Vec<(usize, f32)> {
    let k = count(n);
    let set = |k: usize, [[x, y], [fx, fy]]: [[f32; 2]; 2]| {
        let at = FIRST + k * 4;
        vec![(at, x), (at + 1, y), (at + 2, fx), (at + 3, fy)]
    };
    let clamp = |q: [f32; 2]| q.map(|v| v.clamp(0.0, 1.0));
    match c {
        Change::Add(..) if k >= MOST => vec![],
        Change::Add(at, from) => {
            let mut out = vec![(3, (k + 1) as f32), (SIZES + k, brush(n))];
            out.extend(set(k, [clamp(at), clamp(from)]));
            out
        }
        Change::Move(i, source, to) => {
            let at = FIRST + i * 4 + if source { 2 } else { 0 };
            let to = clamp(to);
            vec![(at, to[0]), (at + 1, to[1])]
        }
        Change::Remove(i) if i < k => {
            // The ones after it move down one.
            let mut out = vec![(3, (k - 1) as f32)];
            for j in i..k - 1 {
                out.extend(set(j, spot(n, j + 1)));
                out.push((SIZES + j, n.float(SIZES + j + 1)));
            }
            out
        }
        Change::Remove(_) => vec![],
        Change::Size(i, r) => {
            let r = r.clamp(2.0, 200.0).round();
            let mut out = vec![(1, r)];
            out.extend(i.filter(|i| *i < k).map(|i| (SIZES + i, r)));
            out
        }
    }
}

fn passes(n: &Node, at: &At, c: &mut Chain) {
    if count(n) == 0 {
        return;
    }
    let [w, h] = at.full.map(|v| v as f32 / at.scale);
    let heal = n.choice(0) == 0;
    let largest = (0..count(n)).map(|k| radius(n, k)).fold(0.0, f32::max) / at.scale;
    let mut args = vec![largest.max(0.5), n.float(2), heal as u32 as f32, count(n) as f32];
    for k in 0..count(n) {
        let [[x, y], [fx, fy]] = spot(n, k);
        let r = (radius(n, k) / at.scale).max(0.5);
        args.extend([x * w, y * h, ((fx - x) * w).round(), ((fy - y) * h).round(), r]);
    }
    let copy = c.add(&SHIFT, args.clone(), 0, &[], 2.0);
    if heal {
        let around = c.blur(0, gaussian(largest.max(0.5)));
        let there = c.add(&SHIFT, args.clone(), around, &[], 2.0);
        c.add(&PATCH, args, copy, &[around, there], 4.0);
    } else {
        c.add(&PATCH, args, copy, &[copy, copy], 2.0);
    }
}

/// As far as the farthest source, and a spot beyond.
fn reach(a: &[f32]) -> u32 {
    let far = (0..a[3] as usize).map(|k| a[6 + 5 * k].abs().max(a[7 + 5 * k].abs())).fold(0.0, f32::max);
    (far + a[0] + 2.0).ceil() as u32
}

/// Puts the function that finds the spots in front of a kernel.
macro_rules! with_spots {
    ($code:literal) => {
        concat!(
            r"
// How much the strongest spot covers a place, and its number; -1 for none.
fn retouch_spot(q: vec2f) -> vec2f {
    var best = vec2f(0.0, -1.0);
    for (var k = 0u; k < u32(args[3u]); k++) {
        let at = 4u + k * 5u;
        let r = args[at + 4u];
        let d = length(q - vec2f(args[at], args[at + 1u]));
        let w = 1.0 - smoothstep(r * (1.0 - args[1u]) - 1e-3, r, d);
        if (w > best.x) { best = vec2f(w, f32(k)); }
    }
    return best;
}
",
            $code
        )
    };
}

/// The pixels from where each spot takes them, at the spot.
static SHIFT: Kernel = Kernel {
    names: &[],
    reach,
    code: with_spots!(
        r"
fn kernel(p: vec2u) -> vec3f {
    let s = retouch_spot(vec2f(p) + 0.5);
    if (s.y < 0.0) { return load_src(p); }
    let at = 4u + u32(s.y) * 5u;
    return near(vec2i(p) + vec2i(i32(args[at + 2u]), i32(args[at + 3u])));
}
"
    ),
};

static PATCH: Kernel = Kernel {
    names: &[],
    reach: |_| 0,
    code: with_spots!(
        r"
fn kernel(p: vec2u) -> vec3f {
    let s = retouch_spot(vec2f(p) + 0.5);
    let o = load_other(p);
    if (s.y < 0.0) { return o; }
    var v = load_src(p);
    // The detail from there on the brightness of here.
    if (args[2u] != 0.0) { v += load_third(p) - load_extra3(p); }
    return mix(o, v, s.x);
}
"
    ),
};

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let f = Picture::new(ui, behind);
    let width = behind.map_or(1000.0, |b| b.size[0] as f32);
    let spots: Vec<[[f32; 2]; 2]> = (0..count(n)).map(|k| spot(n, k)).collect();
    for (k, [to, from]) in spots.iter().enumerate() {
        // Never too small to grab.
        let r = (radius(n, k) / width).max(0.02);
        let half = [r, r * f.aspect];
        f.oval(*to, half);
        f.oval(*from, [half[0] * 0.5, half[1] * 0.5]);
        f.link(*from, *to);
    }
    let handles: Vec<[f32; 2]> = spots.iter().map(|s| s[0]).chain(spots.iter().map(|s| s[1])).collect();
    let mut moved = match f.handles(ui, &handles) {
        Some((i, to)) => change(n, Change::Move(i % spots.len().max(1), i >= spots.len(), to)),
        None => vec![],
    };
    ui.label(quiet(
        "On the image: click places a spot, a drag paints a row of them, a ring drags, right-click removes, \
         Shift+wheel sizes. Alt+click sets where the last spot takes its pixels.",
    ));
    ui.horizontal_wrapped(|ui| {
        let k = count(n);
        ui.label(quiet(format!("{k} of {MOST} spots")));
        if ui.add_enabled(k < MOST, egui::Button::new("ADD SPOT")).clicked() {
            // Somewhere else than the spots before, so that its rings can be told apart.
            let y = 0.3 + 0.08 * (k % 8) as f32;
            moved = change(n, Change::Add([0.45, y], [0.55, y]));
        }
        if ui.add_enabled(k > 0, egui::Button::new("REMOVE LAST")).clicked() {
            moved = change(n, Change::Remove(k - 1));
        }
        if ui.add_enabled(k > 0, egui::Button::new("CLEAR")).clicked() {
            moved = vec![(3, 0.0)];
        }
    });
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(n: &mut Node, c: Change) {
        change(n, c).into_iter().for_each(|(i, v)| n.params[i] = Value::Float(v));
    }

    #[test]
    fn spots_come_and_go_in_order() {
        let mut n = Node::new(Kind::Retouch, String::new(), Default::default());
        for k in 0..3 {
            let at = [0.1 * (k + 1) as f32; 2];
            apply(&mut n, Change::Add(at, [0.9, 0.9]));
        }
        assert_eq!(count(&n), 3);
        apply(&mut n, Change::Size(Some(2), 35.0));
        assert_eq!((radius(&n, 2), radius(&n, 0), brush(&n)), (35.0, 20.0, 35.0));
        apply(&mut n, Change::Remove(0));
        assert_eq!(count(&n), 2);
        assert_eq!(spot(&n, 0)[0], [0.2, 0.2]);
        assert_eq!((spot(&n, 1)[0], radius(&n, 1)), ([0.3, 0.3], 35.0));
        apply(&mut n, Change::Move(1, true, [1.5, 0.25]));
        assert_eq!(spot(&n, 1)[1], [1.0, 0.25]);
        // Never more than the most.
        for _ in 0..MOST + 3 {
            apply(&mut n, Change::Add([0.5; 2], [0.6; 2]));
        }
        assert_eq!(count(&n), MOST);
    }
}
