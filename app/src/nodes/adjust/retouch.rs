//! Retouch: spots painted over with pixels from elsewhere (clone), or with their detail only (heal).
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "RETOUCH",
    group: "ADJUST",
    about: "Covers up to six spots, such as dust, a satellite or a hot pixel, with pixels from another place. \
            Heal takes only their detail and keeps the brightness around the spot.",
    words: "clone heal stamp spot dust satellite trail remove repair",
    params: PARAMS,
    work: Work::Passes(passes),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: Some(|_, _| 0..3) }),
    ..OP
};

/// The most spots.
const MOST: usize = 6;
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
        ];
    };
}
params! { "1" "2" "3" "4" "5" "6" }

fn count(n: &Node) -> usize {
    (n.float(3) as usize).min(MOST)
}

/// Where spot k is, and where its pixels come from, as fractions of the image.
fn spot(n: &Node, k: usize) -> [[f32; 2]; 2] {
    let at = FIRST + k * 4;
    [[n.float(at), n.float(at + 1)], [n.float(at + 2), n.float(at + 3)]]
}

fn passes(n: &Node, at: &At, c: &mut Chain) {
    if count(n) == 0 {
        return;
    }
    let [w, h] = at.full.map(|v| v as f32 / at.scale);
    let r = (n.float(1) / at.scale).max(0.5);
    let heal = n.choice(0) == 0;
    let mut args = vec![r, n.float(2), heal as u32 as f32, count(n) as f32];
    for k in 0..count(n) {
        let [[x, y], [fx, fy]] = spot(n, k);
        args.extend([x * w, y * h, ((fx - x) * w).round(), ((fy - y) * h).round()]);
    }
    let copy = c.add(&SHIFT, args.clone(), 0, &[], 2.0);
    if heal {
        let around = c.blur(0, gaussian(r));
        let there = c.add(&SHIFT, args.clone(), around, &[], 2.0);
        c.add(&PATCH, args, copy, &[around, there], 4.0);
    } else {
        c.add(&PATCH, args, copy, &[copy, copy], 2.0);
    }
}

/// As far as the farthest source, and a spot beyond.
fn reach(a: &[f32]) -> u32 {
    let far = (0..a[3] as usize).map(|k| a[6 + 4 * k].abs().max(a[7 + 4 * k].abs())).fold(0.0, f32::max);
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
    let r = args[0u];
    for (var k = 0u; k < u32(args[3u]); k++) {
        let at = 4u + k * 4u;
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
    let at = 4u + u32(s.y) * 4u;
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
    // Never too small to grab.
    let r = (n.float(1) / width).max(0.02);
    let half = [r, r * f.aspect];
    let spots: Vec<[[f32; 2]; 2]> = (0..count(n)).map(|k| spot(n, k)).collect();
    for [to, from] in &spots {
        f.oval(*to, half);
        f.oval(*from, [half[0] * 0.5, half[1] * 0.5]);
        f.link(*from, *to);
    }
    let handles: Vec<[f32; 2]> = spots.iter().map(|s| s[0]).chain(spots.iter().map(|s| s[1])).collect();
    let mut moved = match f.handles(ui, &handles) {
        Some((i, to)) => {
            let (k, source) = (i % spots.len().max(1), i >= spots.len());
            let at = FIRST + k * 4 + if source { 2 } else { 0 };
            vec![(at, to[0].clamp(0.0, 1.0)), (at + 1, to[1].clamp(0.0, 1.0))]
        }
        None => vec![],
    };
    ui.label(quiet("Drag a big ring onto the spot, and its small ring to where the pixels come from."));
    ui.horizontal(|ui| {
        let k = count(n);
        if ui.add_enabled(k < MOST, egui::Button::new("ADD SPOT")).clicked() {
            // Somewhere else than the spots before, so that its rings can be told apart.
            let y = 0.3 + 0.08 * k as f32;
            let at = FIRST + k * 4;
            moved = vec![(3, (k + 1) as f32), (at, 0.45), (at + 1, y), (at + 2, 0.55), (at + 3, y)];
        }
        if ui.add_enabled(k > 0, egui::Button::new("REMOVE LAST")).clicked() {
            moved = vec![(3, (k - 1) as f32)];
        }
    });
    moved
}
