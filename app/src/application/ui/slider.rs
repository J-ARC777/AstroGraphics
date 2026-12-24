//! The slider that all numbers share. Pressing next to the knob brings it there; grabbing the knob moves it
//! from where it is. Fine control spreads a tenth of the range over the whole slider, around the value.
//! A double-click on the name, the slider or the number brings the default back.
use egui::{Align2, Button, CornerRadius, CursorIcon, DragValue, Id, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use egui::{pos2, vec2};

use egui::{Color32, Mesh};

use crate::application::params::Scale;
use crate::application::ui::theme::*;

/// What a number may be.
#[derive(Clone, Copy)]
pub struct Slide {
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub decimals: usize,
    pub scale: Scale,
    pub bar: Bar,
    /// What it does, or nothing.
    pub tip: &'static str,
}

/// The colors along a slider.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Bar {
    None,
    /// The hue of the value plus this many degrees.
    Hue(f32),
    /// From one color through grey to the other.
    Ends(Color32, Color32),
}

impl Bar {
    fn at(self, value: f32, place: f32) -> Option<Color32> {
        match self {
            Bar::None => None,
            // As pale and dark as the plots, so that it does not shout.
            Bar::Hue(by) => Some(egui::ecolor::Hsva::new(((value + by) / 360.0).rem_euclid(1.0), 0.7, 0.8, 1.0).into()),
            Bar::Ends(a, b) => {
                let grey = Color32::from_gray(96);
                Some(if place < 0.5 {
                    a.lerp_to_gamma(grey, place * 2.0)
                } else {
                    grey.lerp_to_gamma(b, place * 2.0 - 1.0)
                })
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Change {
    To(f32),
    /// Back to the default.
    Reset,
}

/// How much of the range fine control shows.
const FINE: f32 = 0.1;

/// A press that is still down.
#[derive(Clone, Copy)]
struct Held {
    /// The part of the range that the slider shows until the button is up.
    sight: [f32; 2],
    /// Place of the value when it was grabbed, and of the mouse, in points.
    from: f32,
    mouse: f32,
}

impl Slide {
    /// Few whole numbers need no fine control.
    fn can_be_fine(&self) -> bool {
        self.decimals > 0 || self.max - self.min > 60.0
    }
    /// How many decimals to show. More than 8 digits in all would say nothing, and take the room of the slider.
    fn shown(&self, fine: bool) -> usize {
        let whole = self.min.abs().max(self.max.abs()).max(1.0).log10() as usize + 1;
        (self.decimals + fine as usize).min(8usize.saturating_sub(whole))
    }
    fn place(&self, v: f32) -> f32 {
        self.scale.place(v, self.min, self.max)
    }
    /// The value at a place, without digits that say nothing.
    fn value(&self, place: f32, fine: bool) -> f32 {
        let v = self.scale.value(place.clamp(0.0, 1.0), self.min, self.max);
        round(v, self.decimals + fine as usize).clamp(self.min, self.max)
    }
    /// The part of the range around a place that fine control shows.
    fn window(&self, place: f32) -> [f32; 2] {
        let low = (place - FINE / 2.0).clamp(0.0, 1.0 - FINE);
        [low, low + FINE]
    }
}

fn round(v: f32, decimals: usize) -> f32 {
    let k = 10f64.powi(decimals as i32);
    ((v as f64 * k).round() / k) as f32
}

/// A small switch for fine control. The state belongs to the window, not to the graph.
pub fn fine(ui: &mut Ui, key: Id) -> bool {
    let mut on = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    let text = RichText::new("F").font(regular(11.0));
    let button = if on { Button::new(text.color(BG)).fill(TEXT) } else { Button::new(text.color(QUIET)) };
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(3.0, 1.0);
        ui.spacing_mut().interact_size.y = 18.0;
        let tip = "Fine control: a tenth of the range, around the value. Shift while dragging does the same once.";
        if ui.add(button).on_hover_text(tip).clicked() {
            on ^= true;
            ui.data_mut(|d| d.insert_temp(key, on));
        }
    });
    on
}

/// A name, a slider, a number, and the switch for fine control. `key` tells the sliders apart.
pub fn slider(ui: &mut Ui, key: Id, name: &str, v: f32, s: Slide) -> Option<Change> {
    ui.horizontal(|ui| {
        let mut change = None;
        let changed = v != s.default;
        let text = quiet(name).color(if changed { TEXT } else { QUIET });
        let label = ui.add(egui::Label::new(text).selectable(false).sense(Sense::click()));
        let back = format!("Double-click: back to {}", round(s.default, s.decimals.max(4)));
        let tip = if s.tip.is_empty() { back } else { format!("{}\n{back}", s.tip) };
        if label.on_hover_text(&tip).double_clicked() {
            change = Some(Change::Reset);
        }
        let key = key.with("fine");
        let fine_on = s.can_be_fine() && ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
        // Room for the longest number, so that the row keeps its width while one drags.
        let decimals = s.shown(fine_on);
        let font = egui::TextStyle::Button.resolve(ui.style());
        let wide = |v: f32| ui.painter().layout_no_wrap(format!("{v:.decimals$}"), font.clone(), TEXT).size().x;
        let number = [s.min, s.max, v].map(wide).into_iter().fold(0.0, f32::max).ceil();
        let number = (number + 2.0 * ui.spacing().button_padding.x + 2.0).max(ui.spacing().interact_size.x);
        let gap = ui.spacing().item_spacing.x;
        let left = ui.available_width() - number - gap;
        // Where there is no room for the switch, Shift still works.
        let room = 18.0 + gap;
        let switch = s.can_be_fine() && left - room > 60.0;
        let width = (left - if switch { room } else { 0.0 }).max(20.0);
        change = change.or(rail(ui, width, v, s, fine_on));
        let mut n = v;
        ui.spacing_mut().interact_size.x = number;
        let number = DragValue::new(&mut n).range(s.min..=s.max).clamp_existing_to_range(false);
        let speed = match s.scale {
            Scale::Even => (s.max - s.min) / 2000.0,
            Scale::Dark => ((s.max - s.min) / 2000.0).min(v.abs() * 0.01 + 1e-4),
            Scale::Wide => v * 0.01 + 0.01,
            Scale::Factor => v * 0.001,
            Scale::Hue => (s.max - s.min) / 2000.0,
        };
        let speed = if fine_on { speed * FINE } else { speed };
        let r = ui.add(number.speed(speed).fixed_decimals(decimals).update_while_editing(false));
        if r.double_clicked() {
            ui.memory_mut(|m| m.surrender_focus(r.id));
            change = Some(Change::Reset);
        } else if n != v {
            change = Some(Change::To(n));
        }
        if switch {
            fine(ui, key);
        }
        change.filter(|c| *c != Change::Reset || changed)
    })
    .inner
}

/// The slider by itself.
pub fn rail(ui: &mut Ui, width: f32, v: f32, s: Slide, fine: bool) -> Option<Change> {
    let height = ui.spacing().interact_size.y;
    let (r, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
    let knob = vec2(14.0_f32.min(height - 2.0), 18.0_f32.min(height - 2.0));
    let (left, long) = (r.left() + knob.x / 2.0, r.width() - knob.x);
    let state = resp.id.with("held");
    let here = s.place(v);
    let held = ui.data(|d| d.get_temp::<Option<Held>>(state)).flatten();
    let shift = ui.input(|i| i.modifiers.shift);
    let sight_of = |fine: bool| if fine { s.window(here) } else { [0.0, 1.0] };
    let mut sight = held.map_or(sight_of(fine), |h| h.sight);
    let at = |place: f32, [a, b]: [f32; 2]| left + long * ((place - a) / (b - a)).clamp(0.0, 1.0);

    let mut change = None;
    let mut now = None;
    if resp.double_clicked() {
        change = Some(Change::Reset);
    }
    let down = resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
    if let Some(q) = resp.interact_pointer_pos().filter(|_| down) {
        let h = held.unwrap_or_else(|| {
            let on_knob = (q.x - at(here, sight)).abs() <= knob.x / 2.0 + 2.0;
            if shift && !fine && s.can_be_fine() {
                // The knob must not jump, so the mouse counts from here.
                Held { sight: s.window(here), from: here, mouse: q.x }
            } else if on_knob {
                Held { sight, from: here, mouse: q.x }
            } else {
                let place = sight[0] + (sight[1] - sight[0]) * ((q.x - left) / long).clamp(0.0, 1.0);
                Held { sight, from: place, mouse: q.x }
            }
        });
        sight = h.sight;
        now = Some(h);
        let moved = h.from + (q.x - h.mouse) / long * (sight[1] - sight[0]);
        let to = s.value(moved.clamp(sight[0], sight[1]), sight != [0.0, 1.0]);
        // Grabbing the knob alone changes nothing, not even digits that do not show.
        if (moved != here || held.is_some() && q.x != h.mouse) && to != v {
            change = Some(Change::To(to));
        }
    }
    if now.is_some() || held.is_some() {
        ui.data_mut(|d| d.insert_temp(state, now));
    }

    let p = ui.painter();
    let is_fine = sight != [0.0, 1.0];
    let shown = if let Some(Change::To(v)) = change { s.place(v) } else { here };
    let mid = if is_fine && height > 20.0 { r.center().y - 3.0 } else { r.center().y };
    let line = Rect::from_min_max(pos2(r.left(), mid - 4.0), pos2(r.right(), mid + 4.0));
    let x = at(shown, sight);
    p.rect_filled(line, 2.0, RAISED);
    if s.bar != Bar::None {
        // The colors where they are on the slider, also of the part that fine control shows.
        let mut mesh = Mesh::default();
        let steps = (long / 3.0).ceil().max(2.0) as u32;
        for k in 0..=steps {
            let f = k as f32 / steps as f32;
            let place = sight[0] + (sight[1] - sight[0]) * f;
            let color = s.bar.at(s.scale.value(place, s.min, s.max), place).unwrap_or(RAISED);
            let x = if k == 0 {
                line.left()
            } else if k == steps {
                line.right()
            } else {
                left + long * f
            };
            mesh.colored_vertex(pos2(x, line.top() + 1.0), color);
            mesh.colored_vertex(pos2(x, line.bottom() - 1.0), color);
            if k > 0 {
                let i = k * 2;
                mesh.add_triangle(i - 2, i - 1, i);
                mesh.add_triangle(i - 1, i, i + 1);
            }
        }
        p.add(mesh);
    } else if is_fine {
        // Only a part of the range is in sight, so a bar from its start would say something wrong.
        p.hline(line.x_range(), mid, Stroke::new(2.0, BORDER_STRONG));
        if height > 20.0 {
            for (place, x, align) in
                [(sight[0], r.left(), Align2::LEFT_BOTTOM), (sight[1], r.right(), Align2::RIGHT_BOTTOM)]
            {
                let text = format!("{}", round(s.scale.value(place, s.min, s.max), s.decimals + 1));
                p.text(pos2(x, r.bottom() + 5.0), align, text, regular(9.5), QUIET);
            }
        }
    } else {
        p.rect_filled(line.with_max_x(x), 2.0, TEXT);
    }
    let hot = resp.hovered() || now.is_some();
    let grip = Rect::from_center_size(pos2(x, mid), vec2(knob.x, if is_fine { knob.y.min(15.0) } else { knob.y }));
    let edge = Stroke::new(1.0, if hot { TEXT } else { TEXT.gamma_multiply(0.85) });
    p.rect(grip, CornerRadius::same(3), if hot { CHIP } else { RAISED }, edge, StrokeKind::Inside);
    if hot {
        ui.set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    change
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Slide =
        Slide { min: -5.0, max: 5.0, default: 0.0, decimals: 2, scale: Scale::Even, bar: Bar::None, tip: "" };

    /// Runs frames of input over a slider that fills the top of the window. Returns its value after each.
    fn play(start: f32, s: Slide, fine: bool, steps: &[(f32, bool, bool)]) -> Vec<f32> {
        let ctx = egui::Context::default();
        let (mut v, mut out, mut was, mut time) = (start, vec![], false, 0.0);
        for (x, down, shift) in steps.iter().copied().chain([(-50.0, false, false)]) {
            let pos = pos2(x, 10.0);
            let modifiers = egui::Modifiers { shift, ..Default::default() };
            let mut events = vec![egui::Event::ModifiersChanged(modifiers), egui::Event::PointerMoved(pos)];
            if down != was {
                let button = egui::PointerButton::Primary;
                events.push(egui::Event::PointerButton { pos, button, pressed: down, modifiers });
            }
            was = down;
            time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 100.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let _ = ctx.run_ui(input, |ui| {
                ui.set_width(214.0);
                match rail(ui, 214.0, v, s, fine) {
                    Some(Change::To(n)) => v = n,
                    Some(Change::Reset) => v = s.default,
                    None => {}
                }
            });
            out.push(v);
        }
        out
    }
    /// The middle of the knob at a place. The knob is 14 wide and travels 200.
    fn x(place: f32) -> f32 {
        7.0 + 200.0 * place
    }

    #[test]
    fn the_knob_moves_from_where_it_is() {
        let v =
            play(1.0, S, false, &[(x(0.6), false, false), (x(0.6) + 5.0, true, false), (x(0.6) + 5.0, true, false)]);
        assert!(v.iter().all(|v| *v == 1.0), "a press on the knob changed it: {v:?}");
        let v = play(
            1.0,
            S,
            false,
            &[(x(0.6) + 5.0, false, false), (x(0.6) + 5.0, true, false), (x(0.7) + 5.0, true, false)],
        );
        assert!((v[2] - 2.0).abs() < 1e-6, "{v:?}");
        // A press beside it brings it there.
        let v = play(1.0, S, false, &[(x(0.2), false, false), (x(0.2), true, false)]);
        assert!((v[1] + 3.0).abs() < 1e-6, "{v:?}");
        // A value from an old project lies outside until somebody moves it.
        assert!(play(-9.5, S, false, &[(x(0.5), false, false)]).iter().all(|v| *v == -9.5));
    }

    #[test]
    fn fine_control_covers_a_tenth() {
        let steps = [(x(0.6), false, true), (x(0.6), true, true), (x(0.8), true, true), (x(0.8), false, true)];
        let v = play(1.0, S, false, &steps);
        assert!((v[2] - 1.2).abs() < 1e-6, "with shift, a fifth of the slider is a fiftieth of the range: {v:?}");
        let v = play(1.0, S, true, &[(x(0.5), false, false), (x(0.5), true, false), (x(1.0), true, false)]);
        assert!((v[2] - 1.5).abs() < 1e-6, "{v:?}");
        // At the end of the range the window stops.
        assert_eq!(S.window(1.0), [0.9, 1.0]);
    }

    #[test]
    fn a_number_never_makes_the_row_wider() {
        let ranges = [
            Slide { min: -100.0, max: 100.0, decimals: 4, ..S },
            Slide { min: -1000.0, max: 1000.0, decimals: 0, ..S },
            Slide { min: -1e6, max: 1e6, decimals: 4, ..S },
            Slide { min: 3.0, max: 3.0, ..S },
        ];
        let ctx = egui::Context::default();
        crate::application::ui::theme::apply(&ctx);
        for s in ranges {
            for (room, fine) in [(230.0, false), (230.0, true), (400.0, false), (400.0, true)] {
                let mut seen = vec![];
                for v in [s.min, s.min + 0.1 * (s.max - s.min), s.max] {
                    for _ in 0..2 {
                        let _ = ctx.run_ui(Default::default(), |ui| {
                            ui.set_max_width(room);
                            let key = Id::unique("test");
                            ui.data_mut(|d| d.insert_temp(key.with("fine"), fine));
                            let r = ui.scope(|ui| slider(ui, key, "value     ", v, s)).response.rect;
                            seen.push(r.width());
                        });
                    }
                }
                assert!(seen.iter().all(|w| *w <= room + 0.5 && (w - seen[1]).abs() < 0.5), "{room} {seen:?}");
            }
        }
    }

    #[test]
    fn a_drag_past_an_end_stops_there() {
        for s in
            [S, Slide { min: -100.0, max: 100.0, decimals: 4, ..S }, Slide { min: 0.0, max: 9.0, decimals: 0, ..S }]
        {
            let steps = [(0.5, false), (0.5, true), (1.0, true), (3.0, true), (-2.0, true), (0.0, true), (0.5, true)];
            let v = play((s.min + s.max) / 2.0, s, false, &steps.map(|(place, down)| (x(place), down, false)));
            assert_eq!(v[2..6], [s.max, s.max, s.min, s.min], "the whole range from the start, and no more: {v:?}");
            assert!((v[6] - (s.min + s.max) / 2.0).abs() <= 0.5, "{v:?}");
        }
    }

    #[test]
    fn a_double_click_resets() {
        let at = x(0.6);
        let press = [(at, false, false), (at, true, false), (at, false, false), (at, true, false), (at, false, false)];
        assert_eq!(*play(1.0, S, false, &press).last().unwrap(), 0.0);
    }

    #[test]
    fn places_and_values_agree() {
        for scale in [Scale::Even, Scale::Dark, Scale::Wide] {
            for i in 0..=20 {
                let t = i as f32 / 20.0;
                let v = scale.value(t, 0.0, 50.0);
                assert!((scale.place(v, 0.0, 50.0) - t).abs() < 1e-4, "{scale:?} {t} {v}");
            }
        }
    }

    #[test]
    fn a_factor_of_one_is_in_the_middle() {
        let place = |v: f32| Scale::Factor.place(v, 0.5, 2.0);
        for (v, t) in [(0.5, 0.0), (0.5f32.sqrt(), 0.25), (1.0, 0.5), (2f32.sqrt(), 0.75), (2.0, 1.0), (4.0, 1.0)] {
            assert!((place(v) - t).abs() < 1e-6, "{v}");
            assert!((Scale::Factor.value(t, 0.5, 2.0) - v.min(2.0)).abs() < 1e-6, "{v}");
        }
        let s = Slide { min: 0.5, max: 2.0, default: 1.0, decimals: 3, scale: Scale::Factor, ..S };
        assert_eq!(s.value(0.5, false), 1.0);
    }

    #[test]
    fn black_points_have_most_of_their_slider_near_zero() {
        use crate::nodes::Kind;
        for (kind, name) in [(Kind::Mtf, "shadows"), (Kind::Ghs, "shadows"), (Kind::Ghs, "symmetry")] {
            let p = kind.params().iter().find(|p| p.name == name).unwrap();
            let crate::application::params::ParamKind::Float { min, max, scale, .. } = p.kind else {
                panic!("{name} is no slider")
            };
            // On a track of 150 points: linear data has its black below 0.01.
            assert!(scale.place(0.01, min, max) * 150.0 > 45.0, "{kind:?} {name}");
        }
    }

    #[test]
    fn a_hue_slider_has_red_in_the_middle_and_cyan_at_the_ends() {
        let s = Scale::Hue;
        assert_eq!([0.0, 90.0, 180.0, 270.0].map(|v| s.place(v, 0.0, 360.0)), [0.5, 0.75, 0.0, 0.25]);
        assert_eq!([0.0, 0.25, 0.5, 0.75, 1.0].map(|t| s.value(t, 0.0, 360.0)), [180.0, 270.0, 0.0, 90.0, 180.0]);
        // Fine control around red goes on across 0.
        let h = Slide { min: 0.0, max: 360.0, default: 0.0, decimals: 0, scale: s, bar: Bar::Hue(0.0), tip: "" };
        let [a, b] = h.window(h.place(0.0));
        assert_eq!([h.value(a, true), h.value(0.5, true), h.value(b, true)], [342.0, 0.0, 18.0]);
        let red = h.bar.at(0.0, 0.5).unwrap();
        assert!(red.r() > red.g() && red.g() == red.b(), "{red:?}");
    }
}
