//! The images of a folder, one at a time.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "READ SEQUENCE",
    group: "BUFFER / IO",
    about: "Loads the images of a folder one at a time. The graph after it works on each: step through them, and EXPORT ALL \
            on a Write node writes one file for every image. Opening one image picks its whole folder.",
    words: "open load import files folder frames batch series lights subs",
    class: Class::Buffer,
    inputs: &[],
    // The file is the image that shows now; those beside it make the sequence. So a sequence is a Read File
    // node in all that the engine does, and other parameters change no pixel.
    params: &[
        param("file", ParamKind::Open),
        choice("data", &["Auto", "Linear", "Normalized"]),
        param("only", ParamKind::Name),
    ],
    work: Work::Read,
    ..OP
};
