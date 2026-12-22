//! An image file.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "READ FILE",
    group: "BUFFER / IO",
    about: "Loads a TIFF, FITS, PNG or JPG image, or camera raw as DNG. Other raw formats, such as CR3, NEF or ARW, have to \
            become DNG first; Adobe DNG Converter does that and is free. Debayer turns a raw one-channel color sensor image into colors \
            as it loads (bilinear), with the pattern of the camera. An image with a color profile comes in with the \
            colors of sRGB, and keeps its tones. A profile set to Ignore leaves its numbers as they are.",
    words: "open load import camera raw dng cr2 cr3 nef arw raf file debayer bayer cfa raw demosaic icc color profile exif metadata",
    class: Class::Buffer,
    inputs: &[],
    // The type says how to look at the image. It changes no pixel, so it is not in the cache key either.
    // Bayer makes colors from a raw one-channel sensor image as it loads, so that every size has them.
    params: &[
        param("file", ParamKind::Open),
        choice("data", &["Auto", "Linear", "Normalized"]),
        choice("debayer", crate::application::io::image_io::BAYER),
        choice("profile", &["Convert", "Ignore"]),
    ],
    work: Work::Read,
    ..OP
};
