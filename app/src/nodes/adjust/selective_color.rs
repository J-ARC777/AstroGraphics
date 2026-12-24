//! Selective Color: more or less cyan, magenta, yellow and black in each group of colors.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "SELECTIVE COLOR",
    group: "ADJUST",
    about: "Adds or takes away cyan, magenta, yellow and black in one group of colors at a time: reds to \
            magentas, and whites, neutrals and blacks. The other colors stay.",
    words: "cmyk color range print correct",
    params: PARAMS,
    only_color: true,
    work: Work::Pixel(Pixel {
        args: |n, _| Some(plain_args(n)).filter(|a| a.iter().any(|v| *v != 0.0)),
        ..Pixel::of(CODE)
    }),
    panel: Some(Panel { shows_input: false, draw: panel, sliders: Some(sliders) }),
    ..OP
};

const GROUPS: [&str; 9] = ["reds", "yellows", "greens", "cyans", "blues", "magentas", "whites", "neutrals", "blacks"];

macro_rules! params {
    ($($g:literal)*) => {
        const PARAMS: &[Param] = &[$(
            float(concat!($g, "_cyan"), -1.0, 1.0, 0.0, 2).ends(0xd06a5e, 0x5eb0b8),
            float(concat!($g, "_magenta"), -1.0, 1.0, 0.0, 2).ends(0x6fae6a, 0xc070b8),
            float(concat!($g, "_yellow"), -1.0, 1.0, 0.0, 2).ends(0x6c93d8, 0xc8b450),
            float(concat!($g, "_black"), -1.0, 1.0, 0.0, 2).ends(0xd8d8d8, 0x101010),
        )*];
    };
}
params! { "reds" "yellows" "greens" "cyans" "blues" "magentas" "whites" "neutrals" "blacks" }

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let c = clamp(v, vec3f(0.0), vec3f(1.0));
    let r = c.x;
    let g = c.y;
    let b = c.z;
    let high = max(r, max(g, b));
    let low = min(r, min(g, b));
    // How much of each group a pixel has: the part of its color that belongs there.
    var w: array<f32, 9>;
    w[0] = max(r - max(g, b), 0.0);
    w[1] = max(min(r, g) - b, 0.0);
    w[2] = max(g - max(r, b), 0.0);
    w[3] = max(min(g, b) - r, 0.0);
    w[4] = max(b - max(r, g), 0.0);
    w[5] = max(min(r, b) - g, 0.0);
    w[6] = clamp(low * 2.0 - 1.0, 0.0, 1.0);
    w[8] = clamp(1.0 - high * 2.0, 0.0, 1.0);
    w[7] = (1.0 - (high - low)) * (1.0 - w[6] - w[8]);
    var o = v;
    for (var k = 0u; k < 9u; k++) {
        let a = vec4f(arg(k * 4u), arg(k * 4u + 1u), arg(k * 4u + 2u), arg(k * 4u + 3u));
        // Cyan takes red, magenta green, yellow blue; black takes all three.
        o -= w[k] * (a.xyz + a.w);
    }
    return o;
}
";

fn chosen(ui: &Ui) -> usize {
    ui.data(|d| d.get_temp(egui::Id::unique("selective color group"))).unwrap_or(0)
}

fn sliders(ui: &Ui, _: &Node) -> std::ops::Range<usize> {
    let g = chosen(ui);
    g * 4..g * 4 + 4
}

fn panel(ui: &mut Ui, n: &Node, _: Option<&Behind>) -> Vec<(usize, f32)> {
    let now = chosen(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (g, name) in GROUPS.iter().enumerate() {
            // A mark on groups that change something; the buttons must not move.
            let mark = if (g * 4..g * 4 + 4).any(|i| n.float(i) != 0.0) { "*" } else { " " };
            if toggle(ui, now == g, &format!("{}{mark}", name.to_uppercase())).clicked() {
                ui.data_mut(|d| d.insert_temp(egui::Id::unique("selective color group"), g));
            }
        }
    });
    vec![]
}
