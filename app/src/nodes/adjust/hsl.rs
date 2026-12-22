//! HSL: hue, saturation and lightness of all colors, and of regions of the hue circle.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "HSL",
    group: "ADJUST",
    about: "Changes hue, saturation and lightness, of all colors or of one group of them.",
    words: "hue saturation lightness color selective region red green blue",
    params: PARAMS,
    work: Work::Pixel(Pixel { names: &["cos", "sin", "saturation", "gain", "count"], args, code: CODE }),
    panel: Some(Panel { shows_input: false, draw: panel, sliders: Some(sliders) }),
    old: Some((1, |p| p)), // the regions are new
    ..OP
};

/// The numbers of one region: three changes, and the four hues where it begins, is full, and ends.
macro_rules! params {
    ($($name:literal $from:literal $start:literal $end:literal $to:literal)*) => {
        const PARAMS: &[Param] = &[
            float("hue", -180.0, 180.0, 0.0, 1).shift(None),
            float("saturation", -1.0, 1.0, 0.0, 2),
            float("lightness", -1.5, 1.5, 0.0, 2).was(-2.0, 2.0),
            $(
                float(concat!($name, "_hue"), -45.0, 45.0, 0.0, 1).shift(Some(4)), // start and end of the region
                float(concat!($name, "_saturation"), -1.0, 1.0, 0.0, 2),
                float(concat!($name, "_lightness"), -1.5, 1.5, 0.0, 2),
                float(concat!($name, "_fade_in"), 0.0, 360.0, $from, 1),
                float(concat!($name, "_start"), 0.0, 360.0, $start, 1),
                float(concat!($name, "_end"), 0.0, 360.0, $end, 1),
                float(concat!($name, "_fade_out"), 0.0, 360.0, $to, 1),
            )*
        ];
        const REGIONS: &[&str] = &[$($name),*];
    };
}
// Each one fades out while the next fades in, so together they cover every hue once.
params! {
    "red" 326.0 349.0 7.5 22.5
    "orange" 7.5 22.5 37.5 52.5
    "yellow" 37.5 52.5 75.0 105.0
    "green" 75.0 105.0 135.0 165.0
    "aqua" 135.0 165.0 195.0 225.0
    "blue" 195.0 225.0 247.5 262.5
    "purple" 247.5 262.5 281.0 304.0
    "magenta" 281.0 304.0 326.0 349.0
}

/// Where the numbers of a region are.
fn at(region: usize) -> usize {
    3 + region * 7
}

/// A region of the hue circle: where it starts to count, and how far from there it is full, stays full, and
/// ends. In turns.
#[derive(Clone, Copy)]
struct Region {
    from: f32,
    up: f32,
    down: f32,
    to: f32,
}

impl Region {
    fn of(n: &Node, region: usize) -> Self {
        let h = [3, 4, 5, 6].map(|i| n.float(at(region) + i) / 360.0);
        let past = |v: f32| (v - h[0]).rem_euclid(1.0);
        let to = past(h[3]);
        let up = past(h[1]).min(to);
        Self { from: h[0], up, down: past(h[2]).clamp(up, to), to }
    }
    /// How much a hue belongs to it, as `hsl_part` in the shader.
    fn part(self, h: f32) -> f32 {
        let x = (h - self.from).rem_euclid(1.0);
        let w = if x < self.up {
            x / self.up
        } else if x <= self.down {
            1.0
        } else if x < self.to {
            (self.to - x) / (self.to - self.down)
        } else {
            0.0
        };
        w * w * (3.0 - 2.0 * w)
    }
}

/// The turn, saturation and gain for all, how many regions change something, and those.
fn args(n: &Node, _: &At) -> Option<Vec<f32>> {
    let a = n.float(0).to_radians();
    let mut args = vec![a.cos(), a.sin(), 1.0 + n.float(1), n.float(2).exp2(), 0.0];
    for r in 0..REGIONS.len() {
        let [h, s, l] = [0, 1, 2].map(|i| n.float(at(r) + i));
        if [h, s, l] != [0.0; 3] {
            let Region { from, up, down, to } = Region::of(n, r);
            args.extend([from, up, down, to, h.to_radians(), s, l]);
            args[4] += 1.0;
        }
    }
    let idle = args[4] == 0.0 && (0..3).all(|i| n.float(i) == 0.0);
    (!idle).then_some(args)
}

