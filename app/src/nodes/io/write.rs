//! Where the result goes.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "WRITE",
    group: "BUFFER / IO",
    about: "Saves its input as TIFF or FITS when you press EXPORT.",
    words: "save export output file",
    class: Class::Buffer,
    inputs: &[Ty::Image],
    output: None,
    params: &[param("file", ParamKind::Save), choice("depth", DEPTHS)],
    work: Work::Write,
    ..OP
};
