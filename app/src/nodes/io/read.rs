//! An image file.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "READ FILE",
    group: "BUFFER / IO",
    about: "Loads a TIFF, FITS, PNG or JPG image.",
    words: "open load import file",
    class: Class::Buffer,
    inputs: &[],
    // The type says how to look at the image. It changes no pixel, so it is not in the cache key either.
    params: &[param("file", ParamKind::Open), choice("data", &["Auto", "Linear", "Normalized"])],
    work: Work::Read,
    ..OP
};
