//! Path: a file or a folder.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "PATH",
    about: "A file for Read File, or a folder for Write.",
    words: "file folder name location",
    params: &[param("path", ParamKind::Open)],
    ..DATA
};