const CODE: &str = r"
fn hsl_part(h: f32, at: u32) -> f32 {
    let x = fract(h - arg(at) + 1.0);
    var w = 0.0;
    if (x < arg(at + 1u)) { w = x / arg(at + 1u); }
    else if (x <= arg(at + 2u)) { w = 1.0; }
    else if (x < arg(at + 3u)) { w = (arg(at + 3u) - x) / (arg(at + 3u) - arg(at + 2u)); }
    return w * w * (3.0 - 2.0 * w);
}
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    if (!is_color()) { return v * $gain; }
    var turn = vec2f($cos, $sin);
    var saturation = $saturation;
    var gain = $gain;
    let count = u32($count);
    if (count > 0u) {
        // Every region looks at the hue that came in, so their order does not matter.
        let h = hue_of(v);
        var sum = vec3f(0.0);
        for (var i = 0u; i < count; i++) {
            let at = 5u + 7u * i;
            sum += hsl_part(h.x, at) * vec3f(arg(at + 4u), arg(at + 5u), arg(at + 6u));
        }
        // The hue of a pixel that is nearly grey is noise.
        sum *= smoothstep(0.02, 0.12, h.y);
        let c = vec2f(cos(sum.x), sin(sum.x));
        turn = vec2f(turn.x * c.x - turn.y * c.y, turn.x * c.y + turn.y * c.x);
        saturation *= max(1.0 + sum.y, 0.0);
        gain *= exp2(sum.z);
    }
    return recolor(v, turn, saturation) * gain;
}
";

/// Which region the properties show. 0 is all colors.
fn chosen(ui: &Ui) -> usize {
    ui.data(|d| d.get_temp(egui::Id::unique("hsl region"))).unwrap_or(0)
}

/// The sliders of the chosen region.
fn sliders(ui: &Ui, _: &Node) -> std::ops::Range<usize> {
    match chosen(ui) {
        0 => 0..3,
        r => at(r - 1)..at(r),
    }
}

fn panel(ui: &mut Ui, n: &Node, _: Option<&Behind>) -> Vec<(usize, f32)> {
    let now = chosen(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.spacing_mut().button_padding.x = 7.0;
        for r in 0..=REGIONS.len() {
            let first = if r == 0 { 0 } else { at(r - 1) };
            let mark = if (first..first + 3).any(|i| n.float(i) != 0.0) { "*" } else { " " }; // the buttons must not move
            let name = if r == 0 { "all" } else { REGIONS[r - 1] };
            if toggle(ui, now == r, &format!("{}{mark}", name.to_uppercase())).clicked() {
                ui.data_mut(|d| d.insert_temp(egui::Id::unique("hsl region"), r));
            }
        }
    });
    // What comes in below, what goes out above, and between them how much of each hue is meant.
    let a = Area::new(ui, 0.36, 1.0);
    let regions: Vec<_> = (0..REGIONS.len()).map(|r| (r, Region::of(n, r))).collect();
    let after = |h: f32| {
        let sum = |i: usize| regions.iter().map(|(r, g)| g.part(h) * n.float(at(*r) + i)).sum::<f32>();
        let s = (1.0 + n.float(1)) * (1.0 + sum(1)).max(0.0);
        [h + (n.float(0) + sum(0)) / 360.0, s, (n.float(2) + sum(2)).exp2()]
    };
    a.hues(0.0, 0.12, &|h| [h, 1.0, 1.0]);
    a.hues(0.88, 1.0, &after);
    let Some(r) = now.checked_sub(1) else { return vec![] };
    let (low, tall) = (0.16, 0.68);
    a.curve(&|h| low + tall * regions[r].1.part(h));
    let spots: Vec<_> = (["fade in", "start", "end", "fade out"].into_iter().enumerate())
        .map(|(i, name)| ([n.float(at(r) + 3 + i) / 360.0, if i % 3 == 0 { low } else { low + tall }], name))
        .collect();
    a.handles(ui, &spots).map_or(vec![], |(i, [h, _])| {
        // Handles keep their order around the circle, at least a degree apart.
        let g = regions[r].1;
        let places = [0.0, g.up, g.down, g.to];
        let gap = 1.0 / 360.0;
        let before = if i == 0 { g.to - 1.0 } else { places[i - 1] };
        let next = if i == 3 { 1.0 } else { places[i + 1] };
        // The way from the old place that is shorter around the circle.
        let x = (h - g.from - places[i] + 0.5).rem_euclid(1.0) - 0.5 + places[i];
        let x = x.clamp(before + gap, (next - gap).max(before + gap));
        vec![(at(r) + 3 + i, (g.from + x).rem_euclid(1.0) * 360.0)]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_cover_every_hue_once() {
        let n = Node::new(Kind::Hsl, String::new(), Default::default());
        for h in 0..720 {
            let sum: f32 = (0..REGIONS.len()).map(|r| Region::of(&n, r).part(h as f32 / 720.0)).sum();
            assert!((sum - 1.0).abs() < 1e-4, "{sum} at {}", h as f32 / 2.0);
        }
        let part = |r: usize, h: f32| Region::of(&n, r).part(h / 360.0);
        assert!([0.0, 359.0, 5.0].iter().all(|h| part(0, *h) == 1.0) && part(0, 180.0) == 0.0);
        assert!(part(5, 235.0) == 1.0 && part(5, 120.0) == 0.0);
    }
}
