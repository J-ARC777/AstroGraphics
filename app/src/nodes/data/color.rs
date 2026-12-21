//! Color: red, green and blue.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "COLOR",
    about: "A color. Its red, green and blue can each drive a parameter.",
    words: "rgb swatch picker tint",
    params: &[float("red", 0.0, 1.0, 0.5, 3), float("green", 0.0, 1.0, 0.5, 3), float("blue", 0.0, 1.0, 0.5, 3)],
    panel: Some(Panel { shows_input: false, draw: panel, sliders: None }),
    ..DATA
};

fn panel(ui: &mut Ui, n: &Node, _: Option<&Behind>) -> Vec<(usize, f32)> {
    let old = [0, 1, 2].map(|i| n.float(i));
    let mut new = old;
    ui.scope(|ui| {
        ui.spacing_mut().interact_size = vec2(ui.available_width().min(220.0), 24.0);
        ui.color_edit_button_rgb(&mut new);
    });
    if new == old { vec![] } else { new.into_iter().enumerate().collect() }
}
