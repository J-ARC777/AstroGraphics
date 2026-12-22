//! Color Balance: lift, gamma and gain, with a color wheel each.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "COLOR BALANCE",
    group: "ADJUST",
    about: "Colors shadows, midtones and highlights with one wheel each.",
    words: "lift gamma gain wheels grade",
    params: &[
        float("lift_r", -0.25, 0.25, 0.0, 3).was(-0.5, 0.5),
        float("lift_g", -0.25, 0.25, 0.0, 3).was(-0.5, 0.5),
        float("lift_b", -0.25, 0.25, 0.0, 3).was(-0.5, 0.5),
        float("gamma_r", 0.33, 3.0, 1.0, 3).was(0.2, 5.0),
        float("gamma_g", 0.33, 3.0, 1.0, 3).was(0.2, 5.0),
        float("gamma_b", 0.33, 3.0, 1.0, 3).was(0.2, 5.0),
        float("gain_r", 0.25, 3.0, 1.0, 3).was(0.0, 4.0),
        float("gain_g", 0.25, 3.0, 1.0, 3).was(0.0, 4.0),
        float("gain_b", 0.25, 3.0, 1.0, 3).was(0.0, 4.0),
    ],
    only_color: true,
    work: Work::Pixel(Pixel { args, ..Pixel::of(CODE) }),
    panel: Some(Panel { shows_input: false, draw: panel, sliders: None }),
    ..OP
};

fn args(n: &Node, _: &At) -> Option<Vec<f32>> {
    let mut all = plain_args(n);
    let neutral = all == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];
    all[3..6].iter_mut().for_each(|g| *g = 1.0 / *g);
    (!neutral).then_some(all)
}

const CODE: &str = r"
fn pixel(v: vec3f, p: vec2u) -> vec3f {
    let g = vec3f($gamma_r, $gamma_g, $gamma_b); // one over gamma by now
    let o = v * vec3f($gain_r, $gain_g, $gain_b) + vec3f($lift_r, $lift_g, $lift_b) * (1.0 - v);
    return select(sign(o) * pow(abs(o), g), o, g == vec3f(1.0));
}
";

/// What a wheel does to its three numbers: an amount for all of them, and a push towards a color.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wheel {
    all: f32,
    push: Vec2,
}

/// Red points to the right, then counterclockwise over green to blue.
fn axis(c: usize) -> Vec2 {
    Vec2::angled(-(c as f32) * std::f32::consts::TAU / 3.0)
}

impl Wheel {
    fn from(v: [f32; 3]) -> Self {
        let all = v.iter().sum::<f32>() / 3.0;
        let push = (0..3).map(|c| axis(c) * (v[c] - all)).fold(Vec2::ZERO, |a, b| a + b) * (2.0 / 3.0);
        Self { all, push }
    }
    fn values(self) -> [f32; 3] {
        [0, 1, 2].map(|c| self.all + self.push.dot(axis(c)))
    }
}

/// Lift, gamma and gain. Drag a dot to add color, double-click to take it off.
fn panel(ui: &mut Ui, n: &Node, _: Option<&Behind>) -> Vec<(usize, f32)> {
    let mut out = vec![];
    let width = (ui.available_width() - 16.0) / 3.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (k, name) in ["SHADOWS", "MIDTONES", "HIGHLIGHTS"].into_iter().enumerate() {
            // Gamma and gain count in stops.
            let stops = k > 0;
            let v = [0, 1, 2].map(|c| n.float(k * 3 + c)).map(|v| if stops { v.max(1e-3).log2() } else { v });
            let before = Wheel::from(v);
            let mut now = before;
            let reach = if stops { 0.75 } else { 0.15 };
            let most = if stops { 1.5 } else { 0.25 };
            ui.allocate_ui(vec2(width, width + 50.0), |ui| {
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(quiet(name));
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(width), Sense::click_and_drag());
                    let (mid, radius) = (r.center(), width / 2.0 - 4.0);
                    disk(ui.painter(), mid, radius);
                    let dot = mid + now.push / reach * radius;
                    let key = egui::Id::unique(("wheel fine", k));
                    let slow = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
                    if resp.double_clicked() {
                        now.push = Vec2::ZERO;
                    } else if slow || ui.input(|i| i.modifiers.shift) {
                        // From where the dot is, at a tenth of the speed.
                        if resp.dragged_by(egui::PointerButton::Primary) {
                            let push = now.push + resp.drag_delta() / radius * reach * 0.1;
                            now.push = if push.length() > reach { push.normalized() * reach } else { push };
                        }
                    } else if resp.dragged_by(egui::PointerButton::Primary)
                        && let Some(q) = resp.interact_pointer_pos()
                    {
                        let d = (q - mid) / radius;
                        let d = if d.length() > 1.0 { d.normalized() } else { d };
                        now.push = if d.length() < 0.03 { Vec2::ZERO } else { d * reach };
                    }
                    ui.painter().line_segment([mid, dot], Stroke::new(1.0, TEXT));
                    ui.painter().circle(dot, 5.0, TEXT, Stroke::new(1.0, BG));
                    let [r, g, b] = now.values().map(|v| if stops { v.exp2() } else { v });
                    resp.on_hover_text(format!(
                        "Drag to add a color, with Shift for small steps. Double-click to take it off.\n\
                         red {r:.4}  green {g:.4}  blue {b:.4}",
                    ));
                    // The middle of the dragged colors is never quite 0, and -0.000 looks like a mistake.
                    let shown = if now.all.abs() < 5e-5 { 0.0 } else { now.all };
                    let (mut all, mut zero) = (shown, false);
                    let number = egui::DragValue::new(&mut all)
                        .speed(reach * if slow { 0.0004 } else { 0.004 })
                        .range(-most..=most)
                        .clamp_existing_to_range(false);
                    // Where there is no room for the switch, Shift still works.
                    let switch = width > 86.0;
                    let tip = if stops { "All three channels, in stops" } else { "All three channels" };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        ui.spacing_mut().button_padding.x = 4.0;
                        let number = number.fixed_decimals(3 + slow as usize);
                        let n = ui
                            .add_sized(vec2(if switch { width - 32.0 } else { width }, 20.0), number)
                            .on_hover_text(tip);
                        if n.double_clicked() {
                            ui.memory_mut(|m| m.surrender_focus(n.id));
                            zero = true;
                        }
                        if switch {
                            fine(ui, key);
                        }
                    });
                    if zero {
                        now.all = 0.0;
                    } else if all != shown {
                        now.all = all;
                    }
                });
            });
            if now != before {
                let v = now.values().map(|v| if stops { v.exp2() } else { v });
                out.extend((0..3).map(|c| (k * 3 + c, v[c])));
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheels_keep_all_three_numbers() {
        for v in [[0.0, 0.0, 0.0], [0.3, -0.1, 0.2], [-0.5, 0.4, 0.4]] {
            let back = Wheel::from(v).values();
            assert!(v.iter().zip(back).all(|(a, b)| (a - b).abs() < 1e-6), "{v:?} became {back:?}");
        }
        // Towards red: more red, less of the others.
        let [r, g, b] = Wheel { all: 0.0, push: vec2(0.2, 0.0) }.values();
        assert!(r > 0.19 && g < 0.0 && (g - b).abs() < 1e-6);
    }
}
