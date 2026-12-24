//! Process Reel Export: a small image of every step of an edit.
use crate::application::params::text;
use crate::nodes::prelude::*;

/// Places of the parameters.
pub const SIZE: usize = 1;
pub const FORMAT: usize = 2;
pub const QUALITY: usize = 3;
pub const LINEAR: usize = 4;
pub const REEL: usize = 5;
pub const TEXT_ON: usize = 6;
pub const TEXT_SIZE: usize = 7;
pub const POSITION: usize = 8;
pub const NUMBERS: usize = 9;
/// The text of the first input. Those of the others follow.
pub const TEXTS: usize = 10;

/// How many steps it takes.
pub const MOST: usize = 16;

pub const NODE: Spec = Spec {
    name: "PROCESS REEL EXPORT",
    group: "BUFFER / IO",
    about: "Shows an edit step by step: saves a small image of every node that you wire into it when you press EXPORT. \
            A new input shows up as soon as the last one has a wire. The files are numbered in the order of the inputs \
            and named after the nodes. It can also write one reel with all steps in it, and put a text onto each \
            image. It never writes over a file.",
    words: "breakdown contact sheet thumbnails steps demo small images before after tutorial label caption",
    class: Class::Buffer,
    inputs: &[Ty::Image],
    grows: MOST,
    output: None,
    params: &[
        param("folder", ParamKind::Folder),
        float("size", 128.0, 2048.0, 512.0, 0).tip("Pixels along the longer side. Smaller images stay as they are."),
        choice("format", &["JPG", "PNG"]),
        float("quality", 1.0, 100.0, 90.0, 0),
        choice("linear", &["Stretched", "As it is"])
            .tip("How a step with linear data looks, which would be nearly black: stretched like in the filmstrip, or as it is."),
        choice("reel", &["Off", "Row", "Grid"]).tip("One more image with all steps in it."),
        choice("text", OFF_ON).tip("Writes the name of the step, or a text of yours, onto each image."),
        float("text_size", 2.0, 10.0, 5.0, 1).tip("Height of the letters, in percent of the height of the image."),
        choice("position", &["Bottom left", "Bottom right", "Top left", "Top right"]),
        choice("numbers", OFF_ON).tip("Puts the number of the step before its text."),
        text("text_1"),
        text("text_2"),
        text("text_3"),
        text("text_4"),
        text("text_5"),
        text("text_6"),
        text("text_7"),
        text("text_8"),
        text("text_9"),
        text("text_10"),
        text("text_11"),
        text("text_12"),
        text("text_13"),
        text("text_14"),
        text("text_15"),
        text("text_16"),
    ],
    work: Work::Write,
    offers: Some(offers),
    ..OP
};

fn offers(n: &Node, param: usize, option: Option<usize>) -> bool {
    match (param, option) {
        (QUALITY, None) => n.choice(FORMAT) == 0,
        (TEXT_SIZE | POSITION | NUMBERS, None) => n.choice(TEXT_ON) == 1,
        (TEXTS.., None) => n.choice(TEXT_ON) == 1 && n.inputs.get(param - TEXTS).is_some_and(|i| i.is_some()),
        _ => true,
    }
}
