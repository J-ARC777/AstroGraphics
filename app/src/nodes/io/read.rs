//! An image file.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "READ FILE",
    group: "BUFFER / IO",
    about: "Loads a TIFF or FITS image.",
    words: "open load import file",
    class: Class::Buffer,
    inputs: &[],
    params: &[param("file", ParamKind::Open)],
    work: Work::Read,
    ..OP
};
