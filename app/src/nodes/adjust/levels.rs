//! Levels: black, gamma, white, and the range to put out. Once for all channels, then once for each.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "LEVELS",
    group: "ADJUST",
    about: "Sets black, white and middle brightness, and the range to put out, for all channels and for each.",
    words: "histogram gamma contrast channel cast",
    params: PARAMS,
    work: Work::Pixel(Pixel { args, ..Pixel::of(CODE) }),
    panel: Some(Panel { shows_input: true, draw: panel, sliders: Some(sliders) }),
    ..OP
};

/// How many numbers a channel has.
const EACH: usize = 5;

macro_rules! params {
    ($($channel:literal)*) => {
        const PARAMS: &[Param] = &[$(
            float(concat!($channel, "black"), 0.0, 1.0, 0.0, 4),
            float(concat!($channel, "gamma"), 0.25, 4.0, 1.0, 2).was(0.1, 5.0),
            float(concat!($channel, "white"), 0.0, 1.0, 1.0, 4),
            float(concat!($channel, "out_black"), 0.0, 1.0, 0.0, 3),
            float(concat!($channel, "out_white"), 0.0, 1.0, 1.0, 3),
        )*];
    };
}
params! { "" "red_" "green_" "blue_" }

/// Black, gamma, white, and the ends to put out.
fn of(n: &Node, channel: usize) -> [f32; EACH] {
    std::array::from_fn(|i| n.float(channel * EACH + i))
}

const PLAIN: [f32; EACH] = [0.0, 1.0, 1.0, 0.0, 1.0];

/// How many sets there are, 1 or 4, and then each as the shader wants it.
fn args(n: &Node, _: &At) -> Option<Vec<f32>> {
    let sets = [0, 1, 2, 3].map(|c| of(n, c));
    let used = sets.iter().rposition(|s| *s != PLAIN)?;
    let count = if used == 0 { 1 } else { 4 };
    let set = |[black, gamma, white, low, high]: &[f32; EACH]| {
        [*black, 1.0 / (white - black).max(1e-6), 1.0 / gamma, *low, high - low]
    };
    Some([count as f32].into_iter().chain(sets[..count].iter().flat_map(set)).collect())
}

const CODE: &str = r"
fn levels_of(v: vec3f, at: u32) -> vec3f {
    var o = (v - arg(at)) * arg(at + 1u);
    let power = arg(at + 2u);
    if (power != 1.0) { o = sign(o) * pow(abs(o), vec3f(power)); }
    return o * arg(at + 4u) + arg(at + 3u);
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let o = levels_of(v, 1u);
    if (arg(0u) == 1.0 || !is_color()) { return o; }
    return vec3f(levels_of(o, 6u).x, levels_of(o, 11u).y, levels_of(o, 16u).z);
}
";

fn sliders(ui: &Ui, _: &Node) -> std::ops::Range<usize> {
    let c = channel(ui);
    c * EACH..(c + 1) * EACH
}

fn curve(s: [f32; EACH]) -> impl Fn(f32) -> f32 {
    let [black, gamma, white, low, high] = s;
    move |x| {
        let x = (x - black) / (white - black).max(1e-6);
        x.signum() * x.abs().powf(1.0 / gamma) * (high - low) + low
    }
}

fn panel(ui: &mut Ui, n: &Node, behind: Option<&Behind>) -> Vec<(usize, f32)> {
    let changed = [0, 1, 2, 3].map(|c| of(n, c) != PLAIN);
    let now = channels(ui, changed, behind);
    let sets = [0, 1, 2, 3].map(|c| curve(of(n, c)));
    let live = |c: usize, v| if c == 0 { sets[0](v) } else { sets[c](sets[0](v)) };
    let a = Area::tone(ui, n, behind, now, Live::Each(&live));
    for c in (0..4).filter(|c| *c != now && changed[*c]) {
        a.faint(&curve(of(n, c)), c);
    }
    let f = curve(of(n, now));
    a.curve(&f);
    a.readout(&f);
    let [black, gamma, white, low, high] = of(n, now);
    let first = now * EACH;
    let mid = black + 0.5f32.powf(gamma) * (white - black);
    let spots = [([mid, (low + high) / 2.0], "gamma"), ([black, low], "black"), ([white, high], "white")];
    let mut moved = match a.handles(ui, &spots) {
        Some((0, [x, _])) => {
            let x = ((x - black) / (white - black).max(1e-6)).clamp(1e-4, 0.9999);
            vec![(first + 1, x.ln() / 0.5f32.ln())]
        }
        Some((1, [x, y])) => vec![(first, x.min(white - GAP)), (first + 3, snap(y))],
        Some((_, [x, y])) => vec![(first + 2, x.max(black + GAP)), (first + 4, snap(y))],
        None => vec![],
    };
    ui.horizontal_wrapped(|ui| {
        for (label, on, range) in
            [("RESET CHANNEL", changed[now], first..first + EACH), ("RESET ALL", changed.contains(&true), 0..4 * EACH)]
        {
            if ui.add_enabled(on, egui::Button::new(label)).clicked() {
                moved = reset(ui, range);
            }
        }
    });
    moved
}
